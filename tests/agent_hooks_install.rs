#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test helpers fail loudly"
)]
mod support;

use std::fs;
use std::path::{Path, PathBuf};

use tempfile::TempDir;

use support::agent_hooks::{
    json_contains_command, prepare_agent_dirs, read_json, run_script, run_script_with_env,
    write_installed_plugin,
};

fn write_claude_settings_with_user_hook(settings: &Path) {
    fs::write(
        settings,
        serde_json::json!({
            "theme": "dark",
            "hooks": {
                "PreToolUse": [
                    {
                        "matcher": "Bash",
                        "hooks": [
                            { "type": "command", "command": "echo user-keep" }
                        ]
                    }
                ]
            }
        })
        .to_string(),
    )
    .unwrap();
}

fn hook_path(home: &Path, agent_dir: &str, name: &str) -> PathBuf {
    home.join(agent_dir).join("hooks").join(name)
}

fn run_uninstall_script(home: &Path, rc_file: &Path) {
    let rc_file_str = rc_file.display().to_string();
    let fake_bindir = home.join("bin");
    fs::create_dir_all(&fake_bindir).unwrap();
    let bindir_str = fake_bindir.display().to_string();
    let uninstall_output = run_script_with_env(
        "uninstall.sh",
        home,
        &[],
        None,
        &[
            ("AEGIS_SHELL_RC", &rc_file_str),
            ("SHELL", "/bin/bash"),
            ("AEGIS_BINDIR", &bindir_str),
        ],
    );
    assert!(
        uninstall_output.status.success(),
        "uninstall must succeed: stdout=\n{}\nstderr=\n{}",
        String::from_utf8_lossy(&uninstall_output.stdout),
        String::from_utf8_lossy(&uninstall_output.stderr)
    );
}

fn install_all_agent_hooks(home: &Path) -> PathBuf {
    prepare_agent_dirs(home, true, true);
    let rc_file = home.join(".bashrc");
    fs::write(&rc_file, "export FOO=bar\n").unwrap();
    write_claude_settings_with_user_hook(&home.join(".claude").join("settings.json"));

    let install_output = run_script("agent-setup.sh", home, &["--all"], None);
    assert!(install_output.status.success());
    rc_file
}

#[test]
fn install_registers_claude_and_codex_hooks() {
    let home = TempDir::new().unwrap();
    install_all_agent_hooks(home.path());

    let claude_settings = home.path().join(".claude").join("settings.json");
    let codex_hooks = home.path().join(".codex").join("hooks.json");
    let session_hook = hook_path(home.path(), ".codex", "aegis-session-start.sh");
    let ptu_hook = hook_path(home.path(), ".codex", "aegis-pre-tool-use.sh");
    let claude_shim = hook_path(home.path(), ".claude", "aegis-pre-tool-use.sh");
    let claude_session_hook = hook_path(home.path(), ".claude", "aegis-session-start.sh");

    assert!(claude_settings.exists());
    assert!(codex_hooks.exists());
    assert!(session_hook.exists());
    assert!(ptu_hook.exists());
    assert!(
        claude_shim.exists(),
        "Claude shim must be materialized by install"
    );
    assert!(
        claude_session_hook.exists(),
        "Claude session-start hook must be materialized by install"
    );

    let claude_json = read_json(&claude_settings);
    let claude_shim_command = claude_shim.display().to_string();
    assert!(
        json_contains_command(&claude_json, "PreToolUse", &claude_shim_command),
        "Claude settings.json must register the absolute shim path before uninstall"
    );
    assert!(
        json_contains_command(&claude_json, "PreToolUse", "echo user-keep"),
        "Claude install must preserve unrelated user Bash hooks"
    );
    assert!(
        !json_contains_command(&claude_json, "PreToolUse", "aegis hook"),
        "Claude install must register the absolute shim, not the legacy bare command"
    );
}

