use std::borrow::Cow;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use aegis_types::{Category, Pattern, PatternSource, PolicyRuleDecision, RiskLevel};

use super::{AegisConfig, AuditIntegrityMode, ConfigSourceLayer};
use crate::error::ConfigError;

type Result<T> = std::result::Result<T, ConfigError>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(untagged)]
#[schemars(description = "A single token in a typed policy rule pattern.

- `Single(s)` matches exactly the literal string `s`.
- `Alts(v)` matches any one of the strings in `v`.")]
pub enum PolicyPatternToken {
    #[schemars(description = "A single literal token.")]
    Single(String),
    #[schemars(description = "A set of alternative tokens (any one must match).")]
    Alts(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(
    description = "Conditional override: when environment variable `env` equals `value`, use
`then` as the decision instead of the rule's default `decision`."
)]
pub struct WhenClause {
    #[schemars(description = "Environment variable name to check.")]
    pub env: String,
    #[schemars(description = "Expected value of the environment variable.")]
    pub value: String,
    #[schemars(description = "Decision to use when the condition is met.")]
    pub then: PolicyRuleDecision,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(description = "A typed `[[rules]]` entry in `aegis.toml`.

Each rule defines a token-sequence pattern and the decision to apply when a
command matches.  Optional `match_examples` / `not_match_examples` let you
embed self-documenting test cases that are verified at config-load time.")]
pub struct PolicyRule {
    #[schemars(description = "Ordered list of tokens the command must start with.")]
    pub pattern: Vec<PolicyPatternToken>,
    #[schemars(description = "Decision when this rule fires and no `when` clause overrides it.")]
    pub decision: PolicyRuleDecision,
    #[schemars(description = "Human-readable rationale stored in audit logs and shown in the UI.")]
    pub justification: Option<String>,
    #[schemars(
        description = "Example commands that MUST match this rule (validated at load time)."
    )]
    #[serde(default)]
    pub match_examples: Vec<String>,
    #[schemars(
        description = "Example commands that must NOT match this rule (validated at load time)."
    )]
    #[serde(default)]
    pub not_match_examples: Vec<String>,
    #[schemars(description = "Optional conditional override.")]
    pub when: Option<WhenClause>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(description = "A user-defined pattern loaded from `aegis.toml`.")]
pub struct UserPattern {
    #[schemars(description = "Unique identifier for this pattern.")]
    pub id: String,
    #[schemars(description = "Semantic category (e.g. Filesystem, Database).")]
    pub category: Category,
    #[schemars(description = "Risk level assigned when this pattern matches.")]
    pub risk: RiskLevel,
    #[schemars(description = "Regex or literal pattern string.")]
    pub pattern: String,
    #[schemars(description = "Human-readable explanation of what this pattern detects.")]
    pub description: String,
    #[schemars(description = "Safer alternative command to suggest, if any.")]
    pub safe_alt: Option<String>,
    #[schemars(description = "Optional rationale for adding this pattern.")]
    pub justification: Option<String>,
}

impl From<UserPattern> for Pattern {
    fn from(user: UserPattern) -> Self {
        Pattern {
            id: Cow::Owned(user.id),
            category: user.category,
            risk: user.risk,
            pattern: Cow::Owned(user.pattern),
            description: Cow::Owned(user.description),
            safe_alt: user.safe_alt.map(Cow::Owned),
            justification: user.justification.map(Cow::Owned),
            source: PatternSource::Custom,
        }
    }
}

mod offset_datetime_option {
    use serde::{Deserialize, Deserializer, Serializer, de::Error as _};
    use time::{OffsetDateTime, format_description::well_known::Rfc3339};

