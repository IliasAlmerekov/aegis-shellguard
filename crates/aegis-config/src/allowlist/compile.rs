use super::CompiledRule;
use crate::error::ConfigError;
use crate::model::{LayeredAllowlistRule, LayeredBlocklistRule};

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

pub(crate) fn validate_single_rule(rule: LayeredAllowlistRule) -> Result<()> {
    compile_rule(rule).map(|_| ())
}

pub(crate) fn validate_single_block_rule(rule: LayeredBlocklistRule) -> Result<()> {
    compile_block_rule(rule).map(|_| ())
}

pub(super) fn compile_rule(rule: LayeredAllowlistRule) -> Result<CompiledRule> {
    let fields = &rule.rule;
    let (pattern, reason) = required_text("allowlist", &fields.pattern, &fields.reason)?;
    let (cwd, user) = scope_fields("allowlist", fields.cwd.as_deref(), fields.user.as_deref())?;
    let regex = compile_pattern("allowlist", pattern)?;

    Ok(CompiledRule {
        pattern: pattern.to_string(),
        cwd,
        user,
        expires_at: fields.expires_at,
        reason: reason.to_string(),
        source_layer: rule.source_layer,
        regex,
    })
}

pub(super) fn compile_block_rule(rule: LayeredBlocklistRule) -> Result<CompiledRule> {
    let fields = &rule.rule;
    let (pattern, reason) = required_text("blocklist", &fields.pattern, &fields.reason)?;
    let (cwd, user) = scope_fields("blocklist", fields.cwd.as_deref(), fields.user.as_deref())?;
    let regex = compile_pattern("blocklist", pattern)?;

    Ok(CompiledRule {
        pattern: pattern.to_string(),
        cwd,
        user,
        expires_at: fields.expires_at,
        reason: reason.to_string(),
        source_layer: rule.source_layer,
        regex,
    })
}

fn required_text<'a>(
    rule_type: &str,
    pattern: &'a str,
    reason: &'a str,
) -> Result<(&'a str, &'a str)> {
    let pattern = required_field(rule_type, "pattern", pattern)?;
    let reason = required_field(rule_type, "reason", reason)?;
    Ok((pattern, reason))
}

fn scope_fields(
    rule_type: &str,
    cwd: Option<&str>,
    user: Option<&str>,
) -> Result<(Option<String>, Option<String>)> {
    let cwd = optional_scope_field(rule_type, "cwd", cwd)?;
    let user = optional_scope_field(rule_type, "user", user)?;

    validate_scope_fields(rule_type, cwd.as_deref(), user.as_deref())?;
    Ok((cwd, user))
}

fn compile_pattern(rule_type: &str, pattern: &str) -> Result<regex::Regex> {
    aegis_scanner::check_pattern_length(pattern).map_err(|error| {
        ConfigError::Config(format!("invalid {rule_type} rule pattern: {error}"))
    })?;

    aegis_scanner::compile_untrusted_regex(&glob_to_regex(pattern)).map_err(|error| {
        ConfigError::Config(format!(
            "invalid {rule_type} rule pattern {:?}: {error}",
            pattern
        ))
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
