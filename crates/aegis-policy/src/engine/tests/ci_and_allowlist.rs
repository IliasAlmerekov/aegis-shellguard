use super::*;

#[test]
fn ci_policy_block_blocks_non_safe_risks_and_spares_safe_in_ci() {
    for (risk, expected) in [
        (RiskLevel::Warn, PolicyAction::Block),
        (RiskLevel::Danger, PolicyAction::Block),
        (RiskLevel::Block, PolicyAction::Block),
        (RiskLevel::Safe, PolicyAction::AutoApprove),
    ] {
        let action = evaluate(EvalInput {
            risk,
            mode: Mode::Protect,
            ci_detected: true,
            ci_policy: CiPolicy::Block,
            blocklist_matched: false,
            allowlist_matched: false,
            allowlist_override_level: AllowlistOverrideLevel::Never,
            snapshot_policy: SnapshotPolicy::Selective,
            applicable_snapshot_plugins: &[],
        })
        .decision;
        assert_eq!(action, expected, "{risk:?}");
    }
}

#[test]
fn safe_command_autoapproves_regardless_of_ci_state_or_policy() {
    for (ci_detected, ci_policy) in [
        (true, CiPolicy::Allow),
        (false, CiPolicy::Allow),
        (false, CiPolicy::Block),
    ] {
        let action = evaluate(EvalInput {
            risk: RiskLevel::Safe,
            mode: Mode::Protect,
            ci_detected,
            ci_policy,
            blocklist_matched: false,
            allowlist_matched: false,
            allowlist_override_level: AllowlistOverrideLevel::Never,
            snapshot_policy: SnapshotPolicy::Selective,
            applicable_snapshot_plugins: &[],
        })
        .decision;
        assert_eq!(action, PolicyAction::AutoApprove);
    }
}

#[test]
fn strict_allowlisted_warn_follows_override_level() {
    for (level, expected) in [
        (AllowlistOverrideLevel::Warn, PolicyAction::AutoApprove),
        (AllowlistOverrideLevel::Never, PolicyAction::Block),
    ] {
        let action = evaluate(EvalInput {
            risk: RiskLevel::Warn,
            mode: Mode::Strict,
            ci_detected: false,
            ci_policy: CiPolicy::Allow,
            blocklist_matched: false,
            allowlist_matched: true,
            allowlist_override_level: level,
            snapshot_policy: SnapshotPolicy::Selective,
            applicable_snapshot_plugins: &[],
        })
        .decision;
        assert_eq!(action, expected, "{level:?}");
    }
}
