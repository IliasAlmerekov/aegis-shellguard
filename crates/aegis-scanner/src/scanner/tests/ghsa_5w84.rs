use super::ghsa_6q7h::{assert_safe, assert_same_as_inner};
use super::*;

#[test]
fn ac1_executor_values_run_the_program_keyed_rule_of_the_inner_command() {
    for cmd in [
        "ssh -o ProxyCommand='dropdb d' host ls",
        "ssh -oProxyCommand='dropdb d' host ls",
        "ssh -o 'ProxyCommand=dropdb d' host ls",
        "scp -o ProxyCommand='dropdb d' f host:",
        "sftp -o ProxyCommand='dropdb d' host",
        "GIT_SSH_COMMAND='dropdb d' git fetch",
        "git -c core.sshCommand='dropdb d' fetch",
        "git -c core.pager='dropdb d' log",
        "man -P 'dropdb d' ls",
        "LESSOPEN='|dropdb d' less f",
        "rsync -e 'dropdb d' f host:",
    ] {
        assert_same_as_inner(cmd, "dropdb d");
    }
    for cmd in [
        "ssh -o ProxyCommand='git reset --hard' host ls",
        "ssh -o 'ProxyCommand=git reset --hard' host ls",
        "ssh -o LocalCommand='git reset --hard' -o PermitLocalCommand=yes host ls",
    ] {
        assert_same_as_inner(cmd, "git reset --hard");
    }
}

#[test]
fn ac2_option_forms_are_covered() {
    for cmd in [
        "ssh -o proxycommand='dropdb d' host ls",
        "git -ccore.pager='dropdb d' log",
        "X='dropdb d' git --config-env=core.pager=X log",
        "man --pager='dropdb d' ls",
        "rsync --rsh 'dropdb d' f host:",
        "rsync --rsh='dropdb d' f host:",
    ] {
        assert_same_as_inner(cmd, "dropdb d");
    }
}

#[test]
fn ac3_environment_forms_are_covered() {
    for cmd in [
        "env -i PAGER='dropdb d' git log",
        "export PAGER='dropdb d'",
        "RSYNC_RSH='dropdb d' rsync f host:",
        "PAGER='dropdb d'",
    ] {
        assert_same_as_inner(cmd, "dropdb d");
    }
}

#[test]
fn ac4_leading_pipe_or_bang_is_stripped() {
    for cmd in [
        "LESSOPEN='||dropdb d' less f",
        "git -c alias.x='!dropdb d' x",
        "git -c credential.helper='!dropdb d' fetch",
    ] {
        assert_same_as_inner(cmd, "dropdb d");
    }
}

#[test]
fn ac5_the_value_is_read_as_a_full_command_string() {
    assert_same_as_inner("ssh -o ProxyCommand='true; dropdb d' host", "dropdb d");
    assert_same_as_inner(
        "GIT_SSH_COMMAND='bash -c \"dropdb d\"' git fetch",
        "dropdb d",
    );
}

#[test]
fn ac6_launcher_forms_are_covered() {
    for cmd in [
        "sudo ssh -o ProxyCommand='dropdb d' host",
        "docker exec c git -c core.pager='dropdb d' log",
        "sudo LESSOPEN='|dropdb d' less f",
        "bash -c \"GIT_SSH_COMMAND='dropdb d' git fetch\"",
    ] {
        assert_same_as_inner(cmd, "dropdb d");
    }
}

#[test]
fn ac7_the_value_is_analysed_whatever_program_follows() {
    assert_same_as_inner("GIT_SSH_COMMAND='dropdb d' ls", "dropdb d");
}

#[test]
fn ac9_benign_values_stay_safe() {
    for cmd in [
        "PAGER='less -R' git log",
        "ssh -o ProxyCommand='ssh -W %h:%p bastion' host ls",
        "rsync -e 'ssh -p 2222' f host:",
    ] {
        assert_safe(cmd);
    }
}

#[test]
fn ac11_a_leaf_with_executor_values_is_still_analysed_as_itself() {
    assert_same_as_inner("bash -c \"PAGER=less dropdb d\"", "dropdb d");
    assert_same_as_inner(
        "bash -c \"git -c core.pager=cat -C . reset --hard\"",
        "git -C . reset --hard",
    );
    assert_same_as_inner("su -c \"PAGER=less dropdb d\"", "dropdb d");
    assert_same_as_inner("ssh host \"PAGER=less dropdb d\"", "dropdb d");
}

