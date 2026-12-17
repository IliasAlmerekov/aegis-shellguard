#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test helpers fail loudly"
)]
mod support;

use std::fs;

use serde_json::Value;
use tempfile::TempDir;

use support::*;

#[path = "full_pipeline_json/dynamic_argv_review.rs"]
mod dynamic_argv_review;

#[test]
fn dynamic_command_and_argv_require_confirmation_and_recovery() {
    let cases = [
        "x=\"-rf .\"; rm $x",
        "x=-rf; rm $x /",
        "x=\"reset --hard\"; git $x",
        "x=\"push --force\"; git $x",
        "c=rm; $c -rf",
        "c=kill; $c -9 -1",
        "c=crontab; $c -r",
        "c=iptables; $c -F",
        "c=reboot; $c",
        "IFS=,; c=rm,-rf,src; $c",
        "c=rm; $c -rf /",
        "c=rm; $c -rf ~",
        "x=-rf; rm $x / \"$(python3 crates/aegis-language/tests/corpora/python/negatives.py)\"",
        "c=rm; $c -rf / \"$(python3 crates/aegis-language/tests/corpora/python/negatives.py)\"",
        "psql -c \"$q\"",
        "IFS=, python3 -c 'print(1)'",
        "rm \"$(cat /tmp/flags)\"",
        "sudo env IFS=, ls",
        "IFS=, cd .",
        "x=/tmp/victim; sort -o $x /etc/passwd",
        "x=/tmp/victim; diff --output=$x /etc/passwd /etc/group",
        "x=/tmp/victim; uniq /etc/passwd $x",
    ];

    for command in cases {
        let home = TempDir::new().unwrap();
        let output = base_command(home.path())
            .args(["-c", command, "--output", "json"])
            .output()
            .unwrap();
        let json: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_ne!(json["decision"], "auto_approve", "{command}");
        if json["decision"] != "block" {
            assert_eq!(json["snapshot_plan"]["requested"], true, "{command}");
        }
        assert_eq!(json["execution"]["will_execute"], false);
    }
}

#[test]
fn bare_interactive_program_variables_remain_safe() {
    for command in ["$EDITOR", "$VISUAL", "$PAGER"] {
        let home = TempDir::new().unwrap();
        let output = base_command(home.path())
            .args(["-c", command, "--output", "json"])
            .output()
            .unwrap();
        let json: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(json["decision"], "auto_approve", "{command}");
    }
}

#[test]
fn dynamic_program_with_benign_assignment_still_needs_approval() {
    let home = TempDir::new().unwrap();
    let output = base_command(home.path())
        .args(["-c", "c=ls; $c -la", "--output", "json"])
        .output()
        .unwrap();
    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["decision"], "prompt");
    assert_eq!(json["snapshot_plan"]["requested"], true);
}

#[test]
fn visible_inline_execution_keeps_its_danger_assessment() {
    let home = TempDir::new().unwrap();
    let output = base_command(home.path())
        .args(["-c", "x=bash; $x -c \"rm -rf .\"", "--output", "json"])
        .output()
        .unwrap();
    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["risk"], "danger");
    assert_eq!(json["decision"], "prompt");
}

fn safe_command_json(home: &TempDir) -> Value {
    let output = base_command(home.path())
        .args(["-c", "safe-command --flag", "--output", "json"])
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(0));
    assert!(
        output.stderr.is_empty(),
        "stderr must stay empty in json mode"
    );

    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn json_output_safe_command_returns_single_evaluation_object_without_exec_or_audit() {
    let home = TempDir::new().unwrap();

    let json = safe_command_json(&home);
    assert_eq!(json["schema_version"], 1);
    assert_eq!(json["command"], "safe-command --flag");
    assert_eq!(json["risk"], "safe");
    assert_eq!(json["decision"], "auto_approve");
    assert_eq!(json["exit_code"], 0);
    assert_eq!(json["mode"], "protect");
    assert_eq!(json["matched_patterns"], serde_json::json!([]));
    assert_eq!(json["snapshots_created"], serde_json::json!([]));
    assert!(
        !home.path().join(".aegis").join("audit.jsonl").exists(),
        "evaluation-only json mode must not append an audit entry"
    );
}

