use super::super::SnapshotPolicy;
use super::targets::provider_enabled;
use crate::model::ConfigSourceLayer;

use super::super::partial::PartialSupabaseSnapshotConfig;
use super::super::{PostgresSnapshotConfig, SupabaseSnapshotConfig};
use super::direction::bool_true_is_stricter;
use super::warning::RatchetSink;

fn target_protected(
    base: &SupabaseSnapshotConfig,
    layer: ConfigSourceLayer,
    provider_enabled_in_base: bool,
) -> bool {
    layer == ConfigSourceLayer::Project && provider_enabled_in_base && !base.db.database.is_empty()
}

impl RatchetSink {
    pub(crate) fn custom_supabase_snapshot(
        &mut self,
        base: SupabaseSnapshotConfig,
        overlay: PartialSupabaseSnapshotConfig,
        base_snapshot_policy: SnapshotPolicy,
        base_auto_snapshot: bool,
    ) -> SupabaseSnapshotConfig {
        let provider_enabled_in_base = provider_enabled(base_snapshot_policy, base_auto_snapshot);
        let layer = self.layer();
        self.touch("supabase_snapshot");
        let protected = target_protected(&base, layer, provider_enabled_in_base);
        let PartialSupabaseSnapshotConfig {
            project_ref: req_project_ref,
            require_config_target_match_on_rollback: req_match_on_rollback,
            db: req_db,
        } = overlay;
        let super::super::partial::PartialSupabaseDb {
            database: req_database,
            host: req_host,
            port: req_port,
            user: req_user,
        } = req_db;

        let project_ref = if protected {
            base.project_ref.clone()
        } else {
            req_project_ref
                .clone()
                .unwrap_or_else(|| base.project_ref.clone())
        };
        let db = PostgresSnapshotConfig {
            database: if protected {
                base.db.database.clone()
            } else {
                req_database
                    .clone()
                    .unwrap_or_else(|| base.db.database.clone())
            },
            host: if protected {
                base.db.host.clone()
            } else {
                req_host.clone().unwrap_or_else(|| base.db.host.clone())
            },
            port: if protected {
                base.db.port
            } else {
                req_port.unwrap_or(base.db.port)
            },
            user: if protected {
                base.db.user.clone()
            } else {
                req_user.clone().unwrap_or_else(|| base.db.user.clone())
            },
        };
        let require_config_target_match_on_rollback = match layer {
            ConfigSourceLayer::Global => {
                req_match_on_rollback.unwrap_or(base.require_config_target_match_on_rollback)
            }
            ConfigSourceLayer::Project => bool_true_is_stricter(
                base.require_config_target_match_on_rollback,
                req_match_on_rollback.unwrap_or(base.require_config_target_match_on_rollback),
            ),
        };

        let kept = SupabaseSnapshotConfig {
            project_ref,
            require_config_target_match_on_rollback,
            db,
        };

        if self.is_project() {
            if let Some(requested) = req_project_ref {
                self.warn(
                    "supabase_snapshot.project_ref",
                    requested,
                    kept.project_ref.clone(),
                );
            }
            if let Some(requested) = req_database {
                self.warn(
                    "supabase_snapshot.db.database",
                    requested,
                    kept.db.database.clone(),
                );
            }
            if let Some(requested) = req_host {
                self.warn("supabase_snapshot.db.host", requested, kept.db.host.clone());
            }
            if let Some(requested) = req_port {
                self.warn(
                    "supabase_snapshot.db.port",
                    requested.to_string(),
                    kept.db.port.to_string(),
                );
            }
            if let Some(requested) = req_user {
                self.warn("supabase_snapshot.db.user", requested, kept.db.user.clone());
            }
            if let Some(requested) = req_match_on_rollback {
                self.warn(
                    "supabase_snapshot.require_config_target_match_on_rollback",
                    requested.to_string(),
                    kept.require_config_target_match_on_rollback.to_string(),
                );
            }
        }

        kept
    }
}
