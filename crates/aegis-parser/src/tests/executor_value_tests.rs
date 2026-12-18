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

fn values(program: &str, args: &[&'static str]) -> Vec<(&'static str, Option<&'static str>)> {
    option_executor_values(program, args)
        .into_iter()
        .map(|option| (option.value, option.separate_token))
        .collect()
}

fn glued(value: &'static str) -> Vec<(&'static str, Option<&'static str>)> {
    vec![(value, None)]
}

fn separate(value: &'static str) -> Vec<(&'static str, Option<&'static str>)> {
    vec![(value, Some(value))]
}

#[test]
fn flock_and_script_command_spellings_yield_the_value() {
    for program in ["flock", "script", "/usr/bin/flock"] {
        assert_eq!(values(program, &["-c", "x", "f"]), separate("x"));
        assert_eq!(values(program, &["--command", "x"]), separate("x"));
        assert_eq!(values(program, &["--command=x"]), glued("x"));
        assert_eq!(values(program, &["-qc", "x"]), separate("x"));
        assert_eq!(values(program, &["-cx"]), glued("x"));
        assert!(values(program, &["-c"]).is_empty(), "{program}");
        assert!(values(program, &["--command"]).is_empty(), "{program}");
        assert!(values(program, &["--", "f"]).is_empty(), "{program}");
        assert!(values(program, &[]).is_empty(), "{program}");
    }
}

#[test]
fn tar_long_command_options_yield_the_value() {
    for flag in [
        "--to-command",
        "--use-compress-program",
        "--info-script",
        "--new-volume-script",
        "--rsh-command",
        "--rmt-command",
    ] {
        assert_eq!(values("tar", &[flag, "x"]), separate("x"), "{flag}");
        let joined: &'static str = format!("{flag}=x").leak();
        assert_eq!(values("tar", &[joined]), glued("x"), "{flag}");
        assert!(values("tar", &[flag]).is_empty(), "{flag}");
    }
}

#[test]
fn tar_checkpoint_action_yields_only_an_exec_command() {
    assert_eq!(
        values("tar", &["--checkpoint-action=exec=x y"]),
        glued("x y")
    );
    assert_eq!(
        values("tar", &["--checkpoint-action", "exec=x y"]),
        vec![("x y", Some("exec=x y"))]
    );
    for args in [
        &["--checkpoint-action=dot"][..],
        &["--checkpoint-action", "echo=hi"],
        &["--checkpoint-action"],
    ] {
        assert!(values("tar", args).is_empty(), "{args:?}");
    }
}

#[test]
fn tar_short_bundles_follow_getopt() {
    for flag in ["-I", "-F", "-xvI"] {
        assert_eq!(values("tar", &[flag, "x"]), separate("x"), "{flag}");
    }
    assert_eq!(values("tar", &["-Ix"]), glued("x"));
    assert_eq!(values("tar", &["-xIzstd"]), glued("zstd"));
    assert_eq!(values("tar", &["-Ff"]), glued("f"));
    for flag in [
        "-f", "-C", "-T", "-X", "-b", "-g", "-K", "-L", "-N", "-V", "-H",
    ] {
        let bundle: &'static str = format!("{flag}I").leak();
        assert!(values("tar", &[bundle, "x"]).is_empty(), "{bundle}");
    }
    for args in [
        &["-xfI", "x"][..],
        &["-I"],
        &["-"],
        &["--"],
        &["I", "x"],
        &[],
    ] {
        assert!(values("tar", args).is_empty(), "{args:?}");
    }
}

#[test]
fn git_exec_is_an_executor_value_only_after_rebase() {
    assert_eq!(values("git", &["rebase", "-x", "x"]), separate("x"));
    assert_eq!(values("git", &["rebase", "-xfoo"]), glued("foo"));
    assert_eq!(values("git", &["rebase", "--exec", "x"]), separate("x"));
    assert_eq!(values("git", &["rebase", "--exec=x"]), glued("x"));
    assert_eq!(
        values("git", &["rebase", "-x", "a", "-x", "b"]),
        vec![("a", Some("a")), ("b", Some("b"))]
    );
    for args in [
        &["cherry-pick", "-x", "abc"][..],
        &["log", "-x"],
        &["-x", "a", "rebase"],
        &["rebase", "-x"],
        &["rebase", "--exec"],
        &["rebase"],
    ] {
        assert!(values("git", args).is_empty(), "{args:?}");
    }
}

#[test]
fn watch_and_parallel_operands_join_into_one_nested_command() {
    for (command, expected) in [
        ("watch 'git log'", "git log"),
        ("watch -n1 git log", "git log"),
        ("watch -n 1 -q 2 git log", "git log"),
        ("watch --interval=1 --equexit 2 git log", "git log"),
        ("watch -tn 1 git log", "git log"),
        ("watch -x git log", "git log"),
        ("watch -- -n log", "-n log"),
        ("parallel -j2 git log ::: a b", "git log"),
        ("parallel --jobs 2 -S h -I X git log :::: f", "git log"),
        ("parallel -a f --colsep x --delimiter y git log", "git log"),
    ] {
        assert!(
            extract_nested_commands(command).contains(&expected.to_owned()),
            "{command:?} -> {:?}",
            extract_nested_commands(command)
        );
    }
    for command in [
        "watch",
        "watch -n",
        "watch -n1",
        "watch --",
        "watch ''",
        "parallel",
        "parallel -j",
        "parallel --",
        "parallel :::",
    ] {
        assert!(extract_nested_commands(command).is_empty(), "{command:?}");
    }
}

#[test]
fn ambiguous_long_prefixes_yield_no_value() {
    for (program, args) in [
        ("tar", &["--to-", "x"][..]),
        ("tar", &["--us", "x"]),
        ("tar", &["--in", "x"]),
        ("tar", &["--new", "x"]),
        ("tar", &["--r", "x"]),
        ("tar", &["--checkpoint", "exec=x"]),
        ("flock", &["--co", "x"]),
        ("git", &["rebase", "--e", "x"]),
    ] {
        assert!(values(program, args).is_empty(), "{program} {args:?}");
    }
}

#[test]
fn a_glued_c_value_does_not_take_the_next_token() {
    for program in ["flock", "script"] {
        assert_eq!(values(program, &["-cabc", "f"]), glued("abc"), "{program}");
    }
}

#[test]
fn flock_takes_c_only_where_flock_accepts_it() {
    for args in [
        &["/tmp/l", "grep", "-c", "x", "f"][..],
        &["-w", "5", "/tmp/l", "grep", "-c", "x", "f"],
        &["/tmp/l", "gcc", "-I/usr/include/foo", "x.c"],
    ] {
        assert!(values("flock", args).is_empty(), "{args:?}");
    }
}

#[test]
fn a_path_glued_to_a_short_flag_is_not_a_tar_bundle() {
    for token in ["-o/tmp/Ia/out.txt", "-o/tmp/aF/out.txt"] {
        assert!(
            option_executor_values("tar", &[token, "-cf", "a.tar", "d"]).is_empty(),
            "{token:?}"
        );
    }
}

#[test]
fn ac3_su_walk_follows_getopt_bundling() {
    for (command, expected) in [
        ("su -lc 'dropdb d' u", "dropdb d"),
        ("su u -cdropdb", "dropdb"),
        ("su --command='dropdb d' u", "dropdb d"),
        ("su --session-command 'dropdb d' u", "dropdb d"),
        ("runuser -uroot -c 'dropdb d'", "dropdb d"),
        ("runuser -s -c -c 'dropdb d' u", "dropdb d"),
    ] {
        assert_eq!(extract_nested_commands(command), [expected], "{command:?}");
    }
    assert!(extract_nested_commands("su -sc 'dropdb d' u").is_empty());
    assert!(extract_nested_commands("su -gc 'dropdb d' u").is_empty());
}

#[test]
fn ac3_su_walk_holds_for_generated_bundles() {
    for (program, value_letters) in [("su", "gGsw"), ("runuser", "gGswu")] {
        for flags in ["", "m", "lm"] {
            for letter in value_letters.chars() {
                for decoy in ["x", "c", "/bin/csh"] {
                    for other in [
                        format!("-{flags}{letter}{decoy}"),
                        format!("-{flags}{letter} {decoy}"),
                    ] {
                        for command in ["-c 'dropdb d'", "-c'dropdb d'", "-lc 'dropdb d'"] {
                            for line in [
                                format!("{program} {other} u -- {command}"),
                                format!("{program} {other} -- u {command}"),
                                format!("{program} u {other} -- -s {command}"),
                            ] {
                                let nested = extract_nested_commands(&line);
                                assert!(nested.contains(&"dropdb d".to_owned()), "{line:?}");
                            }
                            for line in [
                                format!("{program} {other} {command} u"),
                                format!("{program} {other} u {command}"),
                                format!("{program} u {other} {command}"),
                            ] {
                                assert_eq!(
                                    extract_nested_commands(&line),
                                    ["dropdb d"],
                                    "{line:?}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn ac4_watch_prefix_table_reads_unique_abbreviations() {
    for command in [
        "watch --i 1 dropdb d",
        "watch --inter 1 dropdb d",
        "watch --interval 1 dropdb d",
        "watch --eq 2 dropdb d",
        "watch --equexit 2 dropdb d",
    ] {
        assert_eq!(
            extract_nested_commands(command),
            ["dropdb d"],
            "{command:?}"
        );
    }
    for command in ["watch --ex echo 'a;b'", "watch --exec echo 'a;b'"] {
        assert_eq!(
            extract_nested_commands(command),
            ["echo a;b", r#"echo "a;b""#],
            "{command:?}"
        );
    }
    assert_eq!(
        extract_nested_commands("watch --e echo 'a;b'"),
        ["echo a", "b"]
    );
}

#[test]
fn ac2_nested_leaves_add_a_requoted_reading() {
    for (command, expected) in [
        (
            r#"bash -c "env 'A=1 2' dropdb d""#,
            ["env A=1 2 dropdb d", r#"env "A=1 2" dropdb d"#],
        ),
        (
            r#"bash -c "FOO='a b' dropdb d""#,
            ["FOO=a b dropdb d", r#""FOO=a b" dropdb d"#],
        ),
        (
            r#"bash -c 'echo "$(ls)"'"#,
            ["echo $(ls)", r#"echo "$(ls)""#],
        ),
    ] {
        assert_eq!(extract_nested_commands(command), expected, "{command:?}");
    }
    assert_eq!(
        extract_nested_commands(r#"bash -c "flock '/tmp/a b' -c ls""#),
        ["flock /tmp/a b -c ls", r#"flock "/tmp/a b" -c ls"#, "ls"]
    );
    assert_eq!(extract_nested_commands("bash -c 'ls -l'"), ["ls -l"]);
    assert!(
        extract_nested_commands(r#"parallel "echo 'a b'" ::: d"#)
            .contains(&r#"echo "a b""#.to_owned())
    );
}

#[test]
fn ac2_split_tokens_reads_an_escaped_quote_and_backslash_back() {
    assert_eq!(split_tokens(r#""a\"b\\c""#), [r#"a"b\c"#]);
}

#[test]
fn ac2_requoted_leaf_word_reads_back_as_the_same_token() {
    const ALPHABET: [char; 7] = ['a', ' ', '"', '\\', '\'', ';', '='];
    let mut words = vec![String::new()];
    let mut shorter = 0;
    for _ in 0..6 {
        let longer = words.len();
        for index in shorter..longer {
            for next in ALPHABET {
                let word = format!("{}{next}", words[index]);
                words.push(word);
            }
        }
        shorter = longer;
    }
    for word in &words[1..] {
        assert_eq!(
            split_tokens(&crate::nested_shells::quoted_leaf_word(word)),
            [word.as_str()],
            "{word:?}"
        );
    }
}

#[test]
fn su_walk_returns_every_command_value_in_order() {
    for (command, expected) in [
        ("su -c ls -c df u", &["ls", "df"][..]),
        ("su --command ls u --session-command=df", &["ls", "df"]),
        (
            "su -lcls -s /bin/csh --command=df -c id u",
            &["ls", "df", "id"],
        ),
        ("runuser -uroot -c ls -c df", &["ls", "df"]),
        ("su -c -c -sc u", &["-c"]),
    ] {
        assert_eq!(extract_nested_commands(command), expected, "{command:?}");
    }
}

#[test]
fn su_reads_only_the_tail_behind_the_first_terminator_as_shell_arguments() {
    for (command, expected) in [
        ("su -s -c ls u -- -c df", &["df"][..]),
        ("su -s -c ls u -- x", &[]),
        ("su -sc ls u -- x", &[]),
        ("runuser -g -c ls u -- -lc df", &["df"]),
        ("su u -- -c ls -- -c df", &["ls", "df"]),
    ] {
        assert_eq!(extract_nested_commands(command), expected, "{command:?}");
    }
}
