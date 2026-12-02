use super::*;

fn test_plugin(temp_dir: &TempDir) -> SupabasePlugin {
    SupabasePlugin::new(
        configured_supabase_snapshot_config(
            "proj_123",
            "postgres",
            "db.supabase.co",
            5432,
            "postgres",
        ),
        temp_dir.path().join("snapshots"),
    )
}

#[test]
fn create_bundle_dir_at_retries_with_incrementing_suffix_on_collision() {
    let temp_dir = TempDir::new().unwrap();
    let plugin = test_plugin(&temp_dir);

    let first = plugin.create_bundle_dir_at(12345).unwrap();
    let second = plugin.create_bundle_dir_at(12345).unwrap();
    let third = plugin.create_bundle_dir_at(12345).unwrap();

    assert_eq!(first.file_name().unwrap(), "supabase-12345");
    assert_eq!(second.file_name().unwrap(), "supabase-12345-1");
    assert_eq!(third.file_name().unwrap(), "supabase-12345-2");
}

#[test]
fn cleanup_failed_bundle_ignores_not_found_and_reports_other_errors() {
    let temp_dir = TempDir::new().unwrap();
    let plugin = test_plugin(&temp_dir);

    let missing_dir = temp_dir.path().join("missing-bundle");
    let missing_dump = temp_dir.path().join("missing.dump");
    assert!(
        plugin
            .cleanup_failed_bundle(&missing_dir, Some(&missing_dump))
            .is_ok()
    );

    let dir_where_file_expected = temp_dir.path().join("dump-is-dir");
    let file_where_dir_expected = temp_dir.path().join("bundle-is-file");
    std::fs::create_dir(&dir_where_file_expected).unwrap();
    std::fs::write(&file_where_dir_expected, b"x").unwrap();

    let err = plugin
        .cleanup_failed_bundle(&file_where_dir_expected, Some(&dir_where_file_expected))
        .unwrap_err();
    assert!(
        matches!(err, SnapshotError::CleanupIncomplete { ref failures } if failures.len() == 2),
        "{err:?}"
    );
}
