use aegis_config::AegisConfig;
use aegis_policy::{ExecutionTransport, PolicyRationale};
use aegis_snapshot::SnapshotCoverage;
use aegis_tui::{PromptDecision, RecoveryPromptDecision};
use aegis_types::{
    Assessment, Decision, Mode, RecoveryDegradation, RestoreFirstApproval, SnapshotAttempt,
    SnapshotAttemptReadiness, SnapshotPolicy, SnapshotRecord, StructuralCheck, ValidationLevel,
};

use crate::explanation::CommandExplanation;
use crate::planning::disposition::{DispositionOutput, RecoveryGate, Verdict};
use crate::planning::{
    CwdState, ExecutionDisposition, InterceptionPlan, PlanningOutcome, PlanningRequest,
    plan_with_context_async,
};
use crate::runtime::RuntimeContext;

const WARN_UNMARKED: &str = "git rebase main";
const DANGER_UNMARKED: &str = "rm -rf build";
const DANGER_MARKED: &str = "terraform destroy";
const WARN_MARKED: &str = "git push --force origin main";
const OPAQUE: &str = "(cd ../other); rm -rf y";

#[derive(Clone, Copy)]
struct Run {
    setting: RestoreFirstApproval,
    mode: Mode,
    no_terminal: bool,
    ci: bool,
    transport: ExecutionTransport,
    snapshot_policy: SnapshotPolicy,
}

impl Run {
    fn agent(setting: RestoreFirstApproval) -> Self {
        Self {
            setting,
            mode: Mode::Protect,
            no_terminal: true,
            ci: false,
            transport: ExecutionTransport::Shell,
            snapshot_policy: SnapshotPolicy::Selective,
        }
    }

    fn plan(self, command: &str) -> InterceptionPlan {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut config = AegisConfig::default();
        config.mode = self.mode;
        config.restore_first_approval = self.setting;
        config.snapshot_policy = self.snapshot_policy;
        let mut context = RuntimeContext::new(config, rt.handle().clone()).unwrap();
        context.set_no_terminal(self.no_terminal);
        let outcome = std::thread::scope(|scope| {
            scope
                .spawn(|| {
                    rt.handle().block_on(plan_with_context_async(
                        &context,
                        PlanningRequest {
                            command,
                            cwd_state: CwdState::Resolved(std::env::temp_dir()),
                            transport: self.transport,
                            ci_detected: self.ci,
                        },
                    ))
                })
                .join()
                .unwrap()
        });
        let PlanningOutcome::Planned(plan) = outcome else {
            panic!("expected a normal plan");
        };
        plan
    }
}

#[derive(Default)]
struct Out {
    confirms: usize,
    overrides: usize,
    warnings: Vec<String>,
}

impl DispositionOutput for Out {
    fn confirm(&mut self, _: &Assessment, _: &CommandExplanation) -> PromptDecision {
        self.confirms += 1;
        PromptDecision::Deny
    }
    fn recovery_override(&mut self, _: RecoveryDegradation) -> RecoveryPromptDecision {
        self.overrides += 1;
        RecoveryPromptDecision::Deny
    }
    fn show_policy_block(&mut self, _: &Assessment, _: &CommandExplanation) {}
    fn show_intrinsic_block(&mut self, _: &Assessment, _: &CommandExplanation) {}
    fn warn(&mut self, message: &str) {
        self.warnings.push(message.to_string());
    }
    fn persist_allow(&mut self, _: &str, _: &std::path::Path) {}
}

fn decide(plan: &InterceptionPlan, command: &str) -> (Verdict, Out) {
    let mut out = Out::default();
    let verdict = plan.decide(command, &mut out);
    (verdict, out)
}

fn ready_coverage() -> SnapshotCoverage {
    SnapshotCoverage {
        records: vec![SnapshotRecord {
            plugin: "git",
            snapshot_id: "git-snapshot".to_string(),
            git_target: None,
        }],
        applicable: 1,
        unrecorded: Vec::new(),
        attempts: vec![SnapshotAttempt {
            plugin: "git".to_string(),
            readiness: SnapshotAttemptReadiness::Ready,
            validation_level: ValidationLevel::PresenceOnly,
            structural_check: StructuralCheck::NotRun,
        }],
    }
}

