use super::ghsa_6q7h::{assert_safe, assert_same_as_inner};
use super::*;

const INNERS: [&str; 2] = ["dropdb d", "git reset --hard"];

fn assert_forms(forms: &[&str]) {
    for inner in INNERS {
        for form in forms {
            assert_same_as_inner(&form.replace("INNER", inner), inner);
        }
    }
}

#[test]
fn ac2_every_later_token_of_a_launcher_is_a_candidate_program() {
    assert_forms(&[
        "setsid INNER",
        "stdbuf -oL INNER",
        "ionice -c3 INNER",
        "taskset 1 INNER",
        "unshare INNER",
        "chrt 1 INNER",
        "flock /tmp/l INNER",
        "parallel INNER ::: d",
        "find . -exec INNER \\;",
        "find . -execdir INNER \\;",
        "find . -ok INNER \\;",
        "find . -okdir INNER \\;",
        "git bisect run INNER",
        "git -C repo bisect run INNER",
    ]);
}

#[test]
fn ac4_benign_forms_stay_safe() {
    for cmd in [
        "watch -n1 df",
        "watch -n 1 -q 3 df -h",
        "tar -xf a.tar",
        "tar -I zstd -xf a.tar",
        "tar -xfI a.tar",
        "tar --checkpoint=10 --checkpoint-action=dot -xf a.tar",
        "flock /tmp/l true",
        "flock -c ls /tmp/l",
        "script -c ls /dev/null",
        "setsid sleep 1",
        "stdbuf -oL tail -f log",
        "find . -name x -print",
        "find . -exec ls {} \\;",
        "git bisect start",
        "git bisect run ls",
        "parallel echo ::: a",
        "man -P cat ls",
        "rsync -e ssh f host:",
        "git -c core.pager=cat log",
    ] {
        assert_safe(cmd);
    }
}

#[test]
fn ac1_executor_value_forms_carry_the_inner_command() {
    assert_forms(&[
        "flock /tmp/l -c 'INNER'",
        "flock -c 'INNER' /tmp/l",
        "flock /tmp/l --command 'INNER'",
        "flock /tmp/l --command='INNER'",
        "tar --to-command='INNER' -xf a.tar",
        "tar --to-command 'INNER' -xf a.tar",
        "tar -I 'INNER' -xf a.tar",
        "tar -I'INNER' -xf a.tar",
        "tar --use-compress-program='INNER' -xf a.tar",
        "tar --checkpoint-action=exec='INNER' -cf a.tar x",
        "tar --checkpoint-action exec='INNER' -cf a.tar x",
        "tar --info-script='INNER' -cf a.tar x",
        "tar --new-volume-script='INNER' -cf a.tar x",
        "tar -F 'INNER' -cf a.tar x",
        "tar --rsh-command='INNER' -cf host:a.tar x",
        "tar --rmt-command='INNER' -cf host:a.tar x",
        "tar -xvI 'INNER' -f a.tar",
        "script -qc 'INNER' /dev/null",
    ]);
}

#[test]
fn ac3_script_and_git_rebase_exec_reach_the_inner_risk() {
    assert_forms(&[
        "script -c 'INNER' /dev/null",
        "script --command 'INNER' /dev/null",
        "script --command='INNER' /dev/null",
        "script -c'INNER' /dev/null",
        "git rebase -x 'INNER' HEAD~1",
        "git rebase -x'INNER' HEAD~1",
        "git rebase --exec 'INNER' HEAD~1",
        "git rebase --exec='INNER' HEAD~1",
        "git -C repo rebase -x 'INNER' HEAD~1",
    ]);
}

#[test]
fn ac1_watch_and_parallel_operands_are_read_as_a_command_string() {
    assert_forms(&[
        "watch -n1 'INNER'",
        "watch 'INNER'",
        "watch INNER",
        "watch -x INNER",
        "watch -n 1 'INNER'",
        "watch --interval 1 'INNER'",
        "watch --interval=1 'INNER'",
        "watch -q 3 'INNER'",
        "watch -q3 'INNER'",
        "watch --equexit 3 'INNER'",
        "watch -tn 1 'INNER'",
        "watch -- 'INNER'",
        "bash -c \"watch 'INNER'\"",
    ]);
}

#[test]
fn ac1_parallel_advisory_row_carries_the_inner_command() {
    assert_same_as_inner("parallel dropdb ::: d", "dropdb d");
    assert_same_as_inner("parallel 'dropdb {}' ::: d", "dropdb d");
}

