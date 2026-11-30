use aegis::error::AegisError;
use aegis::explanation::CommandExplanation;
use aegis::planning::disposition::{DispositionOutput, RecoveryGate, persist_allow_rule};
use aegis::planning::{InterceptionPlan, PreparedPlanner};
use aegis::runtime::{
    AuditWriteOptions, PreparedShellCommand, SandboxFailure, setup_failed_message,
};
use aegis_snapshot::SnapshotCoverage;
use aegis_tui::{ExecutionRenderer, PromptDecision, RecoveryPromptDecision, TerminalRenderer};
use aegis_types::{Assessment, Decision, RecoveryDegradation, SandboxStatus, SnapshotRecord};
use tokio::runtime::Handle;

use crate::shell_compat::{ShellLaunchOptions, shell_command};
use crate::{EXIT_BLOCKED, EXIT_DENIED, EXIT_INTERNAL};

struct ShellOutput<'a, R>(&'a R);

impl<R: ExecutionRenderer> DispositionOutput for ShellOutput<'_, R> {
    fn confirm(
        &mut self,
        assessment: &Assessment,
        explanation: &CommandExplanation,
    ) -> PromptDecision {
        self.0.show_confirmation(assessment, explanation, &[])
    }

    fn recovery_override(&mut self, degradation: RecoveryDegradation) -> RecoveryPromptDecision {
        self.0.show_recovery_override(degradation)
    }

    fn show_policy_block(&mut self, assessment: &Assessment, explanation: &CommandExplanation) {
        self.0.show_policy_block(assessment, explanation);
    }

    fn show_intrinsic_block(&mut self, assessment: &Assessment, explanation: &CommandExplanation) {
        self.0.show_intrinsic_block(assessment, explanation, &[]);
    }

    fn warn(&mut self, message: &str) {
        self.0.warn(message);
    }

    fn persist_allow(&mut self, cmd: &str, cwd: &std::path::Path) {
        persist_allow_rule(cmd, cwd);
    }
}

struct ShellRun<'a, R> {
    handle: &'a Handle,
    cmd: &'a str,
    prepared: &'a PreparedPlanner,
    plan: &'a InterceptionPlan,
    launch: &'a ShellLaunchOptions,
    renderer: &'a R,
}

pub(crate) fn run_planned_shell_command(
    handle: &Handle,
    cmd: &str,
    prepared: &PreparedPlanner,
    plan: &InterceptionPlan,
    launch: &ShellLaunchOptions,
) -> i32 {
    run_planned_shell_command_with_renderer(handle, cmd, prepared, plan, launch, &TerminalRenderer)
}

pub(crate) fn run_planned_shell_command_with_renderer<R: ExecutionRenderer>(
    handle: &Handle,
    cmd: &str,
    prepared: &PreparedPlanner,
    plan: &InterceptionPlan,
    launch: &ShellLaunchOptions,
    renderer: &R,
) -> i32 {
    ShellRun {
        handle,
        cmd,
        prepared,
        plan,
        launch,
        renderer,
    }
    .run()
}

impl<R: ExecutionRenderer> ShellRun<'_, R> {
    fn run(&self) -> i32 {
        let verdict = self.plan.decide(self.cmd, &mut ShellOutput(self.renderer));
        match verdict.decision {
            Decision::Denied => self.refuse(Decision::Denied, EXIT_DENIED),
            Decision::Blocked => self.refuse(Decision::Blocked, EXIT_BLOCKED),
            _ => self.execute(verdict),
        }
    }

    fn sandbox_status(&self) -> SandboxStatus {
        match self.prepared {
            PreparedPlanner::Ready(context) => context.sandbox_status_before_preparation(),
            PreparedPlanner::SetupFailure(_) => SandboxStatus::NotConfigured,
        }
    }

    fn refuse(&self, decision: Decision, exit_code: i32) -> i32 {
        let status = self.sandbox_status();
        match self.audit(decision, &[], self.plan.audit_options(status)) {
            Ok(()) => exit_code,
            Err(err) => {
                err!("error: failed to write audit log: {err}");
                EXIT_INTERNAL
            }
        }
    }

    fn execute(&self, verdict: aegis::planning::disposition::Verdict) -> i32 {
        let coverage = self.create_snapshots();
        let gate = self.plan.recovery_gate(
            self.cmd,
            &coverage,
            verdict,
            &mut ShellOutput(self.renderer),
        );
        match gate {
            RecoveryGate::Deny(degradation) => {
                let status = self.sandbox_status();
                match self.audit_covered(Decision::Denied, &coverage, Some(degradation), status) {
                    Ok(()) => EXIT_DENIED,
                    Err(err) => {
                        err!("error: failed to write audit log: {err}");
                        EXIT_INTERNAL
                    }
                }
            }
            RecoveryGate::Run {
                decision,
                degradation,
            } => complete_shell_execution(
                decision,
                &mut ShellPath {
                    run: self,
                    coverage: &coverage,
                    degradation,
                },
            ),
        }
    }

    fn audit_covered(
        &self,
        decision: Decision,
        coverage: &SnapshotCoverage,
        degradation: Option<RecoveryDegradation>,
        status: SandboxStatus,
    ) -> Result<(), AegisError> {
        let attempts = coverage.snapshot_attempts();
        let options = AuditWriteOptions {
            snapshot_attempts: &attempts,
            recovery_degradation: degradation,
            ..self.plan.audit_options(status)
        };
        self.audit(decision, &coverage.records, options)
    }

    fn audit(
        &self,
        decision: Decision,
        snapshots: &[SnapshotRecord],
        options: AuditWriteOptions<'_>,
    ) -> Result<(), AegisError> {
        match self.prepared {
            PreparedPlanner::Ready(context) => self
                .plan
                .append_audit(context, decision, snapshots, options),
            PreparedPlanner::SetupFailure(_) => Ok(()),
        }
    }

    fn create_snapshots(&self) -> SnapshotCoverage {
        let (PreparedPlanner::Ready(context), Some(request)) =
            (self.prepared, self.plan.snapshot_request())
        else {
            return SnapshotCoverage::default();
        };
        self.handle
            .block_on(context.create_snapshots_for_plan_async(
                request.cwd,
                request.command,
                request.git_targets.process_cwd,
                request.git_targets.resolved_paths(),
            ))
    }
}

