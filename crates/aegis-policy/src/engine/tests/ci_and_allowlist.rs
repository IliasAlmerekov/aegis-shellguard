use super::*;

#[test]
fn ci_policy_block_blocks_non_safe_risks_and_spares_safe_in_ci() {
    for (risk, expected) in [
        (RiskLevel::Warn, PolicyAction::Block),
        (RiskLevel::Danger, PolicyAction::Block),
        (RiskLevel::Block, PolicyAction::Block),
        (RiskLevel::Safe, PolicyAction::AutoApprove),
    ] {
        let action = evaluate(&EvalInput {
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
        let action = evaluate(&EvalInput {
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
        let action = evaluate(&EvalInput {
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

#[test]
fn protect_analysis_confirmation_requires_both_ci_detected_and_ci_policy_block() {
    let assessment = degraded_language_aware_assessment(RiskLevel::Safe);
    for (ci_detected, ci_policy) in [(true, CiPolicy::Allow), (false, CiPolicy::Block)] {
        let decision = evaluate_policy(PolicyInput {
            assessment: &assessment,
            mode: Mode::Protect,
            ci_state: PolicyCiState {
                detected: ci_detected,
            },
            allowlist: PolicyAllowlistResult { matched: false },
            blocklist: PolicyBlocklistResult { matched: false },
            config_flags: PolicyConfigFlags {
                ci_policy,
                allowlist_override_level: AllowlistOverrideLevel::Never,
                snapshot_policy: SnapshotPolicy::None,
            },
            execution_context: PolicyExecutionContext {
                transport: ExecutionTransport::Shell,
                applicable_snapshot_plugins: &[],
            },
            rules: PolicyRulesResult::default(),
        });
        assert_decision(
            decision,
            PolicyAction::Prompt,
            PolicyRationale::AnalysisConfirmationRequired,
            true,
            false,
        );
    }
}

#[test]
fn protect_safe_command_with_not_applicable_or_clean_complete_analysis_auto_approves() {
    for status in [
        aegis_types::AnalysisStatus::NotApplicable,
        aegis_types::AnalysisStatus::Complete,
    ] {
        let assessment = Assessment {
            analysis: Some(aegis_types::AnalysisSummary {
                status,
                degradation_reasons: Vec::new(),
            }),
            ..assessment(RiskLevel::Safe)
        };
        let decision = evaluate_policy(PolicyInput {
            assessment: &assessment,
            mode: Mode::Protect,
            ci_state: PolicyCiState { detected: false },
            allowlist: PolicyAllowlistResult { matched: false },
            blocklist: PolicyBlocklistResult { matched: false },
            config_flags: PolicyConfigFlags {
                ci_policy: CiPolicy::Allow,
                allowlist_override_level: AllowlistOverrideLevel::Never,
                snapshot_policy: SnapshotPolicy::None,
            },
            execution_context: PolicyExecutionContext {
                transport: ExecutionTransport::Shell,
                applicable_snapshot_plugins: &[],
            },
            rules: PolicyRulesResult::default(),
        });
        assert_decision(
            decision,
            PolicyAction::AutoApprove,
            PolicyRationale::SafeCommand,
            false,
            false,
        );
    }
}

#[test]
fn strict_regex_only_danger_match_stays_blocked() {
    let regex_match = MatchResult {
        pattern: Arc::new(Pattern {
            id: Cow::Borrowed("FS-001"),
            category: Category::Filesystem,
            risk: RiskLevel::Danger,
            pattern: Cow::Borrowed("rm -rf"),
            description: Cow::Borrowed("recursive force delete"),
            safe_alt: None,
            justification: None,
            source: PatternSource::Builtin,
        }),
        matched_text: "rm -rf /tmp/foo".to_string(),
        highlight_range: None,
        evidence: MatchEvidence::RegexPattern {
            source: DetectionSource::Builtin,
        },
    };
    let assessment = Assessment {
        matched: vec![regex_match],
        ..assessment(RiskLevel::Danger)
    };
    let decision = evaluate_policy(PolicyInput {
        assessment: &assessment,
        mode: Mode::Strict,
        ci_state: PolicyCiState { detected: false },
        allowlist: PolicyAllowlistResult { matched: false },
        blocklist: PolicyBlocklistResult { matched: false },
        config_flags: PolicyConfigFlags {
            ci_policy: CiPolicy::Allow,
            allowlist_override_level: AllowlistOverrideLevel::Never,
            snapshot_policy: SnapshotPolicy::None,
        },
        execution_context: PolicyExecutionContext {
            transport: ExecutionTransport::Shell,
            applicable_snapshot_plugins: &[],
        },
        rules: PolicyRulesResult::default(),
    });
    assert_decision(
        decision,
        PolicyAction::Block,
        PolicyRationale::StrictPolicy,
        false,
        false,
    );
}
