use std::path::PathBuf;

use crate::planning::CwdState;
use crate::planning::git_target::{GitTargetPlan, GitTargetUnresolved};
use crate::planning::prepare::PreparedPlanner;
use crate::planning::types::{DecisionContext, InterceptionPlan, PlanningOutcome, PlanningRequest};
use crate::runtime::{CommandFacts, RuntimeContext};
use aegis_policy::{
    PolicyAllowlistResult, PolicyBlocklistResult, PolicyCiState, PolicyConfigFlags,
    PolicyExecutionContext, PolicyInput, evaluate_policy,
};

fn recovery_backstop_applies(
    assessment: &aegis_types::Assessment,
    snapshot_policy: aegis_types::SnapshotPolicy,
) -> bool {
    (assessment.risk == aegis_types::RiskLevel::Danger || assessment.effect_opaque)
        && snapshot_policy != aegis_types::SnapshotPolicy::None
}

fn recovery_opted_out(
    assessment: &aegis_types::Assessment,
    mode: aegis_types::Mode,
    snapshot_policy: aegis_types::SnapshotPolicy,
) -> bool {
    snapshot_policy == aegis_types::SnapshotPolicy::None
        && mode != aegis_types::Mode::Audit
        && (assessment.risk == aegis_types::RiskLevel::Danger || assessment.effect_opaque)
}

pub async fn plan_with_context_async(
    context: &RuntimeContext,
    request: PlanningRequest<'_>,
) -> PlanningOutcome {
    let facts = context
        .command_facts_async(
            request.command,
            analysis_cwd(&request.cwd_state),
            request.cwd_state.path(),
        )
        .await;
    let backstop = recovery_backstop_applies(&facts.assessment, context.config().snapshot_policy);
    let mut applicable_snapshot_plugins = match (&request.cwd_state, backstop) {
        (CwdState::Resolved(path), true) => context.applicable_snapshot_plugins_async(path).await,
        _ => Vec::new(),
    };

    let mut git_targets = GitTargetPlan::default();
    let mut opportunistic_dirs = Vec::new();
    if backstop {
        let report = context.git_stage_report(request.command, &facts.assessment);
        (git_targets, opportunistic_dirs) = GitTargetPlan::resolve(&report, &request.cwd_state);
    }
    if backstop && matches!(request.cwd_state, CwdState::Resolved(_)) {
        map_git_top_levels(&mut git_targets).await;
        if context.git_snapshot_enabled() {
            cover_git_targets(
                context,
                &request.cwd_state,
                &mut git_targets,
                opportunistic_dirs,
                &mut applicable_snapshot_plugins,
            )
            .await;
        }
    }

    build_planning_outcome(
        context,
        request,
        facts,
        applicable_snapshot_plugins,
        git_targets,
    )
}

async fn map_git_top_levels(git_targets: &mut GitTargetPlan) {
    let mut top_levels: Vec<(PathBuf, PathBuf)> = Vec::new();
    for path in git_targets.resolved_paths() {
        if let Some(top) = aegis_snapshot::git_toplevel(path).await {
            top_levels.push((path.to_path_buf(), top));
        }
    }
    git_targets.map_resolved(
        |path| {
            top_levels
                .iter()
                .find(|(from, _)| from == path)
                .map(|(_, top)| top.clone())
        },
        GitTargetUnresolved::NotAGitRepository,
    );
}

async fn cover_git_targets(
    context: &RuntimeContext,
    cwd_state: &CwdState,
    git_targets: &mut GitTargetPlan,
    opportunistic_dirs: Vec<PathBuf>,
    applicable_snapshot_plugins: &mut Vec<&'static str>,
) {
    if !git_targets.process_cwd {
        applicable_snapshot_plugins.retain(|name| *name != "git");
    }
    let mut covered: Vec<PathBuf> = Vec::new();
    for path in git_targets.resolved_paths() {
        if context.git_snapshot_applicable_at_async(path).await {
            covered.push(path.to_path_buf());
        }
    }
    if !covered.is_empty() && !applicable_snapshot_plugins.contains(&"git") {
        applicable_snapshot_plugins.push("git");
    }
    git_targets.demote_resolved(
        |path| covered.iter().any(|c| c == path),
        GitTargetUnresolved::NotAGitRepository,
    );
    let cwd_top = match (cwd_state, git_targets.process_cwd) {
        (CwdState::Resolved(path), true) => aegis_snapshot::git_toplevel(path).await,
        _ => None,
    };
    if let Some(top) = &cwd_top {
        git_targets.drop_resolved(top);
    }
    for dir in opportunistic_dirs {
        if let Some(top) = aegis_snapshot::git_toplevel(&dir).await
            && cwd_top.as_ref() != Some(&top)
            && context.git_snapshot_applicable_at_async(&top).await
        {
            git_targets.push_resolved(top);
            if !applicable_snapshot_plugins.contains(&"git") {
                applicable_snapshot_plugins.push("git");
            }
        }
    }
}

