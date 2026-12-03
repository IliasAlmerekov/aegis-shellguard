#![cfg(feature = "language-analysis")]
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test helpers fail loudly"
)]

mod support;

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use aegis::analysis::{
    AnalysisCwd, AnalysisRequest, OrchestrationBudget, Outcome, run_with_budget,
    run_with_budget_in_cwd,
};
use aegis_policy::PolicyRulesResult;
use aegis_policy::{
    ExecutionTransport, PolicyAction, PolicyAllowlistResult, PolicyBlocklistResult, PolicyCiState,
    PolicyConfigFlags, PolicyExecutionContext, PolicyInput, evaluate_policy,
};
use aegis_types::{
    AllowlistOverrideLevel, AnalysisStatus, CiPolicy, DegradationReason, MatchEvidence, Mode,
    RiskLevel, SnapshotPolicy,
};
use support::safe_baseline;

#[cfg(unix)]
fn worker_fixture(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    support::write_executable(&path, &format!("#!/bin/sh\n{body}\n"));
    path
}

fn budget_with_timeout(total_timeout: Duration) -> OrchestrationBudget {
    OrchestrationBudget {
        total_timeout,
        ..OrchestrationBudget::L1_DEFAULT
    }
}

#[tokio::test]
async fn run_resolves_relative_script_file_against_command_cwd() {
    let workspace = tempfile::tempdir().unwrap();
    std::fs::write(workspace.path().join("run.py"), "print('ok')\n").unwrap();
    let baseline = safe_baseline();

    let outcome = run_with_budget_in_cwd(
        AnalysisRequest {
            command: "python3 ./run.py",
            baseline: &baseline,
            aegis_path: Some(env!("CARGO_BIN_EXE_aegis")),
            trusted_aliases: &[],
            budget: OrchestrationBudget {
                total_timeout: Duration::from_secs(2),
                ..OrchestrationBudget::L1_DEFAULT
            },
        },
        AnalysisCwd::Resolved(workspace.path()),
        None,
    )
    .await;
    let assessment = match outcome {
        Outcome::Analyzed { assessment, .. } => assessment,
        other @ Outcome::NotStarted { .. } => {
            panic!("relative script file must be analyzed: {other:?}")
        }
    };

    assert_eq!(
        assessment.analysis.as_ref().map(|analysis| analysis.status),
        Some(AnalysisStatus::NotApplicable),
        "{assessment:?}"
    );
}

#[tokio::test]
async fn run_resolves_relative_direct_exec_against_command_cwd() {
    let workspace = tempfile::tempdir().unwrap();
    std::fs::write(
        workspace.path().join("direct-script"),
        "#!/usr/bin/env python3\nimport os\nos.remove('victim')\n",
    )
    .unwrap();
    let baseline = safe_baseline();

    let outcome = run_with_budget_in_cwd(
        AnalysisRequest {
            command: "./direct-script",
            baseline: &baseline,
            aegis_path: Some(env!("CARGO_BIN_EXE_aegis")),
            trusted_aliases: &[],
            budget: OrchestrationBudget {
                total_timeout: Duration::from_secs(2),
                ..OrchestrationBudget::L1_DEFAULT
            },
        },
        AnalysisCwd::Resolved(workspace.path()),
        None,
    )
    .await;
    let assessment = match outcome {
        Outcome::Analyzed { assessment, .. } => assessment,
        other @ Outcome::NotStarted { .. } => {
            panic!("relative direct executable must be analyzed: {other:?}")
        }
    };

    assert!(
        assessment
            .matched
            .iter()
            .any(|matched| matched.pattern.id.as_ref() == "LANG-FS-DEL")
    );
}

#[tokio::test]
async fn run_degrades_relative_script_when_command_cwd_is_unavailable() {
    let baseline = safe_baseline();

    let outcome = run_with_budget_in_cwd(
        AnalysisRequest {
            command: "python3 ./aegis-unavailable-cwd-source.py",
            baseline: &baseline,
            aegis_path: Some(env!("CARGO_BIN_EXE_aegis")),
            trusted_aliases: &[],
            budget: OrchestrationBudget {
                total_timeout: Duration::from_secs(2),
                ..OrchestrationBudget::L1_DEFAULT
            },
        },
        AnalysisCwd::Unavailable,
        None,
    )
    .await;
    let assessment = match outcome {
        Outcome::Analyzed { assessment, .. } => assessment,
        other @ Outcome::NotStarted { .. } => {
            panic!("unavailable cwd must produce degradation: {other:?}")
        }
    };

    assert!(assessment.analysis.as_ref().is_some_and(|analysis| {
        analysis
            .degradation_reasons
            .contains(&DegradationReason::DynamicSource)
    }));
}

