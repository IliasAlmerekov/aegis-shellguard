use std::ffi::{OsStr, OsString};

use crate::{PreparedSandboxCommand, SandboxConfig, SandboxError};

pub(crate) fn sandbox_available_for(config: &SandboxConfig) -> bool {
    crate::bwrap::available_bwrap_program(config).is_some()
}

pub(crate) fn prepare_for_exec(
    config: &SandboxConfig,
    program: &OsStr,
    args: &[OsString],
) -> Result<PreparedSandboxCommand, SandboxError> {
    prepare(config, program, args, true)
}

pub(crate) fn prepare_for_spawn(
    config: &SandboxConfig,
    program: &OsStr,
    args: &[OsString],
) -> Result<PreparedSandboxCommand, SandboxError> {
    prepare(config, program, args, false)
}

fn prepare(
    config: &SandboxConfig,
    program: &OsStr,
    args: &[OsString],
    apply_exec_restrictions: bool,
) -> Result<PreparedSandboxCommand, SandboxError> {
    let mut bwrap_args = crate::bwrap::build_bwrap_args(config)?;
    let Some(bwrap_program) = crate::bwrap::available_bwrap_program(config) else {
        return Err(SandboxError::Required);
    };

    let use_landlock_wrapper = apply_exec_restrictions;
    let mut cmd = std::process::Command::new(bwrap_program);

    if use_landlock_wrapper {
        bwrap_args.extend(crate::landlock::build_landlock_wrapper_args(program, args)?);

        let encoded = crate::landlock::serialize_allow_write(
            &crate::support::resolve_allow_write(config).paths,
        );
        if encoded.len() > crate::landlock::MAX_ALLOW_WRITE_ENV_LEN {
            return Err(SandboxError::Execution(
                "allow_write config too large to pass to the inner wrapper".into(),
            ));
        }
        use std::os::unix::ffi::OsStringExt;
        cmd.env(
            crate::landlock::AEGIS_LANDLOCK_ALLOW_WRITE,
            OsString::from_vec(encoded),
        );
    } else {
        bwrap_args.push(program.to_owned());
        bwrap_args.extend_from_slice(args);
    }

    cmd.args(&bwrap_args);
    Ok(PreparedSandboxCommand::active(cmd, use_landlock_wrapper))
}

#[cfg(test)]
mod tests {

    use crate::support::set_force_sandbox_unavailable;
    use crate::support::test_helpers::ForceUnavailableGuard;
    use crate::{SandboxConfig, SandboxError, sandbox_available_for};

    use super::prepare_for_exec;
    use crate::bwrap::sysctl_userns_available;