fn assert_claude_registrations_pruned(home: &Path) {
    let claude_settings = home.join(".claude").join("settings.json");
    let claude_shim = hook_path(home, ".claude", "aegis-pre-tool-use.sh");
    let claude_session_hook = hook_path(home, ".claude", "aegis-session-start.sh");
    assert!(
        !claude_shim.exists(),
        "uninstall must remove the absolute Claude hook shim"
    );
    assert!(
        !claude_session_hook.exists(),
        "uninstall must remove the Claude session-start hook payload"
    );

    let claude_json = read_json(&claude_settings);
    let claude_shim_command = claude_shim.display().to_string();
    assert!(
        !json_contains_command(&claude_json, "PreToolUse", &claude_shim_command),
        "Claude settings.json must not retain the absolute shim registration"
    );
    assert!(
        !json_contains_command(&claude_json, "PreToolUse", "aegis hook"),
        "Claude settings.json must not retain the legacy bare aegis hook registration"
    );
    let claude_session_command = claude_session_hook.display().to_string();
    assert!(
        !json_contains_command(&claude_json, "SessionStart", &claude_session_command),
        "Claude settings.json must not retain the SessionStart registration"
    );
    assert!(
        json_contains_command(&claude_json, "PreToolUse", "echo user-keep"),
        "uninstall must preserve unrelated user Bash hooks"
    );
    assert_eq!(
        claude_json["theme"], "dark",
        "uninstall must preserve unrelated top-level user settings"
    );
}

fn assert_codex_registrations_pruned(home: &Path) {
    let session_hook = hook_path(home, ".codex", "aegis-session-start.sh");
    let ptu_hook = hook_path(home, ".codex", "aegis-pre-tool-use.sh");
    assert!(!session_hook.exists());
    assert!(!ptu_hook.exists());

    let codex_session_command = session_hook.display().to_string();
    let codex_ptu_command = ptu_hook.display().to_string();
    let codex_json = read_json(&home.join(".codex").join("hooks.json"));
    assert!(
        !json_contains_command(&codex_json, "SessionStart", &codex_session_command),
        "Codex hooks.json must not retain the SessionStart registration"
    );
    assert!(
        !json_contains_command(&codex_json, "PreToolUse", &codex_ptu_command),
        "Codex hooks.json must not retain the PreToolUse registration"
    );
}

#[test]
fn uninstall_prunes_claude_and_codex_hook_registrations() {
    let home = TempDir::new().unwrap();
    let rc_file = install_all_agent_hooks(home.path());

    run_uninstall_script(home.path(), &rc_file);

    assert_claude_registrations_pruned(home.path());
    assert_codex_registrations_pruned(home.path());
    assert_eq!(fs::read_to_string(&rc_file).unwrap(), "export FOO=bar\n");
}

#[test]
fn claude_install_migrates_legacy_aegis_hook_registration_to_absolute_shim() {
    let home = TempDir::new().unwrap();
    prepare_agent_dirs(home.path(), true, false);
    let claude_settings = home.path().join(".claude").join("settings.json");
    fs::write(
        &claude_settings,
        serde_json::json!({
            "hooks": {
                "PreToolUse": [
                    {
                        "matcher": "Bash",
                        "hooks": [{ "type": "command", "command": "aegis hook" }]
                    },
                    {
                        "matcher": "Bash",
                        "hooks": [{ "type": "command", "command": "echo user-keep" }]
                    }
                ]
            }
        })
        .to_string(),
    )
    .unwrap();

    let install_output = run_script("agent-setup.sh", home.path(), &["--claude-code"], None);
    assert!(
        install_output.status.success(),
        "claude install must succeed: stdout=\n{}\nstderr=\n{}",
        String::from_utf8_lossy(&install_output.stdout),
        String::from_utf8_lossy(&install_output.stderr)
    );

    let claude_shim = home
        .path()
        .join(".claude")
        .join("hooks")
        .join("aegis-pre-tool-use.sh");
    assert!(
        claude_shim.exists(),
        "absolute shim must be materialized on disk"
    );

    let claude_json = read_json(&claude_settings);
    let shim_command = claude_shim.display().to_string();
    assert!(
        json_contains_command(&claude_json, "PreToolUse", &shim_command),
        "claude settings must register the absolute shim path; settings=\n{claude_json}"
    );
    assert!(
        !json_contains_command(&claude_json, "PreToolUse", "aegis hook"),
        "legacy bare `aegis hook` registration must be migrated away; settings=\n{claude_json}"
    );
    assert!(
        json_contains_command(&claude_json, "PreToolUse", "echo user-keep"),
        "unrelated user hook must survive the migration; settings=\n{claude_json}"
    );
}

