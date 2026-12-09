use std::path::Path;

use aegis_config::ConfigSourceLayer;
use aegis_config::amend::{
    AppendOutcome, active_config_path_for_append, append_allow_rule, append_block_rule,
};
use aegis_parser::{extract_prefix, split_tokens};
use aegis_policy::BlockReason;
use aegis_snapshot::SnapshotCoverage;
use aegis_tui::{PromptDecision, RecoveryPromptDecision};
use aegis_types::{Assessment, Decision, RecoveryDegradation, RestoreFirstApproval, RiskLevel};

use crate::explanation::CommandExplanation;
use crate::planning::{ExecutionDisposition, GitTargetPlan, InterceptionPlan, SnapshotPlan};

pub trait DispositionOutput {
    fn confirm(
        &mut self,
        assessment: &Assessment,
        explanation: &CommandExplanation,
    ) -> PromptDecision;

    fn recovery_override(&mut self, degradation: RecoveryDegradation) -> RecoveryPromptDecision;

    fn show_policy_block(&mut self, assessment: &Assessment, explanation: &CommandExplanation);

    fn show_intrinsic_block(&mut self, assessment: &Assessment, explanation: &CommandExplanation);

    fn warn(&mut self, message: &str);

    fn persist_allow(&mut self, cmd: &str, cwd: &Path);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Verdict {
    pub decision: Decision,
    pub approve_always: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryGate {
    Run {
        decision: Decision,
        degradation: Option<RecoveryDegradation>,
    },
    Deny(RecoveryDegradation),
}

pub struct SnapshotRequest<'a> {
    pub cwd: &'a Path,
    pub command: &'a str,
    pub git_targets: GitTargetPlan,
}

impl InterceptionPlan {
    pub fn decide(&self, cmd: &str, out: &mut impl DispositionOutput) -> Verdict {
        match self.execution_disposition() {
            ExecutionDisposition::Execute => Verdict {
                decision: Decision::AutoApproved,
                approve_always: false,
            },
            ExecutionDisposition::RequiresApproval => {
                let prompt = out.confirm(&self.assessment, &self.explanation);
                if prompt == PromptDecision::DenyAlways {
                    self.persist_block_rule(cmd);
                }
                let approved = matches!(
                    prompt,
                    PromptDecision::Approve | PromptDecision::ApproveAlways
                );
                Verdict {
                    decision: if approved {
                        Decision::Approved
                    } else {
                        Decision::Denied
                    },
                    approve_always: prompt == PromptDecision::ApproveAlways,
                }
            }
            ExecutionDisposition::Block => {
                self.show_block(out);
                Verdict {
                    decision: Decision::Blocked,
                    approve_always: false,
                }
            }
        }
    }

    fn show_block(&self, out: &mut impl DispositionOutput) {
        match self.policy_decision().block_reason() {
            Some(BlockReason::IntrinsicRiskBlock) => {
                out.show_intrinsic_block(&self.assessment, &self.explanation);
            }
            Some(
                BlockReason::ProtectCiPolicy
                | BlockReason::StrictPolicy
                | BlockReason::BlocklistOverride
                | BlockReason::PolicyRulesOverride,
            ) => out.show_policy_block(&self.assessment, &self.explanation),
            None => {}
        }
    }

    fn persist_block_rule(&self, cmd: &str) {
        let Some(cwd) = self.cwd() else {
            err!("warning: cannot persist block rule: working directory unavailable");
            return;
        };
        persist_rule(RuleKind::Block, cmd, cwd);
    }

    pub fn recovery_gate(
        &self,
        cmd: &str,
        coverage: &SnapshotCoverage,
        verdict: Verdict,
        out: &mut impl DispositionOutput,
    ) -> RecoveryGate {
        let Verdict {
            decision,
            approve_always,
        } = verdict;
        let cwd = self.cwd();
        if approve_always && cwd.is_none() {
            err!("warning: cannot persist allow rule: working directory unavailable");
        }
        let approve_always =
            approve_always && cwd.is_some() && !self.decision_context.recovery_opt_out;
        let persistence_block = if approve_always {
            self.allow_rule_persistence_degradation(coverage)
        } else {
            None
        };
        if persistence_block.is_some() {
            out.warn("allow rule not saved: Recovery is not ready for this run");
        }
        let restore_first = self.decision_context.restore_first();
        let warn_under_restore_first =
            restore_first.is_some() && self.assessment.risk == RiskLevel::Warn;
        let degradation = if warn_under_restore_first {
            None
        } else {
            self.plan_recovery_degradation(decision == Decision::AutoApproved, coverage)
                .or(persistence_block)
        };
        if approve_always
            && degradation.is_none()
            && let Some(cwd) = cwd
        {
            out.persist_allow(cmd, cwd);
        }
        let Some(degradation) = degradation else {
            return RecoveryGate::Run {
                decision,
                degradation: None,
            };
        };
        match restore_first {
            Some(RestoreFirstApproval::Strict | RestoreFirstApproval::Off) => {
                out.warn(&format!(
                    "denied: recovery is not ready ({degradation:?}) and restore_first_approval = \"strict\""
                ));
                return RecoveryGate::Deny(degradation);
            }
            Some(RestoreFirstApproval::Permissive) => {
                out.warn(&format!(
                    "this command cannot be rolled back: recovery is not ready ({degradation:?})"
                ));
                return RecoveryGate::Run {
                    decision,
                    degradation: Some(degradation),
                };
            }
            None => {}
        }
        match out.recovery_override(degradation) {
            RecoveryPromptDecision::RunOnceWithoutRecovery => RecoveryGate::Run {
                decision: Decision::Approved,
                degradation: Some(degradation),
            },
            RecoveryPromptDecision::Deny => RecoveryGate::Deny(degradation),
        }
    }

    pub fn snapshot_request(&self) -> Option<SnapshotRequest<'_>> {
        let SnapshotPlan::Required { git_targets, .. } = self.snapshot_plan() else {
            return None;
        };
        Some(SnapshotRequest {
            cwd: self.cwd()?,
            command: &self.assessment.command.raw,
            git_targets,
        })
    }
}

#[derive(Debug, Clone, Copy)]
enum RuleKind {
    Allow,
    Block,
}

pub fn persist_allow_rule(cmd: &str, cwd: &Path) {
    persist_rule(RuleKind::Allow, cmd, cwd);
}

fn persist_rule(kind: RuleKind, cmd: &str, cwd: &Path) {
    let Some(config_path) = active_config_path_for_append() else {
        match kind {
            RuleKind::Allow => err!("warning: cannot persist allow rule: no config file found"),
            RuleKind::Block => err!("warning: cannot persist block rule: no config file found"),
        }
        return;
    };
    let tokens = split_tokens(cmd);
    let prefix = extract_prefix(&tokens);
    let outcome = match kind {
        RuleKind::Allow => append_allow_rule(&config_path, &prefix, cwd),
        RuleKind::Block => append_block_rule(&config_path, &prefix, cwd),
    };
    match outcome {
        Ok(AppendOutcome::Conflict {
            pattern,
            existing_location,
        }) => {
            let location = match existing_location {
                ConfigSourceLayer::Project => "project",
                ConfigSourceLayer::Global => "global",
            };
            err!("warning: conflicting rule for '{pattern}' already exists in {location} config");
        }
        Ok(AppendOutcome::SkippedDuplicate | AppendOutcome::Appended) => {}
        Err(err) => match kind {
            RuleKind::Allow => err!("error: failed to append allow rule: {err}"),
            RuleKind::Block => err!("error: failed to append block rule: {err}"),
        },
    }
}
