use super::*;

fn assert_db011(cmd: &str) {
    assert_assessment_matches_pattern(cmd, RiskLevel::Warn, "DB-011");
}

fn assert_db012(cmd: &str) {
    assert_assessment_matches_pattern(cmd, RiskLevel::Warn, "DB-012");
}

fn assert_safe(cmd: &str) {
    let assessment = scanner().assess(cmd);
    assert_eq!(assessment.risk, RiskLevel::Safe, "command {cmd:?}");
}

#[test]
fn ac1_dropuser_is_warn_via_db011() {
    assert_db011("dropuser u");
    assert_db011("dropuser --if-exists u");
}

#[test]
fn ac2_sql_role_deletion_is_warn_via_db012() {
    assert_db012("psql -c 'DROP ROLE u'");
    assert_db012("psql -c 'DROP USER u'");
    assert_db012("mysql -e \"DROP USER 'u'@'%'\"");
}

#[test]
fn ac2_sql_role_deletion_ignores_case_whitespace_and_if_exists() {
    assert_db012("psql -c 'drop role u'");
    assert_db012("psql -c 'Drop User u'");
    assert_db012("psql -c 'DROP   ROLE u'");
    assert_db012("psql -c 'DROP\nROLE u'");
    assert_db012("psql -c 'DROP ROLE IF EXISTS u'");
    assert_db012("psql -c 'DROP USER IF EXISTS u'");
}

#[test]
fn ac3_dropuser_help_version_and_createuser_stay_safe() {
    for cmd in [
        "dropuser --help",
        "dropuser --version",
        "dropuser -V",
        "dropuser -?",
        "createuser u",
    ] {
        assert_safe(cmd);
    }
}

#[test]
fn ac4_dropuser_behind_a_launcher_is_warn_via_db011() {
    assert_db011("docker exec pg dropuser u");
    assert_db011("su postgres -c 'dropuser u'");
}

#[test]
fn ac5_dropuser_help_flag_with_other_arguments_is_warn_via_db011() {
    assert_db011("dropuser --help prod");
    assert_db011("dropuser -- --help");
}

#[test]
fn ac6_lookalike_and_create_statements_stay_safe() {
    assert_safe("psql -c 'SELECT * FROM drop_user_log'");
    assert_safe("psql -c 'CREATE ROLE u'");
}
