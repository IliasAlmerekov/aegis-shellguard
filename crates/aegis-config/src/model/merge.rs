use super::partial::PartialConfig;
use super::ratchet::{RatchetSink, SecurityRatchetWarning, bool_true_is_stricter};
use super::{
    AegisConfig, ConfigSourceLayer, most_restrictive_allowlist_override_level,
    most_restrictive_ci_policy, most_restrictive_mode, most_restrictive_snapshot_policy,
};

impl AegisConfig {
    pub(crate) fn merge_layer(
        base: Self,
        overlay: PartialConfig,
        layer: ConfigSourceLayer,
        location: &str,
    ) -> (Self, Vec<SecurityRatchetWarning>) {
        let (config, sink) = Self::merge_layer_with_sink(base, overlay, layer, location);
        (config, sink.into_warnings())
    }

    #[cfg(test)]
    pub(super) fn merge_layer_for_coverage_test(
        base: Self,
        overlay: PartialConfig,
        layer: ConfigSourceLayer,
        location: &str,
    ) -> (Self, RatchetSink) {
        Self::merge_layer_with_sink(base, overlay, layer, location)
    }

    fn merge_layer_with_sink(
        base: Self,
        overlay: PartialConfig,
        layer: ConfigSourceLayer,
        location: &str,
    ) -> (Self, RatchetSink) {
        let mut sink = RatchetSink::new(layer, location);

        let Self {
            config_version: base_config_version,
            mode: base_mode,
            custom_patterns: base_custom_patterns,
            custom_pattern_layers: base_custom_pattern_layers,
            source_current_dir: _base_source_current_dir,
            source_home_dir: _base_source_home_dir,
            allowlist: base_allowlist,
            allowlist_layers: base_allowlist_layers,
            blocklist: base_blocklist,
            blocklist_layers: base_blocklist_layers,
            audit_max_file_size_bytes_source: base_audit_max_file_size_bytes_source,
            audit_retention_files_source: base_audit_retention_files_source,
            allowlist_override_level: base_allowlist_override_level,
            snapshot_policy: base_snapshot_policy,
            auto_snapshot_git: base_auto_snapshot_git,
            auto_snapshot_docker: base_auto_snapshot_docker,
            auto_snapshot_postgres: base_auto_snapshot_postgres,
            postgres_snapshot: base_postgres_snapshot,
            auto_snapshot_mysql: base_auto_snapshot_mysql,
            mysql_snapshot: base_mysql_snapshot,
            auto_snapshot_supabase: base_auto_snapshot_supabase,
            supabase_snapshot: base_supabase_snapshot,
            auto_snapshot_sqlite: base_auto_snapshot_sqlite,
            sqlite_snapshot_path: base_sqlite_snapshot_path,
            docker_scope: base_docker_scope,
            ci_policy: base_ci_policy,
            audit: base_audit,
            rules: base_rules,
            sandbox: base_sandbox,
            prune: base_prune,
            language_analysis: base_language_analysis,
        } = base;

        let PartialConfig {
            config_version: req_config_version,
            mode: req_mode,
            custom_patterns: req_custom_patterns,
            allowlist: req_allowlist,
            blocklist: req_blocklist,
            allowlist_override_level: req_allowlist_override_level,
            snapshot_policy: req_snapshot_policy,
            auto_snapshot_git: req_auto_snapshot_git,
            auto_snapshot_docker: req_auto_snapshot_docker,
            auto_snapshot_postgres: req_auto_snapshot_postgres,
            postgres_snapshot: req_postgres_snapshot,
            auto_snapshot_mysql: req_auto_snapshot_mysql,
            mysql_snapshot: req_mysql_snapshot,
            auto_snapshot_supabase: req_auto_snapshot_supabase,
            supabase_snapshot: req_supabase_snapshot,
            auto_snapshot_sqlite: req_auto_snapshot_sqlite,
            sqlite_snapshot_path: req_sqlite_snapshot_path,
            docker_scope: req_docker_scope,
            ci_policy: req_ci_policy,
            audit: req_audit,
            rules: req_rules,
            sandbox: req_sandbox,
            prune: req_prune,
            language_analysis: req_language_analysis,
        } = overlay;

        let req_max_file_size_bytes = req_audit.max_file_size_bytes;
        let req_retention_files = req_audit.retention_files;

        let (custom_patterns, custom_pattern_layers) = sink.append(
            "custom_patterns",
            base_custom_patterns,
            base_custom_pattern_layers,
            req_custom_patterns,
        );
        let (allowlist, allowlist_layers) = sink.append(
            "allow",
            base_allowlist,
            base_allowlist_layers,
            req_allowlist,
        );
        let (blocklist, blocklist_layers) = sink.append(
            "block",
            base_blocklist,
            base_blocklist_layers,
            req_blocklist,
        );

        let mode = sink.tighten("mode", base_mode, req_mode, most_restrictive_mode);
        let allowlist_override_level = sink.tighten(
            "allowlist_override_level",
            base_allowlist_override_level,
            req_allowlist_override_level,
            most_restrictive_allowlist_override_level,
        );
        let snapshot_policy = sink.tighten(
            "snapshot_policy",
            base_snapshot_policy,
            req_snapshot_policy,
            most_restrictive_snapshot_policy,
        );
        let ci_policy = sink.tighten(
            "ci_policy",
            base_ci_policy,
            req_ci_policy,
            most_restrictive_ci_policy,
        );

        let auto_snapshot_git = sink.tighten(
            "auto_snapshot_git",
            base_auto_snapshot_git,
            req_auto_snapshot_git,
            bool_true_is_stricter,
        );
        let auto_snapshot_docker = sink.tighten(
            "auto_snapshot_docker",
            base_auto_snapshot_docker,
            req_auto_snapshot_docker,
            bool_true_is_stricter,
        );
        let auto_snapshot_postgres = sink.tighten(
            "auto_snapshot_postgres",
            base_auto_snapshot_postgres,
            req_auto_snapshot_postgres,
            bool_true_is_stricter,
        );
        let auto_snapshot_mysql = sink.tighten(
            "auto_snapshot_mysql",
            base_auto_snapshot_mysql,
            req_auto_snapshot_mysql,
            bool_true_is_stricter,
        );
        let auto_snapshot_supabase = sink.tighten(
            "auto_snapshot_supabase",
            base_auto_snapshot_supabase,
            req_auto_snapshot_supabase,
            bool_true_is_stricter,
        );
        let auto_snapshot_sqlite = sink.tighten(
            "auto_snapshot_sqlite",
            base_auto_snapshot_sqlite,
            req_auto_snapshot_sqlite,
            bool_true_is_stricter,
        );

        let postgres_snapshot = sink.custom_postgres_snapshot(
            base_postgres_snapshot,
            req_postgres_snapshot,
            base_snapshot_policy,
            base_auto_snapshot_postgres,
        );
        let mysql_snapshot = sink.custom_mysql_snapshot(
            base_mysql_snapshot,
            req_mysql_snapshot,
            base_snapshot_policy,
            base_auto_snapshot_mysql,
        );
        let supabase_snapshot = sink.custom_supabase_snapshot(
            base_supabase_snapshot,
            req_supabase_snapshot,
            base_snapshot_policy,
            base_auto_snapshot_supabase,
        );
        let sqlite_snapshot_path = sink.custom_sqlite_snapshot(
            base_sqlite_snapshot_path,
            req_sqlite_snapshot_path,
            base_snapshot_policy,
            base_auto_snapshot_sqlite,
        );
        let docker_scope = sink.custom_docker_scope(
            base_docker_scope,
            req_docker_scope,
            base_snapshot_policy,
            base_auto_snapshot_docker,
        );

        let rules = sink.custom_rules(base_rules, req_rules);

        let audit = sink.merge_audit(base_audit, req_audit);
        let audit_max_file_size_bytes_source = sink.scalar_source(
            base_audit_max_file_size_bytes_source,
            req_max_file_size_bytes,
            audit.max_file_size_bytes,
        );
        let audit_retention_files_source = sink.scalar_source(
            base_audit_retention_files_source,
            req_retention_files,
            audit.retention_files,
        );

        let sandbox = sink.merge_sandbox(base_sandbox, req_sandbox);
        let prune = sink.merge_prune(base_prune, req_prune);
        let language_analysis =
            sink.merge_language_analysis(base_language_analysis, req_language_analysis);

        let config_version = sink.take("config_version", base_config_version, req_config_version);

        let config = Self {
            config_version,
            mode,
            custom_patterns,
            custom_pattern_layers,
            source_current_dir: None,
            source_home_dir: None,
            allowlist,
            allowlist_layers,
            blocklist,
            blocklist_layers,
            audit_max_file_size_bytes_source,
            audit_retention_files_source,
            allowlist_override_level,
            snapshot_policy,
            auto_snapshot_git,
            auto_snapshot_docker,
            auto_snapshot_postgres,
            postgres_snapshot,
            auto_snapshot_mysql,
            mysql_snapshot,
            auto_snapshot_supabase,
            supabase_snapshot,
            auto_snapshot_sqlite,
            sqlite_snapshot_path,
            docker_scope,
            ci_policy,
            audit,
            rules,
            sandbox,
            prune,
            language_analysis,
        };

        (config, sink)
    }
}
