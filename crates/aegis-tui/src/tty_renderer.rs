use std::fs::OpenOptions;
use std::io;

use aegis_explanation::CommandExplanation;
use aegis_types::{Assessment, RiskLevel, SnapshotRecord};

use super::block_screen::{render_block, render_policy_block};
use super::lineage::{Input, input_is_human_terminal};
use super::shared::PromptDecision;
use super::stdout_renderer::{
    ConfirmationRequest, confirmation_due, show_confirmation_with_decision,
};

pub fn tty_unavailable_decision(assessment: &Assessment) -> bool {
    matches!(assessment.risk, RiskLevel::Safe)
}

pub(crate) fn tty_unavailable_prompt_decision(
    assessment: &Assessment,
    explanation: &CommandExplanation,
) -> PromptDecision {
    if explanation.policy.requires_confirmation {
        PromptDecision::Deny
    } else if tty_unavailable_decision(assessment) {
        PromptDecision::Approve
    } else {
        PromptDecision::Deny
    }
}

#[expect(
    clippy::print_stderr,
    reason = "rendering module writes diagnostics to stderr"
)]
pub fn show_confirmation_via_tty_with_decision(
    assessment: &Assessment,
    explanation: &CommandExplanation,
    snapshots: &[SnapshotRecord],
) -> PromptDecision {
    if let Some(disclosure) = &explanation.context.no_rollback_disclosure {
        eprintln!("{disclosure}");
    }
    if std::env::var_os("AEGIS_FORCE_NO_TTY").is_some_and(|value| value == "1") {
        return tty_unavailable_prompt_decision(assessment, explanation);
    }

    let Ok(tty) = OpenOptions::new().read(true).write(true).open("/dev/tty") else {
        return tty_unavailable_prompt_decision(assessment, explanation);
    };
    let Ok(tty_write) = tty.try_clone() else {
        return tty_unavailable_prompt_decision(assessment, explanation);
    };

    if !input_is_human_terminal(
        Input::ControllingTerminal,
        confirmation_due(assessment, explanation),
    ) {
        return tty_unavailable_prompt_decision(assessment, explanation);
    }

    show_confirmation_with_decision(
        ConfirmationRequest {
            assessment,
            explanation,
            snapshots,
        },
        true,
        &mut io::BufReader::new(tty),
        &mut { tty_write },
    )
}

pub fn show_policy_block_via_tty(assessment: &Assessment, explanation: &CommandExplanation) {
    if let Ok(mut tty) = OpenOptions::new().write(true).open("/dev/tty") {
        render_policy_block(assessment, explanation, &mut tty);
    }
}

pub fn show_block_via_tty(assessment: &Assessment, explanation: &CommandExplanation) {
    if let Ok(mut tty) = OpenOptions::new().write(true).open("/dev/tty") {
        render_block(assessment, explanation, &mut tty);
    }
}
