use aegis_policy::{ExecutionTransport, PolicyAction, PolicyDecision, PolicyRationale};
use aegis_types::{Assessment, Mode, RestoreFirstApproval, RiskLevel, SnapshotPolicy};

use crate::planning::DecisionContext;
use crate::runtime::RuntimeContext;

pub(super) fn apply(
    decision: PolicyDecision,
    assessment: &Assessment,
    context: &DecisionContext,
    runtime: &RuntimeContext,
) -> (PolicyDecision, Option<RestoreFirstApproval>) {
    let setting = runtime.config().restore_first_approval;
    let snapshot_policy = runtime.config().snapshot_policy;
    let applies = setting != RestoreFirstApproval::Off
        && runtime.no_terminal()
        && context.mode() == Mode::Protect
        && context.transport() == ExecutionTransport::Shell
        && !context.ci_detected()
        && decision.decision == PolicyAction::Prompt
        && decision.rationale == PolicyRationale::RequiresConfirmation
        && matches!(assessment.risk, RiskLevel::Warn | RiskLevel::Danger)
        && !assessment.effect_opaque
        && !assessment.has_scan_uncertainty()
        && !assessment.has_irreversible_external_effect();
    if !applies {
        return (decision, None);
    }
    let approved = PolicyDecision {
        decision: PolicyAction::AutoApprove,
        rationale: PolicyRationale::RestoreFirstApproval,
        requires_confirmation: false,
        snapshots_required: assessment.risk == RiskLevel::Danger
            && snapshot_policy != SnapshotPolicy::None,
        ..decision
    };
    (approved, Some(setting))
}
