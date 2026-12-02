use std::env;
use std::path::Path;

use time::OffsetDateTime;

use crate::allowlist::{Allowlist, Blocklist};
use crate::error::ConfigError;
use crate::model::{
    AegisConfig, ConfigLayerPath, ConfigSourceLayer, GLOBAL_CONFIG_DIR, GLOBAL_CONFIG_FILE,
    PROJECT_CONFIG_FILE, PartialConfig, validate_trusted_aliases,
};

type Result<T> = std::result::Result<T, ConfigError>;

impl AegisConfig {
    pub fn load() -> Result<Self> {
        let current_dir = env::current_dir()?;
        let home_dir = crate::home_dir();

        Self::load_for(&current_dir, home_dir.as_deref())
    }

    pub fn load_inspection() -> Result<Self> {
        let current_dir = env::current_dir()?;
        let home_dir = crate::home_dir();

        Self::load_for_inspection(&current_dir, home_dir.as_deref())
    }

    pub fn validate_runtime_requirements(&self) -> Result<()> {
        self.validate()?;
        Allowlist::from_layered_rules(&self.layered_allowlist_rules()).map(|_| ())?;
        Blocklist::from_layered_rules(&self.layered_blocklist_rules()).map(|_| ())?;
        Ok(())
    }

    pub fn load_for(current_dir: &Path, home_dir: Option<&Path>) -> Result<Self> {
        Self::load_for_internal(current_dir, home_dir, true)
    }

    pub fn load_for_inspection(current_dir: &Path, home_dir: Option<&Path>) -> Result<Self> {
        Self::load_for_internal(current_dir, home_dir, false)
    }

    pub fn layer_paths_for(current_dir: &Path, home_dir: Option<&Path>) -> Vec<ConfigLayerPath> {
        let global_path = home_dir.map(|h| h.join(GLOBAL_CONFIG_DIR).join(GLOBAL_CONFIG_FILE));
        let project_path = current_dir.join(PROJECT_CONFIG_FILE);
        let mut layers = Vec::new();

        if let Some(path) = global_path.filter(|path| path.is_file()) {
            layers.push(ConfigLayerPath {
                source_layer: ConfigSourceLayer::Global,
                path,
            });
        }

        if project_path.is_file() {
            layers.push(ConfigLayerPath {
                source_layer: ConfigSourceLayer::Project,
                path: project_path,
            });
        }

        layers
    }

    pub fn merge_layer_path_unvalidated(base: Self, layer: &ConfigLayerPath) -> Result<Self> {
        Self::merge_layer_path_with_warnings(base, layer).map(|(config, _)| config)
    }

    fn load_for_internal(
        current_dir: &Path,
        home_dir: Option<&Path>,
        validate_runtime_requirements: bool,
    ) -> Result<Self> {
        let global_path = home_dir.map(|h| h.join(GLOBAL_CONFIG_DIR).join(GLOBAL_CONFIG_FILE));
        let project_path = current_dir.join(PROJECT_CONFIG_FILE);

        let mut merged = Self::defaults();

        if let Some(path) = global_path.as_deref().filter(|p| p.is_file()) {
            let global = PartialConfig::from_path(path)?;
            (merged, _) = Self::merge_layer(
                merged,
                global,
                ConfigSourceLayer::Global,
                &path.to_string_lossy(),
            );
            if validate_runtime_requirements {
                merged.validate_runtime_requirements_for_path(path)?;
            }
        }

        if project_path.is_file() {
            let project = PartialConfig::from_path(&project_path)?;
            (merged, _) = Self::merge_layer(
                merged,
                project,
                ConfigSourceLayer::Project,
                &project_path.to_string_lossy(),
            );
            if validate_runtime_requirements {
                merged.validate_runtime_requirements_for_path(&project_path)?;
            }
        }

        merged.source_current_dir = Some(current_dir.to_path_buf());
        merged.source_home_dir = home_dir.map(Path::to_path_buf);

        Ok(merged)
    }

    pub(crate) fn validate(&self) -> Result<()> {
        if self.audit.rotation_enabled && self.audit.max_file_size_bytes == 0 {
            return Err(ConfigError::Config(
                "audit.max_file_size_bytes must be greater than 0 when audit rotation is enabled"
                    .to_string(),
            ));
        }

        if self.audit.rotation_enabled && self.audit.retention_files == 0 {
            return Err(ConfigError::Config(
                "audit.retention_files must be greater than 0 when audit rotation is enabled"
                    .to_string(),
            ));
        }

        let now = OffsetDateTime::now_utc();
        if let Some(rule) = self
            .allowlist
            .iter()
            .find(|rule| rule.expires_at.is_some_and(|expires_at| expires_at <= now))
        {
            return Err(ConfigError::Config(format!(
                "allowlist rule '{}' is expired and cannot be used at runtime",
                rule.pattern
            )));
        }

        if let Some(rule) = self
            .blocklist
            .iter()
            .find(|rule| rule.expires_at.is_some_and(|expires_at| expires_at <= now))
        {
            return Err(ConfigError::Config(format!(
                "blocklist rule '{}' is expired and cannot be used at runtime",
                rule.pattern
            )));
        }

        validate_trusted_aliases(&self.language_analysis.trusted_aliases)?;

        if let Some((index, err)) = self.invalid_policy_rule() {
            return Err(ConfigError::Config(format!("rules[{index}]: {err}")));
        }

        Ok(())
    }

    fn validate_runtime_requirements_for_path(&self, path: &Path) -> Result<()> {
        self.validate_runtime_requirements()
            .map_err(|err| match err {
                ConfigError::Config(message) => {
                    ConfigError::Config(format!("invalid config {}: {message}", path.display()))
                }
                other => other,
            })
    }
}

#[cfg(test)]
mod tests {
    use time::{Duration, OffsetDateTime};

    use crate::model::{AegisConfig, BlockRule};

    fn block_rule(expires_at: OffsetDateTime) -> BlockRule {
        BlockRule {
            pattern: "rm -rf /tmp/demo".to_string(),
            cwd: None,
            user: None,
            expires_at: Some(expires_at),
            reason: String::new(),
        }
    }

    #[test]
    fn validate_rejects_expired_blocklist_rule_and_accepts_future_rule() {
        let mut expired = AegisConfig::default();
        expired
            .blocklist
            .push(block_rule(OffsetDateTime::now_utc() - Duration::hours(1)));
        let err = expired.validate().unwrap_err();
        assert!(err.to_string().contains("expired"), "{err}");

        let mut future = AegisConfig::default();
        future
            .blocklist
            .push(block_rule(OffsetDateTime::now_utc() + Duration::hours(1)));
        assert!(future.validate().is_ok());
    }
}
