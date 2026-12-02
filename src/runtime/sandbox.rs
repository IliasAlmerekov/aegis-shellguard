use std::borrow::Cow;
use std::ffi::OsString;
use std::path::Path;
use std::process::Command;

use aegis_types::{EXIT_BLOCKED, EXIT_INTERNAL, SandboxStatus};

pub const SANDBOX_WSL1_UNAVAILABLE_CODE: &str = "sandbox_wsl1_unavailable";

pub const SANDBOX_WSL1_UNAVAILABLE_MESSAGE: &str = "Sandbox unavailable: WSL1 cannot create the user namespaces bubblewrap needs. Use WSL2 for sandboxed commands.";

pub const SANDBOX_APPARMOR_UNAVAILABLE_CODE: &str = "sandbox_apparmor_unavailable";

pub const SANDBOX_APPARMOR_UNAVAILABLE_MESSAGE: &str = "Sandbox unavailable: kernel.apparmor_restrict_unprivileged_userns=1 may prevent bubblewrap from creating user namespaces. Use a system bwrap with an AppArmor profile permitting user namespaces, or set the sysctl to 0 (reduces system security). Command not executed.";

pub const SANDBOX_REQUIRED_UNAVAILABLE_CODE: &str = "sandbox_required_unavailable";

pub const SANDBOX_REQUIRED_UNAVAILABLE_MESSAGE: &str =
    "Required Sandbox unavailable; command not executed.";

pub fn sandbox_unavailable_code_and_message(
    is_wsl1: bool,
    apparmor_restricted: bool,
) -> (&'static str, &'static str) {
    if is_wsl1 {
        (
            SANDBOX_WSL1_UNAVAILABLE_CODE,
            SANDBOX_WSL1_UNAVAILABLE_MESSAGE,
        )
    } else if apparmor_restricted {
        (
            SANDBOX_APPARMOR_UNAVAILABLE_CODE,
            SANDBOX_APPARMOR_UNAVAILABLE_MESSAGE,
        )
    } else {
        (
            SANDBOX_REQUIRED_UNAVAILABLE_CODE,
            SANDBOX_REQUIRED_UNAVAILABLE_MESSAGE,
        )
    }
}

pub const SANDBOX_REQUIRED_NESTED_UNAVAILABLE_CODE: &str = "sandbox_required_nested_unavailable";

pub const SANDBOX_REQUIRED_NESTED_UNAVAILABLE_MESSAGE: &str = "Required Sandbox unavailable: this process is already nested under an active outer sandbox, which refuses a second, nested confinement layer. Under Claude Code, disable /sandbox and retry. Under Codex, this is unconditional on macOS today and has no bypass. Command not executed.";

pub struct SandboxCeiling {
    pub config: aegis_sandbox::SandboxConfig,
    pub warnings: Vec<aegis_config::ceiling::CeilingWarning>,
}

pub fn sandbox_ceiling(config: &aegis_config::AegisConfig, cwd: &Path) -> Option<SandboxCeiling> {
    use aegis_config::model::WriteRoot;

    let ceiling = config.trusted_ceiling(cwd)?;
    let to_sandbox = |roots: &[WriteRoot]| {
        roots
            .iter()
            .map(|root| aegis_sandbox::WriteRoot {
                path: root.path.clone(),
                layer: root.layer,
                location: root.location.clone(),
            })
            .collect::<Vec<_>>()
    };
    Some(SandboxCeiling {
        config: aegis_sandbox::SandboxConfig {
            allow_write: to_sandbox(&ceiling.roots),
            trusted_roots: to_sandbox(&ceiling.trusted),
            allow_network: config.sandbox.allow_network,
        },
        warnings: ceiling.warnings,
    })
}

pub fn ceiling_issues(ceiling: &SandboxCeiling) -> Vec<aegis_config::validate::ValidationIssue> {
    use aegis_config::ceiling::{CeilingOmitReason, CeilingWarning, PathOmitted};
    use aegis_sandbox::OmitReason;

    let enforcement = aegis_sandbox::resolve_allow_write(&ceiling.config)
        .omitted
        .into_iter()
        .map(|omitted| {
            CeilingWarning::PathOmitted(PathOmitted {
                reason: match omitted.reason {
                    OmitReason::NotFound => CeilingOmitReason::NotFound,
                    OmitReason::OutsideTrustedCeiling => CeilingOmitReason::OutsideTrustedCeiling,
                },
                layer: omitted.root.layer,
                location: omitted.root.location,
                path: omitted.root.path,
            })
        });
    ceiling
        .warnings
        .iter()
        .cloned()
        .chain(enforcement)
        .map(|warning| aegis_config::validate::ceiling_issue(&warning))
        .collect()
}