impl PreparedPlanner {
    pub async fn plan_async(&self, request: PlanningRequest<'_>) -> PlanningOutcome {
        match self {
            PreparedPlanner::Ready(context) => plan_with_context_async(context, request).await,
            PreparedPlanner::SetupFailure(plan) => PlanningOutcome::SetupFailure(plan.clone()),
        }
    }
}

fn analysis_cwd(cwd_state: &CwdState) -> crate::analysis::AnalysisCwd<'_> {
    match cwd_state {
        CwdState::Resolved(path) => crate::analysis::AnalysisCwd::Resolved(path.as_path()),
        CwdState::Unavailable => crate::analysis::AnalysisCwd::Unavailable,
    }
}

fn build_planning_outcome(
    context: &RuntimeContext,
    request: PlanningRequest<'_>,
    facts: CommandFacts,
    applicable_snapshot_plugins: Vec<&'static str>,
    git_targets: GitTargetPlan,
) -> PlanningOutcome {
    let recovery_opt_out = recovery_opted_out(
        &facts.assessment,
        context.config().mode,
        context.config().snapshot_policy,
    );
    let mut decision_context = DecisionContext::new(
        context.config().mode,
        request,
        facts.allowlist_match,
        applicable_snapshot_plugins,
    )
    .with_git_targets(git_targets)
    .with_recovery_opt_out(recovery_opt_out);

    let policy_decision = evaluate_policy(PolicyInput {
        assessment: &facts.assessment,
        mode: decision_context.mode(),
        ci_state: PolicyCiState {
            detected: decision_context.ci_detected(),
        },
        allowlist: PolicyAllowlistResult {
            matched: decision_context.allowlist_match().is_some(),
        },
        blocklist: PolicyBlocklistResult {
            matched: facts.blocked,
        },
        config_flags: PolicyConfigFlags {
            ci_policy: context.config().ci_policy,
            allowlist_override_level: context.config().strict_allowlist_override,
            snapshot_policy: context.config().snapshot_policy,
        },
        execution_context: PolicyExecutionContext {
            transport: decision_context.transport(),
            applicable_snapshot_plugins: decision_context.applicable_snapshot_plugins(),
        },
        rules: facts.policy_rules,
    });

    let (policy_decision, restore_first) = super::restore_first::apply(
        policy_decision,
        &facts.assessment,
        &decision_context,
        context,
    );
    decision_context = decision_context.with_restore_first(restore_first);

    PlanningOutcome::Planned(InterceptionPlan::from_policy(
        facts.assessment,
        decision_context,
        policy_decision,
    ))
}

#[cfg(test)]
#[path = "../../tests/support/isolated_workspace.rs"]
mod isolated_workspace;

#[cfg(test)]
mod tests {

    use super::*;
    use crate::planning::types::{ExecutionDisposition, PlanningOutcome, SnapshotPlan};
    use crate::runtime::RuntimeContext;
    use crate::test_git::git_init;
    use aegis_config::AegisConfig;
    use aegis_policy::ExecutionTransport;
    use aegis_types::{Mode, SnapshotPolicy};
    use tokio::runtime::Handle;

    fn test_handle() -> Handle {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        let handle = rt.handle().clone();
        std::mem::forget(rt);
        handle
    }

    fn context(handle: &Handle, mode: Mode, snapshot_policy: SnapshotPolicy) -> RuntimeContext {
        let mut config = AegisConfig::default();
        config.mode = mode;
        config.snapshot_policy = snapshot_policy;
        config.auto_snapshot_git = false;
        config.auto_snapshot_docker = false;
        RuntimeContext::new(config, handle.clone()).unwrap()
    }

