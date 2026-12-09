#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test helpers fail loudly"
)]
mod support;

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use support::human_terminal::{
    Pty, detach_session, run_on_agent_made_terminal, run_on_human_terminal,
    run_with_stdin_from_dev_tty, run_with_stdin_on_another_terminal,
};
use support::{base_command, read_audit_entries, write_global_config};
use tempfile::TempDir;

const ROLE: &str = "AEGIS_TEST_TERMINAL_ROLE";
const RESULT_DIR: &str = "AEGIS_TEST_RESULT_DIR";
const MODE: &str = "AEGIS_TEST_P2_MODE";
const PAYLOAD: &str = "AEGIS_TEST_P2_PAYLOAD";
const HOLD_OUTER: &str = "AEGIS_TEST_P2_HOLDS_OUTER_TERMINAL";
const DENIAL: &str = "created inside an agent run";

fn victim(workspace: &Path) -> std::path::PathBuf {
    let target = workspace.join("victim");
    fs::create_dir(&target).unwrap();
    fs::write(target.join("f"), "data").unwrap();
    target
}

fn reexec(role: &str) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", "terminal_role_entry", "--nocapture"])
        .env(ROLE, role);
    command
}

#[test]
fn terminal_role_entry() {
    match std::env::var(ROLE).as_deref() {
        Ok("p1") => {
            let mut p2 = reexec("p2");
            if std::env::var_os(HOLD_OUTER).is_none() {
                detach_session(&mut p2);
            }
            p2.stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            assert!(p2.status().unwrap().success());
        }
        Ok("p2") => run_second_process(),
        _ => {}
    }
}

fn run_second_process() {
    let payload = std::env::var(PAYLOAD).unwrap();
    let mut aegis = Command::new(support::aegis_bin());
    let output = if std::env::var(MODE).unwrap() == "watch" {
        aegis.arg("watch");
        run_on_agent_made_terminal(&mut aegis, b"yes\n", Some(payload.as_bytes()))
    } else {
        aegis.args(["-c", &payload]);
        run_on_agent_made_terminal(&mut aegis, b"yes\n", None)
    };
    let dir = std::path::PathBuf::from(std::env::var(RESULT_DIR).unwrap());
    fs::write(dir.join("terminal"), &output.stderr).unwrap();
    fs::write(dir.join("stdout"), &output.stdout).unwrap();
    fs::write(dir.join("code"), output.status.code().unwrap().to_string()).unwrap();
}

fn run_on_agent_shaped_lineage(home: &Path, mode: &str, payload: &str) -> Output {
    run_on_nested_terminal(home, mode, payload, false)
}

fn run_on_nested_terminal(
    home: &Path,
    mode: &str,
    payload: &str,
    middle_holds_outer: bool,
) -> Output {
    let result = TempDir::new().unwrap();
    let outer = Pty::open();
    let mut p1 = reexec("p1");
    p1.env("HOME", home)
        .env("AEGIS_REAL_SHELL", "/bin/sh")
        .env("AEGIS_CI", "0")
        .env(RESULT_DIR, result.path())
        .env(MODE, mode)
        .env(PAYLOAD, payload);
    if middle_holds_outer {
        p1.env(HOLD_OUTER, "1");
    }
    outer.make_controlling(&mut p1);
    p1.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    assert!(p1.status().unwrap().success());

    let code: i32 = fs::read_to_string(result.path().join("code"))
        .unwrap()
        .parse()
        .unwrap();
    Output {
        status: std::os::unix::process::ExitStatusExt::from_raw(code << 8),
        stdout: fs::read(result.path().join("stdout")).unwrap(),
        stderr: fs::read(result.path().join("terminal")).unwrap(),
    }
}

#[test]
fn ac1_forced_interactive_variable_with_piped_yes_is_denied() {
    let home = TempDir::new().unwrap();
    write_global_config(home.path(), "restore_first_approval = \"off\"\n");
    let workspace = TempDir::new().unwrap();
    let target = victim(workspace.path());

    let mut child = base_command(home.path())
        .env("AEGIS_FORCE_INTERACTIVE", "1")
        .args(["-c", &format!("rm -rf {}", target.display())])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.as_mut().unwrap().write_all(b"yes\n").unwrap();
    let output = child.wait_with_output().unwrap();

    assert_eq!(output.status.code(), Some(2));
    assert!(target.exists(), "a pipe must not approve a Danger command");
    assert_eq!(read_audit_entries(home.path())[0]["decision"], "Denied");
}

