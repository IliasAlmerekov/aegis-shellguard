#![expect(clippy::panic_in_result_fn, reason = "test helpers fail loudly")]
use aegis_audit::{
    AuditEntry, AuditError, AuditLogger, AuditQuery, AuditTimestamp, MatchedPattern,
};
use aegis_config::AegisConfig;
use aegis_types::{Decision, RiskLevel};

#[test]
fn test_audit_error_io_variant_is_public() {
    let io_err = std::io::Error::new(std::io::ErrorKind::NotFound, "missing");
    let err: AuditError = AuditError::Io(io_err);
    let msg = err.to_string();
    assert!(
        !msg.is_empty(),
        "AuditError::Io must produce a non-empty Display message"
    );
}

#[test]
fn test_audit_error_parse_variant_is_public() {
    let source = serde_json::from_str::<AuditEntry>("not json").unwrap_err();
    let err: AuditError = AuditError::Parse {
        path: "/home/user/.aegis/audit.jsonl".to_string(),
        line: Some(42),
        source,
    };
    let msg = err.to_string();
    assert!(
        msg.contains("/home/user/.aegis/audit.jsonl"),
        "AuditError::Parse message should name the audit log path; got: {msg}"
    );
    assert!(
        msg.contains("line 42"),
        "AuditError::Parse message should name the line number; got: {msg}"
    );
}

#[test]
fn test_audit_error_parse_variant_source_is_the_json_error() {
    let source = serde_json::from_str::<AuditEntry>("not json").unwrap_err();
    let err: AuditError = AuditError::Parse {
        path: "/home/user/.aegis/audit.jsonl".to_string(),
        line: None,
        source,
    };
    assert!(
        std::error::Error::source(&err).is_some(),
        "AuditError::Parse must expose the underlying serde_json::Error as source()"
    );
}

#[test]
fn test_audit_error_serialize_variant_is_public() {
    let source = serde_json::from_str::<AuditEntry>("not json").unwrap_err();
    let err: AuditError = AuditError::Serialize { source };
    assert!(
        std::error::Error::source(&err).is_some(),
        "AuditError::Serialize must expose the underlying serde_json::Error as source()"
    );
}

#[test]
fn test_audit_error_implements_std_error() {
    fn assert_std_error<E: std::error::Error>() {}
    assert_std_error::<AuditError>();
}

#[test]
fn test_audit_logger_new_does_not_panic() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let path = tmp.path().join("audit.jsonl");
    let logger = AuditLogger::new(&path);
    assert_eq!(logger.path(), path.as_path());
}

#[test]
fn test_audit_logger_from_config_default() {
    let logger = AuditLogger::from_config(&AegisConfig::defaults());
    assert!(
        !logger.path().as_os_str().is_empty(),
        "AuditLogger::from_config must set a non-empty default path"
    );
}

#[test]
fn test_audit_logger_from_config_rotation_disabled_has_no_rotation() {
    let config: AegisConfig =
        toml::from_str("[audit]\nrotation_enabled = false\n").expect("config");
    let logger = AuditLogger::from_config(&config);
    let tmp = tempfile::tempdir().expect("tempdir");
    let path = tmp.path().join("audit.jsonl");
    let logger = logger.with_path(path);
    let _ = logger;
}

#[test]
fn test_audit_entry_new_returns_decision_variant() {
    let entry = AuditEntry::new(
        "rm -rf /tmp/test",
        RiskLevel::Danger,
        vec![],
        Decision::Approved,
        vec![],
        None,
        None,
    );
    assert!(
        matches!(entry, AuditEntry::Decision(_)),
        "AuditEntry::new must return AuditEntry::Decision, got a different variant"
    );
}

#[test]
fn test_audit_entry_new_stores_command() {
    let cmd = "git push --force origin main";
    let entry = AuditEntry::new(
        cmd,
        RiskLevel::Warn,
        vec![],
        Decision::Denied,
        vec![],
        None,
        None,
    );
    assert_eq!(
        entry.as_base().command,
        cmd,
        "AuditEntry::new must preserve the command string"
    );
}

