use std::borrow::Cow;

use serde::{Deserialize, Serialize};

use crate::RiskLevel;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PatternSource {
    Builtin,
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[schemars(description = "Which class of operation the pattern guards against.")]
pub enum Category {
    #[schemars(description = "File system operations (delete, overwrite, chmod, etc.).")]
    Filesystem,
    #[schemars(description = "Git history rewrite operations.")]
    Git,
    #[schemars(description = "Database DDL/DML operations.")]
    Database,
    #[schemars(description = "Cloud-provider resource mutations.")]
    Cloud,
    #[schemars(description = "Docker container and image management.")]
    Docker,
    #[schemars(description = "Process and system-level operations.")]
    Process,
    #[schemars(description = "Package manager operations.")]
    Package,
    #[schemars(description = "Aegis' own enforcement state and installed integration points.")]
    Aegis,
}

impl Pattern {
    #[must_use]
    pub fn irreversible_external_effect(&self) -> bool {
        self.risk >= RiskLevel::Warn
            && (matches!(
                self.category,
                Category::Cloud | Category::Database | Category::Aegis
            ) || matches!(&*self.id, "GIT-003" | "GIT-009" | "PKG-006" | "PKG-007"))
    }
}

pub type PrefixPattern = Vec<PatternToken>;

#[derive(Debug, Clone, PartialEq)]
pub enum PatternToken {
    Single(Cow<'static, str>),
    Alts(Vec<Cow<'static, str>>),
    Any,
    AnyStar,
    ShortFlag {
        short: char,
        long: &'static [&'static str],
    },
}

#[derive(Debug, Clone)]
pub struct Pattern {
    pub id: Cow<'static, str>,
    pub category: Category,
    pub risk: RiskLevel,
    pub pattern: Cow<'static, str>,
    pub description: Cow<'static, str>,
    pub safe_alt: Option<Cow<'static, str>>,
    pub justification: Option<Cow<'static, str>>,
    pub source: PatternSource,
}

#[cfg(test)]
mod tests {
    use super::{Category, Pattern, PatternSource};
    use crate::RiskLevel;

    fn pattern(id: &'static str, category: Category, risk: RiskLevel) -> Pattern {
        Pattern {
            id: id.into(),
            category,
            risk,
            pattern: "".into(),
            description: "test".into(),
            safe_alt: None,
            justification: None,
            source: PatternSource::Builtin,
        }
    }

    #[test]
    fn marked_category_is_an_irreversible_external_effect_from_warn_up() {
        for category in [Category::Cloud, Category::Database, Category::Aegis] {
            assert!(!pattern("TEST-001", category, RiskLevel::Safe).irreversible_external_effect());
            assert!(pattern("TEST-001", category, RiskLevel::Warn).irreversible_external_effect());
            assert!(
                pattern("TEST-001", category, RiskLevel::Danger).irreversible_external_effect()
            );
        }
    }

    #[test]
    fn marked_id_is_an_irreversible_external_effect_in_an_unmarked_category() {
        for id in ["GIT-003", "GIT-009", "PKG-006", "PKG-007"] {
            assert!(!pattern(id, Category::Git, RiskLevel::Safe).irreversible_external_effect());
            assert!(pattern(id, Category::Git, RiskLevel::Warn).irreversible_external_effect());
            assert!(pattern(id, Category::Git, RiskLevel::Danger).irreversible_external_effect());
        }
    }

    #[test]
    fn unmarked_category_and_id_is_not_an_irreversible_external_effect() {
        for category in [
            Category::Filesystem,
            Category::Git,
            Category::Docker,
            Category::Process,
            Category::Package,
        ] {
            for risk in [RiskLevel::Safe, RiskLevel::Warn, RiskLevel::Danger] {
                assert!(!pattern("TEST-001", category, risk).irreversible_external_effect());
            }
        }
    }
}
