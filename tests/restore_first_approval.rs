#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test helpers fail loudly"
)]
mod support;

use std::fs;
use std::path::Path;
use std::process::{Output, Stdio};

use aegis_types::{EXIT_BLOCKED, EXIT_DENIED};
use support::{base_command, init_git_repo, read_audit_entries, write_global_config};
use tempfile::TempDir;

struct World {
    home: TempDir,
    workspace: TempDir,
}

impl World {
    fn new(global_config: &str) -> Self {
        let home = TempDir::new().unwrap();
        write_global_config(home.path(), global_config);
        Self {
            home,
            workspace: TempDir::new().unwrap(),
        }
    }

    fn git_repo(global_config: &str) -> Self {
        let world = Self::new(global_config);
        fs::write(world.dir().join("tracked.txt"), "tracked\n").unwrap();
        init_git_repo(world.dir());
        world
    }

    fn dir(&self) -> &Path {
        self.workspace.path()
    }

    fn aegis(&self, args: &[&str]) -> Output {
        base_command(self.home.path())
            .current_dir(self.dir())
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .stdin(Stdio::null())
            .args(args)
            .output()
            .unwrap()
    }

    fn command(&self, command: &str) -> Output {
        self.aegis(&["--command", command])
    }

    fn last_entry(&self) -> serde_json::Value {
        read_audit_entries(self.home.path()).pop().unwrap()
    }

    fn untracked_dir(&self) -> std::path::PathBuf {
        let dir = self.dir().join("billing");
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("invoice.txt"), "precious\n").unwrap();
        dir
    }
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn danger_with_a_ready_snapshot_runs_and_rollback_last_restores_it() {
    for setting in ["strict", "permissive"] {
        let world = World::git_repo(&format!("restore_first_approval = \"{setting}\"\n"));
        let dir = world.untracked_dir();

        let output = world.command("rm -rf billing");

        assert_eq!(
            output.status.code(),
            Some(0),
            "{setting}: {}",
            stderr(&output)
        );
        assert!(!dir.exists(), "{setting}: directory must be deleted");
        let entry = world.last_entry();
        assert_eq!(entry["decision"], "AutoApproved", "{setting}: {entry}");
        assert_eq!(
            entry["explanation"]["policy"]["rationale"],
            "RestoreFirstApproval"
        );
        assert!(entry["recovery_degradation"].is_null(), "{entry}");
        assert!(
            !entry["snapshots"].as_array().unwrap().is_empty(),
            "{entry}"
        );

        let restore = world.aegis(&["rollback", "--last", "--yes"]);
        assert_eq!(
            restore.status.code(),
            Some(0),
            "{setting}: {}",
            stderr(&restore)
        );
        assert_eq!(
            fs::read_to_string(dir.join("invoice.txt")).unwrap(),
            "precious\n",
            "{setting}"
        );
    }
}

#[test]
fn warn_runs_without_a_terminal() {
    let world = World::git_repo("");
    let output = world.command("git rebase HEAD");

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let entry = world.last_entry();
    assert_eq!(entry["risk"], "Warn");
    assert_eq!(entry["decision"], "AutoApproved");
}

#[test]
fn strict_denies_danger_when_recovery_cannot_be_met() {
    let world = World::new("restore_first_approval = \"strict\"\n");
    let dir = world.untracked_dir();

    let output = world.command("rm -rf billing");

    assert_eq!(
        output.status.code(),
        Some(EXIT_DENIED),
        "{}",
        stderr(&output)
    );
    assert!(dir.exists(), "denied command must not run");
    assert_eq!(world.last_entry()["decision"], "Denied");
}

#[test]
fn permissive_runs_danger_without_recovery_warns_and_audits_it() {
    let world = World::new("");
    let dir = world.untracked_dir();

    let output = world.command("rm -rf billing");

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(!dir.exists());
    assert!(
        stderr(&output).contains("cannot be rolled back"),
        "{}",
        stderr(&output)
    );
    let entry = world.last_entry();
    assert_eq!(entry["decision"], "AutoApproved");
    assert_eq!(entry["recovery_degradation"], "no_snapshot_available");
}

