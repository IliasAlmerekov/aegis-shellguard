use std::path::PathBuf;

use aegis::planning::{
    CwdState, ExecutionDisposition, PlanningOutcome, PlanningRequest, SnapshotPlan,
};
use aegis::runtime::RuntimeContext;
use aegis_config::AegisConfig;
use aegis_policy::ExecutionTransport;
use aegis_types::{Mode, SnapshotPolicy};
use tokio::runtime::Handle;

fn test_handle() -> Handle {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let handle = runtime.handle().clone();
    std::mem::forget(runtime);
    handle
}

#[test]
fn effect_opaque_non_danger_plan_requests_recovery_snapshot() {
    let mut config = AegisConfig::default();
    config.mode = Mode::Protect;
    config.snapshot_policy = SnapshotPolicy::Selective;
    config.auto_snapshot_git = false;
    config.auto_snapshot_docker = false;
    let handle = test_handle();
    let context = RuntimeContext::new(config, handle.clone()).unwrap();

    let outcome = handle.block_on(aegis::planning::plan_with_context_async(
        &context,
        PlanningRequest {
            command: "sh ./cleanup.sh",
            cwd_state: CwdState::Resolved(PathBuf::from(".")),
            transport: ExecutionTransport::Shell,
            ci_detected: false,
        },
    ));

    let PlanningOutcome::Planned(plan) = outcome else {
        panic!("effect-opaque command must produce a plan");
    };
    assert_eq!(
        plan.execution_disposition(),
        ExecutionDisposition::RequiresApproval
    );
    assert_eq!(
        plan.snapshot_plan(),
        SnapshotPlan::Required {
            applicable_plugins: Vec::new(),
            git_targets: aegis::planning::GitTargetPlan::default(),
        }
    );
}

#[test]
fn unavailable_cwd_cannot_persist_shell_rules() {
    const CHILD: &str = "AEGIS_TEST_UNAVAILABLE_SHELL_RULE_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let home = tempfile::TempDir::new().unwrap();
        let workspace = tempfile::TempDir::new().unwrap();
        std::fs::write(workspace.path().join(".aegis.toml"), "").unwrap();
        use std::os::unix::fs::PermissionsExt;
        let marker = home.path().join("runs");
        let git = home.path().join("git");
        std::fs::write(
            &git,
            format!("#!/bin/sh\nprintf 'ran\\n' >> {}\n", marker.display()),
        )
        .unwrap();
        std::fs::set_permissions(&git, std::fs::Permissions::from_mode(0o755)).unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                std::thread::current().name().unwrap(),
                "--nocapture",
            ])
            .env(CHILD, "1")
            .current_dir(workspace.path())
            .env("HOME", home.path())
            .env("AEGIS_REAL_SHELL", "/bin/sh")
            .env(
                "PATH",
                format!(
                    "{}:{}",
                    home.path().display(),
                    std::env::var("PATH").unwrap_or_default()
                ),
            )
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(std::fs::read_to_string(marker).unwrap(), "ran\nran\n");
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert_eq!(
            stderr
                .lines()
                .filter(|line| *line
                    == "warning: cannot persist allow rule: working directory unavailable")
                .count(),
            1
        );
        assert!(stderr.lines().any(
            |line| line == "warning: cannot persist block rule: working directory unavailable"
        ));
    } else {
        let handle = test_handle();
        let context = RuntimeContext::new(AegisConfig::default(), handle.clone()).unwrap();
        let prepared = aegis::planning::PreparedPlanner::Ready(Box::new(context));
        let mut audit_config = AegisConfig::default();
        audit_config.mode = aegis_types::Mode::Audit;
        let unsandboxed = RuntimeContext::new(audit_config, handle.clone()).unwrap();
        let renderer = aegis_tui::TestRenderer::new();
        for decision in [
            aegis_tui::PromptDecision::ApproveAlways,
            aegis_tui::PromptDecision::Approve,
            aegis_tui::PromptDecision::DenyAlways,
        ] {
            let PlanningOutcome::Planned(plan) =
                handle.block_on(prepared.plan_async(PlanningRequest {
                    command: "git stash clear",
                    cwd_state: CwdState::Unavailable,
                    transport: ExecutionTransport::Shell,
                    ci_detected: false,
                }))
            else {
                panic!("expected plan")
            };
            renderer.set_confirmation_decision(decision);
            let exit = super::ShellRun {
                handle: &handle,
                cmd: "git stash clear",
                context: &unsandboxed,
                plan: &plan,
                launch: &crate::shell_compat::ShellLaunchOptions::default(),
                renderer: &renderer,
            }
            .run();
            assert_eq!(
                exit,
                if decision == aegis_tui::PromptDecision::DenyAlways {
                    crate::EXIT_DENIED
                } else {
                    0
                }
            );
        }
        assert_eq!(std::fs::read_to_string(".aegis.toml").unwrap(), "");
    }
}