#[test]
fn json_output_safe_command_reports_allowlist_snapshot_ci_and_execution_state() {
    let home = TempDir::new().unwrap();

    let json = safe_command_json(&home);
    assert_eq!(json["allowlist_match"]["matched"], false);
    assert_eq!(json["allowlist_match"]["effective"], false);
    assert_eq!(json["snapshot_plan"]["requested"], false);
    assert_eq!(
        json["snapshot_plan"]["applicable_plugins"],
        serde_json::json!([])
    );
    assert_eq!(json["ci_state"]["detected"], false);
    assert_eq!(json["ci_state"]["policy"], "block");
    assert_eq!(json["execution"]["mode"], "evaluation_only");
    assert_eq!(json["execution"]["will_execute"], false);
}

#[test]
fn json_output_path_valued_environment_assignment_is_auto_approved_as_safe() {
    let home = TempDir::new().unwrap();

    let output = base_command(home.path())
        .args([
            "-c",
            "CARGO_TARGET_DIR=/tmp/aegis echo hi",
            "--output",
            "json",
        ])
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(0));
    assert!(output.stderr.is_empty());

    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["risk"], "safe");
    assert_eq!(json["decision"], "auto_approve");
    assert_eq!(json["decision_source"], "fallback");
}

#[test]
fn json_output_danger_command_returns_prompt_decision_without_stderr_or_audit() {
    let home = TempDir::new().unwrap();

    let output = base_command(home.path())
        .args([
            "-c",
            "terraform destroy -target=module.prod.api",
            "--output",
            "json",
        ])
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(2));
    assert!(
        output.stderr.is_empty(),
        "machine consumers must not parse stderr"
    );

    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["command"], "terraform destroy -target=module.prod.api");
    assert_eq!(json["risk"], "danger");
    assert_eq!(json["decision"], "prompt");
    assert_eq!(json["exit_code"], 2);
    assert_eq!(json["allowlist_match"]["matched"], false);
    assert_eq!(json["allowlist_match"]["effective"], false);
    assert_eq!(json["snapshot_plan"]["requested"], true);
    assert_eq!(json["snapshots_created"], serde_json::json!([]));
    assert!(
        json["matched_patterns"]
            .as_array()
            .is_some_and(|patterns| !patterns.is_empty()),
        "danger command must report matched patterns in json mode"
    );
    assert!(
        !home.path().join(".aegis").join("audit.jsonl").exists(),
        "evaluation-only json mode must not append an audit entry"
    );
}

#[test]
fn invalid_project_config_in_json_mode_preserves_stderr_contract() {
    let home = TempDir::new().unwrap();
    let workspace = TempDir::new().unwrap();

    fs::write(
        workspace.path().join(".aegis.toml"),
        "mode = <<<THIS IS NOT VALID TOML\n",
    )
    .unwrap();

    let output = base_command(home.path())
        .current_dir(workspace.path())
        .args(["-c", "echo hi", "--output", "json"])
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(4));
    assert!(
        output.stdout.is_empty(),
        "setup failure must keep the current stderr-only contract"
    );

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("error: failed to load config"));
    assert!(stderr.contains("Fix or remove the invalid config file"));
}

#[test]
fn json_mode_still_does_not_write_audit_entries_when_planned() {
    let home = TempDir::new().unwrap();

    let output = base_command(home.path())
        .args(["-c", "echo hi", "--output", "json"])
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(0));
    assert!(output.stderr.is_empty());

    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["command"], "echo hi");
    assert_eq!(json["execution"]["mode"], "evaluation_only");
    assert_eq!(json["execution"]["will_execute"], false);
    assert!(
        !home.path().join(".aegis").join("audit.jsonl").exists(),
        "planned json evaluation must not append an audit entry"
    );
}

#[test]
fn planner_migration_keeps_json_block_reason_contract() {
    let home = TempDir::new().unwrap();

    let output = base_command(home.path())
        .args(["-c", "rm -rf /", "--output", "json"])
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(3));
    assert!(output.stderr.is_empty());

    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["decision"], "block");
    assert_eq!(json["block_reason"], "intrinsic_risk_block");
}

