#![expect(unsafe_code, reason = "FFI calls, each documented by a SAFETY comment")]

use std::fs;
use std::io::{self, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::Path;
use std::process::{Command, ExitStatus, Output, Stdio};
use std::ptr;
use std::time::{Duration, Instant};

use tempfile::TempDir;

const DEADLINE: Duration = Duration::from_secs(60);
#[cfg(target_os = "macos")]
const TIOCSCTTY: libc::c_ulong = libc::TIOCSCTTY as libc::c_ulong;
#[cfg(not(target_os = "macos"))]
const TIOCSCTTY: libc::c_ulong = libc::TIOCSCTTY;
const POLL_MS: libc::c_int = 50;

const LAUNCHER: &str = r#"
status=$1
shift
"$@"
echo $? >"$status.tmp" && mv "$status.tmp" "$status"
"#;

const LAUNCHER_STDIN_FROM_DEV_TTY: &str = r#"
status=$1
shift
"$@" </dev/tty
echo $? >"$status.tmp" && mv "$status.tmp" "$status"
"#;

pub struct Pty {
    master: OwnedFd,
    slave: OwnedFd,
}

impl Pty {
    pub fn open() -> Self {
        let mut master: RawFd = -1;
        let mut slave: RawFd = -1;
        // SAFETY: both out-pointers address live RawFd locals; the name,
        // termios and winsize arguments are null, which openpty accepts.
        let rc = unsafe {
            libc::openpty(
                &mut master,
                &mut slave,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };
        assert_eq!(rc, 0, "openpty: {}", io::Error::last_os_error());
        // SAFETY: openpty returned two fresh descriptors that nothing else owns.
        let (master, slave) =
            unsafe { (OwnedFd::from_raw_fd(master), OwnedFd::from_raw_fd(slave)) };
        for fd in [&master, &slave] {
            // SAFETY: the descriptor is open and owned by `fd` for this call.
            let rc = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) };
            assert_eq!(rc, 0, "set close-on-exec: {}", io::Error::last_os_error());
        }
        let pty = Self { master, slave };
        pty.disable_echo_and_output_translation();
        pty
    }

    fn disable_echo_and_output_translation(&self) {
        let fd = self.slave.as_raw_fd();
        // SAFETY: an all-zero termios is a valid out-buffer for tcgetattr.
        let mut attrs: libc::termios = unsafe { std::mem::zeroed() };
        // SAFETY: `fd` is an open tty and `attrs` is a writable termios.
        assert_eq!(unsafe { libc::tcgetattr(fd, &mut attrs) }, 0);
        attrs.c_lflag &= !libc::ECHO;
        attrs.c_oflag &= !libc::ONLCR;
        // SAFETY: `fd` is an open tty and `attrs` was filled by tcgetattr.
        assert_eq!(unsafe { libc::tcsetattr(fd, libc::TCSANOW, &attrs) }, 0);
    }

    pub fn slave_stdio(&self) -> Stdio {
        Stdio::from(self.slave.try_clone().unwrap())
    }

    pub fn make_controlling(&self, command: &mut Command) {
        let fd = self.slave.as_raw_fd();
        // SAFETY: the closure calls only setsid and ioctl, both async-signal-safe,
        // on a descriptor that stays open until exec.
        unsafe {
            command.pre_exec(move || take_controlling_terminal(fd));
        }
    }

    pub fn make_controlling_detached(&self, command: &mut Command) {
        let fd = self.slave.as_raw_fd();
        // SAFETY: the closure calls only getpid, getppid, sched_yield, fork,
        // _exit, setsid and ioctl, all async-signal-safe, on a descriptor that
        // stays open until exec.
        unsafe {
            command.pre_exec(move || {
                let intermediate = libc::getpid();
                match libc::fork() {
                    -1 => return Err(io::Error::last_os_error()),
                    0 => {}
                    _ => libc::_exit(0),
                }
                while libc::getppid() == intermediate {
                    libc::sched_yield();
                }
                take_controlling_terminal(fd)
            });
        }
    }

    pub fn feed(&self, bytes: &[u8]) {
        fs::File::from(self.master.try_clone().unwrap())
            .write_all(bytes)
            .unwrap();
    }

    pub fn drain(&self, mut finished: impl FnMut() -> bool) -> Vec<u8> {
        let start = Instant::now();
        let mut collected = Vec::new();
        loop {
            let done = finished();
            let timeout = if done { 0 } else { POLL_MS };
            while let Some(chunk) = self.read_chunk(timeout) {
                collected.extend_from_slice(&chunk);
            }
            if done {
                return collected;
            }
            assert!(start.elapsed() < DEADLINE, "terminal run did not finish");
        }
    }

    fn read_chunk(&self, timeout_ms: libc::c_int) -> Option<Vec<u8>> {
        let mut pollfd = libc::pollfd {
            fd: self.master.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: `pollfd` is a live pollfd and the count is 1.
        if unsafe { libc::poll(&mut pollfd, 1, timeout_ms) } <= 0 {
            return None;
        }
        let mut buf = [0u8; 4096];
        // SAFETY: `buf` is writable for `buf.len()` bytes and the fd is open.
        let read = unsafe { libc::read(pollfd.fd, buf.as_mut_ptr().cast(), buf.len()) };
        let len = usize::try_from(read).ok().filter(|len| *len > 0)?;
        Some(buf[..len].to_vec())
    }
}

unsafe fn take_controlling_terminal(fd: RawFd) -> io::Result<()> {
    // SAFETY: setsid takes no arguments and is async-signal-safe.
    if unsafe { libc::setsid() } == -1 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `fd` is an open tty descriptor and TIOCSCTTY ignores its argument.
    if unsafe { libc::ioctl(fd, TIOCSCTTY, 0) } == -1 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub fn detach_session(command: &mut Command) {
    // SAFETY: the closure calls only setsid, which is async-signal-safe.
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
}

fn output_with(code: i32, stdout: Vec<u8>, stderr: Vec<u8>) -> Output {
    Output {
        status: ExitStatus::from_raw(code << 8),
        stdout,
        stderr,
    }
}

fn read_status(path: &Path) -> Option<i32> {
    fs::read_to_string(path).ok()?.trim().parse().ok()
}

pub fn run_on_human_terminal(command: &Command, input: &[u8]) -> Output {
    run_on_terminal_with_stdin(command, input, None, LAUNCHER)
}

pub fn run_with_stdin_from_dev_tty(command: &Command, input: &[u8]) -> Output {
    run_on_terminal_with_stdin(command, input, None, LAUNCHER_STDIN_FROM_DEV_TTY)
}

pub fn run_with_stdin_on_another_terminal(command: &Command, input: &[u8]) -> Output {
    run_on_terminal_with_stdin(command, input, Some(&Pty::open()), LAUNCHER)
}

fn run_on_terminal_with_stdin(
    command: &Command,
    input: &[u8],
    stdin_pty: Option<&Pty>,
    launcher_script: &str,
) -> Output {
    let scratch = TempDir::new().unwrap();
    let stdout_path = scratch.path().join("stdout");
    let status_path = scratch.path().join("status");
    let pty = Pty::open();

    let mut launcher = Command::new("/bin/sh");
    launcher
        .args(["-c", launcher_script, "sh"])
        .arg(&status_path)
        .arg(command.get_program())
        .args(command.get_args());
    for (key, value) in command.get_envs() {
        match value {
            Some(value) => launcher.env(key, value),
            None => launcher.env_remove(key),
        };
    }
    if let Some(dir) = command.get_current_dir() {
        launcher.current_dir(dir);
    }
    pty.make_controlling_detached(&mut launcher);
    let input_pty = stdin_pty.unwrap_or(&pty);
    launcher
        .stdin(input_pty.slave_stdio())
        .stdout(fs::File::create(&stdout_path).unwrap())
        .stderr(pty.slave_stdio());
    assert!(launcher.spawn().unwrap().wait().unwrap().success());

    input_pty.feed(input);
    let terminal = pty.drain(|| read_status(&status_path).is_some());
    let code = read_status(&status_path).unwrap();
    assert!(
        stdin_pty.is_some()
            || !String::from_utf8_lossy(&terminal).contains("created inside an agent run"),
        "the Human terminal check rejected the helper's terminal:\n{}",
        String::from_utf8_lossy(&terminal)
    );
    output_with(code, fs::read(&stdout_path).unwrap_or_default(), terminal)
}

pub fn run_on_agent_made_terminal(
    command: &mut Command,
    terminal_input: &[u8],
    stdin_frames: Option<&[u8]>,
) -> Output {
    let pty = Pty::open();
    pty.make_controlling(command);
    command.stdout(Stdio::piped()).stderr(pty.slave_stdio());
    command.stdin(match stdin_frames {
        Some(_) => Stdio::piped(),
        None => pty.slave_stdio(),
    });
    let mut child = command.spawn().unwrap();
    if let Some(frames) = stdin_frames {
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(frames).unwrap();
    }
    pty.feed(terminal_input);
    let terminal = pty.drain(|| child.try_wait().unwrap().is_some());
    let output = child.wait_with_output().unwrap();
    Output {
        stderr: terminal,
        ..output
    }
}