#[test]
fn ac2_parallel_reads_its_command_and_its_bare_inputs() {
    assert_forms(&[
        "parallel 'INNER {}' ::: d",
        "parallel -j 2 'INNER' ::: d",
        "parallel --jobs=2 'INNER' ::: d",
        "parallel -S host 'INNER' ::: d",
        "parallel -I ,, 'INNER ,,' ::: d",
        "parallel --colsep x 'INNER' :::: f",
        "parallel -a f 'INNER'",
        "parallel -d x 'INNER'",
        "parallel -- 'INNER'",
        "parallel ::: 'INNER'",
        "bash -c \"parallel ::: 'INNER'\"",
        "bash -c \"parallel '{}' ::: 'INNER'\"",
    ]);
}

#[test]
fn ac5_deep_chains_of_the_new_heads_are_assessed_in_polynomial_time() {
    let scanner = scanner();
    let assess_fast = |command: &str| {
        let (assessment, elapsed) = (0..3)
            .map(|_| {
                let started = std::time::Instant::now();
                let assessment = scanner.assess(command);
                (assessment, started.elapsed())
            })
            .min_by_key(|(_, elapsed)| *elapsed)
            .unwrap();
        assert!(
            elapsed < std::time::Duration::from_millis(200),
            "{command:?} took {elapsed:?}"
        );
        assessment
    };
    for unit in ["setsid ", "stdbuf -oL ", "ionice -c3 ", "flock /tmp/l "] {
        let benign = assess_fast(&format!("{}ls", unit.repeat(30)));
        assert_eq!(benign.risk, RiskLevel::Safe, "unit {unit:?}");
        assert_assessment_matches_pattern(
            &format!("{}dropdb d", unit.repeat(30)),
            RiskLevel::Danger,
            "DB-010",
        );
    }
    for unit in ["watch ", "parallel "] {
        let assessment = assess_fast(&format!("{}dropdb d", unit.repeat(30)));
        assert!(assessment.risk >= RiskLevel::Warn, "unit {unit:?}");
        assert!(
            assessment
                .matched
                .iter()
                .any(|m| m.pattern.id.as_ref() == "SCAN-003"),
            "unit {unit:?}"
        );
    }
}

#[test]
fn review_watch_exec_keeps_argv_boundaries() {
    assert_forms(&[
        "watch -x env 'A=1 2' INNER",
        "watch --exec env 'A=1 2' INNER",
        "watch -tx env 'A=1 2' INNER",
        "watch -x -n1 env 'A=1 2' INNER",
        "watch -x bash -c 'INNER'",
        "watch -xn 1 bash -c 'INNER'",
        "watch -x stdbuf -oL env 'A=1 2' INNER",
    ]);
}

#[test]
fn review_git_rebase_short_bundles_follow_getopt() {
    assert_forms(&[
        "git rebase -ix 'INNER' HEAD~1",
        "git rebase -ix'INNER' HEAD~1",
        "git rebase -fix 'INNER' HEAD~1",
    ]);
    for cmd in [
        "git rebase -rx 'git reset --hard' HEAD~1",
        "git rebase -Sx 'git reset --hard' HEAD~1",
    ] {
        assert_eq!(scanner().assess(cmd).risk, RiskLevel::Warn, "{cmd:?}");
    }
}

#[test]
fn review_flock_reads_its_command_only_where_flock_accepts_it() {
    assert_safe("flock /tmp/l gcc -I/usr/include/foo x.c");
    assert_forms(&[
        "flock -w 5 /tmp/l -c 'INNER'",
        "flock --timeout 5 /tmp/l -c 'INNER'",
        "flock --tim 5 /tmp/l -c 'INNER'",
        "flock -nE 3 /tmp/l -c 'INNER'",
        "flock --conflict-exit-code=3 /tmp/l -c 'INNER'",
        "flock -n -- /tmp/l -c 'INNER'",
    ]);
}

#[test]
fn review_tar_old_style_bundle_consumes_the_following_tokens() {
    assert_forms(&[
        "tar xIf 'INNER' a.tar",
        "tar cIf 'INNER' a.tar x",
        "tar xfI a.tar 'INNER'",
        "tar cF 'INNER' -f a.tar x",
        "tar I 'INNER' -xf a.tar",
    ]);
    for cmd in ["tar xf a.tar", "tar xfI a.tar x", "tar czf a.tgz x"] {
        assert_safe(cmd);
    }
}

