use super::super::SnapshotPolicy;
use crate::model::ConfigSourceLayer;

use super::super::{MysqlSnapshotConfig, PostgresSnapshotConfig};
use super::warning::RatchetSink;

pub(super) fn provider_enabled(policy: SnapshotPolicy, auto_snapshot_flag: bool) -> bool {
    policy != SnapshotPolicy::None && (policy == SnapshotPolicy::Full || auto_snapshot_flag)
}

fn ratchet_provider_target<T: ToOwned + ?Sized>(
    base: &T,
    overlay: Option<&T>,
    layer: ConfigSourceLayer,
    provider_enabled_in_base: bool,
    base_target_enabled: bool,
) -> T::Owned {
    match layer {
        ConfigSourceLayer::Global => overlay.map_or_else(|| base.to_owned(), T::to_owned),
        ConfigSourceLayer::Project => {
            if !provider_enabled_in_base || !base_target_enabled {
                overlay.map_or_else(|| base.to_owned(), T::to_owned)
            } else {
                base.to_owned()
            }
        }
    }
}

impl RatchetSink {
    pub(crate) fn custom_sqlite_snapshot(
        &mut self,
        base: &str,
        overlay: Option<String>,
        base_snapshot_policy: SnapshotPolicy,
        base_auto_snapshot: bool,
    ) -> String {
        let provider_enabled_in_base = provider_enabled(base_snapshot_policy, base_auto_snapshot);
        self.touch("sqlite_snapshot_path");
        let base_target_enabled = !base.is_empty();
        let kept = ratchet_provider_target(
            base,
            overlay.as_deref(),
            self.layer(),
            provider_enabled_in_base,
            base_target_enabled,
        );
        if let Some(requested) = overlay {
            self.warn_debug("sqlite_snapshot_path", &requested, &kept);
        }
        kept
    }

    pub(crate) fn custom_postgres_snapshot(
        &mut self,
        base: &PostgresSnapshotConfig,
        overlay: Option<PostgresSnapshotConfig>,
        base_snapshot_policy: SnapshotPolicy,
        base_auto_snapshot: bool,
    ) -> PostgresSnapshotConfig {
        let provider_enabled_in_base = provider_enabled(base_snapshot_policy, base_auto_snapshot);
        self.touch("postgres_snapshot");
        let base_target_enabled = !base.database.is_empty();
        let kept = ratchet_provider_target(
            base,
            overlay.as_ref(),
            self.layer(),
            provider_enabled_in_base,
            base_target_enabled,
        );
        if self.is_project()
            && let Some(PostgresSnapshotConfig {
                database,
                host,
                port,
                user,
            }) = overlay
        {
            self.warn(
                "postgres_snapshot.database",
                database,
                kept.database.clone(),
            );
            self.warn("postgres_snapshot.host", host, kept.host.clone());
            self.warn(
                "postgres_snapshot.port",
                port.to_string(),
                kept.port.to_string(),
            );
            self.warn("postgres_snapshot.user", user, kept.user.clone());
        }
        kept
    }

    pub(crate) fn custom_mysql_snapshot(
        &mut self,
        base: &MysqlSnapshotConfig,
        overlay: Option<MysqlSnapshotConfig>,
        base_snapshot_policy: SnapshotPolicy,
        base_auto_snapshot: bool,
    ) -> MysqlSnapshotConfig {
        let provider_enabled_in_base = provider_enabled(base_snapshot_policy, base_auto_snapshot);
        self.touch("mysql_snapshot");
        let base_target_enabled = !base.database.is_empty();
        let kept = ratchet_provider_target(
            base,
            overlay.as_ref(),
            self.layer(),
            provider_enabled_in_base,
            base_target_enabled,
        );
        if self.is_project()
            && let Some(MysqlSnapshotConfig {
                database,
                host,
                port,
                user,
            }) = overlay
        {
            self.warn("mysql_snapshot.database", database, kept.database.clone());
            self.warn("mysql_snapshot.host", host, kept.host.clone());
            self.warn(
                "mysql_snapshot.port",
                port.to_string(),
                kept.port.to_string(),
            );
            self.warn("mysql_snapshot.user", user, kept.user.clone());
        }
        kept
    }
}