struct ShellPath<'a, R> {
    run: &'a ShellRun<'a, R>,
    coverage: &'a SnapshotCoverage,
    degradation: Option<RecoveryDegradation>,
}

trait ShellLifecycle {
    type Prepared;
    type Running;
    type AuditError: std::fmt::Display;

    fn prepare(&mut self) -> Result<(Self::Prepared, SandboxStatus), aegis_sandbox::SandboxError>;
    fn append_audit(
        &mut self,
        decision: Decision,
        status: SandboxStatus,
    ) -> Result<(), Self::AuditError>;
    fn execute(
        &mut self,
        prepared: Self::Prepared,
    ) -> Result<(Self::Running, SandboxStatus), aegis_sandbox::SandboxError>;
    fn wait(&mut self, running: Self::Running) -> i32;
    fn report_error(&mut self, message: &str);
    fn unavailable_message(&self) -> &'static str;
}

impl<R: ExecutionRenderer> ShellLifecycle for ShellPath<'_, R> {
    type Prepared = aegis::runtime::PreparedShellCommand;
    type Running = aegis_sandbox::ReportedSandboxChild;
    type AuditError = AegisError;

    fn prepare(&mut self) -> Result<(Self::Prepared, SandboxStatus), aegis_sandbox::SandboxError> {
        let (shell, args) = shell_command(self.run.cmd, self.run.launch);
        match self.run.prepared {
            PreparedPlanner::Ready(context) => context.prepare_shell(&shell, &args),
            PreparedPlanner::SetupFailure(_) => Ok((
                PreparedShellCommand::direct(&shell, &args),
                SandboxStatus::NotConfigured,
            )),
        }
    }

    fn append_audit(
        &mut self,
        decision: Decision,
        status: SandboxStatus,
    ) -> Result<(), AegisError> {
        self.run
            .audit_covered(decision, self.coverage, self.degradation, status)
    }

    fn execute(
        &mut self,
        prepared: Self::Prepared,
    ) -> Result<(Self::Running, SandboxStatus), aegis_sandbox::SandboxError> {
        prepared.spawn()
    }

    fn wait(&mut self, running: Self::Running) -> i32 {
        crate::shell_compat::wait_for_child(running)
    }

    fn report_error(&mut self, message: &str) {
        self.run.renderer.report_error(message);
    }

    fn unavailable_message(&self) -> &'static str {
        aegis::runtime::sandbox_unavailable_code_and_message(
            aegis_sandbox::wsl1_unavailable(),
            aegis_sandbox::apparmor_userns_restricted(),
        )
        .1
    }
}

fn complete_shell_execution(decision: Decision, lifecycle: &mut impl ShellLifecycle) -> i32 {
    match lifecycle.prepare() {
        Ok((command, prep_status)) => {
            let needs_inner_report =
                cfg!(target_os = "linux") && prep_status == SandboxStatus::Active;
            if !needs_inner_report {
                if let Err(err) = lifecycle.append_audit(decision, prep_status) {
                    lifecycle.report_error(&format!("failed to write audit log: {err}"));
                    return EXIT_INTERNAL;
                }
                return match lifecycle.execute(command) {
                    Ok((child, _)) => lifecycle.wait(child),
                    Err(err) => {
                        lifecycle.report_error(&setup_failed_message(&err));
                        EXIT_INTERNAL
                    }
                };
            }

            match lifecycle.execute(command) {
                Ok((child, actual_status)) => {
                    if actual_status == SandboxStatus::NotAttempted {
                        if let Err(err) = lifecycle.append_audit(Decision::Blocked, actual_status) {
                            lifecycle.report_error(&format!("failed to write audit log: {err}"));
                            return EXIT_INTERNAL;
                        }
                        let _ = lifecycle.wait(child);
                        lifecycle.report_error(&setup_failed_message(
                            &"inner sandbox wrapper did not report status",
                        ));
                        return EXIT_INTERNAL;
                    }
                    if let Err(err) = lifecycle.append_audit(decision, actual_status) {
                        lifecycle.report_error(&format!("failed to write audit log: {err}"));
                        return EXIT_INTERNAL;
                    }
                    lifecycle.wait(child)
                }
                Err(err) => {
                    if let Err(audit_err) =
                        lifecycle.append_audit(Decision::Blocked, SandboxStatus::NotAttempted)
                    {
                        lifecycle.report_error(&format!("failed to write audit log: {audit_err}"));
                        return EXIT_INTERNAL;
                    }
                    lifecycle.report_error(&setup_failed_message(&err));
                    EXIT_INTERNAL
                }
            }
        }
        Err(err) => match SandboxFailure::record(&err, |decision, status| {
            lifecycle.append_audit(decision, status)
        }) {
            Ok(failure) => {
                lifecycle.report_error(&failure.message(|| lifecycle.unavailable_message()));
                failure.exit_code()
            }
            Err(audit_err) => {
                lifecycle.report_error(&format!("failed to write audit log: {audit_err}"));
                EXIT_INTERNAL
            }
        },
    }
}

#[cfg(test)]
mod sandbox_lifecycle_tests;
#[cfg(test)]
mod snapshot_ordering_tests;
