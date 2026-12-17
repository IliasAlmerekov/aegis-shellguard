use super::*;

#[test]
fn ac8_dynamic_command_word_in_an_executor_value_degrades() {
    for cmd in [
        "GIT_SSH_COMMAND='$x reset --hard' git fetch",
        "ssh -o ProxyCommand='$x reset --hard' host",
        "git -c core.pager='$x reset --hard' log",
        "LESSOPEN='|$x reset --hard' less f",
    ] {
        assert_eq!(route(cmd, &[]), vec![unresolved_dynamic()], "{cmd:?}");
    }
}

#[test]
fn r1_repeated_ssh_options_before_a_brace_stay_fast() {
    let command = format!("{}host {{", "ssh -o ProxyCommand=x ".repeat(20));
    let started = std::time::Instant::now();
    let _ = route(&command, &[]);
    assert!(started.elapsed() < std::time::Duration::from_millis(500));
}

#[test]
fn r7_dynamic_command_word_hidden_from_the_gate_degrades() {
    for cmd in [
        "PAGER='$x reset --hard'",
        "PAGER='$x reset --hard'; git log",
        "GIT_SSH_COMMAND='if PAGER=$x git log; then :; fi' git fetch",
        "env -S 'FOO=1 PAGER=$x git log'",
    ] {
        assert_eq!(route(cmd, &[]), vec![unresolved_dynamic()], "{cmd:?}");
    }
}