#[tokio::test]
async fn run_degrades_relative_direct_exec_after_dynamic_cd() {
    let baseline = safe_baseline();

    let workspace = tempfile::tempdir().unwrap();
    let outcome = run_with_budget_in_cwd(
        AnalysisRequest {
            command: "cd -- $(mktemp -d) && ./script.py",
            baseline: &baseline,
            aegis_path: Some(env!("CARGO_BIN_EXE_aegis")),
            trusted_aliases: &[],
            budget: OrchestrationBudget {
                total_timeout: Duration::from_secs(2),
                ..OrchestrationBudget::L1_DEFAULT
            },
        },
        AnalysisCwd::Resolved(workspace.path()),
        None,
    )
    .await;
    let assessment = match outcome {
        Outcome::Analyzed {
            assessment,
            target_count,
        } => {
            assert_eq!(target_count, 1, "the unresolvable target is retained");
            assessment
        }
        other @ Outcome::NotStarted { .. } => {
            panic!("dynamic cwd must produce degradation: {other:?}")
        }
    };

    assert!(assessment.analysis.as_ref().is_some_and(|analysis| {
        analysis.status == AnalysisStatus::Degraded
            && analysis
                .degradation_reasons
                .contains(&DegradationReason::DynamicSource)
    }));
}

#[tokio::test]
async fn run_preserves_dynamic_source_as_typed_degradation() {
    let baseline = safe_baseline();
    let outcome = run_with_budget(
        "unknown-producer | python3",
        &baseline,
        Some(env!("CARGO_BIN_EXE_aegis")),
        &[],
        budget_with_timeout(Duration::from_secs(2)),
    )
    .await;
    let assessment = match outcome {
        Outcome::Analyzed { assessment, .. } => assessment,
        other @ Outcome::NotStarted { .. } => {
            panic!("dynamic source must produce a degraded assessment: {other:?}")
        }
    };

    assert_eq!(
        assessment.analysis.as_ref().map(|a| a.status),
        Some(AnalysisStatus::Degraded)
    );
    assert!(assessment.analysis.as_ref().is_some_and(|a| {
        a.degradation_reasons
            .contains(&DegradationReason::DynamicSource)
    }));
}

#[cfg(unix)]
#[tokio::test]
async fn worker_failures_degrade_the_full_assessment_without_fail_open() {
    let fixtures = tempfile::tempdir().expect("temporary worker fixture directory");
    let failures = [
        ("crash", "exit 9"),
        ("timeout", "sleep 5"),
        (
            "pipe-noise",
            "printf 'not-a-language-worker-frame'; cat >/dev/null",
        ),
    ];

    for (name, body) in failures {
        let worker = worker_fixture(fixtures.path(), name, body);
        let baseline = safe_baseline();
        let started = Instant::now();
        let outcome = run_with_budget(
            "python3 -c 'print(1)'",
            &baseline,
            worker.to_str(),
            &[],
            OrchestrationBudget {
                total_timeout: Duration::from_millis(50),
                ..OrchestrationBudget::L1_DEFAULT
            },
        )
        .await;

        assert!(
            started.elapsed() < Duration::from_secs(2),
            "{name} must observe the bounded worker deadline"
        );
        let assessment = match outcome {
            Outcome::Analyzed { assessment, .. } => assessment,
            other @ Outcome::NotStarted { .. } => {
                panic!("{name} must return a degraded Assessment, got {other:?}")
            }
        };
        assert_eq!(
            assessment.risk,
            RiskLevel::Safe,
            "{name}: baseline risk is retained"
        );
        assert!(
            assessment.matched.is_empty(),
            "{name}: failure must add no Match"
        );
        assert!(
            assessment.analysis.as_ref().is_some_and(|analysis| {
                analysis.status == AnalysisStatus::Degraded
                    && analysis
                        .degradation_reasons
                        .contains(&DegradationReason::WorkerFailure)
            }),
            "{name} must degrade as WorkerFailure: {assessment:?}"
        );
        let decision = evaluate_policy(PolicyInput {
            assessment: &assessment,
            mode: Mode::Protect,
            ci_state: PolicyCiState { detected: true },
            allowlist: PolicyAllowlistResult { matched: false },
            blocklist: PolicyBlocklistResult { matched: false },
            config_flags: PolicyConfigFlags {
                ci_policy: CiPolicy::Block,
                allowlist_override_level: AllowlistOverrideLevel::Never,
                snapshot_policy: SnapshotPolicy::Selective,
            },
            execution_context: PolicyExecutionContext {
                transport: ExecutionTransport::Shell,
                applicable_snapshot_plugins: &[],
            },
            rules: PolicyRulesResult::default(),
        });
        assert_eq!(
            decision.decision,
            PolicyAction::Block,
            "{name}: non-interactive CI must deny WorkerFailure"
        );
    }
}

