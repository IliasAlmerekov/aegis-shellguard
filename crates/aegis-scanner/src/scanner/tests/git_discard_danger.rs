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