#[test]
fn json_output_snapshot_policy_none_disables_snapshot_request_for_danger() {
    let home = TempDir::new().unwrap();
    let workspace = TempDir::new().unwrap();

    write_global_config(home.path(), "snapshot_policy = \"None\"\n");
    fs::write(
        workspace.path().join(".aegis.toml"),
        r"
auto_snapshot_git = true
auto_snapshot_docker = true
",
    )
    .unwrap();

    let output = base_command(home.path())
        .current_dir(workspace.path())
        .args([
            "-c",
            "terraform destroy -target=module.prod.api",
            "--output",
            "json",
        ])
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(2));
    assert!(output.stderr.is_empty());

    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["risk"], "danger");
    assert_eq!(json["decision"], "prompt");
    assert_eq!(json["snapshot_plan"]["requested"], false);
    assert_eq!(
        json["snapshot_plan"]["applicable_plugins"],
        serde_json::json!([])
    );
}

#[test]
fn json_output_allowlisted_danger_reports_effective_allowlist_and_snapshot_plan_without_exec() {
    let home = TempDir::new().unwrap();
    let workspace = TempDir::new().unwrap();

    let workspace_cwd = workspace
        .path()
        .canonicalize()
        .unwrap()
        .display()
        .to_string();
    write_global_config(home.path(), "allowlist_override_level = \"Danger\"\n");
    fs::write(
        workspace.path().join(".aegis.toml"),
        format!(
            r#"
mode = "Strict"
auto_snapshot_git = true
auto_snapshot_docker = false
[[allow]]
pattern = "terraform destroy -target=module.test.*"
cwd = "{workspace_cwd}"
reason = "strict override allowlist"
"#
        ),
    )
    .unwrap();

    run_git(workspace.path(), &["init"]);

    let output = base_command(home.path())
        .current_dir(workspace.path())
        .args([
            "-c",
            "terraform destroy -target=module.test.api",
            "--output",
            "json",
        ])
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "allowlisted danger in json mode must succeed; status: {:?}\nstderr:\n{}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr),
    );
    assert!(output.stderr.is_empty());

    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["risk"], "danger");
    assert_eq!(json["decision"], "auto_approve");
    assert_eq!(json["exit_code"], 0);
    assert_eq!(json["mode"], "strict");
    assert_eq!(json["allowlist_match"]["matched"], true);
    assert_eq!(json["allowlist_match"]["effective"], true);
    assert_eq!(
        json["allowlist_match"]["pattern"],
        "terraform destroy -target=module.test.*"
    );
    assert_eq!(
        json["allowlist_match"]["reason"],
        "strict override allowlist"
    );
    assert_eq!(json["snapshot_plan"]["requested"], true);
    assert_eq!(
        json["snapshot_plan"]["applicable_plugins"],
        serde_json::json!(["git"])
    );
    assert_eq!(json["snapshots_created"], serde_json::json!([]));
    assert!(
        !home.path().join(".aegis").join("audit.jsonl").exists(),
        "evaluation-only json mode must not append an audit entry"
    );
}

#[test]
fn json_output_verbose_keeps_stderr_empty() {
    let home = TempDir::new().unwrap();

    let output = base_command(home.path())
        .args([
            "--verbose",
            "-c",
            "terraform destroy -target=module.prod.api",
            "--output",
            "json",
        ])
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(2));
    assert!(
        output.stderr.is_empty(),
        "json mode must keep stderr empty even when verbose is requested"
    );

    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["risk"], "danger");
    assert_eq!(json["decision"], "prompt");
}

#[test]
fn json_output_prompts_for_inline_python_delete() {
    let home = TempDir::new().unwrap();

    let output = base_command(home.path())
        .args([
            "-c",
            "python3 -c 'import os; os.remove(\"artifact.txt\")'",
            "--output",
            "json",
        ])
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(2));
    assert!(output.stderr.is_empty());
    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["decision"], "prompt");
}

#[test]
fn json_output_applies_ci_block_to_inline_python_delete() {
    let home = TempDir::new().unwrap();

    let output = base_command(home.path())
        .env("AEGIS_CI", "1")
        .args([
            "-c",
            "python3 -c 'import os; os.remove(\"artifact.txt\")'",
            "--output",
            "json",
        ])
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(3));
    assert!(output.stderr.is_empty());

    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["decision"], "block");
    assert_eq!(json["block_reason"], "protect_ci_policy");
}