fn gate(
    plan: &InterceptionPlan,
    command: &str,
    coverage: &SnapshotCoverage,
) -> (RecoveryGate, Out) {
    let (verdict, mut out) = decide(plan, command);
    let gate = plan.recovery_gate(command, coverage, verdict, &mut out);
    (gate, out)
}

#[test]
fn off_keeps_the_prompt_for_warn_and_danger() {
    for command in [WARN_UNMARKED, DANGER_UNMARKED] {
        let plan = Run::agent(RestoreFirstApproval::Off).plan(command);
        assert_eq!(
            plan.execution_disposition(),
            ExecutionDisposition::RequiresApproval,
            "{command}"
        );
    }
}

#[test]
fn a_terminal_keeps_the_prompt() {
    for setting in [
        RestoreFirstApproval::Strict,
        RestoreFirstApproval::Permissive,
    ] {
        let run = Run {
            no_terminal: false,
            ..Run::agent(setting)
        };
        let plan = run.plan(DANGER_UNMARKED);
        assert_eq!(
            plan.execution_disposition(),
            ExecutionDisposition::RequiresApproval
        );
    }
}

#[test]
fn warn_and_danger_are_approved_without_a_prompt_in_both_strengths() {
    for setting in [
        RestoreFirstApproval::Strict,
        RestoreFirstApproval::Permissive,
    ] {
        for command in [WARN_UNMARKED, DANGER_UNMARKED] {
            let plan = Run::agent(setting).plan(command);
            let (verdict, out) = decide(&plan, command);
            assert_eq!(verdict.decision, Decision::AutoApproved, "{command}");
            assert_eq!(out.confirms, 0, "{command}");
            assert_eq!(
                plan.policy_decision().rationale,
                PolicyRationale::RestoreFirstApproval
            );
        }
    }
}

#[test]
fn danger_asks_for_a_snapshot_even_without_an_applicable_provider() {
    let plan = Run::agent(RestoreFirstApproval::Strict).plan(DANGER_UNMARKED);
    assert!(plan.policy_decision().snapshots_required);
}

#[test]
fn block_and_effect_opaque_keep_their_result_in_both_strengths() {
    for setting in [
        RestoreFirstApproval::Strict,
        RestoreFirstApproval::Permissive,
    ] {
        let plan = Run::agent(setting).plan("rm -rf /");
        assert_eq!(plan.execution_disposition(), ExecutionDisposition::Block);

        let plan = Run::agent(setting).plan(OPAQUE);
        assert_eq!(
            plan.execution_disposition(),
            ExecutionDisposition::RequiresApproval
        );
        let (verdict, _) = decide(&plan, OPAQUE);
        assert_eq!(verdict.decision, Decision::Denied);
    }
}

#[test]
fn scan_uncertainty_is_denied_without_a_terminal_in_both_strengths() {
    let oversized = format!("echo {}", "a".repeat(70_000));
    for setting in [
        RestoreFirstApproval::Strict,
        RestoreFirstApproval::Permissive,
    ] {
        let plan = Run::agent(setting).plan(&oversized);
        let (verdict, _) = decide(&plan, &oversized);
        assert_eq!(verdict.decision, Decision::Denied);
    }
}

#[test]
fn irreversible_external_effects_are_denied_without_a_terminal_in_both_strengths() {
    for setting in [
        RestoreFirstApproval::Strict,
        RestoreFirstApproval::Permissive,
    ] {
        for command in [DANGER_MARKED, WARN_MARKED] {
            let plan = Run::agent(setting).plan(command);
            let (verdict, _) = decide(&plan, command);
            assert_eq!(verdict.decision, Decision::Denied, "{command}");
        }
    }
}

#[test]
fn ci_mode_and_transport_leave_the_result_unchanged() {
    let setting = RestoreFirstApproval::Permissive;
    let ci = Run {
        ci: true,
        ..Run::agent(setting)
    };
    assert_eq!(
        ci.plan(DANGER_UNMARKED).execution_disposition(),
        ExecutionDisposition::Block
    );
    for mode in [Mode::Strict, Mode::Audit] {
        let baseline = Run {
            mode,
            ..Run::agent(RestoreFirstApproval::Off)
        };
        let on = Run {
            mode,
            ..Run::agent(setting)
        };
        assert_eq!(
            on.plan(DANGER_UNMARKED).policy_decision().rationale,
            baseline.plan(DANGER_UNMARKED).policy_decision().rationale
        );
    }
    let evaluation = Run {
        transport: ExecutionTransport::Evaluation,
        ..Run::agent(setting)
    };
    assert_eq!(
        evaluation.plan(DANGER_UNMARKED).execution_disposition(),
        ExecutionDisposition::RequiresApproval
    );
}

