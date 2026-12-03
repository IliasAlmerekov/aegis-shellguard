use std::ffi::{OsStr, OsString};
use std::path::PathBuf;

use aegis_types::{EXIT_INTERNAL, SandboxStatus};

use crate::{SandboxConfig, SandboxError};

mod syscalls {
    pub const ACCESS_FS_WRITE_FILE: u64 = 1 << 1;
    pub const ACCESS_FS_REMOVE_DIR: u64 = 1 << 4;
    pub const ACCESS_FS_REMOVE_FILE: u64 = 1 << 5;
    pub const ACCESS_FS_MAKE_CHAR: u64 = 1 << 6;
    pub const ACCESS_FS_MAKE_DIR: u64 = 1 << 7;
    pub const ACCESS_FS_MAKE_REG: u64 = 1 << 8;
    pub const ACCESS_FS_MAKE_SOCK: u64 = 1 << 9;
    pub const ACCESS_FS_MAKE_FIFO: u64 = 1 << 10;
    pub const ACCESS_FS_MAKE_BLOCK: u64 = 1 << 11;
    pub const ACCESS_FS_MAKE_SYM: u64 = 1 << 12;
    pub const ACCESS_FS_REFER: u64 = 1 << 13;
    pub const ACCESS_FS_TRUNCATE: u64 = 1 << 14;

    pub const ALL_WRITE_V1: u64 = ACCESS_FS_WRITE_FILE
        | ACCESS_FS_REMOVE_DIR
        | ACCESS_FS_REMOVE_FILE
        | ACCESS_FS_MAKE_CHAR
        | ACCESS_FS_MAKE_DIR
        | ACCESS_FS_MAKE_REG
        | ACCESS_FS_MAKE_SOCK
        | ACCESS_FS_MAKE_FIFO
        | ACCESS_FS_MAKE_BLOCK
        | ACCESS_FS_MAKE_SYM;

    pub const RULE_PATH_BENEATH: u32 = 1;
    pub const CREATE_RULESET_VERSION: u32 = 1;

    #[repr(C)]
    pub struct RulesetAttr {
        pub handled_access_fs: u64,
        pub handled_access_net: u64,
    }

    #[repr(C)]
    pub struct PathBeneathAttr {
        pub allowed_access: u64,
        pub parent_fd: i32,
    }

    pub fn detect_abi() -> u32 {
        // SAFETY: SYS_landlock_create_ruleset with the version flag is a
        // read-only query syscall that cannot cause side effects.
        let ret = unsafe {
            libc::syscall(
                libc::SYS_landlock_create_ruleset,
                std::ptr::null::<RulesetAttr>(),
                0usize,
                CREATE_RULESET_VERSION,
            )
        };
        u32::try_from(ret).unwrap_or(0)
    }

    pub fn create_ruleset(
        attr: &RulesetAttr,
        size: usize,
    ) -> std::io::Result<std::os::unix::io::OwnedFd> {
        use std::os::unix::io::FromRawFd;
        // SAFETY: SYS_landlock_create_ruleset creates a new file descriptor; we
        // take ownership via OwnedFd if the call succeeds.
        let fd = unsafe {
            libc::syscall(
                libc::SYS_landlock_create_ruleset,
                attr as *const _ as *const libc::c_void,
                size,
                0u32,
            )
        };
        if fd < 0 {
            Err(std::io::Error::last_os_error())
        } else {
            let fd = std::os::unix::io::RawFd::try_from(fd).map_err(std::io::Error::other)?;
            // SAFETY: `create_ruleset` returned a non-negative fd newly owned by this process.
            Ok(unsafe { std::os::unix::io::OwnedFd::from_raw_fd(fd) })
        }
    }

    pub fn add_path_beneath(
        ruleset_fd: std::os::unix::io::BorrowedFd<'_>,
        attr: &PathBeneathAttr,
    ) -> std::io::Result<()> {
        use std::os::unix::io::AsRawFd;
        // SAFETY: `ruleset_fd` is a borrowed open Landlock ruleset fd, `attr` is a valid
        // `#[repr(C, packed)]` `PathBeneathAttr` reference that outlives the syscall, and
        // `SYS_landlock_add_rule` only reads `attr` for the duration of the call.
        let ret = unsafe {
            libc::syscall(
                libc::SYS_landlock_add_rule,
                ruleset_fd.as_raw_fd(),
                RULE_PATH_BENEATH,
                attr as *const _ as *const libc::c_void,
                0u32,
            )
        };
        if ret != 0 {
            Err(std::io::Error::last_os_error())
        } else {
            Ok(())
        }
    }

