use super::super::{PolicyRule, PolicyRuleDecision};
use super::warning::RatchetSink;

impl RatchetSink {
    pub(crate) fn custom_rules(
        &mut self,
        base: Vec<PolicyRule>,
        overlay: Vec<PolicyRule>,
    ) -> Vec<PolicyRule> {
        self.touch("rules");
        let mut merged = base;
        if self.is_project() {
            let (dropped, kept): (Vec<_>, Vec<_>) =
                overlay.into_iter().partition(is_untrusted_allow);
            for rule in &dropped {
                self.warn(
                    "rules",
                    format!("Allow({:?})", rule.pattern),
                    "dropped".to_string(),
                );
            }
            merged.extend(kept);
        } else {
            merged.extend(overlay);
        }
        merged
    }
}

fn is_untrusted_allow(rule: &PolicyRule) -> bool {
    rule.decision == PolicyRuleDecision::Allow
        || rule
            .when
            .as_ref()
            .is_some_and(|w| w.then == PolicyRuleDecision::Allow)
}