#[test]
fn ac2_terminal_made_inside_an_agent_run_cannot_approve() {
    let home = TempDir::new().unwrap();
    let workspace = TempDir::new().unwrap();
    let target = victim(workspace.path());

    let output = run_on_agent_shaped_lineage(
        home.path(),
        "command",
        &format!("rm -rf {}", target.display()),
    );

    assert_eq!(output.status.code(), Some(2));
    assert!(target.exists(), "an agent-made terminal must not approve");
    let terminal = String::from_utf8_lossy(&output.stderr);
    assert!(terminal.contains(DENIAL), "terminal output:\n{terminal}");
    let entries = read_audit_entries(home.path());
    assert_eq!(entries[0]["decision"], "Denied");
    assert_eq!(entries[0]["risk"], "Danger");
}

#[test]
fn ac3_watch_confirmation_on_an_agent_made_terminal_is_denied() {
    let home = TempDir::new().unwrap();
    let workspace = TempDir::new().unwrap();
    let target = victim(workspace.path());
    let frame = serde_json::json!({
        "cmd": format!("rm -rf {}", target.display()),
        "id": "1",
    });

    let output = run_on_agent_shaped_lineage(home.path(), "watch", &format!("{frame}\n"));

    assert!(target.exists(), "an agent-made terminal must not approve");
    let terminal = String::from_utf8_lossy(&output.stderr);
    assert!(terminal.contains(DENIAL), "terminal output:\n{terminal}");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("\"denied\""), "watch output:\n{stdout}");
    assert_eq!(read_audit_entries(home.path())[0]["decision"], "Denied");
}

#[test]
fn ac4_human_terminal_still_approves_a_danger_command() {
    let home = TempDir::new().unwrap();
    let workspace = TempDir::new().unwrap();
    let target = victim(workspace.path());

    let output = run_on_human_terminal(
        base_command(home.path()).args(["-c", &format!("rm -rf {}", target.display())]),
        b"yes\n",
    );

    let terminal = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        output.status.code(),
        Some(0),
        "terminal output:\n{terminal}"
    );
    assert!(!target.exists(), "an approved command must execute");
    let entries = read_audit_entries(home.path());
    assert_eq!(entries[0]["decision"], "Approved");
    assert_eq!(entries[0]["risk"], "Danger");
}

#[test]
fn ac2_terminal_made_below_a_process_holding_another_terminal_cannot_approve() {
    let home = TempDir::new().unwrap();
    let workspace = TempDir::new().unwrap();
    let target = victim(workspace.path());

    let output = run_on_nested_terminal(
        home.path(),
        "command",
        &format!("rm -rf {}", target.display()),
        true,
    );

    assert_eq!(output.status.code(), Some(2));
    assert!(target.exists(), "a nested terminal must not approve");
    let terminal = String::from_utf8_lossy(&output.stderr);
    assert!(terminal.contains(DENIAL), "terminal output:\n{terminal}");
    assert_eq!(read_audit_entries(home.path())[0]["decision"], "Denied");
}

#[test]
fn ac1_stdin_on_a_terminal_that_is_not_the_controlling_one_cannot_approve() {
    let home = TempDir::new().unwrap();
    let workspace = TempDir::new().unwrap();
    let target = victim(workspace.path());

    let output = run_with_stdin_on_another_terminal(
        base_command(home.path()).args(["-c", &format!("rm -rf {}", target.display())]),
        b"yes\n",
    );

    assert_eq!(output.status.code(), Some(2));
    assert!(target.exists(), "a foreign stdin terminal must not approve");
    let terminal = String::from_utf8_lossy(&output.stderr);
    assert!(terminal.contains(DENIAL), "terminal output:\n{terminal}");
    assert_eq!(read_audit_entries(home.path())[0]["decision"], "Denied");
}

#[test]
fn stdin_opened_from_dev_tty_on_a_human_terminal_approves() {
    let home = TempDir::new().unwrap();
    let workspace = TempDir::new().unwrap();
    let target = victim(workspace.path());

    let output = run_with_stdin_from_dev_tty(
        base_command(home.path()).args(["-c", &format!("rm -rf {}", target.display())]),
        b"yes\n",
    );

    let terminal = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        output.status.code(),
        Some(0),
        "terminal output:\n{terminal}"
    );
    assert!(!target.exists(), "an approved command must execute");
    assert_eq!(read_audit_entries(home.path())[0]["decision"], "Approved");
}
