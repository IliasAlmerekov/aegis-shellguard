use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Serialize;
use time::OffsetDateTime;

use crate::AegisConfig;
use crate::allowlist::{
    Allowlist, analyze_allowlist_rule, validate_single_block_rule, validate_single_rule,
};
use crate::ceiling::CeilingWarning;
use crate::error::ConfigError;
use crate::model::{
    ConfigSourceLayer, GLOBAL_CONFIG_DIR, GLOBAL_CONFIG_FILE, LayeredAllowlistRule,
    PROJECT_CONFIG_FILE,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ValidationIssue {
    pub code: &'static str,
    pub message: String,
    pub location: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ValidationReport {
    pub valid: bool,
    pub errors: Vec<ValidationIssue>,
    pub warnings: Vec<ValidationIssue>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ConfigSourceMap {
    allowlist_locations: Vec<String>,
    blocklist_locations: Vec<String>,
    custom_pattern_locations: Vec<String>,
    audit_max_file_size_bytes_location: String,
    audit_retention_files_location: String,
}

impl ConfigSourceMap {
    #[cfg(test)]
    pub(crate) fn for_config(config: &AegisConfig) -> Self {
        Self::for_config_with_paths(config, None, None)
    }

    pub(crate) fn for_config_with_paths(
        config: &AegisConfig,
        current_dir: Option<&Path>,
        home_dir: Option<&Path>,
    ) -> Self {
        let (project_path, global_path) = source_paths(current_dir, home_dir);

        let allowlist_locations = vector_locations(
            config
                .layered_allowlist_rules()
                .iter()
                .map(|r| r.source_layer),
            "allowlist",
            project_path.as_deref(),
            global_path.as_deref(),
        );

        let blocklist_locations = vector_locations(
            config
                .layered_blocklist_rules()
                .iter()
                .map(|r| r.source_layer),
            "blocklist",
            project_path.as_deref(),
            global_path.as_deref(),
        );

        let custom_pattern_locations = vector_locations(
            config
                .layered_custom_patterns()
                .into_iter()
                .map(|(_, layer)| layer),
            "custom_patterns",
            project_path.as_deref(),
            global_path.as_deref(),
        );

        let audit_max_file_size_bytes_location = scalar_field_location(
            config.audit_max_file_size_bytes_source,
            "audit.max_file_size_bytes",
            project_path.as_deref(),
            global_path.as_deref(),
        );
        let audit_retention_files_location = scalar_field_location(
            config.audit_retention_files_source,
            "audit.retention_files",
            project_path.as_deref(),
            global_path.as_deref(),
        );

        Self {
            allowlist_locations,
            blocklist_locations,
            custom_pattern_locations,
            audit_max_file_size_bytes_location,
            audit_retention_files_location,
        }
    }

    fn allowlist_location(&self, index: usize) -> String {
        self.allowlist_locations
            .get(index)
            .cloned()
            .unwrap_or_else(|| format!("allowlist[{index}]"))
    }

    fn blocklist_location(&self, index: usize) -> String {
        self.blocklist_locations
            .get(index)
            .cloned()
            .unwrap_or_else(|| format!("blocklist[{index}]"))
    }

    fn custom_pattern_location(&self, index: usize) -> String {
        self.custom_pattern_locations
            .get(index)
            .cloned()
            .unwrap_or_else(|| format!("custom_patterns[{index}]"))
    }

    fn audit_max_file_size_bytes_location(&self) -> String {
        self.audit_max_file_size_bytes_location.clone()
    }

    fn audit_retention_files_location(&self) -> String {
        self.audit_retention_files_location.clone()
    }
}

fn policy_star_path(home: &Path) -> std::path::PathBuf {
    home.join(".aegis").join("policy.star")
}

fn unsupported_policy_star_message(path: &Path) -> String {
    format!(
        "policy.star at {} is no longer supported: Aegis reads Policy rules only from [[rules]] in aegis.toml. Move the rules there and delete the file.",
        path.display()
    )
}

pub fn reject_policy_star(home: Option<&Path>) -> Result<(), ConfigError> {
    match home.map(policy_star_path) {
        Some(path) => reject_policy_star_at(&path),
        None => Ok(()),
    }
}

pub fn reject_policy_star_at(path: &Path) -> Result<(), ConfigError> {
    if path.exists() {
        return Err(ConfigError::Config(unsupported_policy_star_message(path)));
    }
    Ok(())
}

pub fn validate_config_layers(current_dir: &Path, home_dir: Option<&Path>) -> ValidationReport {
    let mut report = ValidationReport {
        valid: true,
        errors: Vec::new(),
        warnings: Vec::new(),
    };

    if let Err(err) = reject_policy_star(home_dir) {
        report.valid = false;
        report.errors.push(ValidationIssue {
            code: "unsupported_policy_star",
            message: err.to_string(),
            location: home_dir
                .map(policy_star_path)
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
        });
    }

    let layer_paths = AegisConfig::layer_paths_for(current_dir, home_dir);
    let mut merged = AegisConfig::defaults();

    if layer_paths.is_empty() {
        let source_map =
            ConfigSourceMap::for_config_with_paths(&merged, Some(current_dir), home_dir);
        merge_report(&mut report, validate_config(&merged, &source_map));
    } else {
        for layer in layer_paths {
            match AegisConfig::merge_layer_path_with_warnings(merged, &layer) {
                Ok((next, warnings)) => {
                    for warning in warnings {
                        push_unique_issue(
                            &mut report.warnings,
                            ValidationIssue {
                                code: "project_security_ratchet",
                                message: format!(
                                    "project config attempted to weaken `{}` from {} to {}; keeping {}",
                                    warning.field, warning.kept, warning.requested, warning.kept
                                ),
                                location: warning.location,
                            },
                        );
                    }
                    merged = next;
                    let source_map = ConfigSourceMap::for_config_with_paths(
                        &merged,
                        Some(current_dir),
                        home_dir,
                    );
                    let checkpoint = validate_config(&merged, &source_map);
                    let checkpoint_has_errors = !checkpoint.errors.is_empty();
                    merge_report(&mut report, checkpoint);
                    if checkpoint_has_errors {
                        return report;
                    }
                }
                Err(err) => {
                    push_unique_issue(
                        &mut report.errors,
                        ValidationIssue {
                            code: config_load_error_code(&err),
                            message: err.to_string(),
                            location: layer.path.to_string_lossy().into_owned(),
                        },
                    );
                    report.valid = false;
                    return report;
                }
            }
        }
    }

    for warning in merged
        .trusted_ceiling(current_dir)
        .map(|ceiling| ceiling.warnings)
        .unwrap_or_default()
    {
        push_unique_issue(&mut report.warnings, ceiling_issue(&warning));
    }

    report.valid = report.errors.is_empty();
    report
}

pub fn ceiling_issue(warning: &CeilingWarning) -> ValidationIssue {
    match warning {
        CeilingWarning::PathOmitted(omitted) => ValidationIssue {
            code: "trusted_ceiling_path_omitted",
            message: format!(
                "`{}` ({} layer) left out of the trusted ceiling: {}",
                omitted.path.display(),
                omitted.layer.as_str(),
                omitted.reason.as_str()
            ),
            location: omitted.location.clone(),
        },
        CeilingWarning::ProjectEntryClamped { path, location } => ValidationIssue {
            code: "project_security_ratchet",
            message: format!(
                "project config attempted to weaken `sandbox.allow_write`: `{}` is outside the computed trusted ceiling; clamped",
                path.display()
            ),
            location: location.clone(),
        },
        CeilingWarning::WorkspaceUnresolved { reason, cwd } => ValidationIssue {
            code: "workspace_unresolved",
            message: format!(
                "no workspace for `{}`: {}; the trusted ceiling holds only the temporary directory",
                cwd.display(),
                reason.as_str()
            ),
            location: cwd.to_string_lossy().into_owned(),
        },
    }
}

pub(crate) fn validate_config(
    config: &AegisConfig,
    source_map: &ConfigSourceMap,
) -> ValidationReport {
    let mut errors = Vec::new();
    let mut warnings = Vec::new();

    if config.audit.rotation_enabled && config.audit.max_file_size_bytes == 0 {
        errors.push(ValidationIssue {
            code: "audit_max_file_size",
            message:
                "audit.max_file_size_bytes must be greater than 0 when audit rotation is enabled"
                    .to_string(),
            location: source_map.audit_max_file_size_bytes_location(),
        });
    }

    if config.audit.rotation_enabled && config.audit.retention_files == 0 {
        errors.push(ValidationIssue {
            code: "audit_retention_files",
            message: "audit.retention_files must be greater than 0 when audit rotation is enabled"
                .to_string(),
            location: source_map.audit_retention_files_location(),
        });
    }

    let now = OffsetDateTime::now_utc();
    let allowlist = config.layered_allowlist_rules();
    for (index, LayeredAllowlistRule { rule, .. }) in allowlist.iter().enumerate() {
        let location = source_map.allowlist_location(index);

        if rule
            .cwd
            .as_deref()
            .is_none_or(|value| value.trim().is_empty())
            && rule
                .user
                .as_deref()
                .is_none_or(|value| value.trim().is_empty())
        {
            errors.push(ValidationIssue {
                code: "missing_scope",
                message: "allowlist rule must declare cwd or user scope".to_string(),
                location: location.clone(),
            });
        }

        if rule.expires_at.is_some_and(|expires_at| expires_at <= now) {
            errors.push(ValidationIssue {
                code: "expired_rule",
                message: format!(
                    "allowlist rule '{}' is expired and cannot be used at runtime",
                    rule.pattern
                ),
                location: location.clone(),
            });
        }

        for warning in analyze_allowlist_rule(rule) {
            warnings.push(ValidationIssue {
                code: warning.code,
                message: warning.message,
                location: location.clone(),
            });
        }
    }

    if let Some(issue) = custom_pattern_validation_issue(config, source_map) {
        errors.push(issue);
    }

    if let Some(issue) = first_invalid_allowlist_issue(&allowlist, source_map) {
        errors.push(issue);
    }

    if let Some(issue) = first_invalid_blocklist_issue(config, source_map) {
        errors.push(issue);
    }

    if let Some((index, err)) = config.invalid_policy_rule() {
        errors.push(ValidationIssue {
            code: "invalid_policy_rule",
            message: format!("rules[{index}]: {err}"),
            location: format!("rules[{index}]"),
        });
    }

    ValidationReport {
        valid: errors.is_empty(),
        errors,
        warnings,
    }
}

#[cfg(test)]
pub fn validation_load_error(err: &ConfigError) -> ValidationReport {
    ValidationReport {
        valid: false,
        errors: vec![ValidationIssue {
            code: config_load_error_code(err),
            message: err.to_string(),
            location: "config".to_string(),
        }],
        warnings: Vec::new(),
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ScannerSetupError {
    #[error(transparent)]
    Scanner(aegis_scanner::ScannerError),
    #[error(transparent)]
    InvalidCustomPattern(ConfigError),
}

impl AegisConfig {
    pub fn scanner(&self) -> std::result::Result<Arc<aegis_scanner::Scanner>, ScannerSetupError> {
        let custom_patterns: Vec<aegis_types::Pattern> = self
            .custom_patterns
            .iter()
            .cloned()
            .map(Into::into)
            .collect();
        aegis_scanner::scanner_for(&custom_patterns).map_err(|err| {
            let has_full_provenance = !self.custom_patterns.is_empty()
                && self.custom_pattern_layers.len() == self.custom_patterns.len();
            if !has_full_provenance {
                return ScannerSetupError::Scanner(err);
            }
            let current_dir = self
                .source_current_dir
                .clone()
                .or_else(|| std::env::current_dir().ok());
            let home_dir = self.source_home_dir.clone().or_else(crate::home_dir);
            let (project_path, global_path) =
                source_paths(current_dir.as_deref(), home_dir.as_deref());
            ScannerSetupError::InvalidCustomPattern(match self.invalid_custom_pattern() {
                Some((index, err)) => ConfigError::Config(format!(
                    "invalid config {}: {err}",
                    vector_locations(
                        self.layered_custom_patterns()
                            .into_iter()
                            .map(|(_, layer)| layer),
                        "custom_patterns",
                        project_path.as_deref(),
                        global_path.as_deref(),
                    )
                    .into_iter()
                    .nth(index)
                    .unwrap_or_else(|| format!("custom_patterns[{index}]"))
                )),
                None => ConfigError::Config(
                    "invalid custom pattern configuration (bisection found no failing prefix)"
                        .to_string(),
                ),
            })
        })
    }
}

fn custom_pattern_validation_issue(
    config: &AegisConfig,
    source_map: &ConfigSourceMap,
) -> Option<ValidationIssue> {
    if config.layered_custom_patterns().is_empty() {
        return super::model::validate_builtin_scanner()
            .err()
            .map(|err| ValidationIssue {
                code: "scanner_init_error",
                message: err.to_string(),
                location: "builtin_scanner".to_string(),
            });
    }

    config
        .invalid_custom_pattern()
        .map(|(index, err)| ValidationIssue {
            code: "invalid_custom_pattern",
            message: err.to_string(),
            location: source_map.custom_pattern_location(index),
        })
}

fn first_invalid_allowlist_issue(
    layered_rules: &[LayeredAllowlistRule],
    source_map: &ConfigSourceMap,
) -> Option<ValidationIssue> {
    if Allowlist::new(layered_rules).is_ok() {
        return None;
    }

    for (index, rule) in layered_rules.iter().enumerate() {
        if let Err(err) = validate_single_rule(rule.clone()) {
            return Some(ValidationIssue {
                code: "invalid_allowlist_rule",
                message: err.to_string(),
                location: source_map.allowlist_location(index),
            });
        }
    }

    None
}

fn first_invalid_blocklist_issue(
    config: &AegisConfig,
    source_map: &ConfigSourceMap,
) -> Option<ValidationIssue> {
    config
        .layered_blocklist_rules()
        .into_iter()
        .enumerate()
        .find_map(|(index, rule)| {
            validate_single_block_rule(rule)
                .err()
                .map(|err| ValidationIssue {
                    code: "invalid_allowlist_rule",
                    message: err.to_string(),
                    location: source_map.blocklist_location(index),
                })
        })
}

fn merge_report(target: &mut ValidationReport, incoming: ValidationReport) {
    for issue in incoming.errors {
        push_unique_issue(&mut target.errors, issue);
    }
    for issue in incoming.warnings {
        push_unique_issue(&mut target.warnings, issue);
    }
    target.valid = target.errors.is_empty();
}

fn push_unique_issue(issues: &mut Vec<ValidationIssue>, issue: ValidationIssue) {
    if issues.iter().any(|existing| {
        existing.code == issue.code
            && existing.location == issue.location
            && existing.message == issue.message
    }) {
        return;
    }

    issues.push(issue);
}

fn config_load_error_code(err: &ConfigError) -> &'static str {
    match err {
        ConfigError::ParseFailed { .. } => "config_parse_error",
        _ => "config_load_error",
    }
}

fn source_paths(
    current_dir: Option<&Path>,
    home_dir: Option<&Path>,
) -> (Option<PathBuf>, Option<PathBuf>) {
    (
        current_dir.map(|dir| dir.join(PROJECT_CONFIG_FILE)),
        home_dir.map(|home| home.join(GLOBAL_CONFIG_DIR).join(GLOBAL_CONFIG_FILE)),
    )
}

fn vector_locations(
    layers: impl Iterator<Item = ConfigSourceLayer>,
    field: &str,
    project_path: Option<&Path>,
    global_path: Option<&Path>,
) -> Vec<String> {
    let mut global_index = 0usize;
    let mut project_index = 0usize;

    layers
        .map(|layer| {
            let local_index = match layer {
                ConfigSourceLayer::Global => {
                    let current = global_index;
                    global_index += 1;
                    current
                }
                ConfigSourceLayer::Project => {
                    let current = project_index;
                    project_index += 1;
                    current
                }
            };

            format!(
                "{}:{field}[{local_index}]",
                layer_location(layer, project_path, global_path)
            )
        })
        .collect()
}

fn layer_location(
    layer: ConfigSourceLayer,
    project_path: Option<&Path>,
    global_path: Option<&Path>,
) -> String {
    match layer {
        ConfigSourceLayer::Global => global_path
            .map(path_string)
            .unwrap_or_else(|| "global".to_string()),
        ConfigSourceLayer::Project => project_path
            .map(path_string)
            .unwrap_or_else(|| "project".to_string()),
    }
}

fn scalar_field_location(
    source_layer: Option<ConfigSourceLayer>,
    field: &str,
    project_path: Option<&Path>,
    global_path: Option<&Path>,
) -> String {
    match source_layer {
        Some(layer) => format!(
            "{}:{field}",
            layer_location(layer, project_path, global_path)
        ),
        None => format!("defaults:{field}"),
    }
}

fn path_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod ceiling_tests;
#[cfg(test)]
mod length_tests;

#[cfg(test)]
mod policy_star_tests;