#[test]
fn review_abbreviated_long_options_carry_the_inner_command() {
    assert_forms(&[
        "tar --to-c='INNER' -xf a.tar",
        "tar --to-com 'INNER' -xf a.tar",
        "tar --use='INNER' -xf a.tar",
        "tar --use-compress='INNER' -xf a.tar",
        "tar --checkpoint-=exec='INNER' -cf a.tar x",
        "tar --checkpoint-act=exec='INNER' -cf a.tar x",
        "tar --inf 'INNER' -cf a.tar x",
        "tar --info-scr 'INNER' -cf a.tar x",
        "tar --new-='INNER' -cf a.tar x",
        "tar --rs='INNER' -cf host:a.tar x",
        "tar --rm='INNER' -cf host:a.tar x",
        "flock /tmp/l --com 'INNER'",
        "flock /tmp/l --comm='INNER'",
        "script --c 'INNER' /dev/null",
        "script --com='INNER' /dev/null",
        "git rebase --ex 'INNER' HEAD~1",
        "git rebase --exe='INNER' HEAD~1",
    ]);
}

#[test]
fn review_su_reads_a_glued_command_value() {
    assert_forms(&[
        "su -c'INNER abc' postgres",
        "su -lc'INNER abc' postgres",
        "runuser -c'INNER abc' postgres",
    ]);
}

#[test]
fn ac3_su_reads_the_command_behind_a_value_taking_bundle() {
    assert_forms(&[
        "su -s/bin/csh -c 'INNER' u",
        "su -ms/bin/csh -c 'INNER' u",
        "su -s /bin/csh u -c 'INNER'",
        "runuser -s/bin/csh -c 'INNER' u",
        "su -s/bin/csh -c'INNER' u",
        "runuser -s/bin/csh -c'INNER' u",
    ]);
}

#[test]
fn ac4_watch_accepts_unique_long_option_abbreviations() {
    assert_forms(&[
        "watch --inter 1 INNER",
        "watch --i 1 INNER",
        "watch --eq 2 INNER",
        "watch --exe env 'A=1 2' INNER",
        "watch --ex env 'A=1 2' INNER",
    ]);
}

#[test]
fn ac5_follow_up_benign_forms_stay_safe() {
    for cmd in [
        "watch --inter 1 df",
        "watch --e df",
        "su -s/bin/csh -c ls u",
    ] {
        assert_safe(cmd);
    }
}

fn pattern_ids(cmd: &str) -> Vec<String> {
    scanner()
        .assess(cmd)
        .matched
        .iter()
        .map(|m| m.pattern.id.to_string())
        .collect()
}

#[test]
fn ac1_depth_limit_keeps_the_matches_of_sibling_segments() {
    let chain = format!("{}ls", "watch ".repeat(30));
    for (sibling, risk, id) in [
        ("mkfs.ext4 /dev/sda", RiskLevel::Block, "FS-006"),
        ("dropdb d", RiskLevel::Danger, "DB-010"),
    ] {
        let cmd = format!("{sibling} ; {chain}");
        assert_assessment_matches_pattern(&cmd, risk, id);
        assert_assessment_matches_pattern(&cmd, risk, "SCAN-003");
    }
    assert_safe(&chain);
    let chain = format!("{}git status", "watch ".repeat(30));
    assert_eq!(scanner().assess(&chain).risk, RiskLevel::Warn);
    assert_eq!(pattern_ids(&chain), ["SCAN-003"]);
}