    pub fn restrict_self(ruleset_fd: std::os::unix::io::BorrowedFd<'_>) -> std::io::Result<()> {
        use std::os::unix::io::AsRawFd;
        // SAFETY: valid file descriptor; restricts the calling thread.
        let ret = unsafe {
            libc::syscall(
                libc::SYS_landlock_restrict_self,
                ruleset_fd.as_raw_fd(),
                0u32,
            )
        };
        if ret != 0 {
            Err(std::io::Error::last_os_error())
        } else {
            Ok(())
        }
    }
}

pub(crate) fn apply_landlock_restrictions(config: &SandboxConfig) -> Result<(), SandboxError> {
    let roots = crate::support::resolve_allow_write(config).paths;
    if roots.is_empty() {
        return Ok(());
    }

    let abi = syscalls::detect_abi();
    if abi == 0 {
        return Err(SandboxError::Execution(
            "landlock unavailable (ABI 0) but allow_write is non-empty".into(),
        ));
    }

    // SAFETY: `PR_SET_NO_NEW_PRIVS` takes only scalar integer arguments (no pointers) and sets a
    // one-way kernel thread flag that cannot invalidate Rust memory.
    let nnp = unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) };
    if nnp != 0 {
        return Err(SandboxError::Execution(format!(
            "prctl(PR_SET_NO_NEW_PRIVS): {}",
            std::io::Error::last_os_error()
        )));
    }

    let mut handled_fs = syscalls::ALL_WRITE_V1;
    if abi >= 2 {
        handled_fs |= syscalls::ACCESS_FS_REFER;
    }
    if abi >= 3 {
        handled_fs |= syscalls::ACCESS_FS_TRUNCATE;
    }

    let attr = syscalls::RulesetAttr {
        handled_access_fs: handled_fs,
        handled_access_net: 0,
    };
    let size = std::mem::size_of::<syscalls::RulesetAttr>();

    let ruleset = syscalls::create_ruleset(&attr, size)
        .map_err(|e| SandboxError::Execution(format!("landlock create_ruleset: {e}")))?;

    use std::os::unix::io::{AsFd, AsRawFd};
    let add_rule = |path: &std::path::Path, access: u64| -> Result<(), SandboxError> {
        let file = std::fs::File::open(path)
            .map_err(|e| SandboxError::Execution(format!("open {}: {e}", path.display())))?;
        let rule_attr = syscalls::PathBeneathAttr {
            allowed_access: access,
            parent_fd: file.as_raw_fd(),
        };
        syscalls::add_path_beneath(ruleset.as_fd(), &rule_attr)
            .map_err(|e| SandboxError::Execution(format!("landlock add_rule: {e}")))
    };
    for canonical in &roots {
        add_rule(canonical, handled_fs)?;
    }
    let null_access = syscalls::ACCESS_FS_WRITE_FILE
        | if abi >= 3 {
            syscalls::ACCESS_FS_TRUNCATE
        } else {
            0
        };
    let _ = add_rule(std::path::Path::new("/dev/null"), null_access);

    syscalls::restrict_self(ruleset.as_fd())
        .map_err(|e| SandboxError::Execution(format!("landlock restrict_self: {e}")))?;

    Ok(())
}

pub(crate) const AEGIS_LANDLOCK_ALLOW_WRITE: &str = "AEGIS_LANDLOCK_ALLOW_WRITE";

pub(crate) const AEGIS_LANDLOCK_STATUS_FD: &str = "AEGIS_LANDLOCK_STATUS_FD";

pub(crate) const AEGIS_LANDLOCK_RELEASE_FD: &str = "AEGIS_LANDLOCK_RELEASE_FD";

