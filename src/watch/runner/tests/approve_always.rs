#![expect(
    clippy::print_stderr,
    reason = "test output goes to the captured test stream"
)]
use std::cell::RefCell;

use super::super::{WatchOutput, run_watch_plan_with_persistence};
use super::*;
use aegis_types::SnapshotPolicy;

const DANGER: &str = "terraform destroy -target=module.test.api";
const WARN: &str = "git stash clear";

#[tokio::test(flavor = "multi_thread")]
async fn watch_approve_always_writes_the_active_config() {
    const CHILD: &str = "AEGIS_TEST_WATCH_PERSISTENCE_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let home = TempDir::new().unwrap();
        let cwd = TempDir::new().unwrap();
        fs::write(cwd.path().join(".aegis.toml"), "").unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                std::thread::current().name().unwrap(),
                "--nocapture",
            ])
            .env(CHILD, "1")
            .env("HOME", home.path())
            .current_dir(cwd.path())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    } else {
        let workspace = TempDir::new().unwrap();
        let audit = workspace.path().join("audit.jsonl");
        let context = context_with_snapshot_policy(audit, SnapshotPolicy::Selective, vec![]);
        let (frame, plan) = plan_for_command(&context, &workspace, WARN).await;
        run_watch_plan_with_prompts(
            frame,
            &context,
            plan,
            |_, _| PromptDecision::ApproveAlways,
            |_| panic!("Warn requires no Recovery override"),
        )
        .await;

        let config: AegisConfig =
            toml::from_str(&fs::read_to_string(".aegis.toml").unwrap()).unwrap();
        assert_eq!(config.allowlist.len(), 1);
        assert_eq!(config.allowlist[0].pattern, "git stash clear");
        assert_eq!(
            config.allowlist[0].cwd.as_deref(),
            workspace.path().to_str()
        );
    }
}

fn context_with_snapshot_policy(
    audit_path: PathBuf,
    policy: SnapshotPolicy,
    plugins: Vec<Box<dyn aegis_snapshot::SnapshotPlugin>>,
) -> RuntimeContext {
    let mut config = AegisConfig::default();
    config.snapshot_policy = policy;
    let context =
        RuntimeContext::new_with_audit_path(config, tokio::runtime::Handle::current(), audit_path)
            .unwrap();
    context.set_snapshot_registry_for_tests(SnapshotRegistry::new_with_plugins(plugins));
    context
}

async fn run_approve_always(
    context: &RuntimeContext,
    workspace: &TempDir,
    command: &str,
    recovery: RecoveryPromptDecision,
) -> Vec<String> {
    let (frame, plan) = plan_for_command(context, workspace, command).await;
    let events = RefCell::new(Vec::new());
    run_watch_plan_with_persistence(
        frame,
        context,
        plan,
        WatchOutput {
            confirmation_prompt: |_, _| PromptDecision::ApproveAlways,
            recovery_prompt: |degradation| {
                events
                    .borrow_mut()
                    .push(format!("override:{degradation:?}"));
                recovery
            },
            persist_allow: |cmd, _| events.borrow_mut().push(format!("persist:{cmd}")),
        },
    )
    .await;
    events.into_inner()
}

