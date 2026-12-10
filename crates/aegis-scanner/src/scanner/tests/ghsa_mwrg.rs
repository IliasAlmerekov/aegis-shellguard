use super::*;

fn assert_db002(cmd: &str) {
    assert_assessment_matches_pattern(cmd, RiskLevel::Danger, "DB-002");
}

fn assert_db010(cmd: &str) {
    assert_assessment_matches_pattern(cmd, RiskLevel::Danger, "DB-010");
}

fn assert_safe(cmd: &str) {
    let assessment = scanner().assess(cmd);
    assert_eq!(assessment.risk, RiskLevel::Safe, "command {cmd:?}");
}

#[test]
fn ac1_dropdb_is_danger_via_db010() {
    assert_db010("dropdb d");
    assert_db010("dropdb --if-exists d");
}

#[test]
fn ac2_mysqladmin_drop_is_danger_via_db010() {
    assert_db010("mysqladmin drop d");
    assert_db010("mysqladmin -f drop d");
    assert_db010("mysqladmin DROP d");
    assert_db010("mariadb-admin drop d");
    assert_db010("mysqladmin dr d");
}

#[test]
fn ac3_mongo_drop_database_is_danger_via_db002() {
    assert_db002("mongosh --eval 'db.dropDatabase()'");
    assert_db002("mongo d --eval 'db.dropDatabase()'");
    assert_db002("echo 'db.dropDatabase()' | mongosh");
    assert_db002("mongosh --eval 'db.dropDatabase ()'");
    assert_db002("mongosh --eval 'db[\"dropDatabase\"]()'");
    assert_db002("mongosh --eval 'db.runCommand({dropDatabase: 1})'");
}

#[test]
fn ac4_prefixed_dropdb_is_danger_via_db010() {
    assert_db010("sudo dropdb d");
    assert_db010("/usr/bin/dropdb d");
}

#[test]
fn ac5_read_only_db_client_commands_stay_safe() {
    for cmd in [
        "dropdb --help",
        "dropdb --version",
        "dropdb -V",
        "dropdb -?",
        "mysqladmin status",
        "mongosh --eval 'db.stats()'",
        "createdb d",
    ] {
        assert_safe(cmd);
    }
}

#[test]
fn ac9_dropdb_help_flag_with_other_arguments_is_danger_via_db010() {
    assert_db010("dropdb d -U --version");
    assert_db010("dropdb -h --help d");
    assert_db010("dropdb -- --help");
    assert_db010("dropdb -? prod");
    assert_db010("dropdb --help prod");
}