    #[test]
    fn safe_command_plans_execute_without_approval() {
        let handle = test_handle();
        let context = context(&handle, Mode::Protect, SnapshotPolicy::Selective);
        let outcome = handle.block_on(super::plan_with_context_async(
            &context,
            super::PlanningRequest {
                command: "echo hello",
                cwd_state: CwdState::Resolved(std::path::PathBuf::from(".")),
                transport: ExecutionTransport::Shell,
                ci_detected: false,
            },
        ));

        let PlanningOutcome::Planned(plan) = outcome else {
            panic!("safe command must produce a normal plan");
        };
        assert_eq!(plan.execution_disposition(), ExecutionDisposition::Execute);
        assert_eq!(plan.snapshot_plan(), SnapshotPlan::NotRequired);
    }

    #[test]
    fn safe_command_plan_does_not_materialize_snapshot_registry() {
        aegis_snapshot::testing::reset_registry_build_count();

        let mut config = AegisConfig::default();
        config.mode = Mode::Protect;
        config.snapshot_policy = SnapshotPolicy::Selective;
        config.auto_snapshot_git = true;
        config.auto_snapshot_docker = false;
        let handle = test_handle();
        let context = RuntimeContext::new(config, handle.clone()).unwrap();

        let outcome = handle.block_on(super::plan_with_context_async(
            &context,
            super::PlanningRequest {
                command: "echo hello",
                cwd_state: CwdState::Resolved(std::path::PathBuf::from(".")),
                transport: ExecutionTransport::Shell,
                ci_detected: false,
            },
        ));

        let PlanningOutcome::Planned(plan) = outcome else {
            panic!("safe command must produce a normal plan");
        };
        assert_eq!(plan.snapshot_plan(), SnapshotPlan::NotRequired);
        assert_eq!(aegis_snapshot::testing::registry_build_count(), 0);
    }

    #[test]
    fn protect_warn_plans_requires_approval() {
        let handle = test_handle();
        let context = context(&handle, Mode::Protect, SnapshotPolicy::Selective);
        let outcome = handle.block_on(super::plan_with_context_async(
            &context,
            super::PlanningRequest {
                command: "git stash clear",
                cwd_state: CwdState::Resolved(std::path::PathBuf::from(".")),
                transport: ExecutionTransport::Shell,
                ci_detected: false,
            },
        ));

        let PlanningOutcome::Planned(plan) = outcome else {
            panic!("warn command must produce a normal plan");
        };
        assert_eq!(
            plan.execution_disposition(),
            ExecutionDisposition::RequiresApproval
        );
    }

    #[test]
    fn warn_command_plan_keeps_snapshot_registry_unmaterialized() {
        aegis_snapshot::testing::reset_registry_build_count();

        let mut config = AegisConfig::default();
        config.mode = Mode::Protect;
        config.snapshot_policy = SnapshotPolicy::Selective;
        config.auto_snapshot_git = true;
        let handle = test_handle();
        let context = RuntimeContext::new(config, handle.clone()).unwrap();

        let outcome = handle.block_on(super::plan_with_context_async(
            &context,
            super::PlanningRequest {
                command: "git stash clear",
                cwd_state: CwdState::Resolved(std::path::PathBuf::from(".")),
                transport: ExecutionTransport::Shell,
                ci_detected: false,
            },
        ));

        let PlanningOutcome::Planned(plan) = outcome else {
            panic!("warn command must produce a normal plan");
        };
        assert_eq!(plan.snapshot_plan(), SnapshotPlan::NotRequired);
        assert_eq!(aegis_snapshot::testing::registry_build_count(), 0);
    }

    #[test]
    fn block_command_plans_block_without_approval() {
        let handle = test_handle();
        let context = context(&handle, Mode::Strict, SnapshotPolicy::Full);
        let outcome = handle.block_on(super::plan_with_context_async(
            &context,
            super::PlanningRequest {
                command: "rm -rf /",
                cwd_state: CwdState::Resolved(std::path::PathBuf::from(".")),
                transport: ExecutionTransport::Shell,
                ci_detected: false,
            },
        ));

        let PlanningOutcome::Planned(plan) = outcome else {
            panic!("block command must produce a normal plan");
        };
        assert_eq!(plan.execution_disposition(), ExecutionDisposition::Block);
    }

