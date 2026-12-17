use super::super::*;

#[test]
fn ac2_option_forms_yield_the_value_as_a_nested_command() {
    for command in [
        "ssh -o ProxyCommand='dropdb d' host ls",
        "ssh -oProxyCommand='dropdb d' host ls",
        "ssh -o 'ProxyCommand=dropdb d' host ls",
        "ssh -o 'ProxyCommand dropdb d' host ls",
        "ssh -o proxycommand='dropdb d' host ls",
        "scp -o ProxyCommand='dropdb d' f host:",
        "sftp -o ProxyCommand='dropdb d' host",
        "git -c core.pager='dropdb d' log",
        "git -ccore.pager='dropdb d' log",
        "git -c credential.helper='!dropdb d' fetch",
        "git -c alias.x='!dropdb d' x",
        "X='dropdb d' git --config-env=core.pager=X log",
        "man -P 'dropdb d' ls",
        "man --pager='dropdb d' ls",
        "rsync -e 'dropdb d' f host:",
        "rsync -avze 'dropdb d' f host:",
        "rsync --rsh 'dropdb d' f host:",
        "rsync --rsh='dropdb d' f host:",
        "rg --pre 'dropdb d' x",
        "ag --pager 'dropdb d' x",
    ] {
        assert!(
            extract_nested_commands(command).contains(&"dropdb d".to_owned()),
            "{command:?}"
        );
    }
}

#[test]
fn ac3_environment_forms_yield_the_value_as_a_nested_command() {
    for command in [
        "GIT_SSH_COMMAND='dropdb d' git fetch",
        "RSYNC_RSH='dropdb d' rsync f host:",
        "env -i PAGER='dropdb d' git log",
        "sudo EDITOR='dropdb d' git commit",
        "export PAGER='dropdb d'",
        "PAGER='dropdb d'",
        "GIT_SSH_COMMAND='dropdb d' ls",
    ] {
        assert!(
            extract_nested_commands(command).contains(&"dropdb d".to_owned()),
            "{command:?}"
        );
    }
}

#[test]
fn ac4_leading_pipe_or_bang_is_stripped() {
    for command in [
        "LESSOPEN='|dropdb d' less f",
        "LESSOPEN='||dropdb d' less f",
        "git -c alias.x='!dropdb d' x",
    ] {
        assert_eq!(
            extract_nested_commands(command),
            ["dropdb d"],
            "{command:?}"
        );
    }
}

#[test]
fn ac5_the_value_is_a_full_command_string() {
    let nested = extract_nested_commands("ssh -o ProxyCommand='true; dropdb d' host");
    assert!(nested.contains(&"true".to_owned()) && nested.contains(&"dropdb d".to_owned()));
    assert!(
        extract_nested_commands("GIT_SSH_COMMAND='bash -c \"dropdb d\"' git fetch")
            .contains(&"dropdb d".to_owned())
    );
}

#[test]
fn ac6_launcher_forms_yield_the_value() {
    for command in [
        "sudo ssh -o ProxyCommand='dropdb d' host",
        "docker exec c git -c core.pager='dropdb d' log",
        "sudo LESSOPEN='|dropdb d' less f",
        "bash -c \"GIT_SSH_COMMAND='dropdb d' git fetch\"",
        "su -c \"GIT_SSH_COMMAND='dropdb d' git fetch\"",
    ] {
        assert!(
            extract_nested_commands(command).contains(&"dropdb d".to_owned()),
            "{command:?}"
        );
    }
}

#[test]
fn ac9_benign_values_stay_nested_commands_without_a_destructive_program() {
    assert!(extract_nested_commands("PAGER='less -R' git log").contains(&"less -R".to_owned()));
    assert!(extract_nested_commands("git log").is_empty());
}

#[test]
fn nested_proxy_commands_stay_fast() {
    let mut command = String::from("dropdb d");
    for _ in 0..6 {
        command = format!("ssh -o ProxyCommand=\"{}\" host", command.replace('"', "'"));
    }
    let started = std::time::Instant::now();
    let _ = extract_nested_commands(&command);
    assert!(started.elapsed() < std::time::Duration::from_millis(500));
}

#[test]
fn option_executor_values_report_the_token_shape() {
    let separate = option_executor_values("man", &["-P", "x", "ls"]);
    assert_eq!(separate.len(), 1);
    assert_eq!(separate[0].separate_token, Some("x"));
    let env = option_executor_values("git", &["--config-env=core.pager=X", "log"]);
    assert!(env[0].names_env_var);
    assert_eq!(env[0].value, "X");
    assert!(option_executor_values("git", &["-c", "user.name=x", "log"]).is_empty());
}

#[test]
fn append_assignment_and_git_alias_yield_command_strings() {
    assert!(extract_nested_commands("PAGER+='dropdb d' less f").contains(&"dropdb d".to_owned()));
    assert!(
        extract_nested_commands("git -c alias.x='reset --hard' x")
            .contains(&"git reset --hard".to_owned())
    );
}

#[test]
fn prefix_assignment_values_read_every_assignment_before_the_program() {
    assert_eq!(
        prefix_assignment_values(&["env", "-i", "X=1", "git", "log"], "X"),
        ["1"]
    );
    assert_eq!(
        prefix_assignment_values(
            &["X=a", "sudo", "X=b", "env", "-", "X=c", "git", "X=d"],
            "X"
        ),
        ["a", "b", "c"]
    );
    assert!(prefix_assignment_values(&["git", "X=1"], "X").is_empty());
}

fn assert_fast_and_bounded(command: &str) {
    let command = command.to_owned();
    let started = std::time::Instant::now();
    std::thread::Builder::new()
        .stack_size(2 * 1024 * 1024)
        .spawn(move || extract_nested_commands(&command))
        .expect("spawn")
        .join()
        .expect("extraction must not overflow the stack");
    assert!(started.elapsed() < std::time::Duration::from_secs(1));
}

#[test]
fn r2_long_assignment_chains_stay_bounded() {
    assert_fast_and_bounded(&format!("{}true", "PAGER=".repeat(2000)));
    assert_fast_and_bounded(&format!("{}true", "PAGER=".repeat(5000)));
    assert_fast_and_bounded(&format!("{}true", "PAGER=x ".repeat(5000)));
}

#[test]
fn r2_long_env_split_chains_stay_bounded() {
    assert_fast_and_bounded(&format!("{}true", "env -S ".repeat(5000)));
}

#[test]
fn r2_nesting_past_the_bound_is_reported() {
    let (_, exceeded) = extract_nested_commands_checked(&format!("{}true", "PAGER=".repeat(50)));
    assert!(exceeded);
    assert!(!extract_nested_commands_checked("PAGER='less -R' git log").1);
    assert!(logical_scan_segments_checked(&format!("{}true", "env -S ".repeat(50))).1);
}