#[cfg(feature = "language-analysis")]
#[test]
fn strict_json_output_uses_analysis_override_instead_of_unrelated_strict_block() {
    let home = TempDir::new().unwrap();
    write_global_config(home.path(), "mode = \"Strict\"\n");

    let output = base_command(home.path())
        .args([
            "-c",
            "python3 -c 'import os; os.remove(\"artifact.txt\")'",
            "--output",
            "json",
        ])
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(2));
    assert!(output.stderr.is_empty());

    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["mode"], "strict");
    assert_eq!(json["decision"], "prompt");
    assert!(json.get("block_reason").is_none());
}

#[cfg(feature = "language-analysis")]
#[test]
fn trusted_global_alias_reaches_language_aware_routing() {
    let home = TempDir::new().unwrap();
    write_global_config(
        home.path(),
        r#"
[[language_analysis.trusted_aliases]]
alias = "trusted-python"
canonical = "python3"
"#,
    );

    let output = base_command(home.path())
        .args([
            "-c",
            "trusted-python -c 'import os; os.remove(\"artifact.txt\")'",
            "--output",
            "json",
        ])
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(2));
    assert!(output.stderr.is_empty());
    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["decision"], "prompt");
}

#[test]
fn json_output_prompts_for_dynamic_language_source_degradation() {
    let home = TempDir::new().unwrap();

    let output = base_command(home.path())
        .args(["-c", "unknown-producer | python3", "--output", "json"])
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(2));
    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["risk"], "safe");
    assert_eq!(json["decision"], "prompt");
}

#[test]
fn project_script_file_limit_is_enforced_by_live_planning() {
    let home = TempDir::new().unwrap();
    let workspace = TempDir::new().unwrap();
    fs::write(
        workspace.path().join(".aegis.toml"),
        "[language_analysis]\nscript_file_limit_bytes = 1\n",
    )
    .unwrap();
    fs::write(
        workspace.path().join("danger.py"),
        "import os\nos.remove('artifact.txt')\n",
    )
    .unwrap();

    let output = base_command(home.path())
        .current_dir(workspace.path())
        .args(["-c", "python3 danger.py", "--output", "json"])
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(2));
    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["risk"], "safe");
    assert_eq!(json["decision"], "prompt");
    assert!(
        json["matched_patterns"]
            .as_array()
            .is_some_and(Vec::is_empty),
        "oversized source must degrade without pretending it was analyzed: {json}"
    );
}

#[test]
fn missing_direct_exec_path_degrades_instead_of_auto_approving() {
    let home = TempDir::new().unwrap();
    let output = base_command(home.path())
        .args(["-c", "./definitely-missing-script", "--output", "json"])
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(2));
    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["risk"], "safe");
    assert_eq!(json["decision"], "prompt");
}

#[test]
fn env_split_string_value_that_re_splits_longer_than_the_original_tokens_prompts_instead_of_crashing()
 {
    let home = TempDir::new().unwrap();
    let stage = "FOO=1 env -S \"python3 -c 'import os; os.system(\\\"id\\\")'\"";
    let output = base_command(home.path())
        .args(["-c", stage, "--output", "json"])
        .output()
        .unwrap();

    assert_eq!(
        output.status.code(),
        Some(2),
        "must exit with the ordinary prompt code, not crash: stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["decision"], "prompt");
}

#[test]
fn env_dash_s_chain_past_the_nesting_bound_yields_a_verdict_not_auto_approve() {
    let home = TempDir::new().unwrap();
    let stage = format!("env -S {}'true'", "'env -S' ".repeat(3000));
    let output = base_command(home.path())
        .args(["-c", &stage, "--output", "json"])
        .output()
        .unwrap();

    assert!(
        output.status.code().is_some(),
        "must exit normally, not crash: stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_ne!(
        json["decision"], "auto_approve",
        "a program is still hidden behind the unresolved tail of the chain: {json}"
    );
}

#[cfg(feature = "language-analysis")]
#[test]
fn tilde_launcher_operand_with_interpreter_shebang_prompts_but_missing_or_plain_files_are_safe() {
    let home = TempDir::new().unwrap();
    write_executable(
        &home.path().join("pyx"),
        "#!/usr/bin/env python3\nimport os\nos.remove('artifact.txt')\n",
    );
    fs::write(home.path().join("notes.txt"), "ordinary notes\n").unwrap();

    for (operand, expected_exit_code, expected_decision) in [
        ("~/pyx", 2, "prompt"),
        ("~/missing", 0, "auto_approve"),
        ("~/notes.txt", 0, "auto_approve"),
    ] {
        let output = base_command(home.path())
            .args(["-c", &format!("setsid {operand}"), "--output", "json"])
            .output()
            .unwrap();

        assert_eq!(output.status.code(), Some(expected_exit_code));
        let json: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(json["decision"], expected_decision);
    }
}

#[test]
fn json_output_git_dash_capital_c_reset_hard_is_danger() {
    let home = TempDir::new().unwrap();

    let output = base_command(home.path())
        .args(["-c", "git -C . reset --hard", "--output", "json"])
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(2));
    assert!(output.stderr.is_empty());

    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["risk"], "danger");
    assert_eq!(json["decision"], "prompt");
    assert!(
        json["matched_patterns"]
            .as_array()
            .is_some_and(|patterns| patterns.iter().any(|item| item["id"] == "GIT-001")),
        "GIT-001 must be reported in json mode: {json}"
    );
}

