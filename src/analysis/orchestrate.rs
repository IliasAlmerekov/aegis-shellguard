use std::path::Path;
use std::time::Instant;

#[cfg(feature = "language-analysis")]
use aegis_language::SourceLanguage;
#[cfg(feature = "language-analysis")]
use aegis_language::protocol::Response;
#[cfg(feature = "language-analysis")]
use aegis_types::SourceOrigin;
use aegis_types::{AnalysisStatus, Assessment, DegradationReason};

#[cfg(feature = "language-analysis")]
use super::mapping::{ProvenanceContext, map_adapter_result};
use super::merge::{LanguageAnalysisResult, merge_analysis};
#[cfg(feature = "language-analysis")]
use super::queue::{AnalysisQueue, QueueBudget, QueueTarget};
use super::router::{Resolution, RoutedTarget, resolve_for_analysis, route_with_home};
#[cfg(feature = "language-analysis")]
use super::shell_scan::{fold_result, scan_shell_source};
#[cfg(feature = "language-analysis")]
use super::worker_client::{RequestKind, TargetRequest, TargetResult, Worker, WorkerError};
use super::{AnalysisCwd, OrchestrationBudget};
use aegis_scanner::Scanner;

#[derive(Debug, Clone)]
pub enum Outcome {
    NotStarted {
        baseline: Assessment,
    },
    Analyzed {
        assessment: Assessment,
        target_count: usize,
    },
}

pub async fn run_with_budget(
    command: &str,
    baseline: &Assessment,
    aegis_path: Option<&str>,
    trusted_aliases: &[(&str, &str)],
    budget: OrchestrationBudget,
) -> Outcome {
    let builtin_scanner = aegis_scanner::scanner_for(&[])
        .inspect_err(|error| {
            tracing::warn!(%error, "built-in Scanner unavailable; Bash targets degrade");
        })
        .ok();
    run_with_budget_in_cwd(
        AnalysisRequest {
            command,
            baseline,
            aegis_path,
            trusted_aliases,
            budget,
        },
        AnalysisCwd::Resolved(Path::new(".")),
        builtin_scanner.as_deref(),
    )
    .await
}

#[derive(Clone, Copy)]
pub struct AnalysisRequest<'a> {
    pub command: &'a str,
    pub baseline: &'a Assessment,
    pub aegis_path: Option<&'a str>,
    pub trusted_aliases: &'a [(&'a str, &'a str)],
    pub budget: OrchestrationBudget,
}

pub async fn run_with_budget_in_cwd(
    request: AnalysisRequest<'_>,
    command_cwd: AnalysisCwd<'_>,
    shell_scanner: Option<&Scanner>,
) -> Outcome {
    let AnalysisRequest {
        command,
        baseline,
        aegis_path,
        trusted_aliases,
        budget,
    } = request;
    let session_deadline = Instant::now() + budget.total_timeout;
    let home = aegis_config::home_dir();
    let routed = route_with_home(command, trusted_aliases, home.as_deref());
    if routed.is_empty() {
        return Outcome::NotStarted {
            baseline: baseline.clone(),
        };
    }
    let mut intake = Intake::new(&routed, budget, session_deadline, command_cwd);

    for target in routed {
        let Some(shape) = intake.admit(&target) else {
            continue;
        };
        let Some(resolution) = intake.resolve(target).await else {
            break;
        };
        intake.record(resolution, shape);
    }

    #[cfg(not(feature = "language-analysis"))]
    {
        let _ = (aegis_path, shell_scanner);
        if let Some(outcome) = intake.finish_without_language_analysis(baseline) {
            return outcome;
        }
    }

    #[cfg(feature = "language-analysis")]
    intake.drain_queue(aegis_path, shell_scanner).await;

    intake.finish(baseline)
}

struct Intake<'a> {
    budget: OrchestrationBudget,
    session_deadline: Instant,
    command_cwd: AnalysisCwd<'a>,
    per_target: Vec<LanguageAnalysisResult>,
    script_files: usize,
    launcher_operand_candidates: usize,
    unresolved_execution: bool,
    #[cfg(feature = "language-analysis")]
    queue: AnalysisQueue,
    #[cfg(not(feature = "language-analysis"))]
    any_resolved: bool,
}

struct TargetShape {
    is_launcher_operand: bool,
    #[cfg(feature = "language-analysis")]
    origin: SourceOrigin,
    #[cfg(feature = "language-analysis")]
    file_path: Option<String>,
}

impl<'a> Intake<'a> {
    fn new(
        routed: &[RoutedTarget],
        budget: OrchestrationBudget,
        session_deadline: Instant,
        command_cwd: AnalysisCwd<'a>,
    ) -> Self {
        let unresolved_execution = routed.iter().any(|target| {
            matches!(
                target,
                RoutedTarget::Unresolved {
                    reason: DegradationReason::DynamicSource
                } | RoutedTarget::Dynamic {
                    reason: DegradationReason::DynamicSource,
                    ..
                }
            )
        });
        Self {
            budget,
            session_deadline,
            command_cwd,
            per_target: Vec::new(),
            script_files: 0,
            launcher_operand_candidates: 0,
            unresolved_execution,
            #[cfg(feature = "language-analysis")]
            queue: AnalysisQueue::new(QueueBudget {
                max_depth: budget.max_depth,
                max_targets: budget.max_targets,
                max_aggregate_bytes: budget.max_aggregate_bytes,
                deadline: Some(session_deadline),
            }),
            #[cfg(not(feature = "language-analysis"))]
            any_resolved: false,
        }
    }