    #[test]
    fn unavailable_cwd_plans_recovery_without_snapshot_plugins() {
        super::isolated_workspace::run(git_init, |_| {
            aegis_snapshot::testing::reset_registry_build_count();

            let mut config = AegisConfig::default();
            config.mode = Mode::Protect;
            config.snapshot_policy = SnapshotPolicy::Selective;
            config.auto_snapshot_git = true;
            config.auto_snapshot_docker = false;
            let handle = test_handle();
            let context = RuntimeContext::new(config, handle.clone()).unwrap();

            let outcome = handle.block_on(super::plan_with_context_async(
                &context,
                super::PlanningRequest {
                    command: "terraform destroy -target=module.prod.api",
                    cwd_state: CwdState::Unavailable,
                    transport: ExecutionTransport::Shell,
                    ci_detected: false,
                },
            ));

            let PlanningOutcome::Planned(plan) = outcome else {
                panic!("danger command must produce a normal plan");
            };
            assert_eq!(aegis_snapshot::testing::registry_build_count(), 0);
            assert_eq!(
                plan.snapshot_plan(),
                SnapshotPlan::Required {
                    applicable_plugins: vec![],
                    git_targets: GitTargetPlan::default(),
                }
            );
        });
    }

    #[test]
    fn danger_command_plan_materializes_snapshot_registry_once() {
        super::isolated_workspace::run(git_init, |workspace| {
            aegis_snapshot::testing::reset_registry_build_count();

            let mut config = AegisConfig::default();
            config.mode = Mode::Protect;
            config.snapshot_policy = SnapshotPolicy::Selective;
            config.auto_snapshot_git = true;
            config.auto_snapshot_docker = false;
            let handle = test_handle();
            let context = RuntimeContext::new(config, handle.clone()).unwrap();

            let outcome = handle.block_on(super::plan_with_context_async(
                &context,
                super::PlanningRequest {
                    command: "terraform destroy -target=module.prod.api",
                    cwd_state: CwdState::Resolved(workspace.to_path_buf()),
                    transport: ExecutionTransport::Shell,
                    ci_detected: false,
                },
            ));

            let PlanningOutcome::Planned(plan) = outcome else {
                panic!("danger command must produce a normal plan");
            };
            assert!(matches!(
                plan.snapshot_plan(),
                SnapshotPlan::Required { .. }
            ));
            assert_eq!(aegis_snapshot::testing::registry_build_count(), 1);
        });
    }

    #[test]
    fn effect_opaque_script_degradation_requires_approval_and_recovery_snapshot() {
        super::isolated_workspace::run(
            |workspace| {
                git_init(workspace);
                std::fs::write(workspace.join("cleanup.sh"), "echo ok\n").unwrap();
            },
            |workspace| {
                aegis_snapshot::testing::reset_registry_build_count();

                let mut config = AegisConfig::default();
                config.mode = Mode::Protect;
                config.snapshot_policy = SnapshotPolicy::Selective;
                config.auto_snapshot_git = true;
                config.auto_snapshot_docker = false;
                config.language_analysis.script_file_limit_bytes = 1;
                let handle = test_handle();
                let context = RuntimeContext::new(config, handle.clone()).unwrap();

                let outcome = handle.block_on(super::plan_with_context_async(
                    &context,
                    super::PlanningRequest {
                        command: "sh ./cleanup.sh",
                        cwd_state: CwdState::Resolved(workspace.to_path_buf()),
                        transport: ExecutionTransport::Shell,
                        ci_detected: false,
                    },
                ));

                let PlanningOutcome::Planned(plan) = outcome else {
                    panic!("effect-opaque safe command must produce a normal plan");
                };
                assert_eq!(
                    plan.execution_disposition(),
                    ExecutionDisposition::RequiresApproval
                );
                assert_eq!(
                    plan.snapshot_plan(),
                    SnapshotPlan::Required {
                        applicable_plugins: vec!["git"],
                        git_targets: GitTargetPlan::default(),
                    }
                );
            },
        );
    }

    #[test]
    fn effect_opaque_safe_command_plans_required_recovery_without_plugins() {
        let handle = test_handle();
        let context = context(&handle, Mode::Protect, SnapshotPolicy::Selective);
        let outcome = handle.block_on(super::plan_with_context_async(
            &context,
            super::PlanningRequest {
                command: "sh ./cleanup.sh",
                cwd_state: CwdState::Resolved(std::path::PathBuf::from(".")),
                transport: ExecutionTransport::Shell,
                ci_detected: false,
            },
        ));

        let PlanningOutcome::Planned(plan) = outcome else {
            panic!("effect-opaque command must produce a normal plan");
        };
        assert_eq!(
            plan.snapshot_plan(),
            SnapshotPlan::Required {
                applicable_plugins: Vec::new(),
                git_targets: GitTargetPlan::default(),
            }
        );
    }
}