pub(super) fn sandbox_status_before_preparation(
    sandbox_config: Option<&aegis_sandbox::SandboxConfig>,
) -> aegis_types::SandboxStatus {
    if sandbox_config.is_some() {
        aegis_types::SandboxStatus::NotAttempted
    } else {
        aegis_types::SandboxStatus::NotConfigured
    }
}

pub enum PreparedShellCommand {
    Direct(Command),
    Sandboxed(aegis_sandbox::PreparedSandboxCommand),
}

impl PreparedShellCommand {
    pub fn direct(shell: &Path, args: &[OsString]) -> Self {
        let mut command = Command::new(shell);
        command.args(args);
        aegis_sandbox::inherit_stdio(&mut command);
        Self::Direct(command)
    }

    pub fn spawn(
        self,
    ) -> Result<(aegis_sandbox::ReportedSandboxChild, SandboxStatus), aegis_sandbox::SandboxError>
    {
        #[cfg(unix)]
        {
            match self {
                Self::Direct(mut command) => {
                    let child = command.spawn().map_err(aegis_sandbox::SandboxError::Io)?;
                    Ok((
                        aegis_sandbox::ReportedSandboxChild::from_child(
                            child,
                            SandboxStatus::NotConfigured,
                        ),
                        SandboxStatus::NotConfigured,
                    ))
                }
                Self::Sandboxed(command) => command.spawn_and_report().map(|child| {
                    let status = child.status();
                    (child, status)
                }),
            }
        }

        #[cfg(not(unix))]
        {
            #[cfg(windows)]
            {
                let _ = self;
                return Err(aegis_sandbox::SandboxError::Execution(
                    "native Windows is unsupported; run Aegis inside WSL2/Linux instead"
                        .to_string(),
                ));
            }

            #[cfg(not(windows))]
            let child = match self {
                Self::Direct(mut command) => {
                    command.spawn().map_err(aegis_sandbox::SandboxError::Io)?
                }
                Self::Sandboxed(prepared) => prepared.spawn()?,
            };
            #[cfg(not(windows))]
            Ok((
                aegis_sandbox::ReportedSandboxChild::from_child(
                    child,
                    SandboxStatus::NotConfigured,
                ),
                SandboxStatus::NotConfigured,
            ))
        }
    }
}

