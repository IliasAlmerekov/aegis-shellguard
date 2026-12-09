use std::env;
use std::io::IsTerminal;

use tokio::runtime::Handle;

use aegis::planning::{
    CwdState, InterceptionPlan, PlanningOutcome, PreparedPlanner, SetupFailurePlan, prepare_planner,
};
use aegis::runtime_gate::is_ci_environment;
use aegis::toggle;
use aegis_policy::ExecutionTransport;

use crate::shell_compat::{self, ShellLaunchOptions};
use crate::{CommandOutputFormat, EXIT_INTERNAL, OutputVerbosity};

pub(crate) fn run_shell_wrapper(
    cmd: &str,
    output: CommandOutputFormat,
    verbosity: OutputVerbosity,
    handle: &Handle,
    launch: &ShellLaunchOptions,
) -> i32 {
    let in_ci = is_ci_environment();
    if !in_ci {
        let toggle_state = match toggle::status() {
            Ok(state) => state,
            Err(err) => {
                err!("error: failed to read toggle state: {err}");
                return EXIT_INTERNAL;
            }
        };

        if matches!(toggle_state, toggle::ToggleState::Disabled)
            && matches!(output, CommandOutputFormat::Text)
        {
            return shell_compat::exec_command(cmd, launch);
        }
    }

    let mut prepared = prepare_planner(verbosity.is_verbose(), handle.clone());
    if let PreparedPlanner::Ready(context) = &mut prepared {
        context.set_no_terminal(aegis_tui::run_has_no_terminal());
    }
    let cwd_state = match env::current_dir() {
        Ok(path) => CwdState::Resolved(path),
        Err(_) => CwdState::Unavailable,
    };
    let transport = match output {
        CommandOutputFormat::Text => ExecutionTransport::Shell,
        CommandOutputFormat::Json => ExecutionTransport::Evaluation,
    };
    let outcome = handle.block_on(prepared.plan_async(aegis::planning::PlanningRequest {
        command: cmd,
        cwd_state,
        transport,
        ci_detected: in_ci,
    }));

    if verbosity.is_verbose() && matches!(output, CommandOutputFormat::Text) {
        if in_ci && let PreparedPlanner::Ready(context) = &prepared {
            err!(
                "ci: detected CI environment, ci_policy={:?}",
                context.config().ci_policy
            );
        }
        if let PlanningOutcome::Planned(plan) = &outcome {
            plan.log_scan();
        }
    }

    if matches!(output, CommandOutputFormat::Json) {
        return render_json_outcome(&prepared, &outcome);
    }

    run_shell_text_outcome(handle, cmd, &prepared, outcome, launch)
}

fn report_setup_failure(plan: &SetupFailurePlan) -> i32 {
    err!("{}", plan.user_message());
    if plan.is_config_fault() {
        err!("error: Fix or remove the invalid config file and try again.");
    }
    EXIT_INTERNAL
}

fn render_json_outcome(prepared: &PreparedPlanner, outcome: &PlanningOutcome) -> i32 {
    match outcome {
        PlanningOutcome::SetupFailure(plan) => report_setup_failure(plan),
        PlanningOutcome::Planned(plan) => match prepared {
            PreparedPlanner::Ready(context) => {
                emit_policy_evaluation_json(plan, context.config().ci_policy)
            }
            PreparedPlanner::SetupFailure(_) => EXIT_INTERNAL,
        },
    }
}

fn run_shell_text_outcome(
    handle: &Handle,
    cmd: &str,
    prepared: &PreparedPlanner,
    outcome: PlanningOutcome,
    launch: &ShellLaunchOptions,
) -> i32 {
    let exit_code = match outcome {
        PlanningOutcome::SetupFailure(plan) => report_setup_failure(&plan),
        PlanningOutcome::Planned(plan) => match prepared {
            PreparedPlanner::Ready(context) => {
                crate::execution::run_planned_shell_command(handle, cmd, context, &plan, launch)
            }
            PreparedPlanner::SetupFailure(failure) => report_setup_failure(failure),
        },
    };

    maybe_offer_update_notice();

    exit_code
}

fn maybe_offer_update_notice() {
    if is_ci_environment() || !std::io::stdout().is_terminal() {
        return;
    }
    let _ = aegis::update::maybe_render_notice(env!("CARGO_PKG_VERSION"));
    aegis::update::maybe_spawn_background_check();
}

fn emit_policy_evaluation_json(plan: &InterceptionPlan, ci_policy: aegis_types::CiPolicy) -> i32 {
    match plan.evaluation_json(ci_policy) {
        Ok(json) => {
            out!("{json}");
            plan.evaluation_exit_code()
        }
        Err(err) => {
            err!("error: failed to serialize policy evaluation output: {err}");
            EXIT_INTERNAL
        }
    }
}