fn report_status(status: SandboxStatus) -> Result<(), SandboxError> {
    let fd = match std::env::var(AEGIS_LANDLOCK_STATUS_FD) {
        Ok(s) => s
            .parse::<i32>()
            .map_err(|_| SandboxError::Execution("invalid status fd".into()))?,
        Err(_) => return Ok(()),
    };
    let byte = match status {
        SandboxStatus::Active => b'a',
        SandboxStatus::Unavailable => b'u',
        SandboxStatus::NotAttempted => b'n',
        SandboxStatus::NotConfigured => b'c',
    };
    // SAFETY: `&byte` is valid for 1 readable byte; `fd` is dedicated by the parent wrapper
    // protocol (`AEGIS_LANDLOCK_STATUS_FD`), and `write` returns `EBADF` rather than UB if invalid.
    let n = unsafe { libc::write(fd, &byte as *const u8 as *const libc::c_void, 1) };
    if n != 1 {
        return Err(SandboxError::Io(std::io::Error::last_os_error()));
    }
    // SAFETY: `fd` was dedicated to this wrapper via `AEGIS_LANDLOCK_STATUS_FD`, is owned by this
    // process alone, and is not used after close.
    unsafe {
        libc::close(fd);
    }
    Ok(())
}

fn wait_for_release() -> Result<(), SandboxError> {
    let fd = match std::env::var(AEGIS_LANDLOCK_RELEASE_FD) {
        Ok(s) => s
            .parse::<i32>()
            .map_err(|_| SandboxError::Execution("invalid release fd".into()))?,
        Err(_) => return Ok(()),
    };
    wait_for_release_from_fd(fd)
}

fn wait_for_release_from_fd(fd: i32) -> Result<(), SandboxError> {
    let mut byte = [0_u8; 1];
    // SAFETY: `byte` is valid for 1 writable byte; `fd` is dedicated by the parent wrapper
    // protocol (`AEGIS_LANDLOCK_RELEASE_FD`), and `read` returns `EBADF` rather than UB if invalid.
    let n = unsafe { libc::read(fd, byte.as_mut_ptr() as *mut libc::c_void, 1) };
    // SAFETY: `fd` was dedicated to this wrapper via `AEGIS_LANDLOCK_RELEASE_FD`, is owned by this
    // process alone, and is not used after close.
    unsafe { libc::close(fd) };
    if n != 1 {
        return Err(SandboxError::Execution(
            "parent did not release inner landlock wrapper".into(),
        ));
    }
    Ok(())
}

pub(crate) const MAX_ALLOW_WRITE_ENV_LEN: usize = 128 * 1024;

pub(crate) fn serialize_allow_write(paths: &[PathBuf]) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    let mut out = Vec::new();
    for p in paths {
        let bytes = p.as_os_str().as_bytes();
        out.extend_from_slice(bytes.len().to_string().as_bytes());
        out.push(b':');
        out.extend_from_slice(bytes);
    }
    out
}

pub(crate) fn parse_allow_write(encoded: &[u8]) -> Result<Vec<PathBuf>, SandboxError> {
    use std::os::unix::ffi::OsStringExt;
    let mut paths = Vec::new();
    let mut rest = encoded;
    while !rest.is_empty() {
        let colon = rest
            .iter()
            .position(|&b| b == b':')
            .ok_or_else(|| SandboxError::Execution("malformed allow_write encoding".into()))?;
        let len: usize = std::str::from_utf8(&rest[..colon])
            .ok()
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| SandboxError::Execution("malformed allow_write length".into()))?;
        let start = colon + 1;
        if start + len > rest.len() {
            return Err(SandboxError::Execution(
                "malformed allow_write length".into(),
            ));
        }
        paths.push(PathBuf::from(OsString::from_vec(
            rest[start..start + len].to_vec(),
        )));
        rest = &rest[start + len..];
    }
    Ok(paths)
}

pub(crate) fn build_landlock_wrapper_args(
    program: &OsStr,
    args: &[OsString],
) -> Result<Vec<OsString>, SandboxError> {
    let exe = std::env::current_exe()
        .map_err(|e| SandboxError::Execution(format!("current_exe: {e}")))?;

    let mut out = vec![
        OsString::from("--ro-bind"),
        exe.clone().into_os_string(),
        exe.clone().into_os_string(),
        exe.into_os_string(),
        OsString::from(crate::INNER_LANDLOCK_FLAG),
        program.to_owned(),
    ];
    out.extend_from_slice(args);
    Ok(out)
}

fn inner_config(allow_write: Vec<PathBuf>) -> SandboxConfig {
    SandboxConfig {
        trusted_roots: allow_write.iter().map(crate::WriteRoot::new).collect(),
        allow_write: allow_write.into_iter().map(crate::WriteRoot::new).collect(),
        ..Default::default()
    }
}