    fn admit(&mut self, target: &RoutedTarget) -> Option<TargetShape> {
        let max_launcher_operand_candidates = self.budget.max_script_files.saturating_mul(4);
        let (is_script_file, is_launcher_operand) = match target {
            RoutedTarget::Unresolved { reason } => {
                self.per_target.push(degraded(*reason));
                return None;
            }
            RoutedTarget::Inline { source, .. } => {
                if source.len() > self.budget.inline_source_limit_bytes {
                    self.per_target
                        .push(degraded(DegradationReason::LimitExceeded));
                    return None;
                }
                (false, false)
            }
            RoutedTarget::ScriptFile { .. } | RoutedTarget::DirectExec { .. } => (true, false),
            RoutedTarget::LauncherOperand { .. } => {
                self.launcher_operand_candidates += 1;
                if self.launcher_operand_candidates > max_launcher_operand_candidates {
                    self.per_target
                        .push(degraded(DegradationReason::LimitExceeded));
                    return None;
                }
                (false, true)
            }
            RoutedTarget::Dynamic { .. } => (false, false),
        };
        if is_script_file {
            self.script_files += 1;
            if self.script_files > self.budget.max_script_files {
                self.per_target
                    .push(degraded(DegradationReason::LimitExceeded));
                return None;
            }
        }
        Some(TargetShape {
            is_launcher_operand,
            #[cfg(feature = "language-analysis")]
            origin: match target {
                RoutedTarget::Inline { .. } => SourceOrigin::Inline,
                RoutedTarget::Dynamic { .. } => SourceOrigin::Stdin,
                _ => SourceOrigin::ScriptFile,
            },
            #[cfg(feature = "language-analysis")]
            file_path: match target {
                RoutedTarget::ScriptFile { path, .. }
                | RoutedTarget::DirectExec { path }
                | RoutedTarget::LauncherOperand { path } => {
                    Some(path.to_string_lossy().into_owned())
                }
                _ => None,
            },
        })
    }

    async fn resolve(&mut self, target: RoutedTarget) -> Option<Resolution> {
        let Some(remaining) = self.session_deadline.checked_duration_since(Instant::now()) else {
            self.per_target
                .push(degraded(DegradationReason::LimitExceeded));
            return None;
        };
        match tokio::time::timeout(
            remaining,
            resolve_for_analysis(
                target,
                self.command_cwd,
                self.budget.script_file_limit_bytes,
            ),
        )
        .await
        {
            Ok(resolution) => Some(resolution),
            Err(_) => {
                self.per_target
                    .push(degraded(DegradationReason::LimitExceeded));
                None
            }
        }
    }

    fn record(&mut self, resolution: Resolution, shape: TargetShape) {
        match resolution {
            Resolution::Resolved {
                #[cfg(feature = "language-analysis")]
                language,
                #[cfg(feature = "language-analysis")]
                source,
                #[cfg(feature = "language-analysis")]
                source_hash,
                #[cfg(feature = "language-analysis")]
                source_byte_offset,
                ..
            } => {
                if shape.is_launcher_operand {
                    self.script_files += 1;
                    if self.script_files > self.budget.max_script_files {
                        self.per_target
                            .push(degraded(DegradationReason::LimitExceeded));
                        return;
                    }
                }
                #[cfg(feature = "language-analysis")]
                push_with_degradation(
                    &mut self.queue,
                    QueueTarget::new(language, source, 0)
                        .with_source_hash(source_hash)
                        .with_source_byte_offset(source_byte_offset)
                        .with_provenance(shape.origin, shape.file_path),
                    &mut self.per_target,
                );
                #[cfg(not(feature = "language-analysis"))]
                {
                    self.any_resolved = true;
                }
            }
            Resolution::Degraded(reason) => {
                self.unresolved_execution |= reason == DegradationReason::DynamicSource;
                self.per_target.push(degraded(reason));
            }
            Resolution::NotApplicable => {}
        }
    }

    fn finish(self, baseline: &Assessment) -> Outcome {
        let aggregated = aggregate(&self.per_target);
        let mut assessment = merge_analysis(baseline, &aggregated);
        assessment.effect_opaque |= self.unresolved_execution;
        Outcome::Analyzed {
            assessment,
            target_count: self.per_target.len(),
        }
    }

    #[cfg(not(feature = "language-analysis"))]
    fn finish_without_language_analysis(&mut self, baseline: &Assessment) -> Option<Outcome> {
        if self.per_target.is_empty() {
            if self.any_resolved {
                let mut assessment = baseline.clone();
                assessment.effect_opaque = true;
                return Some(Outcome::Analyzed {
                    assessment,
                    target_count: 0,
                });
            }
            return Some(Outcome::NotStarted {
                baseline: baseline.clone(),
            });
        }
        self.unresolved_execution |= self.any_resolved;
        None
    }