#[test]
fn danger_with_ready_recovery_runs_without_any_prompt() {
    for setting in [
        RestoreFirstApproval::Strict,
        RestoreFirstApproval::Permissive,
    ] {
        let plan = Run::agent(setting).plan(DANGER_UNMARKED);
        let (gate, out) = gate(&plan, DANGER_UNMARKED, &ready_coverage());
        assert_eq!(
            gate,
            RecoveryGate::Run {
                decision: Decision::AutoApproved,
                degradation: None
            }
        );
        assert_eq!(out.overrides, 0);
    }
}

#[test]
fn strict_denies_danger_when_recovery_is_unmet_without_a_prompt() {
    let plan = Run::agent(RestoreFirstApproval::Strict).plan(DANGER_UNMARKED);
    let (gate, out) = gate(&plan, DANGER_UNMARKED, &SnapshotCoverage::default());
    assert_eq!(
        gate,
        RecoveryGate::Deny(RecoveryDegradation::NoSnapshotAvailable)
    );
    assert_eq!(out.overrides, 0);
}

#[test]
fn permissive_runs_danger_with_unmet_recovery_and_warns() {
    let plan = Run::agent(RestoreFirstApproval::Permissive).plan(DANGER_UNMARKED);
    let (gate, out) = gate(&plan, DANGER_UNMARKED, &SnapshotCoverage::default());
    assert_eq!(
        gate,
        RecoveryGate::Run {
            decision: Decision::AutoApproved,
            degradation: Some(RecoveryDegradation::NoSnapshotAvailable)
        }
    );
    assert_eq!(out.overrides, 0);
    assert!(
        out.warnings
            .iter()
            .any(|w| w.contains("cannot be rolled back")),
        "{:?}",
        out.warnings
    );
}

#[test]
fn recovery_opt_out_follows_the_strength() {
    for (setting, runs) in [
        (RestoreFirstApproval::Strict, false),
        (RestoreFirstApproval::Permissive, true),
    ] {
        let run = Run {
            snapshot_policy: SnapshotPolicy::None,
            ..Run::agent(setting)
        };
        let plan = run.plan(DANGER_UNMARKED);
        let (gate, _) = gate(&plan, DANGER_UNMARKED, &SnapshotCoverage::default());
        assert_eq!(
            matches!(gate, RecoveryGate::Run { .. }),
            runs,
            "{setting:?}"
        );
    }
}

#[test]
fn warn_runs_even_when_its_snapshot_failed() {
    for setting in [
        RestoreFirstApproval::Strict,
        RestoreFirstApproval::Permissive,
    ] {
        let plan = Run::agent(setting).plan(WARN_UNMARKED);
        let (gate, out) = gate(&plan, WARN_UNMARKED, &SnapshotCoverage::default());
        assert_eq!(
            gate,
            RecoveryGate::Run {
                decision: Decision::AutoApproved,
                degradation: None
            }
        );
        assert_eq!(out.overrides, 0);
    }
}

#[test]
fn approved_decision_needs_no_confirmation_and_snapshots_only_for_danger_with_a_policy() {
    let selective = Run::agent(RestoreFirstApproval::Strict);
    let no_policy = Run {
        snapshot_policy: SnapshotPolicy::None,
        ..selective
    };
    for (run, command, snapshots_required) in [
        (selective, DANGER_UNMARKED, true),
        (selective, WARN_UNMARKED, false),
        (no_policy, DANGER_UNMARKED, false),
        (no_policy, WARN_UNMARKED, false),
    ] {
        let plan = run.plan(command);
        let decision = plan.policy_decision();
        assert_eq!(
            decision.rationale,
            PolicyRationale::RestoreFirstApproval,
            "{command}"
        );
        assert!(!decision.requires_confirmation, "{command}");
        assert_eq!(decision.snapshots_required, snapshots_required, "{command}");
    }
}