    pub fn serialize<S>(value: &Option<OffsetDateTime>, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match value {
            Some(value) => serializer
                .serialize_some(&value.format(&Rfc3339).map_err(serde::ser::Error::custom)?),
            None => serializer.serialize_none(),
        }
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Option<OffsetDateTime>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = Option::<String>::deserialize(deserializer)?;
        value
            .map(|value| {
                OffsetDateTime::parse(&value, &Rfc3339).map_err(|error| {
                    D::Error::custom(format!("invalid RFC 3339 timestamp: {error}"))
                })
            })
            .transpose()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(description = "A structured allowlist rule with optional scope, expiry, and rationale.")]
pub struct AllowlistRule {
    #[schemars(description = "Command pattern to allow.")]
    pub pattern: String,
    #[schemars(description = "Optional working-directory scope.")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[schemars(description = "Optional user scope.")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    #[schemars(description = "Optional expiry timestamp (RFC 3339).")]
    #[serde(
        default,
        with = "offset_datetime_option",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Option<String>")]
    pub expires_at: Option<OffsetDateTime>,
    #[schemars(description = "Human-readable reason for allowing this pattern.")]
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(description = "A structured block rule with optional scope, expiry, and rationale.")]
pub struct BlockRule {
    #[schemars(description = "Command pattern to block.")]
    pub pattern: String,
    #[schemars(description = "Optional working-directory scope.")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[schemars(description = "Optional user scope.")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    #[schemars(description = "Optional expiry timestamp (RFC 3339).")]
    #[serde(
        default,
        with = "offset_datetime_option",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Option<String>")]
    pub expires_at: Option<OffsetDateTime>,
    #[schemars(description = "Human-readable reason for blocking this pattern.")]
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
#[schemars(description = "Audit log rotation and integrity configuration.")]
pub struct AuditConfig {
    #[schemars(description = "Enable automatic audit log rotation.")]
    pub rotation_enabled: bool,
    #[schemars(description = "Max audit file size in bytes before rotation.")]
    pub max_file_size_bytes: u64,
    #[schemars(description = "Number of rotated audit files to retain.")]
    pub retention_files: usize,
    #[schemars(description = "Compress rotated audit files with gzip.")]
    pub compress_rotated: bool,
    #[schemars(
        description = "Integrity chaining mode for corruption and inconsistent-edit checks."
    )]
    pub integrity_mode: AuditIntegrityMode,
}

impl Default for AuditConfig {
    fn default() -> Self {
        Self {
            rotation_enabled: false,
            max_file_size_bytes: 10 * 1024 * 1024,
            retention_files: 5,
            compress_rotated: true,
            integrity_mode: AuditIntegrityMode::ChainSha256,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(
    description = "A trusted global alias for the Language-aware analysis interpreter
registry — e.g. a wrapper script name that should be treated
as a stand-in for a canonical registry interpreter."
)]
pub struct TrustedAlias {
    #[schemars(description = "The alias program name as it appears in a command (e.g. `\"py\"`).")]
    pub alias: String,
    #[schemars(
        description = "The canonical registry program name it stands in for (e.g. `\"python3\"`)."
    )]
    pub canonical: String,
}

pub const LANGUAGE_ANALYSIS_SCRIPT_FILE_HARD_CEILING_BYTES: u64 = 1024 * 1024;

const LANGUAGE_ANALYSIS_SCRIPT_FILE_DEFAULT_BYTES: u64 = 256 * 1024;
pub const LANGUAGE_ANALYSIS_INLINE_SOURCE_MAX_BYTES: u64 = 16 * 1024;
pub const LANGUAGE_ANALYSIS_MAX_SCRIPT_FILES: u64 = 8;
pub const LANGUAGE_ANALYSIS_MAX_DEPTH: u64 = 8;
pub const LANGUAGE_ANALYSIS_MAX_TARGETS: u64 = 16;
pub const LANGUAGE_ANALYSIS_MAX_AGGREGATE_BYTES: u64 = 1024 * 1024;
pub const LANGUAGE_ANALYSIS_TIMEOUT_MS: u64 = 100;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
#[schemars(
    description = "Language-aware analysis script-file and trusted-alias budgets.

`script_file_limit_bytes` is bounded by
[`LANGUAGE_ANALYSIS_SCRIPT_FILE_HARD_CEILING_BYTES`] at every layer; project
config may additionally only lower it, never raise it. `trusted_aliases` is
a Global-layer-only concept (\"trusted global aliases only\") —
project-layer entries are dropped entirely rather than merged, since a
project must never be able to introduce a new trusted interpreter alias."
)]
pub struct LanguageAnalysisConfig {
    #[schemars(description = "Maximum bytes accepted from one inline source body.")]
    pub inline_source_limit_bytes: u64,
    #[schemars(description = "Maximum bytes read from a routed script file.")]
    pub script_file_limit_bytes: u64,
    #[schemars(description = "Maximum top-level script files inspected for one command.")]
    pub max_script_files: u64,
    #[schemars(description = "Maximum recursive analysis depth.")]
    pub max_depth: u64,
    #[schemars(description = "Maximum distinct top-level and recursive analysis targets.")]
    pub max_targets: u64,
    #[schemars(description = "Maximum aggregate source bytes across all accepted targets.")]
    pub max_aggregate_bytes: u64,
    #[schemars(description = "Total wall-clock budget for language analysis of one command.")]
    pub timeout_ms: u64,
    #[schemars(
        description = "Trusted global aliases mapping a wrapper program name to the canonical
registry interpreter it stands in for."
    )]
    pub trusted_aliases: Vec<TrustedAlias>,
}