#[tokio::test]
async fn run_resolves_script_file_and_honors_file_limit() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("danger.py");
    std::fs::write(&path, "import os\nos.remove('victim')\n").unwrap();
    let command = format!("python3 {}", path.display());
    let baseline = safe_baseline();

    let analyzed = run_with_budget(
        &command,
        &baseline,
        Some(env!("CARGO_BIN_EXE_aegis")),
        &[],
        budget_with_timeout(Duration::from_secs(2)),
    )
    .await;
    let assessment = match analyzed {
        Outcome::Analyzed { assessment, .. } => assessment,
        other @ Outcome::NotStarted { .. } => panic!("script file must be analyzed: {other:?}"),
    };
    assert!(
        assessment
            .matched
            .iter()
            .any(|m| m.pattern.id.as_ref() == "LANG-FS-DEL")
    );

    let degraded = run_with_budget(
        &command,
        &baseline,
        Some(env!("CARGO_BIN_EXE_aegis")),
        &[],
        OrchestrationBudget {
            script_file_limit_bytes: 1,
            total_timeout: Duration::from_secs(2),
            ..OrchestrationBudget::L1_DEFAULT
        },
    )
    .await;
    let assessment = match degraded {
        Outcome::Analyzed { assessment, .. } => assessment,
        other @ Outcome::NotStarted { .. } => panic!("oversized script must degrade: {other:?}"),
    };
    assert!(assessment.analysis.as_ref().is_some_and(|a| {
        a.degradation_reasons
            .contains(&DegradationReason::LimitExceeded)
    }));
}

#[tokio::test]
async fn run_degrades_missing_script_file_instead_of_auto_safe() {
    let baseline = safe_baseline();
    let outcome = run_with_budget(
        "python3 /definitely/missing/aegis-language-test.py",
        &baseline,
        Some(env!("CARGO_BIN_EXE_aegis")),
        &[],
        budget_with_timeout(Duration::from_secs(2)),
    )
    .await;
    let assessment = match outcome {
        Outcome::Analyzed { assessment, .. } => assessment,
        other @ Outcome::NotStarted { .. } => {
            panic!("missing script must produce degradation: {other:?}")
        }
    };
    assert!(assessment.analysis.as_ref().is_some_and(|a| {
        a.degradation_reasons
            .contains(&DegradationReason::UnsafeSource)
    }));
}

#[tokio::test]
async fn run_analyzes_direct_exec_with_verified_shebang() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("direct-script");
    std::fs::write(
        &path,
        "#!/usr/bin/env python3\nimport os\nos.remove('victim')\n",
    )
    .unwrap();
    let baseline = safe_baseline();
    let outcome = run_with_budget(
        &path.display().to_string(),
        &baseline,
        Some(env!("CARGO_BIN_EXE_aegis")),
        &[],
        budget_with_timeout(Duration::from_secs(2)),
    )
    .await;
    let assessment = match outcome {
        Outcome::Analyzed { assessment, .. } => assessment,
        other @ Outcome::NotStarted { .. } => {
            panic!("verified direct script must be analyzed: {other:?}")
        }
    };
    assert!(
        assessment
            .matched
            .iter()
            .any(|m| m.pattern.id.as_ref() == "LANG-FS-DEL")
    );
}