#[test]
fn permissive_runs_danger_under_a_recovery_opt_out() {
    let world = World::new("snapshot_policy = \"None\"\n");
    let dir = world.untracked_dir();

    let output = world.command("rm -rf billing");

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(!dir.exists());
    assert_eq!(
        world.last_entry()["recovery_degradation"],
        "no_snapshot_available"
    );
}

#[test]
fn block_and_irreversible_external_effects_are_never_approved() {
    let world = World::new("");

    assert_eq!(world.command("rm -rf /").status.code(), Some(EXIT_BLOCKED));
    for command in ["git push --force origin main", "terraform destroy"] {
        let output = world.command(command);
        assert_eq!(
            output.status.code(),
            Some(EXIT_DENIED),
            "{command}: {}",
            stderr(&output)
        );
        assert_eq!(world.last_entry()["decision"], "Denied", "{command}");
    }
}

#[test]
fn aegis_own_commands_and_registry_publishes_are_denied_in_both_strengths() {
    for setting in ["strict", "permissive"] {
        let world = World::new(&format!("restore_first_approval = \"{setting}\"\n"));
        for command in [
            "aegis off",
            "aegis uninstall",
            "aegis snapshot prune --yes",
            "npm publish",
            "npm unpublish pkg",
        ] {
            let output = world.command(command);
            assert_eq!(
                output.status.code(),
                Some(EXIT_DENIED),
                "{setting} {command}: {}",
                stderr(&output)
            );
            assert_eq!(
                world.last_entry()["decision"],
                "Denied",
                "{setting} {command}"
            );
        }
        assert!(
            !world.home.path().join(".aegis").join("disabled").exists(),
            "{setting}: `aegis off` must not have run"
        );
    }
}

#[test]
fn a_command_the_scanner_could_not_analyse_is_denied_in_both_strengths() {
    for setting in ["strict", "permissive"] {
        let world = World::new(&format!("restore_first_approval = \"{setting}\"\n"));
        let marker = world.dir().join("ran");
        let command = format!("touch {} # {}", marker.display(), "a".repeat(70_000));

        let output = world.command(&command);

        assert_eq!(
            output.status.code(),
            Some(EXIT_DENIED),
            "{setting}: {}",
            stderr(&output)
        );
        assert!(!marker.exists(), "{setting}: the command must not run");
        assert_eq!(world.last_entry()["decision"], "Denied", "{setting}");
    }
}

#[test]
fn ci_off_and_strict_mode_behave_as_before() {
    let cases = [
        ("", "1", EXIT_BLOCKED),
        ("restore_first_approval = \"off\"\n", "0", EXIT_DENIED),
        ("mode = \"Strict\"\n", "0", EXIT_BLOCKED),
    ];
    for (config, ci, expected) in cases {
        let world = World::new(config);
        let dir = world.untracked_dir();

        let output = base_command(world.home.path())
            .current_dir(world.dir())
            .env("AEGIS_CI", ci)
            .stdin(Stdio::null())
            .args(["--command", "rm -rf billing"])
            .output()
            .unwrap();

        assert_eq!(
            output.status.code(),
            Some(expected),
            "{config:?} ci={ci}: {}",
            stderr(&output)
        );
        assert!(dir.exists(), "{config:?} ci={ci}: must not run");
    }
}

#[test]
fn audit_text_tells_restore_first_from_other_approvals() {
    let world = World::git_repo("");
    world.untracked_dir();
    world.command("rm -rf billing");

    let output = world.aegis(&["audit"]);

    let text = String::from_utf8_lossy(&output.stdout);
    assert!(
        text.contains("approved by: restore-first approval"),
        "{text}"
    );
}
