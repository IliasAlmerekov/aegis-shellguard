use std::mem::take;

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
        mut overlay: PartialConfig,
        layer: ConfigSourceLayer,
        location: &str,
    ) -> (Self, RatchetSink) {
        let PartialConfig {
            config_version: _,
            mode: _,
            custom_patterns: _,
            allowlist: _,
            blocklist: _,
            allowlist_override_level: _,
            snapshot_policy: _,
            auto_snapshot_git: _,
            auto_snapshot_docker: _,
            auto_snapshot_postgres: _,
            postgres_snapshot: _,
            auto_snapshot_mysql: _,
            mysql_snapshot: _,
            auto_snapshot_supabase: _,
            supabase_snapshot: _,
            auto_snapshot_sqlite: _,
            sqlite_snapshot_path: _,
            docker_scope: _,
            ci_policy: _,
            restore_first_approval: _,
            audit: _,
            rules: _,
            sandbox: _,
            prune: _,
            language_analysis: _,
        } = &overlay;
        let Self {
            config_version: _,
            mode: _,
            custom_patterns: _,
            custom_pattern_layers: _,
            source_current_dir: _,
            source_home_dir: _,
            allowlist: _,
            allowlist_layers: _,
            blocklist: _,
            blocklist_layers: _,
            audit_max_file_size_bytes_source: _,
            audit_retention_files_source: _,
            allowlist_override_level: _,
            snapshot_policy: _,
            auto_snapshot_git: _,
            auto_snapshot_docker: _,
            auto_snapshot_postgres: _,
            postgres_snapshot: _,
            auto_snapshot_mysql: _,
            mysql_snapshot: _,
            auto_snapshot_supabase: _,
            supabase_snapshot: _,
            auto_snapshot_sqlite: _,
            sqlite_snapshot_path: _,
            docker_scope: _,
            ci_policy: _,
            restore_first_approval: _,
            audit: _,
            rules: _,
            sandbox: _,
            prune: _,
            language_analysis: _,
        } = &base;
        let mut sink = RatchetSink::new(layer, location);
        let original = base.clone();
        let mut config = base;

        config.merge_lists_and_policies(&mut sink, &mut overlay);
        config.merge_snapshot_flags(&mut sink, &mut overlay);
        config.merge_snapshot_targets(&mut sink, &original, &mut overlay);
        config.merge_settings(&mut sink, &mut overlay);
        config.source_current_dir = None;
        config.source_home_dir = None;

        (config, sink)
    }

    fn merge_lists_and_policies(&mut self, sink: &mut RatchetSink, overlay: &mut PartialConfig) {
        (self.custom_patterns, self.custom_pattern_layers) = sink.append(
            "custom_patterns",
            take(&mut self.custom_patterns),
            take(&mut self.custom_pattern_layers),
            take(&mut overlay.custom_patterns),
        );
        (self.allowlist, self.allowlist_layers) = sink.append(
            "allow",
            take(&mut self.allowlist),
            take(&mut self.allowlist_layers),
            take(&mut overlay.allowlist),
        );
        (self.blocklist, self.blocklist_layers) = sink.append(
            "block",
            take(&mut self.blocklist),
            take(&mut self.blocklist_layers),
            take(&mut overlay.blocklist),
        );

        self.mode = sink.tighten(
            "mode",
            self.mode,
            overlay.mode.take(),
            most_restrictive_mode,
        );
        self.allowlist_override_level = sink.tighten(
            "allowlist_override_level",
            self.allowlist_override_level,
            overlay.allowlist_override_level.take(),
            most_restrictive_allowlist_override_level,
        );
        self.snapshot_policy = sink.tighten(
            "snapshot_policy",
            self.snapshot_policy,
            overlay.snapshot_policy.take(),
            most_restrictive_snapshot_policy,
        );
        self.restore_first_approval = sink.global_only(
            "restore_first_approval",
            self.restore_first_approval,
            overlay.restore_first_approval.take(),
        );
        self.ci_policy = sink.tighten(
            "ci_policy",
            self.ci_policy,
            overlay.ci_policy.take(),
            most_restrictive_ci_policy,
        );
    }

    fn merge_snapshot_flags(&mut self, sink: &mut RatchetSink, overlay: &mut PartialConfig) {
        self.auto_snapshot_git = sink.tighten(
            "auto_snapshot_git",
            self.auto_snapshot_git,
            overlay.auto_snapshot_git.take(),
            bool_true_is_stricter,
        );
        self.auto_snapshot_docker = sink.tighten(
            "auto_snapshot_docker",
            self.auto_snapshot_docker,
            overlay.auto_snapshot_docker.take(),
            bool_true_is_stricter,
        );
        self.auto_snapshot_postgres = sink.tighten(
            "auto_snapshot_postgres",
            self.auto_snapshot_postgres,
            overlay.auto_snapshot_postgres.take(),
            bool_true_is_stricter,
        );
        self.auto_snapshot_mysql = sink.tighten(
            "auto_snapshot_mysql",
            self.auto_snapshot_mysql,
            overlay.auto_snapshot_mysql.take(),
            bool_true_is_stricter,
        );
        self.auto_snapshot_supabase = sink.tighten(
            "auto_snapshot_supabase",
            self.auto_snapshot_supabase,
            overlay.auto_snapshot_supabase.take(),
            bool_true_is_stricter,
        );
        self.auto_snapshot_sqlite = sink.tighten(
            "auto_snapshot_sqlite",
            self.auto_snapshot_sqlite,
            overlay.auto_snapshot_sqlite.take(),
            bool_true_is_stricter,
        );
    }

    fn merge_snapshot_targets(
        &mut self,
        sink: &mut RatchetSink,
        original: &Self,
        overlay: &mut PartialConfig,
    ) {
        self.postgres_snapshot = sink.custom_postgres_snapshot(
            &self.postgres_snapshot,
            overlay.postgres_snapshot.take(),
            original.snapshot_policy,
            original.auto_snapshot_postgres,
        );
        self.mysql_snapshot = sink.custom_mysql_snapshot(
            &self.mysql_snapshot,
            overlay.mysql_snapshot.take(),
            original.snapshot_policy,
            original.auto_snapshot_mysql,
        );
        self.supabase_snapshot = sink.custom_supabase_snapshot(
            &self.supabase_snapshot,
            take(&mut overlay.supabase_snapshot),
            original.snapshot_policy,
            original.auto_snapshot_supabase,
        );
        self.sqlite_snapshot_path = sink.custom_sqlite_snapshot(
            &self.sqlite_snapshot_path,
            overlay.sqlite_snapshot_path.take(),
            original.snapshot_policy,
            original.auto_snapshot_sqlite,
        );
        self.docker_scope = sink.custom_docker_scope(
            take(&mut self.docker_scope),
            overlay.docker_scope.take(),
            original.snapshot_policy,
            original.auto_snapshot_docker,
        );
    }

    fn merge_settings(&mut self, sink: &mut RatchetSink, overlay: &mut PartialConfig) {
        self.rules = sink.custom_rules(take(&mut self.rules), take(&mut overlay.rules));

        let req_max_file_size_bytes = overlay.audit.max_file_size_bytes;
        let req_retention_files = overlay.audit.retention_files;
        self.audit = sink.merge_audit(&self.audit, &overlay.audit);
        self.audit_max_file_size_bytes_source = sink.scalar_source(
            self.audit_max_file_size_bytes_source,
            req_max_file_size_bytes,
            self.audit.max_file_size_bytes,
        );
        self.audit_retention_files_source = sink.scalar_source(
            self.audit_retention_files_source,
            req_retention_files,
            self.audit.retention_files,
        );

        self.sandbox = sink.merge_sandbox(take(&mut self.sandbox), take(&mut overlay.sandbox));
        self.prune = sink.merge_prune(&self.prune, &overlay.prune);
        self.language_analysis = sink.merge_language_analysis(
            take(&mut self.language_analysis),
            take(&mut overlay.language_analysis),
        );

        self.config_version = sink.take(
            "config_version",
            self.config_version,
            overlay.config_version.take(),
        );
    }
}