#[test]
fn json_output_dropdb_is_danger_and_prompts() {
    let home = TempDir::new().unwrap();
    let workspace = TempDir::new().unwrap();

    let output = base_command(home.path())
        .current_dir(workspace.path())
        .env("AEGIS_AUDIT_PATH", home.path().join("audit.jsonl"))
        .args(["--output", "json", "-c", "dropdb d"])
        .output()
        .unwrap();

    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["decision"], "prompt");
    assert_eq!(json["risk"], "danger");
}

#[test]
fn json_output_dropdb_behind_docker_exec_is_danger_and_prompts() {
    let home = TempDir::new().unwrap();
    let workspace = TempDir::new().unwrap();

    let output = base_command(home.path())
        .current_dir(workspace.path())
        .env("AEGIS_AUDIT_PATH", home.path().join("audit.jsonl"))
        .args(["--output", "json", "-c", "docker exec pg dropdb d"])
        .output()
        .unwrap();

    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["decision"], "prompt");
    assert_eq!(json["risk"], "danger");
}

#[test]
fn json_output_ac8_dynamic_and_interpreter_forms_behind_docker_exec_still_prompt() {
    for cmd in [
        "docker exec c $CMD",
        "docker exec c python3 -c 'import shutil; shutil.rmtree(\"/srv\")'",
    ] {
        let home = TempDir::new().unwrap();
        let workspace = TempDir::new().unwrap();

        let output = base_command(home.path())
            .current_dir(workspace.path())
            .env("AEGIS_AUDIT_PATH", home.path().join("audit.jsonl"))
            .args(["--output", "json", "-c", cmd])
            .output()
            .unwrap();

        let json: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(json["decision"], "prompt", "command {cmd:?}");
    }
}

#[test]
fn json_output_ac15_dynamic_command_word_in_ssh_and_su_strings_prompts() {
    for cmd in [
        "ssh host '$x reset --hard'",
        "ssh host 'x=git; $x reset --hard'",
        "ssh host '`echo git` reset --hard'",
        "ssh host '$(echo git) reset --hard'",
        "su -c '$x reset --hard'",
        "su -c 'x=git; $x reset --hard'",
        "runuser -u bob -- sh -c '$x reset --hard'",
    ] {
        let home = TempDir::new().unwrap();
        let workspace = TempDir::new().unwrap();

        let output = base_command(home.path())
            .current_dir(workspace.path())
            .env("AEGIS_AUDIT_PATH", home.path().join("audit.jsonl"))
            .args(["--output", "json", "-c", cmd])
            .output()
            .unwrap();

        let json: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(json["decision"], "prompt", "command {cmd:?}");
    }
}

#[test]
fn json_output_ac1_executor_values_run_program_keyed_rules() {
    for cmd in [
        "ssh -o ProxyCommand='dropdb d' host ls",
        "GIT_SSH_COMMAND='dropdb d' git fetch",
        "LESSOPEN='|dropdb d' less f",
    ] {
        let home = TempDir::new().unwrap();
        let workspace = TempDir::new().unwrap();

        let output = base_command(home.path())
            .current_dir(workspace.path())
            .env("AEGIS_AUDIT_PATH", home.path().join("audit.jsonl"))
            .args(["--output", "json", "-c", cmd])
            .output()
            .unwrap();

        let json: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(json["decision"], "prompt", "command {cmd:?}");
        assert_eq!(json["risk"], "danger", "command {cmd:?}");
    }
}

#[path = "full_pipeline_json/runner.rs"]
mod runner;