#[test]
fn agent_setup_wrapper_delegates_to_binary_install_hooks_command() {
    let home = TempDir::new().unwrap();
    let fake_bin_dir = home.path().join("bin");
    let fake_aegis = fake_bin_dir.join("aegis");
    let args_log = home.path().join("agent-setup-args.log");

    fs::create_dir_all(&fake_bin_dir).unwrap();
    fs::write(
        &fake_aegis,
        format!(
            "#!/bin/sh\nset -eu\nprintf '%s\\n' \"$*\" > '{}'\nprintf 'delegated from wrapper\\n'\n",
            args_log.display()
        ),
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        let mut permissions = fs::metadata(&fake_aegis).unwrap().permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&fake_aegis, permissions).unwrap();
    }

    let fake_aegis_str = fake_aegis.display().to_string();
    let output = run_script_with_env(
        "agent-setup.sh",
        home.path(),
        &["--codex"],
        None,
        &[("AEGIS_BIN", &fake_aegis_str)],
    );

    assert!(
        output.status.success(),
        "wrapper must delegate successfully: stdout=\n{}\nstderr=\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        fs::read_to_string(&args_log).unwrap(),
        "install-hooks --codex\n",
        "compatibility wrapper must forward its supported flags to aegis install-hooks"
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "delegated from wrapper\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn codex_install_coexists_with_a_foreign_session_start_entry_without_a_matcher() {
    let home = TempDir::new().unwrap();
    prepare_agent_dirs(home.path(), false, true);
    let hooks_json = home.path().join(".codex").join("hooks.json");
    fs::write(
        &hooks_json,
        serde_json::json!({
            "hooks": {
                "SessionStart": [
                    { "hooks": [{ "type": "command", "command": "echo foreign-keep" }] }
                ]
            }
        })
        .to_string(),
    )
    .unwrap();

    let install_output = run_script("agent-setup.sh", home.path(), &["--codex"], None);
    assert!(
        install_output.status.success(),
        "codex install must survive a matcher-less foreign entry: stdout=\n{}\nstderr=\n{}",
        String::from_utf8_lossy(&install_output.stdout),
        String::from_utf8_lossy(&install_output.stderr)
    );

    let session_shim = home
        .path()
        .join(".codex")
        .join("hooks")
        .join("aegis-session-start.sh");
    let json = read_json(&hooks_json);
    assert!(
        json_contains_command(&json, "SessionStart", &session_shim.display().to_string()),
        "codex hooks must register the session-start shim; hooks=\n{json}"
    );
    assert!(
        json_contains_command(&json, "SessionStart", "echo foreign-keep"),
        "the foreign matcher-less entry must survive the install; hooks=\n{json}"
    );
}

#[test]
fn claude_install_coexists_with_a_foreign_session_start_entry_without_a_matcher() {
    let home = TempDir::new().unwrap();
    prepare_agent_dirs(home.path(), true, false);
    let claude_settings = home.path().join(".claude").join("settings.json");
    fs::write(
        &claude_settings,
        serde_json::json!({
            "hooks": {
                "SessionStart": [
                    { "hooks": [{ "type": "command", "command": "echo foreign-keep" }] }
                ]
            }
        })
        .to_string(),
    )
    .unwrap();

    let install_output = run_script("agent-setup.sh", home.path(), &["--claude-code"], None);
    assert!(
        install_output.status.success(),
        "claude install must survive a matcher-less foreign entry: stdout=\n{}\nstderr=\n{}",
        String::from_utf8_lossy(&install_output.stdout),
        String::from_utf8_lossy(&install_output.stderr)
    );

    let session_shim = home
        .path()
        .join(".claude")
        .join("hooks")
        .join("aegis-session-start.sh");
    let json = read_json(&claude_settings);
    assert!(
        json_contains_command(&json, "SessionStart", &session_shim.display().to_string()),
        "claude settings must register the session-start shim; settings=\n{json}"
    );
    assert!(
        json_contains_command(&json, "SessionStart", "echo foreign-keep"),
        "the foreign matcher-less entry must survive the install; settings=\n{json}"
    );
}

