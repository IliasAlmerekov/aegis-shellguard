use super::super::{PolicyRule, PolicyRuleDecision, SnapshotPolicy};

pub(crate) fn provider_enabled(policy: SnapshotPolicy, auto_snapshot_flag: bool) -> bool {
    policy != SnapshotPolicy::None && (policy == SnapshotPolicy::Full || auto_snapshot_flag)
}

pub(crate) fn is_untrusted_allow(rule: &PolicyRule) -> bool {
    rule.decision == PolicyRuleDecision::Allow
        || rule
            .when
            .as_ref()
            .is_some_and(|w| w.then == PolicyRuleDecision::Allow)
}
