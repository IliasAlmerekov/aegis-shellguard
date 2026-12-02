#![cfg(target_os = "linux")]
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test helpers fail loudly"
)]

mod support;

use std::fs;
use std::path::Path;

use tempfile::TempDir;

use support::{base_command, confinement_available, read_audit_entries, write_global_config};

const SETUP_FAILED_PREFIX: &str = "Sandbox setup failed; command not executed:";
const EXIT_INTERNAL: i32 = 4;

/// Writes a global config whose `allow_write` list encodes to more than the
/// 128 KiB the inner wrapper can receive, so sandbox preparation fails before
/// the command is spawned.
fn oversized_allow_write_home() -> (TempDir, TempDir) {
    let home = TempDir::new().unwrap();
    let roots = TempDir::new().unwrap();
    let pad = "a".repeat(200);
    let mut config = String::from("[sandbox]\nallow_write = [\n");
    for idx in 0..700 {
        let dir = roots.path().join(format!("{idx:04}_{pad}"));
        fs::create_dir(&dir).unwrap();
        config.push_str(&format!("  \"{}\",\n", dir.display()));
    }
    config.push_str("]\n");
    write_global_config(home.path(), &config);
    (home, roots)
}

fn assert_one_not_attempted_blocked_entry(home: &Path) {
    let entries = read_audit_entries(home);
    assert_eq!(entries.len(), 1, "expected one audit entry: {entries:?}");
    assert_eq!(entries[0]["decision"], "Blocked", "{entries:?}");
    assert_eq!(entries[0]["sandbox_status"], "not_attempted", "{entries:?}");
}

#[test]
fn ac4_shell_setup_failure_writes_blocked_entry_and_reports_setup_failed() {
    if confinement_available() {
        shell_setup_failure_is_audited_and_reported();
    }
}

fn shell_setup_failure_is_audited_and_reported() {
    let (home, _roots) = oversized_allow_write_home();
    let cwd = TempDir::new().unwrap();

    let output = base_command(home.path())
        .current_dir(cwd.path())
        .args(["-c", "echo should-not-run"])
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(EXIT_INTERNAL));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains(SETUP_FAILED_PREFIX), "{stderr}");
    assert!(!String::from_utf8_lossy(&output.stdout).contains("should-not-run"));
    assert_one_not_attempted_blocked_entry(home.path());
}