#[tokio::test(flavor = "multi_thread")]
async fn watch_approve_always_on_danger_with_a_ready_snapshot_writes_the_rule() {
    let workspace = TempDir::new().unwrap();
    let audit = TempDir::new().unwrap().keep().join("audit.jsonl");
    let context = context_with_snapshot_policy(
        audit.clone(),
        SnapshotPolicy::Selective,
        vec![Box::new(SucceedingPlugin)],
    );

    let events =
        run_approve_always(&context, &workspace, DANGER, RecoveryPromptDecision::Deny).await;

    assert_eq!(events, [format!("persist:{DANGER}")]);
    let entry = read_audit_entry(&audit);
    assert_eq!(entry["decision"], "Approved");
    assert!(
        entry["explanation"]["context"]
            .get("recovery_opt_out")
            .is_none()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn watch_approve_always_on_danger_with_a_degraded_snapshot_writes_no_rule_then_shows_the_override()
 {
    let workspace = TempDir::new().unwrap();
    let audit = TempDir::new().unwrap().keep().join("audit.jsonl");
    let context = context_with_snapshot_policy(
        audit.clone(),
        SnapshotPolicy::Selective,
        vec![Box::new(FailingPlugin)],
    );

    let events =
        run_approve_always(&context, &workspace, DANGER, RecoveryPromptDecision::Deny).await;

    assert_eq!(events, ["override:NoSnapshotAvailable"]);
    let entry = read_audit_entry(&audit);
    assert_eq!(entry["decision"], "Denied");
    assert_eq!(entry["recovery_degradation"], "no_snapshot_available");
}

#[tokio::test(flavor = "multi_thread")]
async fn watch_approve_always_on_danger_run_once_without_recovery_still_writes_no_rule() {
    let workspace = TempDir::new().unwrap();
    let audit = TempDir::new().unwrap().keep().join("audit.jsonl");
    let context = context_with_snapshot_policy(
        audit.clone(),
        SnapshotPolicy::Selective,
        vec![Box::new(FailingPlugin)],
    );

    let events = run_approve_always(
        &context,
        &workspace,
        DANGER,
        RecoveryPromptDecision::RunOnceWithoutRecovery,
    )
    .await;

    assert_eq!(events, ["override:NoSnapshotAvailable"]);
    assert_eq!(read_audit_entry(&audit)["decision"], "Approved");
}

#[tokio::test(flavor = "multi_thread")]
async fn watch_approve_always_on_warn_writes_the_rule_with_no_snapshot() {
    let workspace = TempDir::new().unwrap();
    let audit = TempDir::new().unwrap().keep().join("audit.jsonl");
    let context = context_with_snapshot_policy(audit.clone(), SnapshotPolicy::Selective, vec![]);

    let events = run_approve_always(&context, &workspace, WARN, RecoveryPromptDecision::Deny).await;

    assert_eq!(events, [format!("persist:{WARN}")]);
    assert_eq!(read_audit_entry(&audit)["snapshots"], serde_json::json!([]));
}

#[tokio::test(flavor = "multi_thread")]
async fn watch_snapshot_policy_none_marks_the_danger_dialog_and_audit_and_writes_no_rule() {
    let workspace = TempDir::new().unwrap();
    let audit = TempDir::new().unwrap().keep().join("audit.jsonl");
    let context = context_with_snapshot_policy(audit.clone(), SnapshotPolicy::None, vec![]);
    let (frame, plan) = plan_for_command(&context, &workspace, DANGER).await;
    let offered = Cell::new(None);
    let persisted = Cell::new(false);

    run_watch_plan_with_persistence(
        frame,
        &context,
        plan,
        WatchOutput {
            confirmation_prompt: |_, explanation| {
                offered.set(Some(explanation.context.recovery_opt_out));
                PromptDecision::ApproveAlways
            },
            recovery_prompt: |_| RecoveryPromptDecision::Deny,
            persist_allow: |_, _| persisted.set(true),
        },
    )
    .await;

    assert_eq!(offered.get(), Some(true));
    assert!(!persisted.get(), "None must never persist an approval");
    let entry = read_audit_entry(&audit);
    assert_eq!(entry["decision"], "Approved");
    assert_eq!(entry["explanation"]["context"]["recovery_opt_out"], true);
}

#[tokio::test(flavor = "multi_thread")]
async fn watch_snapshot_policy_none_still_persists_an_ordinary_warn_approval() {
    let workspace = TempDir::new().unwrap();
    let audit = TempDir::new().unwrap().keep().join("audit.jsonl");
    let context = context_with_snapshot_policy(audit.clone(), SnapshotPolicy::None, vec![]);
    let (frame, plan) = plan_for_command(&context, &workspace, WARN).await;
    let opted_out = Cell::new(None);
    let persisted = Cell::new(false);

    run_watch_plan_with_persistence(
        frame,
        &context,
        plan,
        WatchOutput {
            confirmation_prompt: |_, explanation| {
                opted_out.set(Some(explanation.context.recovery_opt_out));
                PromptDecision::ApproveAlways
            },
            recovery_prompt: |_| RecoveryPromptDecision::Deny,
            persist_allow: |_, _| persisted.set(true),
        },
    )
    .await;

    assert_eq!(opted_out.get(), Some(false));
    assert!(persisted.get(), "a plain Warn keeps persistent approval");
}

#[tokio::test(flavor = "multi_thread")]
async fn watch_snapshot_policy_none_marks_a_denied_danger_audit_entry() {
    let workspace = TempDir::new().unwrap();
    let audit = TempDir::new().unwrap().keep().join("audit.jsonl");
    let context = context_with_snapshot_policy(audit.clone(), SnapshotPolicy::None, vec![]);
    let (frame, plan) = plan_for_command(&context, &workspace, DANGER).await;

    run_watch_plan_with_persistence(
        frame,
        &context,
        plan,
        WatchOutput {
            confirmation_prompt: |_, _| PromptDecision::Deny,
            recovery_prompt: |_| RecoveryPromptDecision::Deny,
            persist_allow: |_, _| {},
        },
    )
    .await;

    let entry = read_audit_entry(&audit);
    assert_eq!(entry["decision"], "Denied");
    assert_eq!(entry["explanation"]["context"]["recovery_opt_out"], true);
}

#[tokio::test(flavor = "multi_thread")]
async fn unavailable_cwd_never_persists_watch_rules() {
    const CHILD: &str = "AEGIS_TEST_UNAVAILABLE_RULE_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let home = TempDir::new().unwrap();
        let temp = TempDir::new().unwrap();
        fs::write(temp.path().join(".aegis.toml"), "").unwrap();
        use std::os::unix::fs::PermissionsExt;
        let marker = home.path().join("runs");
        let git = home.path().join("git");
        fs::write(
            &git,
            format!("#!/bin/sh\nprintf 'ran\\n' >> {}\n", marker.display()),
        )
        .unwrap();
        fs::set_permissions(&git, fs::Permissions::from_mode(0o755)).unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                std::thread::current().name().unwrap(),
                "--nocapture",
            ])
            .env(CHILD, "1")
            .current_dir(temp.path())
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
        assert_eq!(fs::read_to_string(marker).unwrap(), "ran\n");
        let stderr = String::from_utf8(output.stderr).unwrap();
        let (before_deny, after_deny) = stderr.split_once("deny-always begins").unwrap();
        assert_eq!(
            before_deny
                .lines()
                .filter(|line| *line
                    == "warning: cannot persist allow rule: working directory unavailable")
                .count(),
            1
        );
        assert!(!after_deny.lines().any(
            |line| line == "warning: cannot persist allow rule: working directory unavailable"
        ));
        assert!(stderr.lines().any(
            |line| line == "warning: cannot persist block rule: working directory unavailable"
        ));
    } else {
        let audit = std::env::current_dir().unwrap().join("audit.jsonl");
        let context = context_with_snapshot_policy(audit, SnapshotPolicy::Selective, vec![]);
        for decision in [PromptDecision::ApproveAlways, PromptDecision::DenyAlways] {
            if decision == PromptDecision::DenyAlways {
                eprintln!("deny-always begins");
            }
            let PlanningOutcome::Planned(plan) = plan_with_context_async(
                &context,
                PlanningRequest {
                    command: WARN,
                    cwd_state: CwdState::Unavailable,
                    transport: ExecutionTransport::Watch,
                    ci_detected: false,
                },
            )
            .await
            else {
                panic!("expected plan")
            };
            run_watch_plan_with_prompts(
                InputFrame {
                    cmd: WARN.into(),
                    cwd: None,
                    interactive: None,
                    source: None,
                    id: None,
                },
                &context,
                plan,
                |_, _| decision,
                |_| panic!("Warn needs no recovery"),
            )
            .await;
        }
        assert_eq!(fs::read_to_string(".aegis.toml").unwrap(), "");
    }
}
