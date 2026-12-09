use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::snapshot::{
    DockerScope, MysqlSnapshotConfig, PostgresSnapshotConfig, SupabaseSnapshotConfig,
};
use crate::error::ConfigError;

pub(crate) fn validate_custom_patterns(patterns: &[UserPattern]) -> Result<()> {
    if patterns.is_empty() {
        return Ok(());
    }
    let converted: Vec<aegis_types::Pattern> = patterns.iter().cloned().map(Into::into).collect();
    aegis_scanner::PatternSet::from_sources(&converted)
        .and_then(|patterns| aegis_scanner::Scanner::try_new(&patterns))
        .map(|_| ())
        .map_err(|err| ConfigError::Config(err.to_string()))
}

pub(crate) fn validate_builtin_scanner() -> Result<()> {
    aegis_scanner::PatternSet::from_sources(&[])
        .and_then(|patterns| aegis_scanner::Scanner::try_new(&patterns))
        .map(|_| ())
        .map_err(|err| ConfigError::Config(err.to_string()))
}

mod enums;
mod merge;
mod partial;
mod ratchet;
mod rules;
mod serde_helpers;
mod template;
mod write_root;

use aegis_types::{
    AllowlistOverrideLevel, CiPolicy, Mode, PolicyRuleDecision, RestoreFirstApproval,
    SnapshotPolicy,
};
pub use enums::{AuditIntegrityMode, ConfigSourceLayer};
#[cfg(test)]
pub(crate) use rules::validate_policy_rules;
pub use rules::{
    AllowlistRule, AuditConfig, BlockRule, LANGUAGE_ANALYSIS_SCRIPT_FILE_HARD_CEILING_BYTES,
    LanguageAnalysisConfig, LayeredAllowlistRule, LayeredBlocklistRule, PolicyPatternToken,
    PolicyRule, TrustedAlias, UserPattern, WhenClause, policy_pattern_matches,
};
pub use write_root::WriteRoot;
pub(crate) use write_root::{contains, has_parent_dir, intersect, is_lexically_invalid};

pub(crate) use partial::PartialConfig;
#[cfg(test)]
use partial::{PartialSupabaseDb, PartialSupabaseSnapshotConfig};
use serde_helpers::{
    default_config_version, deserialize_allowlist_rules, deserialize_config_version,
};
pub(crate) use template::PROJECT_CONFIG_FILE;

pub(crate) const GLOBAL_CONFIG_DIR: &str = ".config/aegis";
pub(crate) const GLOBAL_CONFIG_FILE: &str = "config.toml";
pub const CURRENT_CONFIG_VERSION: u32 = 1;

type Result<T> = std::result::Result<T, ConfigError>;

fn most_restrictive_mode(left: Mode, right: Mode) -> Mode {
    if mode_rank(right) >= mode_rank(left) {
        right
    } else {
        left
    }
}

fn mode_rank(mode: Mode) -> u8 {
    match mode {
        Mode::Audit => 0,
        Mode::Protect => 1,
        Mode::Strict => 2,
    }
}

fn most_restrictive_allowlist_override_level(
    left: AllowlistOverrideLevel,
    right: AllowlistOverrideLevel,
) -> AllowlistOverrideLevel {
    if allowlist_override_level_rank(right) >= allowlist_override_level_rank(left) {
        right
    } else {
        left
    }
}

fn allowlist_override_level_rank(level: AllowlistOverrideLevel) -> u8 {
    match level {
        AllowlistOverrideLevel::Danger => 0,
        AllowlistOverrideLevel::Warn => 1,
        AllowlistOverrideLevel::Never => 2,
    }
}

fn most_restrictive_ci_policy(left: CiPolicy, right: CiPolicy) -> CiPolicy {
    if ci_policy_rank(right) >= ci_policy_rank(left) {
        right
    } else {
        left
    }
}

fn ci_policy_rank(policy: CiPolicy) -> u8 {
    match policy {
        CiPolicy::Allow => 0,
        CiPolicy::Block => 1,
    }
}

fn most_restrictive_snapshot_policy(left: SnapshotPolicy, right: SnapshotPolicy) -> SnapshotPolicy {
    if snapshot_policy_rank(right) >= snapshot_policy_rank(left) {
        right
    } else {
        left
    }
}