#[test]
fn test_audit_entry_json_round_trip() -> Result<(), Box<dyn std::error::Error>> {
    let pattern = MatchedPattern {
        id: "FS-001".to_string(),
        risk: RiskLevel::Danger,
        description: "Recursive delete".to_string(),
        safe_alt: None,
        category: None,
        matched_text: None,
        source: None,
        evidence: None,
        detection_id: None,
    };
    let entry = AuditEntry::new(
        "rm -rf /",
        RiskLevel::Danger,
        vec![pattern],
        Decision::Blocked,
        vec![],
        None,
        None,
    );

    let json = serde_json::to_string(&entry)?;
    assert!(
        json.contains("FS-001"),
        "serialized JSON must contain the pattern id"
    );

    let recovered: AuditEntry = serde_json::from_str(&json)?;
    assert_eq!(
        recovered.as_base().command,
        "rm -rf /",
        "deserialized entry must preserve the command"
    );
    assert_eq!(
        recovered.as_base().matched_patterns.len(),
        1,
        "deserialized entry must preserve matched_patterns"
    );
    Ok(())
}

#[test]
fn test_audit_timestamp_displays_as_rfc3339() {
    let ts = AuditTimestamp::from_unix_seconds(0).expect("epoch must be a valid timestamp");
    let display = ts.to_string();
    assert!(
        display.starts_with("1970"),
        "timestamp display should start with the year; got: {display}"
    );
    assert!(
        display.contains('T'),
        "RFC 3339 timestamps must contain 'T'; got: {display}"
    );
}

#[test]
fn test_audit_timestamp_parse_rfc3339_round_trip() {
    let original = "2024-01-15T12:34:56Z";
    let ts = AuditTimestamp::parse_rfc3339(original).expect("valid RFC 3339 string must parse");
    let formatted = ts.to_string();
    let reparsed =
        AuditTimestamp::parse_rfc3339(&formatted).expect("formatted timestamp must re-parse");
    assert_eq!(
        ts, reparsed,
        "round-tripped timestamp must equal the original"
    );
}

#[test]
fn test_audit_query_default_all_none() {
    let q = AuditQuery::default();
    assert!(q.last.is_none(), "default AuditQuery.last must be None");
    assert!(q.risk.is_none(), "default AuditQuery.risk must be None");
    assert!(
        q.decision.is_none(),
        "default AuditQuery.decision must be None"
    );
    assert!(q.since.is_none(), "default AuditQuery.since must be None");
    assert!(q.until.is_none(), "default AuditQuery.until must be None");
    assert!(
        q.command_contains.is_none(),
        "default AuditQuery.command_contains must be None"
    );
}

fn rotated_file_count(toml_text: &str) -> Result<usize, Box<dyn std::error::Error>> {
    let config: AegisConfig = toml::from_str(toml_text)?;
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("audit.jsonl");
    let logger = AuditLogger::from_config(&config).with_path(&path);
    for _ in 0..3 {
        let entry = AuditEntry::new(
            "echo rotate",
            RiskLevel::Safe,
            Vec::<MatchedPattern>::new(),
            Decision::AutoApproved,
            Vec::new(),
            None,
            None,
        );
        logger.append(entry)?;
    }
    let archives = std::fs::read_dir(tmp.path())?
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .strip_prefix("audit.jsonl.")
                .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
        })
        .count();
    Ok(archives)
}

#[test]
fn test_audit_logger_from_config_rotation_disabled_does_not_rotate()
-> Result<(), Box<dyn std::error::Error>> {
    assert_eq!(
        rotated_file_count("[audit]\nrotation_enabled = false\nmax_file_size_bytes = 1\n")?,
        0,
        "AuditLogger::from_config must not rotate when rotation is disabled"
    );
    Ok(())
}

#[test]
fn test_audit_logger_from_config_rotation_enabled_rotates() -> Result<(), Box<dyn std::error::Error>>
{
    assert!(
        rotated_file_count(
            "[audit]\nrotation_enabled = true\nmax_file_size_bytes = 1\nretention_files = 3\n"
        )? > 0,
        "AuditLogger::from_config must rotate when rotation is enabled"
    );
    Ok(())
}