#[expect(
    clippy::print_stderr,
    reason = "the exec'd wrapper child reports failures on stderr"
)]
pub(crate) fn run_inner_landlock_wrapper() -> i32 {
    use std::os::unix::ffi::OsStringExt;

    let encoded = match std::env::var_os(AEGIS_LANDLOCK_ALLOW_WRITE) {
        Some(v) => v.into_vec(),
        None => {
            eprintln!("aegis: inner landlock wrapper: missing {AEGIS_LANDLOCK_ALLOW_WRITE}");
            return EXIT_INTERNAL;
        }
    };
    let allow_write = match parse_allow_write(&encoded) {
        Ok(paths) => paths,
        Err(e) => {
            eprintln!("aegis: inner landlock wrapper: {e}");
            return EXIT_INTERNAL;
        }
    };
    let config = inner_config(allow_write);
    if let Err(e) = apply_landlock_restrictions(&config) {
        eprintln!("aegis: failed to apply landlock: {e}");
        return EXIT_INTERNAL;
    }
    if let Err(e) = report_status(SandboxStatus::Active) {
        eprintln!("aegis: failed to report status: {e}");
        return EXIT_INTERNAL;
    }
    if let Err(e) = wait_for_release() {
        eprintln!("aegis: inner landlock wrapper: {e}");
        return EXIT_INTERNAL;
    }

    let argv: Vec<OsString> = std::env::args_os().skip(2).collect();
    let Some(program) = argv.first() else {
        eprintln!("aegis: inner landlock wrapper: no program to exec");
        return EXIT_INTERNAL;
    };

    use std::os::unix::process::CommandExt;
    let err = std::process::Command::new(program).args(&argv[1..]).exec();
    eprintln!("aegis: failed to exec {program:?}: {err}");
    EXIT_INTERNAL
}