#[test]
fn ac2_nested_leaves_keep_their_quoting() {
    assert_forms(&[
        r#"bash -c "env 'A=1 2' INNER""#,
        r#"bash -c "FOO='a b' INNER""#,
        r#"su -c "env 'A=1 2' INNER" u"#,
        r#"su -c "FOO='a b' INNER" u"#,
    ]);
    assert_same_as_inner(r#"bash -c 'echo "$(dropdb d)"'"#, "dropdb d");
}

#[test]
fn ac2_nested_leaves_are_still_read_unquoted() {
    for cmd in [
        r#"su -c "(dropdb d)" u"#,
        r#"watch "(dropdb d)""#,
        r#"bash -c "(dropdb d)""#,
        r#"bash -c "{ dropdb d; }""#,
        r#"bash -c "! dropdb d""#,
    ] {
        assert_assessment_matches_pattern(cmd, RiskLevel::Danger, "DB-010");
    }
}

#[test]
fn ac5_quoted_nested_words_keep_the_base_decision() {
    for cmd in [r#"su -c "echo 'a b'" u"#, r#"su -c "FOO='a b' ls" u"#] {
        assert_safe(cmd);
    }
    for cmd in [r#"bash -c "echo 'a b'""#, r#"bash -c "FOO='a b' ls""#] {
        assert_eq!(pattern_ids(cmd), ["EXEC-006"], "{cmd:?}");
    }
}

#[test]
fn review_su_reads_every_command_value() {
    assert_forms(&[
        "su -c ls -c 'INNER' u",
        "su -c 'INNER' -c ls u",
        "su -c ls u -c 'INNER'",
        "su --command=ls -c 'INNER' u",
        "su -c ls --session-command 'INNER' u",
        "su --command ls --command='INNER' u",
        "su -lc ls -s/bin/csh -c'INNER' u",
        "runuser -c ls -c 'INNER' u",
        "runuser -c 'INNER' --session-command=ls u",
        "su -c ls -c 'cd /tmp && INNER' u",
        "su -c 'cd /tmp && INNER' -c ls u",
        "runuser -c ls -c 'cd /tmp && INNER' u",
    ]);
    for cmd in [
        "su -c ls -c df u",
        "su -c ls -sc u",
        "runuser -c df --command ls u",
    ] {
        assert_safe(cmd);
    }
}

const QUOTED_LAUNCHER_VALUES: [&str; 3] = [
    "env -i 'A=1 2' INNER",
    "sudo -p 'pw please' INNER",
    "sudo FOO='a b' INNER",
];

#[test]
fn review_nested_leaves_keep_token_boundaries_at_the_scanner() {
    for value in QUOTED_LAUNCHER_VALUES {
        assert_forms(&[
            &format!(r#"watch "{value}""#),
            &format!(r#"bash -c "{value}""#),
        ]);
    }
}

#[test]
fn review_nested_leaves_keep_token_boundaries_on_the_recursive_path() {
    for value in QUOTED_LAUNCHER_VALUES {
        let value = value.replace("INNER", "dropdb d");
        for cmd in [
            format!(r#"watch "{value}" ; echo `date`"#),
            format!(r#"bash -c "{value}" ; eval true"#),
            format!(r#"eval true ; watch "{value}""#),
            format!(r#"eval "watch \"{value}\"""#),
            format!("bash <<'EOF'\nwatch \"{value}\"\nEOF"),
        ] {
            assert_assessment_matches_pattern(&cmd, RiskLevel::Danger, "DB-010");
        }
    }
}

#[test]
fn review_su_reads_the_shell_command_after_the_terminator() {
    assert_forms(&[
        "su u -- -c 'INNER'",
        "su u -- -s -c 'INNER'",
        "su u -- -es -c 'INNER'",
        "su u -- -sc 'INNER'",
        "su u -- -xsc 'INNER'",
        "su u -- -cx 'INNER'",
        "su - u -- -s -c 'INNER'",
        "su -- u -s -c 'INNER'",
        "runuser u -- -s -c 'INNER'",
        "su -sc 'INNER' u -- x",
        r#"su u -- -s -c 'bash -c "INNER"'"#,
        r#"su u -- -s -c 'watch "INNER"'"#,
    ]);
    for cmd in ["su u -- -s -c ls", "su -s -- u -c ls"] {
        assert_safe(cmd);
    }
}

fn recursive_path_forms(command: &str) -> [String; 4] {
    let chain = format!("{}{command}", "watch ".repeat(30));
    [
        format!("{chain} ; echo `date`"),
        format!("eval true ; {chain}"),
        format!("{chain} ; cat <<EOF\nx\nEOF"),
        format!("{chain} ; cat <(true)"),
    ]
}

#[test]
fn review_depth_limit_is_reported_on_the_recursive_path() {
    let deep = format!("{}dropdb d", "watch ".repeat(30));
    let mut cmds = recursive_path_forms("dropdb d").to_vec();
    let [backtick, eval, heredoc, substitution] = recursive_path_forms("ls");
    cmds.extend([backtick, eval]);
    cmds.extend([
        format!("eval \"{deep}\""),
        format!("bash <<'EOF'\n{deep}\nEOF"),
        format!("source <({deep})"),
        format!("echo `{deep}`"),
    ]);
    for cmd in cmds {
        let assessment = scanner().assess(&cmd);
        assert_eq!(assessment.risk, RiskLevel::Warn, "{cmd:?}");
        assert!(
            pattern_ids(&cmd).contains(&"SCAN-003".to_string()),
            "{cmd:?}"
        );
    }
    assert_safe(&heredoc);
    assert_safe(&substitution);
    for cmd in recursive_path_forms("ls") {
        let cmd = format!("dropdb d ; {cmd}");
        assert_assessment_matches_pattern(&cmd, RiskLevel::Danger, "DB-010");
        assert_assessment_matches_pattern(&cmd, RiskLevel::Danger, "SCAN-003");
    }
}