#[test]
fn codex_install_repairs_its_own_pre_tool_use_entry_under_a_wrong_matcher() {
    let home = TempDir::new().unwrap();
    prepare_agent_dirs(home.path(), false, true);
    let hooks_json = home.path().join(".codex").join("hooks.json");
    let ptu_shim = home
        .path()
        .join(".codex")
        .join("hooks")
        .join("aegis-pre-tool-use.sh");
    fs::write(
        &hooks_json,
        serde_json::json!({
            "hooks": {
                "PreToolUse": [
                    {
                        "matcher": "never",
                        "hooks": [{ "type": "command", "command": ptu_shim.display().to_string() }]
                    }
                ]
            }
        })
        .to_string(),
    )
    .unwrap();

    assert!(
        run_script("agent-setup.sh", home.path(), &["--codex"], None)
            .status
            .success()
    );

    let json = read_json(&hooks_json);
    let matchers: Vec<String> = json["hooks"]["PreToolUse"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|entry| {
            entry["hooks"].as_array().is_some_and(|hooks| {
                hooks
                    .iter()
                    .any(|hook| hook["command"] == ptu_shim.display().to_string())
            })
        })
        .map(|entry| entry["matcher"].as_str().unwrap_or_default().to_owned())
        .collect();

    assert!(
        matchers.iter().any(|matcher| matcher == "Bash"),
        "a rerun must register the interception hook under Bash; matchers={matchers:?}"
    );
}

#[test]
fn install_repairs_its_own_session_start_entry_under_a_stale_matcher() {
    for (agent_dir, flag, settings_name) in [
        (".claude", "--claude-code", "settings.json"),
        (".codex", "--codex", "hooks.json"),
    ] {
        let home = TempDir::new().unwrap();
        prepare_agent_dirs(home.path(), agent_dir == ".claude", agent_dir == ".codex");
        let settings = home.path().join(agent_dir).join(settings_name);
        let session_shim = home
            .path()
            .join(agent_dir)
            .join("hooks")
            .join("aegis-session-start.sh");
        fs::write(
            &settings,
            serde_json::json!({
                "hooks": {
                    "SessionStart": [
                        {
                            "matcher": "startup",
                            "hooks": [
                                { "type": "command", "command": session_shim.display().to_string() }
                            ]
                        }
                    ]
                }
            })
            .to_string(),
        )
        .unwrap();

        assert!(
            run_script("agent-setup.sh", home.path(), &[flag], None)
                .status
                .success()
        );

        let json = read_json(&settings);
        let matchers: Vec<String> = json["hooks"]["SessionStart"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|entry| {
                entry["hooks"].as_array().is_some_and(|hooks| {
                    hooks
                        .iter()
                        .any(|hook| hook["command"] == session_shim.display().to_string())
                })
            })
            .map(|entry| entry["matcher"].as_str().unwrap_or_default().to_owned())
            .collect();

        assert!(
            matchers.iter().any(|matcher| matcher == "startup|resume"),
            "{agent_dir}: a rerun must register the notice under startup|resume; matchers={matchers:?}"
        );
        assert!(
            !matchers.iter().any(|matcher| matcher == "startup"),
            "{agent_dir}: the stale startup registration must be pruned; matchers={matchers:?}"
        );
    }
}