    #[cfg(target_os = "linux")]
    #[test]
    fn sandbox_available_for_returns_false_when_forced_unavailable() {
        set_force_sandbox_unavailable(true);
        let _guard = ForceUnavailableGuard;
        assert!(!sandbox_available_for(&SandboxConfig::default()));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn sysctl_userns_available_returns_true_when_file_absent() {
        let file_present =
            std::path::Path::new("/proc/sys/kernel/unprivileged_userns_clone").exists();
        if !file_present {
            assert!(
                sysctl_userns_available(),
                "must return true when sysctl file is absent"
            );
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn test_sysctl_userns_available_returns_true_when_file_missing() {
        let file_present =
            std::path::Path::new("/proc/sys/kernel/unprivileged_userns_clone").exists();

        if file_present {
            let expected = std::fs::read_to_string("/proc/sys/kernel/unprivileged_userns_clone")
                .map(|v| v.trim() == "1")
                .unwrap_or(true);
            assert_eq!(sysctl_userns_available(), expected);
        } else {
            assert!(sysctl_userns_available());
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn prepare_for_exec_fails_closed_when_unavailable() {
        use std::ffi::OsStr;

        set_force_sandbox_unavailable(true);
        let _guard = ForceUnavailableGuard;
        let cfg = SandboxConfig::default();
        let err = prepare_for_exec(&cfg, OsStr::new("/usr/bin/true"), &[])
            .expect_err("unavailability must fail closed with SandboxError::Required");

        assert!(matches!(err, SandboxError::Required));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn prepare_for_spawn_fails_closed_when_unavailable() {
        use std::ffi::OsStr;

        set_force_sandbox_unavailable(true);
        let _guard = ForceUnavailableGuard;
        let cfg = SandboxConfig::default();

        let err = super::prepare_for_spawn(&cfg, OsStr::new("/usr/bin/true"), &[])
            .expect_err("unavailability must fail closed with SandboxError::Required");

        assert!(matches!(err, SandboxError::Required));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn prepare_for_exec_enforces_exact_max_allow_write_env_len() {
        use std::ffi::OsStr;

        if !sandbox_available_for(&SandboxConfig::default()) {
            assert!(
                std::env::var_os("AEGIS_CI_REQUIRE_SANDBOX").as_deref() != Some(OsStr::new("1")),
                "AEGIS_CI_REQUIRE_SANDBOX=1 is set, but sandbox is unavailable on this host"
            );
        } else {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().canonicalize().unwrap();
            let limit = crate::landlock::MAX_ALLOW_WRITE_ENV_LEN;
            let min_filler_len =
                crate::landlock::serialize_allow_write(std::slice::from_ref(&root.join("b"))).len()
                    + 16;

            let mut base_roots = Vec::new();
            let mut used = 0usize;
            let pad = "a".repeat(200);
            let mut idx = 0usize;
            loop {
                let candidate = root.join(format!("{idx:04}_{pad}"));
                let entry_len =
                    crate::landlock::serialize_allow_write(std::slice::from_ref(&candidate)).len();
                if used + entry_len + min_filler_len > limit {
                    break;
                }
                std::fs::create_dir(&candidate).unwrap();
                base_roots.push(crate::WriteRoot::new(candidate));
                used += entry_len;
                idx += 1;
            }
            let rem = limit - used;
            let root_str = root.to_str().unwrap();
            let mut filler_name_len = rem.saturating_sub(root_str.len() + 1 + 4).max(1);
            loop {
                let candidate = root.join("b".repeat(filler_name_len));
                let len =
                    crate::landlock::serialize_allow_write(std::slice::from_ref(&candidate)).len();
                if len == rem {
                    break;
                }
                if len < rem {
                    filler_name_len += 1;
                } else {
                    filler_name_len -= 1;
                }
            }
            let exact_filler = root.join("b".repeat(filler_name_len));
            let over_filler = root.join("b".repeat(filler_name_len + 1));
            std::fs::create_dir(&exact_filler).unwrap();
            std::fs::create_dir(&over_filler).unwrap();

            let small_cfg = SandboxConfig {
                allow_write: vec![base_roots[0].clone()],
                trusted_roots: vec![crate::WriteRoot::new(&root)],
                allow_network: false,
            };
            assert!(prepare_for_exec(&small_cfg, OsStr::new("/bin/true"), &[]).is_ok());

            let mut exact_roots = base_roots.clone();
            exact_roots.push(crate::WriteRoot::new(&exact_filler));
            let exact_cfg = SandboxConfig {
                allow_write: exact_roots,
                trusted_roots: vec![crate::WriteRoot::new(&root)],
                allow_network: false,
            };
            assert_eq!(
                crate::landlock::serialize_allow_write(
                    &crate::support::resolve_allow_write(&exact_cfg).paths
                )
                .len(),
                limit
            );
            assert!(prepare_for_exec(&exact_cfg, OsStr::new("/bin/true"), &[]).is_ok());

            let mut over_roots = base_roots;
            over_roots.push(crate::WriteRoot::new(&over_filler));
            let over_cfg = SandboxConfig {
                allow_write: over_roots,
                trusted_roots: vec![crate::WriteRoot::new(&root)],
                allow_network: false,
            };
            assert_eq!(
                crate::landlock::serialize_allow_write(
                    &crate::support::resolve_allow_write(&over_cfg).paths
                )
                .len(),
                limit + 1
            );
            assert!(prepare_for_exec(&over_cfg, OsStr::new("/bin/true"), &[]).is_err());
        }
    }
}