#[test]
fn unavailable_cwd_denies_unattended_shell_without_snapshot_plugin() {
    const CHILD: &str = "AEGIS_TEST_UNATTENDED_SHELL_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let home = tempfile::TempDir::new().unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                std::thread::current().name().unwrap(),
                "--nocapture",
            ])
            .env(CHILD, "1")
            .env("HOME", home.path())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    } else {
        use aegis_tui::ExecutionRendererCall;
        let workspace = tempfile::TempDir::new().unwrap();
        let marker = workspace.path().join("marker");
        std::fs::write(&marker, "keep").unwrap();
        let command = format!("rm -rf {}", marker.display());
        let user = std::process::Command::new("id")
            .arg("-un")
            .output()
            .unwrap();
        let user = String::from_utf8(user.stdout).unwrap();
        let mut config = AegisConfig::default();
        config.allowlist_override_level = aegis_types::AllowlistOverrideLevel::Danger;
        config.allowlist.push(aegis_config::AllowlistRule {
            pattern: command.clone(),
            cwd: None,
            user: Some(user.trim().into()),
            expires_at: None,
            reason: "test".into(),
        });
        let handle = test_handle();
        let context = RuntimeContext::new(config, handle.clone()).unwrap();
        let prepared = aegis::planning::PreparedPlanner::Ready(Box::new(context));
        let PlanningOutcome::Planned(plan) =
            handle.block_on(prepared.plan_async(PlanningRequest {
                command: &command,
                cwd_state: CwdState::Unavailable,
                transport: ExecutionTransport::Shell,
                ci_detected: false,
            }))
        else {
            panic!("expected plan")
        };
        assert_eq!(plan.execution_disposition(), ExecutionDisposition::Execute);
        let renderer = aegis_tui::TestRenderer::new();
        let aegis::planning::PreparedPlanner::Ready(context) = &prepared else {
            panic!("expected ready planner")
        };
        let exit = super::ShellRun {
            handle: &handle,
            cmd: &command,
            context,
            plan: &plan,
            launch: &crate::shell_compat::ShellLaunchOptions::default(),
            renderer: &renderer,
        }
        .run();
        assert_eq!(exit, crate::EXIT_DENIED);
        assert_eq!(
            renderer.calls(),
            vec![ExecutionRendererCall::RecoveryOverride(
                aegis_types::RecoveryDegradation::UnavailableCwd
            )]
        );
        assert!(marker.exists());
        let audit = std::fs::read_to_string(
            std::path::PathBuf::from(std::env::var_os("HOME").unwrap()).join(".aegis/audit.jsonl"),
        )
        .unwrap();
        let entry: serde_json::Value = serde_json::from_str(audit.trim()).unwrap();
        assert_eq!(entry["decision"], "Denied");
        assert_eq!(entry["recovery_degradation"], "unavailable_cwd");
    }
}