pub(crate) fn landlock_abi() -> u32 {
    syscalls::detect_abi()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use crate::SandboxConfig;

    use super::{
        apply_landlock_restrictions, build_landlock_wrapper_args, inner_config, parse_allow_write,
        serialize_allow_write,
    };

    #[test]
    fn inner_config_makes_the_paths_both_writable_and_trusted() {
        let config = inner_config(vec!["/srv/a".into(), "/srv/b".into()]);
        let paths =
            |roots: &[crate::WriteRoot]| roots.iter().map(|r| r.path.clone()).collect::<Vec<_>>();
        let expected = vec![
            std::path::PathBuf::from("/srv/a"),
            std::path::PathBuf::from("/srv/b"),
        ];
        assert_eq!(paths(&config.allow_write), expected);
        assert_eq!(paths(&config.trusted_roots), expected);
    }

    #[test]
    fn apply_landlock_restrictions_ok_on_empty_allow_write() {
        assert!(apply_landlock_restrictions(&SandboxConfig::default()).is_ok());
    }

    #[test]
    fn apply_landlock_restrictions_fails_closed_when_abi_zero() {
        if super::landlock_abi() != 0 {
            return;
        }
        let cfg = SandboxConfig {
            allow_write: vec![crate::WriteRoot::new("/tmp")],
            trusted_roots: vec![crate::WriteRoot::new("/tmp")],
            ..Default::default()
        };
        assert!(
            apply_landlock_restrictions(&cfg).is_err(),
            "non-empty allow_write on ABI 0 must fail closed"
        );
    }

    #[test]
    fn allow_write_serialization_round_trips_utf8_and_tricky_paths() {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;

        let paths = vec![
            PathBuf::from("/workspace"),
            PathBuf::from("/tmp/with space"),
            PathBuf::from("/tmp/colon:and:colons"),
            PathBuf::from(OsString::from_vec(b"/tmp/non-utf8-\xff".to_vec())),
        ];
        let encoded = serialize_allow_write(&paths);
        let decoded = parse_allow_write(&encoded).expect("round-trip parse must succeed");
        assert_eq!(decoded, paths);
    }

    #[test]
    fn allow_write_serialization_empty_round_trips() {
        let encoded = serialize_allow_write(&[]);
        assert!(encoded.is_empty());
        assert!(
            parse_allow_write(&encoded)
                .expect("empty parse must succeed")
                .is_empty()
        );
    }

    #[test]
    fn build_landlock_wrapper_args_emits_ro_bind_and_inner_command() {
        use std::ffi::{OsStr, OsString};

        let exe = std::env::current_exe().expect("current_exe must resolve in tests");
        let args = build_landlock_wrapper_args(
            OsStr::new("/bin/sh"),
            &[OsString::from("-c"), OsString::from("echo hi")],
        )
        .expect("build_landlock_wrapper_args must succeed for /tmp");

        assert_eq!(args[0].as_os_str(), "--ro-bind");
        assert_eq!(args[1].as_os_str(), exe.as_os_str());
        assert_eq!(args[2].as_os_str(), exe.as_os_str());
        assert_eq!(args[3].as_os_str(), exe.as_os_str());
        assert_eq!(args[4].as_os_str(), crate::INNER_LANDLOCK_FLAG);
        assert_eq!(args[5].as_os_str(), "/bin/sh");
        assert_eq!(args[6].as_os_str(), "-c");
        assert_eq!(args[7].as_os_str(), "echo hi");
    }

    #[test]
    fn test_landlock_stub_is_callable() {
        assert!(apply_landlock_restrictions(&SandboxConfig::default()).is_ok());
    }

    #[test]
    fn parse_allow_write_rejects_malformed_encoding() {
        assert!(parse_allow_write(b"999:/tmp").is_err());
        assert!(parse_allow_write(b"xx:/tmp").is_err());
    }

    #[test]
    fn add_path_beneath_rejects_non_ruleset_fd() {
        use std::os::unix::io::{AsFd, AsRawFd};

        let file = std::fs::File::open("/dev/null").expect("/dev/null must open");
        let attr = super::syscalls::PathBeneathAttr {
            allowed_access: super::syscalls::ACCESS_FS_WRITE_FILE,
            parent_fd: file.as_raw_fd(),
        };
        assert!(
            super::syscalls::add_path_beneath(file.as_fd(), &attr).is_err(),
            "add_path_beneath on a non-ruleset fd must fail"
        );
    }

    #[test]
    fn landlock_abi_access_bitmasks_and_env_limit_match_contract() {
        use super::syscalls;

        assert_eq!(syscalls::ACCESS_FS_WRITE_FILE, 0x0002);
        assert_eq!(syscalls::ACCESS_FS_REMOVE_DIR, 0x0010);
        assert_eq!(syscalls::ACCESS_FS_REMOVE_FILE, 0x0020);
        assert_eq!(syscalls::ACCESS_FS_MAKE_CHAR, 0x0040);
        assert_eq!(syscalls::ACCESS_FS_MAKE_DIR, 0x0080);
        assert_eq!(syscalls::ACCESS_FS_MAKE_REG, 0x0100);
        assert_eq!(syscalls::ACCESS_FS_MAKE_SOCK, 0x0200);
        assert_eq!(syscalls::ACCESS_FS_MAKE_FIFO, 0x0400);
        assert_eq!(syscalls::ACCESS_FS_MAKE_BLOCK, 0x0800);
        assert_eq!(syscalls::ACCESS_FS_MAKE_SYM, 0x1000);
        assert_eq!(syscalls::ACCESS_FS_REFER, 0x2000);
        assert_eq!(syscalls::ACCESS_FS_TRUNCATE, 0x4000);
        assert_eq!(syscalls::ALL_WRITE_V1, 0x1ff2);
        assert_eq!(super::MAX_ALLOW_WRITE_ENV_LEN, 131_072);
    }

    #[test]
    fn wait_for_release_from_fd_handles_byte_eof_and_bad_fd() {
        use std::io::Write;
        use std::os::unix::io::IntoRawFd;

        let (reader, mut writer) = std::io::pipe().expect("pipe must succeed");
        writer.write_all(b"1").expect("write must succeed");
        drop(writer);
        let raw_fd = reader.into_raw_fd();
        assert!(super::wait_for_release_from_fd(raw_fd).is_ok());
        // SAFETY: `fcntl(F_GETFD)` takes no pointers and returns `-1` (`EBADF`) once `raw_fd` is closed.
        assert_eq!(unsafe { libc::fcntl(raw_fd, libc::F_GETFD) }, -1);

        let (reader, writer) = std::io::pipe().expect("pipe must succeed");
        drop(writer);
        assert!(super::wait_for_release_from_fd(reader.into_raw_fd()).is_err());

        assert!(super::wait_for_release_from_fd(-1).is_err());
    }
}
