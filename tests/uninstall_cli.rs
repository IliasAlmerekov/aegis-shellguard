#![cfg(unix)]
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test helpers fail loudly"
)]

mod support;

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::json;
use tempfile::TempDir;

const RC_WITH_BLOCK: &str =
    "keep\n# >>> aegis shell setup >>>\nmanaged\n# <<< aegis shell setup <<<\n";
const SETTINGS_WITH_AEGIS_HOOK: &str = r#"{"hooks":{"PreToolUse":[{"matcher":"Bash","hooks":[{"type":"command","command":"/home/u/.claude/hooks/aegis-pre-tool-use.sh"}]}]}}"#;

fn uninstall(home: &Path, args: &[&str]) -> Output {
    Command::new(support::aegis_bin())
        .env_clear()
        .env("HOME", home)
        .env("PATH", "/usr/bin:/bin")
        .args(["uninstall"])
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn uninstall_removes_managed_integrations_but_keeps_user_hooks_data_and_binary() {
    let home = TempDir::new().unwrap();
    let hooks = home.path().join(".claude/hooks");
    fs::create_dir_all(&hooks).unwrap();
    fs::write(hooks.join("aegis-pre-tool-use.sh"), "managed").unwrap();
    fs::write(hooks.join("user.sh"), "user").unwrap();
    let settings = home.path().join(".claude/settings.json");
    fs::write(
        &settings,
        json!({"theme": "dark", "hooks": {"PreToolUse": [{"matcher": "Bash", "hooks": [
            {"type": "command", "command": "aegis hook"},
            {"type": "command", "command": "echo keep"}
        ]}]}})
        .to_string(),
    )
    .unwrap();
    let rc = home.path().join(".zshrc");
    fs::write(&rc, "alias ll='ls -la'\n# >>> aegis shell setup >>>\nexport SHELL='/tmp/aegis'\n# <<< aegis shell setup <<<\n").unwrap();
    fs::create_dir_all(home.path().join(".aegis/snapshots")).unwrap();
    let audit = home.path().join(".aegis/audit.jsonl");
    fs::write(&audit, "keep audit\n").unwrap();

    let output = uninstall(home.path(), &["--channel", "homebrew"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let message = String::from_utf8(output.stdout).unwrap();
    assert!(message.contains("brew uninstall aegis"), "{message}");
    assert!(message.contains("kept"), "{message}");
    assert!(!hooks.join("aegis-pre-tool-use.sh").exists());
    assert_eq!(fs::read_to_string(hooks.join("user.sh")).unwrap(), "user");
    assert_eq!(fs::read_to_string(&rc).unwrap(), "alias ll='ls -la'\n");
    assert_eq!(fs::read_to_string(&audit).unwrap(), "keep audit\n");
    let remaining: serde_json::Value =
        serde_json::from_slice(&fs::read(settings).unwrap()).unwrap();
    assert_eq!(remaining["theme"], "dark");
    assert_eq!(
        remaining["hooks"]["PreToolUse"][0]["hooks"],
        json!([
            {"type": "command", "command": "echo keep"}
        ])
    );
    assert!(support::aegis_bin().is_file());
}

#[test]
fn uninstall_requires_explicit_data_purge_and_keeps_user_configuration() {
    let home = TempDir::new().unwrap();
    fs::create_dir_all(home.path().join(".aegis/snapshots")).unwrap();
    fs::write(home.path().join(".aegis/snapshots/backup"), "backup").unwrap();
    fs::create_dir_all(home.path().join(".config/aegis")).unwrap();
    fs::write(home.path().join(".config/aegis/config.toml"), "keep").unwrap();
    let output = uninstall(home.path(), &["--purge-data", "--channel", "npm"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!home.path().join(".aegis").exists());
    assert_eq!(
        fs::read_to_string(home.path().join(".config/aegis/config.toml")).unwrap(),
        "keep"
    );
}

#[test]
fn uninstall_refuses_symlinked_data_before_changing_integrations() {
    let home = TempDir::new().unwrap();
    let outside = TempDir::new().unwrap();
    fs::write(outside.path().join("audit.jsonl"), "private").unwrap();
    std::os::unix::fs::symlink(outside.path(), home.path().join(".aegis")).unwrap();
    fs::create_dir_all(home.path().join(".codex/hooks")).unwrap();
    let hook = home.path().join(".codex/hooks/aegis-pre-tool-use.sh");
    fs::write(&hook, "managed").unwrap();
    let output = uninstall(home.path(), &["--purge-data"]);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("symlink"));
    assert!(hook.exists());
    assert_eq!(
        fs::read_to_string(outside.path().join("audit.jsonl")).unwrap(),
        "private"
    );
}

#[test]
fn uninstall_refuses_a_home_that_is_a_regular_file() {
    let temp = TempDir::new().unwrap();
    let home = temp.path().join("home");
    fs::write(&home, "").unwrap();
    let output = uninstall(&home, &[]);
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("HOME must be a directory other than the filesystem root")
    );
}

#[test]
fn uninstall_rejects_invalid_settings_without_deleting_hook_payloads() {
    let home = TempDir::new().unwrap();
    fs::create_dir_all(home.path().join(".codex/hooks")).unwrap();
    let hook = home.path().join(".codex/hooks/aegis-session-start.sh");
    fs::write(&hook, "managed").unwrap();
    fs::write(home.path().join(".codex/hooks.json"), "not JSON").unwrap();
    let output = uninstall(home.path(), &[]);
    assert!(!output.status.success());
    assert!(hook.exists());
}

#[test]
fn uninstall_reports_exact_commands_without_running_package_managers() {
    for (channel, expected) in [
        ("npm", "npm uninstall -g @iliasalmerekov/aegis"),
        ("homebrew", "brew uninstall aegis"),
        ("cargo", "cargo uninstall aegis"),
        ("curl", "rm -- '"),
    ] {
        let home = TempDir::new().unwrap();
        let tools = home.path().join("tools");
        fs::create_dir_all(&tools).unwrap();
        for name in ["npm", "brew", "cargo"] {
            support::write_executable(
                &tools.join(name),
                "#!/bin/sh\nprintf ran > \"$HOME/manager-ran\"\nexit 1\n",
            );
        }
        let output = Command::new(support::aegis_bin())
            .env_clear()
            .env("HOME", home.path())
            .env("PATH", &tools)
            .args(["uninstall", "--channel", channel])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(String::from_utf8_lossy(&output.stdout).contains(expected));
        assert!(!home.path().join("manager-ran").exists());
    }
}

#[test]
fn uninstall_does_not_guess_global_npm_for_a_project_local_binary() {
    let home = TempDir::new().unwrap();
    let binary = home
        .path()
        .join("project/node_modules/@iliasalmerekov/aegis/bin/aegis");
    fs::create_dir_all(binary.parent().unwrap()).unwrap();
    assert!(
        Command::new("/bin/cp")
            .arg(support::aegis_bin())
            .arg(&binary)
            .status()
            .unwrap()
            .success()
    );
    let output = Command::new(binary)
        .env_clear()
        .env("HOME", home.path())
        .args(["uninstall"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let message = String::from_utf8_lossy(&output.stdout);
    assert!(message.contains("Removal channel unknown"), "{message}");
    assert!(!message.contains("channel inferred"), "{message}");
    assert!(!message.contains("npm uninstall -g"), "{message}");
}

#[test]
fn uninstall_preserves_settings_permissions_and_unrelated_empty_hook_entries() {
    use std::os::unix::fs::PermissionsExt;
    let home = TempDir::new().unwrap();
    fs::create_dir_all(home.path().join(".codex")).unwrap();
    let path = home.path().join(".codex/hooks.json");
    fs::write(
        &path,
        json!({"hooks": {"PreToolUse": [
            {"matcher": "User", "hooks": []},
            {"matcher": "Bash", "hooks": [{"type": "command", "command": "aegis hook"}]}
        ]}})
        .to_string(),
    )
    .unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    let output = uninstall(home.path(), &[]);
    assert!(output.status.success());
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let value: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert_eq!(
        value["hooks"]["PreToolUse"],
        json!([{"matcher": "User", "hooks": []}])
    );
}

#[test]
fn uninstall_is_idempotent_and_does_not_create_missing_agent_or_shell_files() {
    let home = TempDir::new().unwrap();
    for _ in 0..2 {
        assert!(uninstall(home.path(), &[]).status.success());
        for path in [".bashrc", ".zshrc", ".claude", ".codex", ".aegis"] {
            assert!(!home.path().join(path).exists());
        }
    }
}

#[test]
fn uninstall_infers_known_binary_layouts_without_deleting_the_binary() {
    for (layout, expected) in [
        (
            "prefix/lib/node_modules/@iliasalmerekov/aegis/bin/aegis",
            "npm uninstall -g @iliasalmerekov/aegis",
        ),
        ("prefix/Cellar/aegis/1.0/bin/aegis", "brew uninstall aegis"),
        (".cargo/bin/aegis", "cargo uninstall aegis"),
        ("curl-bin/aegis", "rm -- '"),
        ("unknown/aegis", "Removal channel unknown"),
    ] {
        let home = TempDir::new().unwrap();
        let binary = home.path().join(layout);
        fs::create_dir_all(binary.parent().unwrap()).unwrap();
        assert!(
            Command::new("/bin/cp")
                .arg(support::aegis_bin())
                .arg(&binary)
                .status()
                .unwrap()
                .success()
        );
        let output = Command::new(&binary)
            .env_clear()
            .env("HOME", home.path())
            .env("AEGIS_BINDIR", home.path().join("curl-bin"))
            .args(["uninstall"])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let message = String::from_utf8_lossy(&output.stdout);
        assert!(message.contains(expected), "{message}");
        assert!(binary.exists());
    }
}

#[test]
fn uninstall_preserves_custom_rc_permissions_and_prunes_codex_session_start() {
    use std::os::unix::fs::PermissionsExt;
    let home = TempDir::new().unwrap();
    let rc = home.path().join("custom rc");
    fs::write(
        &rc,
        "keep\n# >>> aegis shell setup >>>\nmanaged\n# <<< aegis shell setup <<<\n",
    )
    .unwrap();
    fs::set_permissions(&rc, fs::Permissions::from_mode(0o640)).unwrap();
    fs::create_dir_all(home.path().join(".codex")).unwrap();
    let settings = home.path().join(".codex/hooks.json");
    fs::write(
        &settings,
        json!({"hooks":{"SessionStart":[{"hooks":[
            {"type":"command","command":home.path().join(".codex/hooks/aegis-session-start.sh")},
            {"type":"command","command":"echo keep"}
        ]}]}})
        .to_string(),
    )
    .unwrap();
    assert!(
        uninstall(home.path(), &["--rc-file", rc.to_str().unwrap()])
            .status
            .success()
    );
    assert_eq!(fs::read_to_string(&rc).unwrap(), "keep\n");
    assert_eq!(
        fs::metadata(&rc).unwrap().permissions().mode() & 0o777,
        0o640
    );
    let remaining: serde_json::Value =
        serde_json::from_slice(&fs::read(settings).unwrap()).unwrap();
    assert_eq!(
        remaining["hooks"]["SessionStart"][0]["hooks"],
        json!([{"type":"command","command":"echo keep"}])
    );
}

#[test]
fn uninstall_preflights_malformed_rc_and_symlinked_settings_or_rc() {
    for fixture in ["malformed", "settings-link", "rc-link"] {
        let home = TempDir::new().unwrap();
        let outside = TempDir::new().unwrap();
        fs::write(outside.path().join("target"), "keep").unwrap();
        fs::create_dir_all(home.path().join(".claude/hooks")).unwrap();
        let hook = home.path().join(".claude/hooks/aegis-pre-tool-use.sh");
        fs::write(&hook, "managed").unwrap();
        match fixture {
            "malformed" => {
                fs::write(home.path().join(".bashrc"), "# >>> aegis shell setup >>>\n").unwrap();
            }
            "settings-link" => {
                fs::write(outside.path().join("target"), SETTINGS_WITH_AEGIS_HOOK).unwrap();
                std::os::unix::fs::symlink(
                    outside.path().join("target"),
                    home.path().join(".claude/settings.json"),
                )
                .unwrap();
            }
            _ => {
                fs::write(outside.path().join("target"), RC_WITH_BLOCK).unwrap();
                std::os::unix::fs::symlink(
                    outside.path().join("target"),
                    home.path().join(".zshrc"),
                )
                .unwrap();
            }
        }
        let expected = match fixture {
            "rc-link" => RC_WITH_BLOCK,
            "settings-link" => SETTINGS_WITH_AEGIS_HOOK,
            _ => "keep",
        };
        assert!(!uninstall(home.path(), &[]).status.success());
        assert!(hook.exists());
        assert_eq!(
            fs::read_to_string(outside.path().join("target")).unwrap(),
            expected
        );
    }
}

#[test]
fn uninstall_data_purge_does_not_follow_descendant_symlinks() {
    let home = TempDir::new().unwrap();
    let outside = TempDir::new().unwrap();
    fs::write(outside.path().join("backup"), "keep").unwrap();
    fs::create_dir_all(home.path().join(".aegis")).unwrap();
    std::os::unix::fs::symlink(outside.path(), home.path().join(".aegis/snapshots")).unwrap();
    assert!(uninstall(home.path(), &["--purge-data"]).status.success());
    assert!(!home.path().join(".aegis").exists());
    assert_eq!(
        fs::read_to_string(outside.path().join("backup")).unwrap(),
        "keep"
    );
}

#[test]
fn uninstall_reports_that_project_local_hooks_need_manual_cleanup() {
    let home = TempDir::new().unwrap();
    let output = uninstall(home.path(), &["--channel", "npm"]);
    assert!(output.status.success());
    let message = String::from_utf8_lossy(&output.stdout);
    assert!(message.contains("install-hooks --local"), "{message}");
    assert!(message.contains("manual cleanup"), "{message}");
}

#[test]
fn uninstall_detects_homebrew_through_a_symlink_that_matches_the_curl_bindir() {
    let temp = TempDir::new().unwrap();
    let home = temp.path().join("home");
    fs::create_dir_all(&home).unwrap();
    let cellar_binary = temp.path().join("Cellar/aegis/1.0/bin/aegis");
    fs::create_dir_all(cellar_binary.parent().unwrap()).unwrap();
    support::copy_executable(&support::aegis_bin(), &cellar_binary);
    let bindir = temp.path().join("bin");
    fs::create_dir_all(&bindir).unwrap();
    let link = bindir.join("aegis");
    std::os::unix::fs::symlink(&cellar_binary, &link).unwrap();

    let output = Command::new(&link)
        .env_clear()
        .env("HOME", &home)
        .env("AEGIS_BINDIR", &bindir)
        .args(["uninstall"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let message = String::from_utf8_lossy(&output.stdout);
    assert!(message.contains("brew uninstall aegis"), "{message}");
    assert!(!message.contains("rm -- "), "{message}");
    assert!(link.exists() && cellar_binary.exists());
}

#[test]
fn uninstall_leaves_a_symlinked_rc_without_a_managed_block_alone() {
    let home = TempDir::new().unwrap();
    let dotfiles = TempDir::new().unwrap();
    let target = dotfiles.path().join("bashrc");
    fs::write(&target, "alias ll='ls -la'\n").unwrap();
    std::os::unix::fs::symlink(&target, home.path().join(".bashrc")).unwrap();
    fs::create_dir_all(home.path().join(".claude/hooks")).unwrap();
    let hook = home.path().join(".claude/hooks/aegis-pre-tool-use.sh");
    fs::write(&hook, "managed").unwrap();

    let output = uninstall(home.path(), &["--channel", "npm"]);

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!hook.exists());
    assert!(home.path().join(".bashrc").is_symlink());
    assert_eq!(fs::read_to_string(&target).unwrap(), "alias ll='ls -la'\n");
}

#[test]
fn uninstall_without_purge_leaves_a_symlinked_data_directory_alone() {
    let home = TempDir::new().unwrap();
    let outside = TempDir::new().unwrap();
    fs::create_dir_all(outside.path().join("lib")).unwrap();
    fs::write(outside.path().join("lib/toggle-state.sh"), "toggle").unwrap();
    fs::write(outside.path().join("audit.jsonl"), "private").unwrap();
    std::os::unix::fs::symlink(outside.path(), home.path().join(".aegis")).unwrap();
    fs::create_dir_all(home.path().join(".codex/hooks")).unwrap();
    let hook = home.path().join(".codex/hooks/aegis-pre-tool-use.sh");
    fs::write(&hook, "managed").unwrap();

    let output = uninstall(home.path(), &["--channel", "npm"]);

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!hook.exists());
    assert!(home.path().join(".aegis").is_symlink());
    assert_eq!(
        fs::read_to_string(outside.path().join("lib/toggle-state.sh")).unwrap(),
        "toggle"
    );
    assert_eq!(
        fs::read_to_string(outside.path().join("audit.jsonl")).unwrap(),
        "private"
    );
}

#[test]
fn uninstall_warns_when_shell_still_points_at_aegis_and_no_block_was_found() {
    let home = TempDir::new().unwrap();
    let profile = home.path().join(".zprofile");
    fs::write(&profile, RC_WITH_BLOCK).unwrap();

    let output = Command::new(support::aegis_bin())
        .env_clear()
        .env("HOME", home.path())
        .env("PATH", "/usr/bin:/bin")
        .env("SHELL", support::aegis_bin())
        .args(["uninstall", "--channel", "npm"])
        .output()
        .unwrap();

    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("--rc-file"), "{stderr}");
    assert!(!stdout.contains("Removed managed shell blocks"), "{stdout}");
    assert_eq!(fs::read_to_string(&profile).unwrap(), RC_WITH_BLOCK);
}

#[test]
fn uninstall_does_not_warn_unless_shell_is_aegis_and_no_block_was_found() {
    let home = TempDir::new().unwrap();
    let output = uninstall(home.path(), &["--channel", "npm"]);
    assert!(output.status.success());
    assert!(output.stderr.is_empty(), "{output:?}");

    fs::write(home.path().join(".zshrc"), RC_WITH_BLOCK).unwrap();
    let output = Command::new(support::aegis_bin())
        .env_clear()
        .env("HOME", home.path())
        .env("PATH", "/usr/bin:/bin")
        .env("SHELL", support::aegis_bin())
        .args(["uninstall", "--channel", "npm"])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(output.stderr.is_empty(), "{output:?}");
}

#[test]
fn uninstall_purge_data_reports_a_missing_data_directory() {
    let home = TempDir::new().unwrap();
    let output = uninstall(home.path(), &["--purge-data", "--channel", "npm"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("No data directory at"));
}

#[test]
fn uninstall_keeps_crlf_line_endings_of_the_lines_it_keeps() {
    let home = TempDir::new().unwrap();
    let rc = home.path().join(".bashrc");
    fs::write(
        &rc,
        "first\r\n# >>> aegis shell setup >>>\r\nmanaged\r\n# <<< aegis shell setup <<<\r\nlast\r\n",
    )
    .unwrap();

    assert!(
        uninstall(home.path(), &["--channel", "npm"])
            .status
            .success()
    );

    assert_eq!(fs::read_to_string(&rc).unwrap(), "first\r\nlast\r\n");
}

#[test]
fn uninstall_cleans_shell_setup_when_a_symlinked_claude_directory_holds_nothing_to_remove() {
    let home = TempDir::new().unwrap();
    let dotfiles = TempDir::new().unwrap();
    fs::write(dotfiles.path().join("settings.json"), r#"{"theme":"dark"}"#).unwrap();
    std::os::unix::fs::symlink(dotfiles.path(), home.path().join(".claude")).unwrap();
    let rc = home.path().join(".bashrc");
    fs::write(&rc, RC_WITH_BLOCK).unwrap();

    let output = uninstall(home.path(), &["--channel", "npm"]);

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(fs::read_to_string(&rc).unwrap(), "keep\n");
    assert!(home.path().join(".claude").is_symlink());
    assert_eq!(
        fs::read_to_string(dotfiles.path().join("settings.json")).unwrap(),
        r#"{"theme":"dark"}"#
    );
}

#[test]
fn uninstall_refuses_to_delete_a_hook_payload_through_a_symlinked_claude_directory() {
    let home = TempDir::new().unwrap();
    let dotfiles = TempDir::new().unwrap();
    fs::create_dir_all(dotfiles.path().join("hooks")).unwrap();
    let hook = dotfiles.path().join("hooks/aegis-pre-tool-use.sh");
    fs::write(&hook, "managed").unwrap();
    std::os::unix::fs::symlink(dotfiles.path(), home.path().join(".claude")).unwrap();
    let rc = home.path().join(".bashrc");
    fs::write(&rc, RC_WITH_BLOCK).unwrap();

    let output = uninstall(home.path(), &["--channel", "npm"]);

    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("symlink"));
    assert!(hook.exists());
    assert_eq!(fs::read_to_string(&rc).unwrap(), RC_WITH_BLOCK);
}

#[test]
fn uninstall_reports_the_codex_hooks_feature_flag_it_leaves_enabled() {
    let home = TempDir::new().unwrap();
    fs::create_dir_all(home.path().join(".codex")).unwrap();
    let config = home.path().join(".codex/config.toml");
    fs::write(&config, "[features]\nhooks = true\n").unwrap();

    let output = uninstall(home.path(), &["--channel", "npm"]);

    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("features.hooks"), "{stdout}");
    assert_eq!(
        fs::read_to_string(&config).unwrap(),
        "[features]\nhooks = true\n"
    );
}

#[test]
fn uninstall_cleans_a_custom_rc_reached_through_a_symlinked_directory() {
    let home = TempDir::new().unwrap();
    let real = home.path().join("real");
    fs::create_dir_all(&real).unwrap();
    fs::write(real.join("rc"), RC_WITH_BLOCK).unwrap();
    std::os::unix::fs::symlink(&real, home.path().join("link")).unwrap();
    let rc = home.path().join("link/rc");

    let output = uninstall(home.path(), &["--rc-file", rc.to_str().unwrap()]);

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(fs::read_to_string(real.join("rc")).unwrap(), "keep\n");
}

#[test]
fn uninstall_still_refuses_a_custom_rc_that_is_itself_a_symlink() {
    let home = TempDir::new().unwrap();
    let outside = TempDir::new().unwrap();
    let target = outside.path().join("target");
    fs::write(&target, RC_WITH_BLOCK).unwrap();
    let rc = home.path().join("rc-link");
    std::os::unix::fs::symlink(&target, &rc).unwrap();

    let output = uninstall(home.path(), &["--rc-file", rc.to_str().unwrap()]);

    assert!(!output.status.success());
    assert_eq!(fs::read_to_string(&target).unwrap(), RC_WITH_BLOCK);
}

#[test]
fn uninstall_explains_manual_cleanup_for_a_symlinked_claude_directory() {
    let home = TempDir::new().unwrap();
    let dotfiles = TempDir::new().unwrap();
    fs::write(
        dotfiles.path().join("settings.json"),
        SETTINGS_WITH_AEGIS_HOOK,
    )
    .unwrap();
    std::os::unix::fs::symlink(dotfiles.path(), home.path().join(".claude")).unwrap();

    let output = uninstall(home.path(), &[]);

    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains(".claude/settings.json"), "{stderr}");
    assert!(stderr.contains("by hand"), "{stderr}");
}
