use time::OffsetDateTime;

use super::CompiledRule;
use crate::error::ConfigError;
use crate::model::{ConfigSourceLayer, LayeredAllowlistRule, LayeredBlocklistRule};

type Result<T> = std::result::Result<T, ConfigError>;

pub(crate) fn validate_scope_fields(
    rule_type: &str,
    cwd: Option<&str>,
    user: Option<&str>,
) -> Result<()> {
    if has_scope(cwd) || has_scope(user) {
        Ok(())
    } else {
        Err(ConfigError::Config(format!(
            "{rule_type} rule must declare cwd or user scope"
        )))
    }
}

pub(crate) fn validate_single_rule(rule: &LayeredAllowlistRule) -> Result<()> {
    compile_rule(rule).map(|_| ())
}

pub(crate) fn validate_single_block_rule(rule: &LayeredBlocklistRule) -> Result<()> {
    compile_block_rule(rule).map(|_| ())
}

pub(super) fn compile_rule(rule: &LayeredAllowlistRule) -> Result<CompiledRule> {
    compile_fields(&RuleFields {
        rule_type: "allowlist",
        pattern: &rule.rule.pattern,
        reason: &rule.rule.reason,
        cwd: rule.rule.cwd.as_deref(),
        user: rule.rule.user.as_deref(),
        expires_at: rule.rule.expires_at,
        source_layer: rule.source_layer,
    })
}

pub(super) fn compile_block_rule(rule: &LayeredBlocklistRule) -> Result<CompiledRule> {
    compile_fields(&RuleFields {
        rule_type: "blocklist",
        pattern: &rule.rule.pattern,
        reason: &rule.rule.reason,
        cwd: rule.rule.cwd.as_deref(),
        user: rule.rule.user.as_deref(),
        expires_at: rule.rule.expires_at,
        source_layer: rule.source_layer,
    })
}

struct RuleFields<'a> {
    rule_type: &'a str,
    pattern: &'a str,
    reason: &'a str,
    cwd: Option<&'a str>,
    user: Option<&'a str>,
    expires_at: Option<OffsetDateTime>,
    source_layer: ConfigSourceLayer,
}

fn compile_fields(fields: &RuleFields<'_>) -> Result<CompiledRule> {
    let RuleFields {
        rule_type,
        pattern,
        reason,
        cwd,
        user,
        expires_at,
        source_layer,
    } = *fields;
    let pattern = required_field(rule_type, "pattern", pattern)?;
    let reason = required_field(rule_type, "reason", reason)?;
    let cwd = optional_scope_field(rule_type, "cwd", cwd)?;
    let user = optional_scope_field(rule_type, "user", user)?;

    validate_scope_fields(rule_type, cwd.as_deref(), user.as_deref())?;

    aegis_scanner::check_pattern_length(pattern).map_err(|error| {
        ConfigError::Config(format!("invalid {rule_type} rule pattern: {error}"))
    })?;

    let regex =
        aegis_scanner::compile_untrusted_regex(&glob_to_regex(pattern)).map_err(|error| {
            ConfigError::Config(format!(
                "invalid {rule_type} rule pattern {:?}: {error}",
                pattern
            ))
        })?;

    Ok(CompiledRule {
        pattern: pattern.to_string(),
        cwd,
        user,
        expires_at,
        reason: reason.to_string(),
        source_layer,
        regex,
    })
}

fn required_field<'a>(rule_type: &str, field: &str, value: &'a str) -> Result<&'a str> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(ConfigError::Config(format!(
            "{rule_type} rule {field} must not be empty"
        )));
    }

    Ok(trimmed)
}

fn optional_scope_field(
    rule_type: &str,
    field: &str,
    value: Option<&str>,
) -> Result<Option<String>> {
    match value {
        Some(value) => Ok(Some(required_field(rule_type, field, value)?.to_string())),
        None => Ok(None),
    }
}

fn has_scope(value: Option<&str>) -> bool {
    value.is_some_and(|value| !value.trim().is_empty())
}

fn glob_to_regex(pattern: &str) -> String {
    let mut regex = String::from("^");

    for ch in pattern.chars() {
        match ch {
            '*' => regex.push_str("[^;&|]+"),
            '?' => regex.push('.'),
            '.' | '+' | '(' | ')' | '|' | '^' | '$' | '{' | '}' | '[' | ']' | '\\' => {
                regex.push('\\');
                regex.push(ch);
            }
            _ => regex.push(ch),
        }
    }

    regex.push('$');
    regex
}