impl Default for LanguageAnalysisConfig {
    fn default() -> Self {
        Self {
            inline_source_limit_bytes: LANGUAGE_ANALYSIS_INLINE_SOURCE_MAX_BYTES,
            script_file_limit_bytes: LANGUAGE_ANALYSIS_SCRIPT_FILE_DEFAULT_BYTES,
            max_script_files: LANGUAGE_ANALYSIS_MAX_SCRIPT_FILES,
            max_depth: LANGUAGE_ANALYSIS_MAX_DEPTH,
            max_targets: LANGUAGE_ANALYSIS_MAX_TARGETS,
            max_aggregate_bytes: LANGUAGE_ANALYSIS_MAX_AGGREGATE_BYTES,
            timeout_ms: LANGUAGE_ANALYSIS_TIMEOUT_MS,
            trusted_aliases: Vec::new(),
        }
    }
}

pub(crate) fn validate_trusted_aliases(aliases: &[TrustedAlias]) -> Result<()> {
    let mut seen_aliases = std::collections::HashSet::with_capacity(aliases.len());
    for entry in aliases {
        if entry.alias.trim().is_empty() || entry.canonical.trim().is_empty() {
            return Err(ConfigError::Config(
                "language_analysis.trusted_aliases entries must have non-empty alias and \
                 canonical fields"
                    .to_string(),
            ));
        }
        if entry.alias == entry.canonical {
            return Err(ConfigError::Config(format!(
                "language_analysis.trusted_aliases alias '{}' must not map a program to itself",
                entry.alias
            )));
        }
        if !seen_aliases.insert(entry.alias.as_str()) {
            return Err(ConfigError::Config(format!(
                "language_analysis.trusted_aliases contains a duplicate alias '{}'",
                entry.alias
            )));
        }
    }
    Ok(())
}

impl AegisConfig {
    pub(crate) fn invalid_policy_rule(&self) -> Option<(usize, ConfigError)> {
        validate_policy_rules(&self.rules).err()
    }
}

pub(crate) fn validate_policy_rules(
    rules: &[PolicyRule],
) -> std::result::Result<(), (usize, ConfigError)> {
    for (index, rule) in rules.iter().enumerate() {
        if rule.pattern.is_empty() {
            return Err((
                index,
                ConfigError::Config("pattern must not be empty".to_string()),
            ));
        }

        for example in &rule.match_examples {
            let tokens: Vec<&str> = example.split_whitespace().collect();
            if !policy_pattern_matches(&rule.pattern, &tokens) {
                return Err((
                    index,
                    ConfigError::Config(format!(
                        "match_example `{example}` does not match the rule pattern"
                    )),
                ));
            }
        }

        for example in &rule.not_match_examples {
            let tokens: Vec<&str> = example.split_whitespace().collect();
            if policy_pattern_matches(&rule.pattern, &tokens) {
                return Err((
                    index,
                    ConfigError::Config(format!(
                        "not_match_example `{example}` unexpectedly matches the rule pattern"
                    )),
                ));
            }
        }
    }
    Ok(())
}