pub(super) fn prepare_shell(
    sandbox_config: Option<&aegis_sandbox::SandboxConfig>,
    shell: &Path,
    args: &[OsString],
) -> Result<(PreparedShellCommand, SandboxStatus), aegis_sandbox::SandboxError> {
    let Some(config) = sandbox_config else {
        return Ok((
            PreparedShellCommand::direct(shell, args),
            SandboxStatus::NotConfigured,
        ));
    };
    let mut prepared = aegis_sandbox::prepare_for_exec(config, shell.as_os_str(), args)?;
    prepared.inherit_stdio();
    let status = prepared.status;
    Ok((PreparedShellCommand::Sandboxed(prepared), status))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SandboxFailure {
    RequiredBlocked,
    RequiredBlockedNested,
    SetupFailed(String),
}

impl From<&aegis_sandbox::SandboxError> for SandboxFailure {
    fn from(error: &aegis_sandbox::SandboxError) -> Self {
        match error {
            aegis_sandbox::SandboxError::Required => Self::RequiredBlocked,
            aegis_sandbox::SandboxError::RequiredNestedUnderOuterSandbox => {
                Self::RequiredBlockedNested
            }
            other => Self::SetupFailed(other.to_string()),
        }
    }
}

impl SandboxFailure {
    pub fn audit_status(&self) -> SandboxStatus {
        match self {
            Self::RequiredBlocked | Self::RequiredBlockedNested => SandboxStatus::Unavailable,
            Self::SetupFailed(_) => SandboxStatus::NotAttempted,
        }
    }

    pub fn exit_code(&self) -> i32 {
        match self {
            Self::RequiredBlocked | Self::RequiredBlockedNested => EXIT_BLOCKED,
            Self::SetupFailed(_) => EXIT_INTERNAL,
        }
    }

    pub fn message(&self, unavailable: &'static str) -> Cow<'static, str> {
        match self {
            Self::RequiredBlocked => Cow::Borrowed(unavailable),
            Self::RequiredBlockedNested => {
                Cow::Borrowed(SANDBOX_REQUIRED_NESTED_UNAVAILABLE_MESSAGE)
            }
            Self::SetupFailed(err) => Cow::Owned(setup_failed_message(err)),
        }
    }
}

pub fn setup_failed_message(err: &impl std::fmt::Display) -> String {
    format!("Sandbox setup failed; command not executed: {err}")
}

#[cfg(test)]
mod status_tests {
    use super::sandbox_status_before_preparation;
    use aegis_types::SandboxStatus;

    #[test]
    fn status_before_preparation_reflects_configuration() {
        assert_eq!(
            sandbox_status_before_preparation(None),
            SandboxStatus::NotConfigured
        );
        assert_eq!(
            sandbox_status_before_preparation(Some(&aegis_sandbox::SandboxConfig::default())),
            SandboxStatus::NotAttempted
        );
    }

    #[test]
    fn prepare_shell_runs_direct_without_sandbox_config() {
        let (prepared, status) =
            super::prepare_shell(None, std::path::Path::new("/bin/sh"), &[]).unwrap();
        assert!(matches!(prepared, super::PreparedShellCommand::Direct(_)));
        assert_eq!(status, SandboxStatus::NotConfigured);
    }
}

#[cfg(test)]
mod failure_tests {
    use super::{SandboxFailure, setup_failed_message};
    use aegis_sandbox::SandboxError;
    use aegis_types::SandboxStatus;

    fn classify(error: &SandboxError) -> SandboxFailure {
        SandboxFailure::from(error)
    }

    #[test]
    fn ac2_required_maps_to_required_blocked_with_unavailable_status() {
        let failure = classify(&SandboxError::Required);
        assert_eq!(failure, SandboxFailure::RequiredBlocked);
        assert_eq!(failure.audit_status(), SandboxStatus::Unavailable);
    }

    #[test]
    fn ac2_nested_maps_to_required_blocked_nested_with_unavailable_status() {
        let failure = classify(&SandboxError::RequiredNestedUnderOuterSandbox);
        assert_eq!(failure, SandboxFailure::RequiredBlockedNested);
        assert_eq!(failure.audit_status(), SandboxStatus::Unavailable);
    }

    #[test]
    fn ac2_every_other_error_maps_to_setup_failed_with_its_text() {
        let errors = [
            SandboxError::SetupFailed("bad root".into()),
            SandboxError::Execution("no memfd".into()),
            SandboxError::Spawn {
                operation: "spawn",
                source: std::io::Error::other("boom"),
            },
            SandboxError::Io(std::io::Error::other("disk")),
        ];
        let texts = [
            "sandbox setup failed: bad root",
            "sandbox execution error: no memfd",
            "failed to spawn sandboxed command: boom",
            "sandbox I/O error: disk",
        ];
        for (error, text) in errors.iter().zip(texts) {
            let failure = classify(error);
            assert_eq!(failure, SandboxFailure::SetupFailed(text.to_owned()));
            assert_eq!(failure.audit_status(), SandboxStatus::NotAttempted);
        }
    }

    #[test]
    fn ac3_message_uses_the_given_text_for_required_blocked() {
        assert_eq!(
            SandboxFailure::RequiredBlocked.message("given text"),
            "given text"
        );
    }

    #[test]
    fn ac3_message_uses_the_nested_text_for_required_blocked_nested() {
        assert_eq!(
            SandboxFailure::RequiredBlockedNested.message("ignored"),
            super::SANDBOX_REQUIRED_NESTED_UNAVAILABLE_MESSAGE
        );
    }

    #[test]
    fn ac3_message_uses_the_setup_failed_text_for_setup_failed() {
        assert_eq!(
            SandboxFailure::SetupFailed("why".into()).message("ignored"),
            setup_failed_message(&"why")
        );
    }
}