fn snapshot_policy_rank(policy: SnapshotPolicy) -> u8 {
    match policy {
        SnapshotPolicy::None => 0,
        SnapshotPolicy::Selective => 1,
        SnapshotPolicy::Full => 2,
    }
}

pub(super) fn most_restrictive_integrity_mode(
    left: AuditIntegrityMode,
    right: AuditIntegrityMode,
) -> AuditIntegrityMode {
    if integrity_mode_rank(right) >= integrity_mode_rank(left) {
        right
    } else {
        left
    }
}

fn integrity_mode_rank(mode: AuditIntegrityMode) -> u8 {
    match mode {
        AuditIntegrityMode::Off => 0,
        AuditIntegrityMode::ChainSha256 => 1,
    }
}

use ratchet::SecurityRatchetWarning;
pub(crate) use rules::validate_trusted_aliases;

#[derive(Debug, Clone)]
pub struct ConfigLayerPath {
    pub source_layer: ConfigSourceLayer,
    pub path: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema, Default)]
#[serde(default, deny_unknown_fields)]
#[schemars(
    description = "Sandbox configuration — controls the Trusted ceiling for mandatory Sandbox confinement."
)]
pub struct SandboxSettings {
    #[schemars(
        description = "Writable roots of the Trusted ceiling. Absent means the computed
default (workspace plus temporary directory); a present list replaces
that default, and an explicit `[]` means zero writable roots."
    )]
    #[schemars(with = "Option<Vec<PathBuf>>")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allow_write: Option<Vec<WriteRoot>>,
    #[schemars(
        description = "True when `allow_write` is a project list over an absent trusted list:
it can only narrow the computed default, which is intersected at
ceiling resolution (not known at merge). Not part of the wire format."
    )]
    #[serde(skip)]
    pub allow_write_narrows_computed: bool,
    #[schemars(
        description = "The list a project `allow_write` narrowed, kept so enforcement can check
canonical containment against it. `None` when no project list narrowed
a present trusted list. Not part of the wire format."
    )]
    #[serde(skip)]
    pub allow_write_trusted: Option<Vec<WriteRoot>>,
    #[schemars(description = "Whether the sandboxed process may access the network.")]
    pub allow_network: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema, Default)]
#[serde(default, deny_unknown_fields)]
#[schemars(description = "Prune configuration for `aegis snapshot prune`.")]
pub struct PruneConfig {
    #[schemars(
        description = "Whether Aegis automatically prunes Snapshots after each recorded Snapshot, using the retention limits below. Manual `aegis snapshot prune` still needs `--yes` to delete."
    )]
    pub enabled: bool,
    #[schemars(
        description = "Keep the newest N snapshots per provider. `None` disables the count rule."
    )]
    pub max_count_per_provider: Option<usize>,
    #[schemars(
        description = "Keep snapshots newer than this many days. `None` disables the age rule."
    )]
    pub max_age_days: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
#[schemars(description = "Top-level Aegis runtime configuration.

Loaded in order: built-in defaults → `~/.config/aegis/config.toml` (user-global)
→ `.aegis.toml` (project). Every field's Ratchet direction — how far the
project layer may change it, if at all — is declared in `model::merge_layer`.")]
pub struct AegisConfig {
    #[schemars(description = "Schema version. Must equal [`CURRENT_CONFIG_VERSION`].")]
    #[serde(
        default = "default_config_version",
        deserialize_with = "deserialize_config_version"
    )]
    pub config_version: u32,
    #[schemars(description = "Operating mode: `Protect`, `Audit`, or `Strict`.")]
    pub mode: Mode,
    #[schemars(
        description = "Extra user-defined patterns merged with built-in patterns at runtime."
    )]
    pub custom_patterns: Vec<UserPattern>,
    #[schemars(
        description = "Per-pattern provenance (which layer each `custom_patterns` entry came from). Internal; not serialized."
    )]
    #[serde(skip)]
    pub(crate) custom_pattern_layers: Vec<ConfigSourceLayer>,
    #[schemars(
        description = "`current_dir` this config was resolved against, when loaded via