pub fn policy_pattern_matches(pattern: &[PolicyPatternToken], cmd_tokens: &[&str]) -> bool {
    if pattern.is_empty() {
        return false;
    }
    if pattern.len() > cmd_tokens.len() {
        return false;
    }
    pattern
        .iter()
        .zip(cmd_tokens.iter())
        .all(|(pat, tok)| match pat {
            PolicyPatternToken::Single(s) => s == tok,
            PolicyPatternToken::Alts(alts) => alts.iter().any(|a| a == tok),
        })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayeredAllowlistRule {
    pub rule: AllowlistRule,
    pub source_layer: ConfigSourceLayer,
}

impl LayeredAllowlistRule {
    pub fn global(rule: AllowlistRule) -> Self {
        Self {
            rule,
            source_layer: ConfigSourceLayer::Global,
        }
    }

    pub fn project(rule: AllowlistRule) -> Self {
        Self {
            rule,
            source_layer: ConfigSourceLayer::Project,
        }
    }
}

impl From<AllowlistRule> for LayeredAllowlistRule {
    fn from(rule: AllowlistRule) -> Self {
        Self::project(rule)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayeredBlocklistRule {
    pub rule: BlockRule,
    pub source_layer: ConfigSourceLayer,
}

impl LayeredBlocklistRule {
    pub fn global(rule: BlockRule) -> Self {
        Self {
            rule,
            source_layer: ConfigSourceLayer::Global,
        }
    }

    pub fn project(rule: BlockRule) -> Self {
        Self {
            rule,
            source_layer: ConfigSourceLayer::Project,
        }
    }
}

impl From<BlockRule> for LayeredBlocklistRule {
    fn from(rule: BlockRule) -> Self {
        Self::project(rule)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        PolicyPatternToken, PolicyRule, PolicyRuleDecision, WhenClause, policy_pattern_matches,
        validate_policy_rules,
    };

    #[test]
    fn test_policy_rule_deserializes_with_single_tokens() {
        let toml = r#"
pattern  = ["git", "push"]
decision = "prompt"
"#;
        let rule: PolicyRule =
            toml::from_str(toml).expect("should deserialize policy rule with single tokens");

        assert_eq!(rule.pattern.len(), 2);
        assert_eq!(
            rule.pattern[0],
            PolicyPatternToken::Single("git".to_string())
        );
        assert_eq!(
            rule.pattern[1],
            PolicyPatternToken::Single("push".to_string())
        );
        assert_eq!(rule.decision, PolicyRuleDecision::Prompt);
    }

    #[test]
    fn test_policy_rule_deserializes_with_alts() {
        let toml = r#"
pattern  = ["git", "push", ["--force", "-f"]]
decision = "block"
"#;
        let rule: PolicyRule =
            toml::from_str(toml).expect("should deserialize policy rule with alts token");

        assert_eq!(rule.pattern.len(), 3);
        assert_eq!(
            rule.pattern[0],
            PolicyPatternToken::Single("git".to_string())
        );
        assert_eq!(
            rule.pattern[1],
            PolicyPatternToken::Single("push".to_string())
        );
        assert_eq!(
            rule.pattern[2],
            PolicyPatternToken::Alts(vec!["--force".to_string(), "-f".to_string()])
        );
        assert_eq!(rule.decision, PolicyRuleDecision::Block);
    }

    #[test]
    fn test_policy_rule_decision_variants() {
        let allow: PolicyRuleDecision =
            toml::from_str("decision = \"allow\"").expect("allow should deserialize");
        let prompt: PolicyRuleDecision =
            toml::from_str("decision = \"prompt\"").expect("prompt should deserialize");
        let block: PolicyRuleDecision =
            toml::from_str("decision = \"block\"").expect("block should deserialize");

        assert_eq!(allow, PolicyRuleDecision::Allow);
        assert_eq!(prompt, PolicyRuleDecision::Prompt);
        assert_eq!(block, PolicyRuleDecision::Block);
    }

    #[test]
    fn test_when_clause_deserializes() {
        let toml = r#"
env   = "CI"
value = "true"
then  = "allow"
"#;
        let when: WhenClause = toml::from_str(toml).expect("should deserialize WhenClause");

        assert_eq!(when.env, "CI");
        assert_eq!(when.value, "true");
        assert_eq!(when.then, PolicyRuleDecision::Allow);
    }

    #[test]
    fn test_policy_rule_requires_nonempty_pattern() {
        let toml = r#"
pattern  = []
decision = "block"
"#;
        let result: Result<PolicyRule, _> = toml::from_str(toml);
        match result {
            Err(_) => {}
            Ok(rule) => {
                let validation = validate_policy_rules(&[rule]);
                assert!(
                    validation.is_err(),
                    "empty pattern must be rejected by validate_policy_rules"
                );
            }
        }
    }

    fn single(s: &str) -> PolicyPatternToken {
        PolicyPatternToken::Single(s.to_string())
    }

    fn alts(v: &[&str]) -> PolicyPatternToken {
        PolicyPatternToken::Alts(v.iter().map(ToString::to_string).collect())
    }

    #[test]
    fn empty_pattern_never_matches() {
        assert!(!policy_pattern_matches(&[], &["git", "push"]));
    }

    #[test]
    fn pattern_longer_than_tokens_does_not_match() {
        assert!(!policy_pattern_matches(
            &[single("git"), single("push")],
            &["git"]
        ));
    }

    #[test]
    fn exact_prefix_matches() {
        assert!(policy_pattern_matches(
            &[single("git"), single("push")],
            &["git", "push", "origin", "main"]
        ));
    }

    #[test]
    fn exact_case_required_for_single_tokens() {
        assert!(!policy_pattern_matches(
            &[single("Git"), single("Push")],
            &["git", "push"]
        ));
        assert!(!policy_pattern_matches(
            &[single("git"), single("push")],
            &["Git", "Push"]
        ));
    }

    #[test]
    fn alts_matches_any_exact_alternative() {
        assert!(policy_pattern_matches(
            &[single("git"), single("push"), alts(&["--force", "-f"])],
            &["git", "push", "--force"]
        ));
        assert!(policy_pattern_matches(
            &[single("git"), single("push"), alts(&["--force", "-f"])],
            &["git", "push", "-f"]
        ));
    }

    #[test]
    fn alts_case_sensitive() {
        assert!(!policy_pattern_matches(
            &[single("git"), single("push"), alts(&["--force", "-f"])],
            &["git", "push", "--Force"]
        ));
    }
}