#[tokio::test]
async fn run_records_target_aggregate_and_total_time_budget_exhaustion() {
    let baseline = safe_baseline();
    for budget in [
        OrchestrationBudget {
            inline_source_limit_bytes: 1,
            total_timeout: Duration::from_secs(2),
            ..OrchestrationBudget::L1_DEFAULT
        },
        OrchestrationBudget {
            max_targets: 0,
            total_timeout: Duration::from_secs(2),
            ..OrchestrationBudget::L1_DEFAULT
        },
        OrchestrationBudget {
            max_aggregate_bytes: 1,
            total_timeout: Duration::from_secs(2),
            ..OrchestrationBudget::L1_DEFAULT
        },
        OrchestrationBudget {
            total_timeout: Duration::ZERO,
            ..OrchestrationBudget::L1_DEFAULT
        },
    ] {
        let outcome = run_with_budget(
            "python3 -c 'print(1)'",
            &baseline,
            Some(env!("CARGO_BIN_EXE_aegis")),
            &[],
            budget,
        )
        .await;
        let assessment = match outcome {
            Outcome::Analyzed { assessment, .. } => assessment,
            other @ Outcome::NotStarted { .. } => {
                panic!("budget exhaustion must degrade: {other:?}")
            }
        };
        assert!(
            assessment.analysis.as_ref().is_some_and(|a| a
                .degradation_reasons
                .contains(&DegradationReason::LimitExceeded)),
            "{assessment:?}"
        );
    }
}

#[tokio::test]
async fn script_resolution_is_inside_total_deadline_and_preserves_original_byte_hash() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bom.py");
    let bytes = b"\xEF\xBB\xBFimport os\nos.remove('victim')\n";
    std::fs::write(&path, bytes).unwrap();
    let command = format!("python3 {}", path.display());
    let baseline = safe_baseline();

    let timed_out = run_with_budget(
        &command,
        &baseline,
        Some(env!("CARGO_BIN_EXE_aegis")),
        &[],
        OrchestrationBudget {
            total_timeout: Duration::ZERO,
            ..OrchestrationBudget::L1_DEFAULT
        },
    )
    .await;
    let timed_out = match timed_out {
        Outcome::Analyzed { assessment, .. } => assessment,
        other @ Outcome::NotStarted { .. } => {
            panic!("zero deadline must degrade before file resolution: {other:?}")
        }
    };
    assert!(timed_out.analysis.as_ref().is_some_and(|a| {
        a.degradation_reasons
            .contains(&DegradationReason::LimitExceeded)
    }));

    let analyzed = run_with_budget(
        &command,
        &baseline,
        Some(env!("CARGO_BIN_EXE_aegis")),
        &[],
        budget_with_timeout(Duration::from_secs(2)),
    )
    .await;
    let analyzed = match analyzed {
        Outcome::Analyzed { assessment, .. } => assessment,
        other @ Outcome::NotStarted { .. } => panic!("BOM script must be analyzed: {other:?}"),
    };
    let expected_hash = support::installer::sha256_hex(bytes);
    let provenance = analyzed.matched.iter().find_map(|matched| {
        if let MatchEvidence::LanguageRule { provenance, .. } = &matched.evidence {
            Some(provenance)
        } else {
            None
        }
    });
    let provenance = provenance.expect("language match provenance");
    assert_eq!(
        provenance.source_hash.as_deref(),
        Some(expected_hash.as_str())
    );
    assert_eq!(
        provenance.span.map(|span| span.byte_start),
        Some(13),
        "BOM-prefixed spans must map back to original bytes"
    );
}

#[tokio::test]
async fn bom_script_match_on_the_first_line_maps_column_back_to_original_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bom.py");
    std::fs::write(&path, b"\xEF\xBB\xBFimport os; os.remove('victim')\n").unwrap();
    let command = format!("python3 {}", path.display());

    let analyzed = run_with_budget(
        &command,
        &safe_baseline(),
        Some(env!("CARGO_BIN_EXE_aegis")),
        &[],
        budget_with_timeout(Duration::from_secs(2)),
    )
    .await;
    let analyzed = match analyzed {
        Outcome::Analyzed { assessment, .. } => assessment,
        other @ Outcome::NotStarted { .. } => panic!("BOM script must be analyzed: {other:?}"),
    };
    let span = analyzed
        .matched
        .iter()
        .find_map(|matched| match &matched.evidence {
            MatchEvidence::LanguageRule { provenance, .. } => provenance.span,
            _ => None,
        })
        .expect("language match span");
    assert_eq!(
        (span.line, span.column, span.byte_start),
        (1, 15, 14),
        "a first-line span must shift its column by the BOM length"
    );
}

