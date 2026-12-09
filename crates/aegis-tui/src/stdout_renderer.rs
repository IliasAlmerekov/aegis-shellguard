use std::fs::OpenOptions;
use std::io::{self, BufRead, Write};

use aegis_explanation::{CommandExplanation, PolicyRationale};
use aegis_types::{Assessment, RiskLevel, SnapshotRecord};

use super::block_screen::{
    render_block, render_noninteractive_analysis_denial, render_noninteractive_denial,
    render_policy_block,
};
use super::confirm_screen::render_dialog;
use super::lineage::{Input, input_is_human_terminal, stdin_input};
use super::shared::PromptDecision;

#[derive(Clone, Copy)]
pub struct ConfirmationRequest<'a> {
    pub assessment: &'a Assessment,
    pub explanation: &'a CommandExplanation,
    pub snapshots: &'a [SnapshotRecord],
}

pub(crate) fn confirmation_due(assessment: &Assessment, explanation: &CommandExplanation) -> bool {
    !matches!(assessment.risk, RiskLevel::Safe | RiskLevel::Block)
        || matches!(
            explanation.policy.rationale,
            PolicyRationale::AnalysisConfirmationRequired
                | PolicyRationale::AnalysisOverrideRequired
        )
}

pub fn show_confirmation(
    assessment: &Assessment,
    explanation: &CommandExplanation,
    snapshots: &[SnapshotRecord],
) -> bool {
    matches!(
        show_confirmation_decision(assessment, explanation, snapshots),
        PromptDecision::Approve | PromptDecision::ApproveAlways
    )
}

pub fn show_confirmation_decision(
    assessment: &Assessment,
    explanation: &CommandExplanation,
    snapshots: &[SnapshotRecord],
) -> PromptDecision {
    let request = ConfirmationRequest {
        assessment,
        explanation,
        snapshots,
    };
    let input = stdin_input();
    let is_interactive = input_is_human_terminal(input, confirmation_due(assessment, explanation));
    if input == Input::ControllingTerminal
        && let Ok(tty) = OpenOptions::new().read(true).write(true).open("/dev/tty")
        && let Ok(tty_write) = tty.try_clone()
    {
        return show_confirmation_with_decision(
            request,
            is_interactive,
            &mut io::BufReader::new(tty),
            &mut { tty_write },
        );
    }
    show_confirmation_with_decision(
        request,
        is_interactive && input == Input::Stdin,
        &mut io::stdin().lock(),
        &mut io::stderr(),
    )
}

pub fn show_policy_block(assessment: &Assessment, explanation: &CommandExplanation) {
    let mut stderr = io::stderr();
    render_policy_block(assessment, explanation, &mut stderr);
}

pub fn show_confirmation_with_input<R: BufRead, W: Write>(
    request: ConfirmationRequest<'_>,
    is_interactive: bool,
    input: &mut R,
    output: &mut W,
) -> bool {
    matches!(
        show_confirmation_with_decision(request, is_interactive, input, output),
        PromptDecision::Approve | PromptDecision::ApproveAlways
    )
}

pub fn show_confirmation_with_decision<R: BufRead, W: Write>(
    request: ConfirmationRequest<'_>,
    is_interactive: bool,
    input: &mut R,
    output: &mut W,
) -> PromptDecision {
    let ConfirmationRequest {
        assessment,
        explanation,
        snapshots,
    } = request;
    let known_risk = matches!(
        assessment.risk,
        RiskLevel::Safe | RiskLevel::Warn | RiskLevel::Danger | RiskLevel::Block
    );
    if known_risk && explanation.policy.rationale == PolicyRationale::AnalysisConfirmationRequired {
        if !is_interactive {
            render_noninteractive_analysis_denial(assessment, explanation, output);
            return PromptDecision::Deny;
        }

        super::confirm_screen::render_dialog(assessment, explanation, snapshots, output);
        return super::confirm_screen::prompt_analysis_confirmation(input, output);
    }

    if known_risk && explanation.policy.rationale == PolicyRationale::AnalysisOverrideRequired {
        if !is_interactive {
            render_noninteractive_analysis_denial(assessment, explanation, output);
            return PromptDecision::Deny;
        }

        super::confirm_screen::render_dialog(assessment, explanation, snapshots, output);
        return super::confirm_screen::prompt_analysis_override(input, output);
    }

    let no_snapshot = explanation.context.no_rollback_disclosure.is_some();
    if let Some(disclosure) = &explanation.context.no_rollback_disclosure {
        let _ = writeln!(output, "{disclosure}");
    }

    match assessment.risk {
        RiskLevel::Block => {
            render_block(assessment, explanation, output);
            PromptDecision::Deny
        }
        RiskLevel::Danger | RiskLevel::Warn if !is_interactive => {
            render_noninteractive_denial(assessment, explanation, output);
            PromptDecision::Deny
        }
        RiskLevel::Danger => {
            render_dialog(assessment, explanation, snapshots, output);
            super::confirm_screen::prompt_danger_with_always(
                input,
                output,
                !explanation.context.recovery_opt_out,
                no_snapshot,
            )
        }
        RiskLevel::Warn => {
            render_dialog(assessment, explanation, snapshots, output);
            super::confirm_screen::prompt_warn_with_always(
                input,
                output,
                !explanation.context.recovery_opt_out,
            )
        }
        RiskLevel::Safe => PromptDecision::Approve,
        _ => {
            render_block(assessment, explanation, output);
            PromptDecision::Deny
        }
    }
}
