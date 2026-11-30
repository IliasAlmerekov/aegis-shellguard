use super::AppendOutcome;
use crate::AegisConfig;
use crate::model::ConfigSourceLayer;

pub(super) fn config_layer_from_path(config_path: &std::path::Path) -> ConfigSourceLayer {
    if config_path.file_name().is_some_and(|n| n == ".aegis.toml") {
        ConfigSourceLayer::Project
    } else {
        ConfigSourceLayer::Global
    }
}

impl AegisConfig {
    pub(super) fn rule_clash(
        &self,
        pattern: &str,
        cwd: &str,
        target_table: super::TableKind,
        location: ConfigSourceLayer,
    ) -> Option<AppendOutcome> {
        match target_table {
            super::TableKind::Allow => {
                if self.allowlist.iter().any(|r| {
                    r.pattern == pattern && r.cwd.as_deref() == Some(cwd) && r.user.is_none()
                }) {
                    return Some(AppendOutcome::SkippedDuplicate);
                }
                if self
                    .blocklist
                    .iter()
                    .any(|r| r.pattern == pattern && r.cwd.as_deref() == Some(cwd))
                {
                    return Some(AppendOutcome::Conflict {
                        pattern: pattern.to_string(),
                        existing_location: location,
                    });
                }
            }
            super::TableKind::Blocklist => {
                if self.blocklist.iter().any(|r| {
                    r.pattern == pattern && r.cwd.as_deref() == Some(cwd) && r.user.is_none()
                }) {
                    return Some(AppendOutcome::SkippedDuplicate);
                }
                if self
                    .allowlist
                    .iter()
                    .any(|r| r.pattern == pattern && r.cwd.as_deref() == Some(cwd))
                {
                    return Some(AppendOutcome::Conflict {
                        pattern: pattern.to_string(),
                        existing_location: location,
                    });
                }
            }
        }
        None
    }
}