#[tokio::test]
async fn run_launcher_operand_directories_beyond_max_script_files_do_not_prompt() {
    let workspace = tempfile::tempdir().unwrap();
    let mut command = String::from("du -sh");
    for n in 1..=9 {
        let dir = workspace.path().join(format!("d{n}"));
        std::fs::create_dir(&dir).unwrap();
        let _ = write!(command, " {}", dir.display());
    }
    let baseline = safe_baseline();

    let outcome = run_with_budget_in_cwd(
        AnalysisRequest {
            command: &command,
            baseline: &baseline,
            aegis_path: Some(env!("CARGO_BIN_EXE_aegis")),
            trusted_aliases: &[],
            budget: OrchestrationBudget {
                total_timeout: Duration::from_secs(5),
                ..OrchestrationBudget::L1_DEFAULT
            },
        },
        AnalysisCwd::Resolved(workspace.path()),
        None,
    )
    .await;

    let assessment = match outcome {
        Outcome::Analyzed { assessment, .. } => assessment,
        other @ Outcome::NotStarted { .. } => {
            panic!("nine speculative directory operands must not fail closed: {other:?}")
        }
    };
    assert!(
        !assessment.analysis.as_ref().is_some_and(|a| a
            .degradation_reasons
            .contains(&DegradationReason::LimitExceeded)),
        "nine plain directories under the default 8-file budget must not report LimitExceeded: {assessment:?}"
    );
}

#[tokio::test]
async fn run_launcher_operand_candidates_beyond_the_pre_resolution_cap_fail_closed() {
    let workspace = tempfile::tempdir().unwrap();
    let mut command = String::from("du -sh");
    for n in 1..=6 {
        let dir = workspace.path().join(format!("d{n}"));
        std::fs::create_dir(&dir).unwrap();
        let _ = write!(command, " {}", dir.display());
    }
    let baseline = safe_baseline();

    let outcome = run_with_budget_in_cwd(
        AnalysisRequest {
            command: &command,
            baseline: &baseline,
            aegis_path: Some(env!("CARGO_BIN_EXE_aegis")),
            trusted_aliases: &[],
            budget: OrchestrationBudget {
                max_script_files: 1,
                total_timeout: Duration::from_secs(5),
                ..OrchestrationBudget::L1_DEFAULT
            },
        },
        AnalysisCwd::Resolved(workspace.path()),
        None,
    )
    .await;

    let (assessment, target_count) = match outcome {
        Outcome::Analyzed {
            assessment,
            target_count,
        } => (assessment, target_count),
        other @ Outcome::NotStarted { .. } => {
            panic!("candidates beyond the hard cap must fail closed: {other:?}")
        }
    };
    assert!(
        assessment.analysis.as_ref().is_some_and(|a| a
            .degradation_reasons
            .contains(&DegradationReason::LimitExceeded)),
        "{assessment:?}"
    );
    assert_eq!(
        target_count, 2,
        "only the two candidates past the pre-resolution cap (4) should be recorded; \
         the other four are speculative directories that resolve NotApplicable: {assessment:?}"
    );
}

#[tokio::test]
async fn run_launcher_operand_real_script_files_beyond_max_script_files_still_limit_exceeded() {
    let workspace = tempfile::tempdir().unwrap();
    let mut command = String::from("du -sh");
    for n in 1..=9 {
        let path = workspace.path().join(format!("script{n}.py"));
        std::fs::write(
            &path,
            "#!/usr/bin/env python3\nimport os\nos.remove('victim')\n",
        )
        .unwrap();
        let _ = write!(command, " {}", path.display());
    }
    let baseline = safe_baseline();

    let outcome = run_with_budget_in_cwd(
        AnalysisRequest {
            command: &command,
            baseline: &baseline,
            aegis_path: Some(env!("CARGO_BIN_EXE_aegis")),
            trusted_aliases: &[],
            budget: OrchestrationBudget {
                total_timeout: Duration::from_secs(10),
                ..OrchestrationBudget::L1_DEFAULT
            },
        },
        AnalysisCwd::Resolved(workspace.path()),
        None,
    )
    .await;

    let assessment = match outcome {
        Outcome::Analyzed { assessment, .. } => assessment,
        other @ Outcome::NotStarted { .. } => {
            panic!("nine real scripts must still be budgeted: {other:?}")
        }
    };
    assert!(
        assessment.analysis.as_ref().is_some_and(|a| a
            .degradation_reasons
            .contains(&DegradationReason::LimitExceeded)),
        "the ninth confirmed script must still exceed max_script_files: {assessment:?}"
    );
    assert!(
        assessment
            .matched
            .iter()
            .any(|m| m.pattern.id.as_ref() == "LANG-FS-DEL"),
        "the eight scripts under budget must still be analyzed: {assessment:?}"
    );
}