[`Self::load_for`]/[`Self::load`]. Internal; not serialized."
    )]
    #[serde(skip)]
    pub(crate) source_current_dir: Option<PathBuf>,
    #[schemars(
        description = "`home_dir` this config was resolved against, when loaded via
[`Self::load_for`]/[`Self::load`]. Internal; not serialized."
    )]
    #[serde(skip)]
    pub(crate) source_home_dir: Option<PathBuf>,
    #[schemars(description = "Structured allow-list rules (TOML: `[[allow]]`).")]
    #[serde(
        default,
        rename = "allow",
        alias = "allowlist",
        deserialize_with = "deserialize_allowlist_rules"
    )]
    pub allowlist: Vec<AllowlistRule>,
    #[schemars(description = "Per-rule provenance for `allowlist`. Internal; not serialized.")]
    #[serde(skip)]
    pub(crate) allowlist_layers: Vec<ConfigSourceLayer>,
    #[schemars(description = "Structured block-list rules (TOML: `[[block]]`).")]
    #[serde(default, rename = "block", alias = "blocklist")]
    pub blocklist: Vec<BlockRule>,
    #[schemars(description = "Per-rule provenance for `blocklist`. Internal; not serialized.")]
    #[serde(skip)]
    pub(crate) blocklist_layers: Vec<ConfigSourceLayer>,
    #[schemars(
        description = "Which layer set `audit.max_file_size_bytes`. Internal; not serialized."
    )]
    #[serde(skip)]
    pub(crate) audit_max_file_size_bytes_source: Option<ConfigSourceLayer>,
    #[schemars(description = "Which layer set `audit.retention_files`. Internal; not serialized.")]
    #[serde(skip)]
    pub(crate) audit_retention_files_source: Option<ConfigSourceLayer>,
    #[schemars(
        description = "Maximum risk level the allow-list may auto-approve in Protect/Strict mode."
    )]
    pub allowlist_override_level: AllowlistOverrideLevel,
    #[schemars(description = "Controls which Snapshot plugins run for planned recovery.")]
    pub snapshot_policy: SnapshotPolicy,
    #[schemars(description = "Enable Git when a command's Snapshot plan requests it.")]
    pub auto_snapshot_git: bool,
    #[schemars(description = "Enable Docker when a command's Snapshot plan requests it.")]
    pub auto_snapshot_docker: bool,
    #[schemars(description = "Enable PostgreSQL when a command's Snapshot plan requests it.")]
    pub auto_snapshot_postgres: bool,
    #[schemars(description = "PostgreSQL connection details used when snapshotting is enabled.")]
    pub postgres_snapshot: PostgresSnapshotConfig,
    #[schemars(description = "Enable MySQL when a command's Snapshot plan requests it.")]
    pub auto_snapshot_mysql: bool,
    #[schemars(description = "MySQL connection details used when snapshotting is enabled.")]
    pub mysql_snapshot: MysqlSnapshotConfig,
    #[schemars(description = "Enable Supabase when a command's Snapshot plan requests it.")]
    pub auto_snapshot_supabase: bool,
    #[schemars(
        description = "Supabase snapshot provider settings used when snapshotting is enabled.
Layered config replaces this provider config as a whole."
    )]
    pub supabase_snapshot: SupabaseSnapshotConfig,
    #[schemars(description = "Enable SQLite when a command's Snapshot plan requests it.")]
    pub auto_snapshot_sqlite: bool,
    #[schemars(
        description = "Path to a SQLite database file, relative to the current working
directory or absolute."
    )]
    pub sqlite_snapshot_path: String,
    #[schemars(description = "Which Docker containers to include in snapshots.")]
    pub docker_scope: DockerScope,
    #[schemars(description = "Behaviour when a CI environment is detected.")]
    pub ci_policy: CiPolicy,
    #[schemars(
        description = "Approval of Warn and Danger commands in a run without a terminal outside CI. Global config only."
    )]
    pub restore_first_approval: RestoreFirstApproval,
    #[schemars(description = "Audit log rotation and integrity settings.")]
    pub audit: AuditConfig,
    #[schemars(description = "Typed policy rules (TOML: `[[rules]]`).")]
    #[serde(default, rename = "rules")]
    pub rules: Vec<PolicyRule>,
    #[schemars(description = "Sandbox layer settings.")]
    pub sandbox: SandboxSettings,
    #[schemars(description = "Snapshot prune retention settings.")]
    pub prune: PruneConfig,
    #[schemars(description = "Language-aware analysis script-file and trusted-alias budgets.")]
    pub language_analysis: LanguageAnalysisConfig,
}