#[test]
fn claude_install_coexists_with_a_foreign_pre_tool_use_entry_without_a_matcher() {
    let home = TempDir::new().unwrap();
    prepare_agent_dirs(home.path(), true, false);
    let claude_settings = home.path().join(".claude").join("settings.json");
    fs::write(
        &claude_settings,
        serde_json::json!({
            "hooks": {
                "PreToolUse": [
                    { "hooks": [{ "type": "command", "command": "echo foreign-keep" }] }
                ]
            }
        })
        .to_string(),
    )
    .unwrap();

    let install_output = run_script("agent-setup.sh", home.path(), &["--claude-code"], None);
    assert!(
        install_output.status.success(),
        "claude install must survive a matcher-less foreign PreToolUse entry: stdout=\n{}\nstderr=\n{}",
        String::from_utf8_lossy(&install_output.stdout),
        String::from_utf8_lossy(&install_output.stderr)
    );

    let hooks_dir = home.path().join(".claude").join("hooks");
    let json = read_json(&claude_settings);
    assert!(
        json_contains_command(
            &json,
            "PreToolUse",
            &hooks_dir
                .join("aegis-pre-tool-use.sh")
                .display()
                .to_string()
        ),
        "the interception hook must still be registered; settings=\n{json}"
    );
    assert!(
        json_contains_command(
            &json,
            "SessionStart",
            &hooks_dir
                .join("aegis-session-start.sh")
                .display()
                .to_string()
        ),
        "the session-start notice must still be registered; settings=\n{json}"
    );
    assert!(
        json_contains_command(&json, "PreToolUse", "echo foreign-keep"),
        "the foreign entry must survive the install; settings=\n{json}"
    );
}

#[test]
fn codex_session_start_hook_keeps_its_codex_identity_when_installed() {
    let home = TempDir::new().unwrap();
    prepare_agent_dirs(home.path(), false, true);

    let install_output = run_script("agent-setup.sh", home.path(), &["--codex"], None);
    assert!(
        install_output.status.success(),
        "codex install must succeed: stdout=\n{}\nstderr=\n{}",
        String::from_utf8_lossy(&install_output.stdout),
        String::from_utf8_lossy(&install_output.stderr)
    );

    let session_hook = home
        .path()
        .join(".codex")
        .join("hooks")
        .join("aegis-session-start.sh");
    let content = fs::read_to_string(&session_hook)
        .expect("codex session-start hook must be materialized by install");

    assert!(
        content
            .starts_with("#!/usr/bin/env bash\n# aegis-hook-version: 2\n# Codex SessionStart hook"),
        "the codex session hook must keep its Codex identity header, got:\n{}",
        content.lines().take(4).collect::<Vec<_>>().join("\n")
    );
    assert!(
        content.contains("Installed to: ~/.codex/hooks/aegis-session-start.sh"),
        "the codex session hook must document its real install path"
    );
    assert!(
        !content.contains("~/.claude/"),
        "the codex session hook must not carry the Claude hook's install path"
    );
}

const PLUGIN_SKIP_LINE: &str = "Claude Code: skipped (Claude Code plugin aegis is enabled)";

fn write_enabled_plugin(settings: &std::path::Path, plugin: &str, enabled: bool) {
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    fs::write(
        settings,
        serde_json::json!({ "enabledPlugins": { plugin: enabled } }).to_string(),
    )
    .unwrap();
}

fn install_claude_code(
    home: &std::path::Path,
    cwd: &std::path::Path,
    extra: &[&str],
) -> std::process::Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_aegis"))
        .arg("install-hooks")
        .arg("--claude-code")
        .args(extra)
        .env("HOME", home)
        .current_dir(cwd)
        .output()
        .unwrap()
}

#[test]
fn install_claude_skips_when_plugin_enabled() {
    for plugin in ["aegis@claude-community", "aegis@aegis-shellguard"] {
        for extra in [&[][..], &["--local"][..]] {
            let home = TempDir::new().unwrap();
            let project = TempDir::new().unwrap();
            let user_settings = home.path().join(".claude/settings.json");
            write_enabled_plugin(&user_settings, plugin, true);
            write_installed_plugin(home.path(), plugin);

            let output = install_claude_code(home.path(), project.path(), extra);

            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(output.status.success(), "{plugin} {extra:?}: {stdout}");
            assert!(
                stdout.contains(PLUGIN_SKIP_LINE),
                "{plugin} {extra:?}: {stdout}"
            );
            for dir in [home.path(), project.path()] {
                assert!(
                    !dir.join(".claude/hooks").exists(),
                    "{plugin} {extra:?}: no shim may be written under {}",
                    dir.display()
                );
            }
            assert!(read_json(&user_settings).get("hooks").is_none());
            assert!(!project.path().join(".claude/settings.json").exists());
        }
    }
}