#[tokio::test]
async fn run_launcher_operand_mix_of_scripts_and_directories_only_budgets_real_scripts() {
    let workspace = tempfile::tempdir().unwrap();
    let mut command = String::from("du -sh");
    for n in 1..=3 {
        let path = workspace.path().join(format!("script{n}.py"));
        std::fs::write(
            &path,
            format!("#!/usr/bin/env python3\nimport os\nos.remove('victim{n}')\n"),
        )
        .unwrap();
        let _ = write!(command, " {}", path.display());
    }
    for n in 1..=8 {
        let dir = workspace.path().join(format!("d{n}"));
        std::fs::create_dir(&dir).unwrap();
        let _ = write!(command, " {}", dir.display());
    }
    let baseline = safe_baseline();

    let outcome = run_with_budget_in_cwd(
        AnalysisRequest {
            command: &command,
            baseline: &baseline,
            aegis_path: Some(env!("CARGO_BIN_EXE_aegis")),
            trusted_aliases: &[],
            budget: OrchestrationBudget {
                total_timeout: Duration::from_secs(10),
                ..OrchestrationBudget::L1_DEFAULT
            },
        },
        AnalysisCwd::Resolved(workspace.path()),
        None,
    )
    .await;

    let (assessment, target_count) = match outcome {
        Outcome::Analyzed {
            assessment,
            target_count,
        } => (assessment, target_count),
        other @ Outcome::NotStarted { .. } => {
            panic!("a mix of scripts and directories must still be analyzed: {other:?}")
        }
    };
    assert!(
        !assessment.analysis.as_ref().is_some_and(|a| a
            .degradation_reasons
            .contains(&DegradationReason::LimitExceeded)),
        "3 real scripts + 8 plain directories must stay under the 8-file budget: {assessment:?}"
    );
    assert_eq!(
        target_count, 3,
        "only the 3 real scripts should be recorded; the 8 directories resolve \
         NotApplicable and contribute nothing: {assessment:?}"
    );
    assert!(
        assessment
            .matched
            .iter()
            .any(|m| m.pattern.id.as_ref() == "LANG-FS-DEL"),
        "{assessment:?}"
    );
}

async fn language_provenance(command: &str) -> aegis_types::AnalysisProvenance {
    let outcome = run_with_budget(
        command,
        &safe_baseline(),
        Some(env!("CARGO_BIN_EXE_aegis")),
        &[],
        budget_with_timeout(Duration::from_secs(5)),
    )
    .await;
    let Outcome::Analyzed { assessment, .. } = outcome else {
        panic!("{command} must be analyzed: {outcome:?}");
    };
    assessment
        .matched
        .iter()
        .find_map(|matched| match &matched.evidence {
            MatchEvidence::LanguageRule { provenance, .. } => Some(provenance.clone()),
            _ => None,
        })
        .expect("language match provenance")
}

#[tokio::test]
async fn provenance_records_inline_source_without_a_file_path() {
    let provenance = language_provenance("python3 -c \"import os; os.remove('victim')\"").await;

    assert_eq!(provenance.source_origin, aegis_types::SourceOrigin::Inline);
    assert_eq!(provenance.file_path, None);
}

#[tokio::test]
async fn provenance_records_script_origin_and_path_for_every_script_target_kind() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("victim.py");
    std::fs::write(
        &script,
        "#!/usr/bin/env python3\nimport os\nos.remove('victim')\n",
    )
    .unwrap();
    let path = script.to_string_lossy().into_owned();

    for command in [
        format!("python3 {path}"),
        path.clone(),
        format!("du -sh {path}"),
    ] {
        let provenance = language_provenance(&command).await;
        assert_eq!(
            provenance.source_origin,
            aegis_types::SourceOrigin::ScriptFile,
            "{command}"
        );
        assert_eq!(
            provenance.file_path.as_deref(),
            Some(path.as_str()),
            "{command}"
        );
    }
}