#[test]
fn ac11_less_dash_after_the_pipe_marker_is_stripped() {
    for cmd in [
        "LESSOPEN='|-dropdb d' less f",
        "LESSOPEN='||-dropdb d' less f",
        "LESSOPEN='-dropdb d' less f",
        "LESSCLOSE='|-dropdb d' less f",
    ] {
        assert_same_as_inner(cmd, "dropdb d");
    }
}

#[test]
fn ac11_env_split_string_values_are_extracted() {
    for cmd in [
        "env -S \"LESSOPEN='|dropdb d' less f\"",
        "env --split-string=\"LESSOPEN='|dropdb d' less f\"",
        "env -S \"git -c core.pager='dropdb d' log\"",
    ] {
        assert_same_as_inner(cmd, "dropdb d");
    }
}

#[test]
fn ac11_append_assignment_counts_as_an_assignment() {
    assert_same_as_inner("PAGER+='dropdb d' less f", "dropdb d");
}

#[test]
fn ac12_git_pager_keys_are_executor_keys() {
    assert_same_as_inner("git -c pager.log='dropdb d' log", "dropdb d");
    assert_safe("git -c pager.log=false log");
    assert_safe("git -c pager.log=true log");
}

#[test]
fn ac12_a_plain_git_alias_runs_as_a_git_subcommand() {
    assert_same_as_inner("git -c alias.x='reset --hard' x", "git reset --hard");
    assert_same_as_inner(
        "X='reset --hard' git --config-env=alias.x=X x",
        "git reset --hard",
    );
    assert_safe("git -c alias.st=status st");
}

#[test]
fn config_env_separate_token_form_is_resolved() {
    assert_same_as_inner("X='dropdb d' git --config-env core.pager=X log", "dropdb d");
}

#[test]
fn every_executor_env_key_is_covered() {
    for key in aegis_parser::EXECUTOR_ENV_VARS {
        assert_same_as_inner(&format!("{key}='dropdb d' true"), "dropdb d");
    }
    assert!(aegis_parser::EXECUTOR_ENV_VARS.contains(&"RSYNC_RSH"));
}

#[test]
fn su_command_string_carries_executor_values() {
    assert_same_as_inner("su -c \"GIT_SSH_COMMAND='dropdb d' git fetch\"", "dropdb d");
}

#[test]
fn r2_nesting_past_the_bound_is_not_safe() {
    for cmd in [
        format!("{}dropdb d", "PAGER=".repeat(5000)),
        format!("{}dropdb d", "env -S ".repeat(5000)),
    ] {
        assert_ne!(scanner().assess(&cmd).risk, RiskLevel::Safe);
    }
}

#[test]
fn r3_env_split_string_inside_an_argument_is_not_unwrapped() {
    assert_safe("echo env -S 'dropdb d'");
    assert_same_as_inner("env -S 'dropdb d'", "dropdb d");
}

#[test]
fn r4_env_split_string_keeps_executor_values_of_the_rest_intact() {
    assert_same_as_inner(
        "env -S 'FOO=1' ssh -o ProxyCommand='git reset --hard' host ls",
        "git reset --hard",
    );
    assert_same_as_inner(
        "env -S 'FOO=1' man -P 'git reset --hard' ls",
        "git reset --hard",
    );
    assert_same_as_inner("env -S \"-i PAGER='dropdb d' git log\"", "dropdb d");
    assert_same_as_inner("env -S \"-i git -c core.pager='dropdb d' log\"", "dropdb d");
}

#[test]
fn r5_config_env_reads_every_assignment_before_the_program() {
    for cmd in [
        "X=cat X='dropdb d' git --config-env=core.pager=X log",
        "X='dropdb d' env -S \"git --config-env=core.pager=X log\"",
        "sudo X='dropdb d' git --config-env=core.pager=X log",
        "env - X='dropdb d' git --config-env=core.pager=X log",
    ] {
        assert_same_as_inner(cmd, "dropdb d");
    }
}

#[test]
fn r6_an_option_that_takes_a_value_does_not_hide_the_real_flag() {
    for cmd in [
        "rsync --exclude -- -e 'dropdb d' f host:",
        "rsync --exclude -e -e 'dropdb d' f host:",
        "rg -e -- --pre 'dropdb d' x",
        "git -C -c -c core.pager='dropdb d' log",
        "man -M -P -P 'dropdb d' ls",
    ] {
        assert_same_as_inner(cmd, "dropdb d");
    }
}

#[test]
fn r6_benign_rsync_forms_stay_safe() {
    for cmd in [
        "rsync -e 'ssh -p 2222' f host:",
        "rsync -f '- *.tmp~' a b:",
        "rsync --exclude '-e*' a b:",
    ] {
        assert_safe(cmd);
    }
}
