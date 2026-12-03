use super::*;

#[test]
fn git_commands_that_discard_uncommitted_work_are_danger() {
    for (cmd, id) in [
        ("git reset --hard", "GIT-001"),
        ("git reset --hard HEAD", "GIT-001"),
        ("git clean -fd", "GIT-002"),
        ("git checkout -- .", "GIT-007"),
    ] {
        assert_assessment_matches_pattern(cmd, RiskLevel::Danger, id);
    }
}

#[test]
fn git_non_discard_and_out_of_scope_commands_keep_lower_risk() {
    let s = scanner();
    for cmd in [
        "git reset --soft HEAD~1",
        "git clean -n",
        "git checkout -- file.rs",
    ] {
        let assessment = s.assess(cmd);
        assert_eq!(
            assessment.risk,
            RiskLevel::Safe,
            "command {cmd:?}: got {:?}, expected Safe",
            assessment.risk
        );
    }
    assert_assessment_matches_pattern("git push --force", RiskLevel::Warn, "GIT-003");
}