#[test]
fn install_claude_respects_plugin_scope_precedence() {
    let home = TempDir::new().unwrap();
    let project = TempDir::new().unwrap();
    write_enabled_plugin(
        &home.path().join(".claude/settings.json"),
        "aegis@aegis-shellguard",
        true,
    );
    let project_settings = project.path().join(".claude/settings.json");
    write_enabled_plugin(&project_settings, "aegis@aegis-shellguard", false);
    write_installed_plugin(home.path(), "aegis@aegis-shellguard");

    let output = install_claude_code(home.path(), project.path(), &["--local"]);

    assert!(
        String::from_utf8_lossy(&output.stdout).contains("Claude Code: hook installed"),
        "project settings.json must override user settings"
    );
    let shim = fs::canonicalize(project.path())
        .unwrap()
        .join(".claude/hooks/aegis-pre-tool-use.sh");
    assert!(json_contains_command(
        &read_json(&project_settings),
        "PreToolUse",
        &shim.display().to_string()
    ));

    let home = TempDir::new().unwrap();
    let project = TempDir::new().unwrap();
    let project_settings = project.path().join(".claude/settings.json");
    write_enabled_plugin(&project_settings, "aegis@aegis-shellguard", true);
    write_enabled_plugin(
        &project.path().join(".claude/settings.local.json"),
        "aegis@aegis-shellguard",
        false,
    );
    write_installed_plugin(home.path(), "aegis@aegis-shellguard");

    let output = install_claude_code(home.path(), project.path(), &["--local"]);

    assert!(
        String::from_utf8_lossy(&output.stdout).contains(PLUGIN_SKIP_LINE),
        "a personal settings.local.json must not add hooks to the shared settings.json"
    );
    assert!(read_json(&project_settings).get("hooks").is_none());
}

#[test]
fn install_claude_global_decides_from_user_settings_only() {
    let home = TempDir::new().unwrap();
    let project = TempDir::new().unwrap();
    let user_settings = home.path().join(".claude/settings.json");
    fs::create_dir_all(home.path().join(".claude")).unwrap();
    write_enabled_plugin(
        &project.path().join(".claude/settings.json"),
        "aegis@aegis-shellguard",
        true,
    );
    write_installed_plugin(home.path(), "aegis@aegis-shellguard");

    let output = install_claude_code(home.path(), project.path(), &[]);

    assert!(
        String::from_utf8_lossy(&output.stdout).contains("Claude Code: hook installed"),
        "a project-scope plugin must not skip the global install"
    );
    let shim = home.path().join(".claude/hooks/aegis-pre-tool-use.sh");
    assert!(json_contains_command(
        &read_json(&user_settings),
        "PreToolUse",
        &shim.display().to_string()
    ));

    let home = TempDir::new().unwrap();
    let project = TempDir::new().unwrap();
    write_enabled_plugin(
        &home.path().join(".claude/settings.json"),
        "aegis@aegis-shellguard",
        true,
    );
    write_enabled_plugin(
        &project.path().join(".claude/settings.local.json"),
        "aegis@aegis-shellguard",
        false,
    );
    write_installed_plugin(home.path(), "aegis@aegis-shellguard");

    let output = install_claude_code(home.path(), project.path(), &[]);

    assert!(
        String::from_utf8_lossy(&output.stdout).contains(PLUGIN_SKIP_LINE),
        "a project that disables the plugin must not add global hooks"
    );
    assert!(!home.path().join(".claude/hooks").exists());
}

#[test]
fn install_claude_ignores_foreign_aegis_plugin() {
    let home = TempDir::new().unwrap();
    let project = TempDir::new().unwrap();
    let user_settings = home.path().join(".claude/settings.json");
    write_enabled_plugin(&user_settings, "aegis@someone-else", true);
    write_installed_plugin(home.path(), "aegis@someone-else");

    let output = install_claude_code(home.path(), project.path(), &[]);

    assert!(String::from_utf8_lossy(&output.stdout).contains("Claude Code: hook installed"));
    let shim = home.path().join(".claude/hooks/aegis-pre-tool-use.sh");
    assert!(json_contains_command(
        &read_json(&user_settings),
        "PreToolUse",
        &shim.display().to_string()
    ));
}