    #[cfg(feature = "language-analysis")]
    async fn drain_queue(&mut self, aegis_path: Option<&str>, shell_scanner: Option<&Scanner>) {
        while let Some(target) = self.queue.pop() {
            let Some(remaining) = self.session_deadline.checked_duration_since(Instant::now())
            else {
                self.per_target
                    .push(degraded(DegradationReason::LimitExceeded));
                break;
            };
            let request = TargetRequest {
                request_id: 1,
                language: target.language,
                source: target.source.as_bytes().to_vec(),
                kind: RequestKind::Analyze,
            };
            let results: Vec<TargetResult> = match Worker::spawn(aegis_path).await {
                Ok(mut worker) => worker.analyze(vec![request], remaining).await,
                Err(_) => vec![TargetResult::Failed(WorkerError::Closed)],
            };
            let result = results
                .into_iter()
                .next()
                .unwrap_or(TargetResult::Failed(WorkerError::Closed));
            let (mut analysis, recursive_targets) = map_target_result(result, &target);
            if target.language == SourceLanguage::Bash {
                let shell_scan = match shell_scanner {
                    Some(scanner) => scan_shell_source(scanner, &target.source),
                    None => degraded(DegradationReason::GrammarUnavailable),
                };
                fold_result(&mut analysis, shell_scan);
            }
            self.per_target.push(analysis);
            for recursive in recursive_targets {
                push_with_degradation(&mut self.queue, recursive, &mut self.per_target);
            }
        }
    }
}

fn degraded(reason: DegradationReason) -> LanguageAnalysisResult {
    LanguageAnalysisResult {
        status: AnalysisStatus::Degraded,
        matches: Vec::new(),
        degradation_reasons: vec![reason],
    }
}

#[cfg(feature = "language-analysis")]
fn push_with_degradation(
    queue: &mut AnalysisQueue,
    target: QueueTarget,
    per_target: &mut Vec<LanguageAnalysisResult>,
) {
    if let Some(reason) = queue.push(target).degradation_reason() {
        per_target.push(LanguageAnalysisResult {
            status: AnalysisStatus::Degraded,
            matches: Vec::new(),
            degradation_reasons: vec![reason],
        });
    }
}

#[cfg(feature = "language-analysis")]
fn map_target_result(
    result: TargetResult,
    target: &QueueTarget,
) -> (LanguageAnalysisResult, Vec<QueueTarget>) {
    match result {
        TargetResult::Responded(Response::Analyzed { result }) => {
            let mut outcome = map_adapter_result(
                &result,
                ProvenanceContext {
                    language: target.language,
                    source_origin: target.source_origin,
                    file_path: target.file_path.as_deref(),
                    source_hash: Some(target.source_hash.as_str()),
                },
                target.depth,
            );
            if target.source_byte_offset > 0 {
                for matched in &mut outcome.analysis.matches {
                    if let aegis_types::MatchEvidence::LanguageRule { provenance, .. } =
                        &mut matched.evidence
                        && let Some(span) = &mut provenance.span
                    {
                        span.byte_start += target.source_byte_offset;
                        span.byte_end += target.source_byte_offset;
                        if span.line == 1 {
                            span.column += target.source_byte_offset as u32;
                        }
                    }
                }
            }
            (outcome.analysis, outcome.recursive_targets)
        }
        TargetResult::Responded(Response::UnsupportedLanguage) => (
            LanguageAnalysisResult {
                status: AnalysisStatus::Degraded,
                matches: Vec::new(),
                degradation_reasons: vec![DegradationReason::GrammarUnavailable],
            },
            Vec::new(),
        ),
        TargetResult::Responded(_) => (
            LanguageAnalysisResult {
                status: AnalysisStatus::Degraded,
                matches: Vec::new(),
                degradation_reasons: vec![DegradationReason::WorkerFailure],
            },
            Vec::new(),
        ),
        TargetResult::Failed(err) => (
            LanguageAnalysisResult {
                status: AnalysisStatus::Degraded,
                matches: Vec::new(),
                degradation_reasons: vec![DegradationReason::from(err)],
            },
            Vec::new(),
        ),
    }
}

fn aggregate(per_target: &[LanguageAnalysisResult]) -> LanguageAnalysisResult {
    let mut matches = Vec::new();
    let mut reasons: Vec<DegradationReason> = Vec::new();
    let mut any_degraded = false;
    for r in per_target {
        matches.extend(r.matches.iter().cloned());
        for reason in &r.degradation_reasons {
            if !reasons.contains(reason) {
                reasons.push(*reason);
            }
        }
        if r.status == AnalysisStatus::Degraded {
            any_degraded = true;
        }
    }
    let status = if any_degraded {
        AnalysisStatus::Degraded
    } else if !matches.is_empty() {
        AnalysisStatus::Complete
    } else {
        AnalysisStatus::NotApplicable
    };
    LanguageAnalysisResult {
        status,
        matches,
        degradation_reasons: reasons,
    }
}