impl Default for AegisConfig {
    fn default() -> Self {
        Self::defaults()
    }
}

impl AegisConfig {
    pub fn defaults() -> Self {
        Self {
            config_version: CURRENT_CONFIG_VERSION,
            mode: Mode::Protect,
            custom_patterns: Vec::new(),
            custom_pattern_layers: Vec::new(),
            source_current_dir: None,
            source_home_dir: None,
            allowlist: Vec::new(),
            allowlist_layers: Vec::new(),
            blocklist: Vec::new(),
            blocklist_layers: Vec::new(),
            audit_max_file_size_bytes_source: None,
            audit_retention_files_source: None,
            allowlist_override_level: AllowlistOverrideLevel::Warn,
            snapshot_policy: SnapshotPolicy::Selective,
            auto_snapshot_git: true,
            auto_snapshot_docker: false,
            auto_snapshot_postgres: false,
            postgres_snapshot: PostgresSnapshotConfig::default(),
            auto_snapshot_mysql: false,
            mysql_snapshot: MysqlSnapshotConfig::default(),
            auto_snapshot_supabase: false,
            supabase_snapshot: SupabaseSnapshotConfig::default(),
            auto_snapshot_sqlite: false,
            sqlite_snapshot_path: String::new(),
            docker_scope: DockerScope::default(),
            ci_policy: CiPolicy::Block,
            restore_first_approval: RestoreFirstApproval::Permissive,
            audit: AuditConfig::default(),
            rules: Vec::new(),
            sandbox: SandboxSettings::default(),
            prune: PruneConfig::default(),
            language_analysis: LanguageAnalysisConfig::default(),
        }
    }

    pub fn to_toml_string(&self) -> Result<String> {
        toml::to_string_pretty(self)
            .map_err(|error| ConfigError::Config(format!("failed to serialize config: {error}")))
    }

    pub fn source_current_dir(&self) -> Option<&Path> {
        self.source_current_dir.as_deref()
    }

    pub(crate) fn merge_layer_path_with_warnings(
        base: Self,
        layer: &ConfigLayerPath,
    ) -> Result<(Self, Vec<SecurityRatchetWarning>)> {
        let overlay = PartialConfig::from_path(&layer.path)?;
        Ok(Self::merge_layer(
            base,
            overlay,
            layer.source_layer,
            &layer.path.to_string_lossy(),
        ))
    }

    pub fn layered_allowlist_rules(&self) -> Vec<LayeredAllowlistRule> {
        layered(&self.allowlist, &self.allowlist_layers)
            .map(|(rule, source_layer)| LayeredAllowlistRule {
                rule: rule.clone(),
                source_layer,
            })
            .collect()
    }

    pub fn layered_blocklist_rules(&self) -> Vec<LayeredBlocklistRule> {
        layered(&self.blocklist, &self.blocklist_layers)
            .map(|(rule, source_layer)| LayeredBlocklistRule {
                rule: rule.clone(),
                source_layer,
            })
            .collect()
    }

    pub(crate) fn layered_custom_patterns(&self) -> Vec<(&UserPattern, ConfigSourceLayer)> {
        layered(&self.custom_patterns, &self.custom_pattern_layers).collect()
    }

    pub(crate) fn invalid_custom_pattern(&self) -> Option<(usize, ConfigError)> {
        validate_custom_patterns(&self.custom_patterns).err()?;
        (0..self.custom_patterns.len()).find_map(|index| {
            validate_custom_patterns(&self.custom_patterns[..=index])
                .err()
                .map(|err| (index, err))
        })
    }
}

fn layered<'a, T>(
    items: &'a [T],
    layers: &'a [ConfigSourceLayer],
) -> impl Iterator<Item = (&'a T, ConfigSourceLayer)> + 'a {
    items.iter().enumerate().map(|(index, item)| {
        let layer = layers
            .get(index)
            .copied()
            .unwrap_or(ConfigSourceLayer::Project);
        (item, layer)
    })
}

#[cfg(test)]
mod tests;
