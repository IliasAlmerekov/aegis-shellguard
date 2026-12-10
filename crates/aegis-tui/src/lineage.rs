use std::io::{self, Write};
use std::os::fd::AsFd;
use std::os::unix::fs::{FileTypeExt, MetadataExt};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LineageEntry {
    Terminal(u64),
    NoTerminal,
    Unreadable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Channel {
    Human,
    NoTerminal,
    AgentMadeTerminal,
}

pub(crate) const AGENT_TERMINAL_DENIAL: &str = "  AEGIS: this terminal was created inside an agent run (or its terminal lineage could not be read) and cannot carry a human decision.";

struct ProcessInfo {
    ppid: u32,
    terminal: Option<u64>,
    in_session: bool,
}

const MAX_DEPTH: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Input {
    Stdin,
    ControllingTerminal,
}

fn lineage_is_human(entries: &[LineageEntry]) -> bool {
    let Some(&LineageEntry::Terminal(own)) = entries.first() else {
        return false;
    };
    let mut terminal_less_below = false;
    for entry in entries {
        match *entry {
            LineageEntry::Unreadable => return false,
            LineageEntry::NoTerminal => terminal_less_below = true,
            LineageEntry::Terminal(device) if terminal_less_below || device != own => {
                return false;
            }
            LineageEntry::Terminal(_) => {}
        }
    }
    true
}

fn input_is_own_terminal(entries: &[LineageEntry], input_device: Option<u64>) -> bool {
    matches!(
        (entries.first(), input_device),
        (Some(&LineageEntry::Terminal(own)), Some(device)) if own == device
    )
}

fn resolve_channel(
    confirmation_due: bool,
    has_terminal: bool,
    lineage_check: impl FnOnce() -> bool,
) -> Channel {
    if !has_terminal {
        Channel::NoTerminal
    } else if !confirmation_due || lineage_check() {
        Channel::Human
    } else {
        Channel::AgentMadeTerminal
    }
}

fn has_terminal(input: Input) -> bool {
    use std::io::IsTerminal;
    input_has_terminal(input, io::stdin().is_terminal())
}

fn input_has_terminal(input: Input, stdin_is_terminal: bool) -> bool {
    input == Input::ControllingTerminal || stdin_is_terminal
}

fn channel_is_no_terminal(has_terminal: bool) -> bool {
    resolve_channel(true, has_terminal, || false) == Channel::NoTerminal
}

#[must_use]
pub fn run_has_no_terminal() -> bool {
    channel_is_no_terminal(has_terminal(stdin_input()))
}

pub(crate) fn input_is_human_terminal(input: Input, confirmation_due: bool) -> bool {
    let has_terminal = has_terminal(input);
    let channel = resolve_channel(confirmation_due, has_terminal, || {
        let entries = walk(read_process);
        lineage_is_human(&entries)
            && (input == Input::ControllingTerminal
                || input_is_own_terminal(&entries, stdin_device()))
    });
    if channel == Channel::AgentMadeTerminal {
        let _ = writeln!(io::stderr(), "{AGENT_TERMINAL_DENIAL}");
    }
    channel == Channel::Human
}

fn char_device_id(metadata: &std::fs::Metadata) -> Option<u64> {
    metadata
        .file_type()
        .is_char_device()
        .then(|| device_id_from_rdev(metadata.rdev()))
}

fn stdin_device() -> Option<u64> {
    let stdin = std::fs::File::from(io::stdin().as_fd().try_clone_to_owned().ok()?);
    char_device_id(&stdin.metadata().ok()?)
}

pub(crate) fn stdin_input() -> Input {
    let alias = std::fs::metadata("/dev/tty")
        .ok()
        .and_then(|metadata| char_device_id(&metadata));
    match (alias, stdin_device()) {
        (Some(alias), Some(device)) if alias == device => Input::ControllingTerminal,
        _ => Input::Stdin,
    }
}

fn walk(mut read: impl FnMut(u32) -> Option<ProcessInfo>) -> Vec<LineageEntry> {
    let mut entries = Vec::new();
    let mut pid = std::process::id();
    for _ in 0..MAX_DEPTH {
        let Some(info) = read(pid) else {
            entries.push(LineageEntry::Unreadable);
            return entries;
        };
        if !info.in_session {
            return entries;
        }
        entries.push(
            info.terminal
                .map_or(LineageEntry::NoTerminal, LineageEntry::Terminal),
        );
        if pid == 1 || info.ppid == 0 {
            return entries;
        }
        pid = info.ppid;
    }
    entries.push(LineageEntry::Unreadable);
    entries
}

#[cfg(target_os = "linux")]
fn read_process(pid: u32) -> Option<ProcessInfo> {
    parse_stat(&std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?)
}
#[cfg(target_os = "linux")]
fn device_id_from_rdev(rdev: u64) -> u64 {
    u64::from(libc::major(rdev)) << 32 | u64::from(libc::minor(rdev))
}
#[cfg(target_os = "macos")]
fn device_id_from_rdev(rdev: u64) -> u64 {
    rdev & u64::from(u32::MAX)
}
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn device_id_from_rdev(rdev: u64) -> u64 {
    rdev
}
#[cfg(target_os = "linux")]
fn device_id_from_tty_nr(tty_nr: u64) -> u64 {
    let major = (tty_nr >> 8) & 0xfff;
    let minor = (tty_nr & 0xff) | ((tty_nr >> 12) & 0xfff00);
    major << 32 | minor
}
#[cfg(target_os = "linux")]
fn parse_stat(stat: &str) -> Option<ProcessInfo> {
    let rest = stat.get(stat.rfind(')')? + 1..)?;
    let mut fields = rest.split_whitespace();
    fields.next()?;
    let ppid = fields.next()?.parse().ok()?;
    let session: u32 = fields.nth(1)?.parse().ok()?;
    let tty_nr: i32 = fields.next()?.parse().ok()?;
    let terminal = match tty_nr {
        0 => None,
        nr => Some(device_id_from_tty_nr(u64::from(nr.cast_unsigned()))),
    };
    Some(ProcessInfo {
        ppid,
        terminal,
        in_session: session != 0,
    })
}

#[cfg(target_os = "macos")]
#[repr(C)]
struct KinfoProc {
    extern_proc: [u8; 296],
    eproc_before_ppid: [u8; 264],
    e_ppid: i32,
    e_pgid: i32,
    e_jobc: i16,
    e_tdev: i32,
    eproc_after_tdev: [u8; 72],
}

#[cfg(target_os = "macos")]
const _: () = assert!(std::mem::size_of::<KinfoProc>() == 648);
#[cfg(target_os = "macos")]
const _: () = assert!(std::mem::offset_of!(KinfoProc, e_ppid) == 560);

#[cfg(target_os = "macos")]
#[expect(unsafe_code, reason = "FFI calls, each documented by a SAFETY comment")]
fn read_process(pid: u32) -> Option<ProcessInfo> {
    let mut mib = [
        libc::CTL_KERN,
        libc::KERN_PROC,
        libc::KERN_PROC_PID,
        libc::c_int::try_from(pid).ok()?,
    ];
    let mut info = std::mem::MaybeUninit::<KinfoProc>::zeroed();
    let mut len = std::mem::size_of::<KinfoProc>();
    // SAFETY: `mib` holds the four name components, `info` is a writable buffer
    // of `len` bytes, and sysctl writes at most `len` bytes into it.
    let rc = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            4,
            info.as_mut_ptr().cast(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc != 0 || len != std::mem::size_of::<KinfoProc>() {
        return None;
    }
    // SAFETY: the buffer started zeroed and the struct holds only integers and
    // byte arrays, valid for any bit pattern.
    let info = unsafe { info.assume_init() };
    Some(ProcessInfo {
        ppid: u32::try_from(info.e_ppid).ok()?,
        terminal: (info.e_tdev != 0 && info.e_tdev != -1)
            .then(|| u64::from(info.e_tdev.cast_unsigned())),
        in_session: true,
    })
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn read_process(_pid: u32) -> Option<ProcessInfo> {
    None
}

#[cfg(test)]
mod tests {
    use super::LineageEntry::{NoTerminal, Terminal, Unreadable};
    use super::*;
    use std::collections::HashMap;

    const B: u64 = 7;
    const A: u64 = 9;

    #[test]
    fn input_has_terminal_for_every_input_and_stdin_state() {
        assert!(input_has_terminal(Input::ControllingTerminal, true));
        assert!(input_has_terminal(Input::ControllingTerminal, false));
        assert!(input_has_terminal(Input::Stdin, true));
        assert!(!input_has_terminal(Input::Stdin, false));
    }

    #[test]
    fn channel_is_no_terminal_only_without_a_terminal() {
        assert!(channel_is_no_terminal(false));
        assert!(!channel_is_no_terminal(true));
    }

    #[test]
    fn run_has_no_terminal_matches_the_live_terminal_state() {
        assert_eq!(run_has_no_terminal(), !has_terminal(stdin_input()));
    }

    #[test]
    fn s5_no_terminal_anywhere_fails() {
        assert!(!lineage_is_human(&[NoTerminal, NoTerminal, NoTerminal]));
    }

    #[test]
    fn s5_empty_lineage_fails() {
        assert!(!lineage_is_human(&[]));
    }

    #[test]
    fn s5_ac5_read_failure_fails() {
        assert!(!lineage_is_human(&[Terminal(B), Unreadable]));
    }

    #[test]
    fn s5_ac5_read_failure_of_aegis_itself_fails() {
        assert!(!lineage_is_human(&[Unreadable]));
    }

    #[test]
    fn s5_terminal_less_process_below_a_terminal_fails() {
        assert!(!lineage_is_human(&[Terminal(B), NoTerminal, Terminal(B)]));
    }

    #[test]
    fn s5_aegis_without_terminal_fails() {
        assert!(!lineage_is_human(&[NoTerminal, Terminal(B)]));
    }

    #[test]
    fn s5_plain_human_chain_passes() {
        assert!(lineage_is_human(&[Terminal(B), Terminal(B), Terminal(B)]));
    }

    #[test]
    fn s5_another_terminal_above_aegis_terminal_fails() {
        assert!(!lineage_is_human(&[Terminal(B), Terminal(B), Terminal(A)]));
    }

    #[test]
    fn s5_another_terminal_above_a_terminal_less_run_fails() {
        assert!(!lineage_is_human(&[Terminal(B), NoTerminal, Terminal(A)]));
    }

    #[test]
    fn s5_terminal_less_top_above_terminals_passes() {
        assert!(lineage_is_human(&[
            Terminal(B),
            Terminal(B),
            NoTerminal,
            NoTerminal
        ]));
    }

    #[test]
    fn walk_stops_at_pid_one_and_includes_it() {
        let me = std::process::id();
        let table = HashMap::from([(me, (7, Some(B))), (7, (1, Some(B))), (1, (0, None))]);
        let entries = walk(|pid| {
            table.get(&pid).map(|&(ppid, terminal)| ProcessInfo {
                ppid,
                terminal,
                in_session: true,
            })
        });
        assert_eq!(entries, [Terminal(B), Terminal(B), NoTerminal]);
    }

    #[test]
    fn walk_stops_before_a_process_outside_every_session() {
        let me = std::process::id();
        let entries = walk(|pid| {
            Some(ProcessInfo {
                ppid: 7,
                terminal: Some(B),
                in_session: pid == me,
            })
        });
        assert_eq!(entries, [Terminal(B)]);
    }

    #[test]
    fn walk_marks_an_unreadable_parent() {
        let me = std::process::id();
        let entries = walk(|pid| {
            (pid == me).then_some(ProcessInfo {
                ppid: 7,
                terminal: Some(B),
                in_session: true,
            })
        });
        assert_eq!(entries, [Terminal(B), Unreadable]);
    }

    #[test]
    fn walk_marks_a_parent_cycle_unreadable() {
        let entries = walk(|pid| {
            Some(ProcessInfo {
                ppid: pid + 1,
                terminal: Some(B),
                in_session: true,
            })
        });
        assert_eq!(entries.last(), Some(&Unreadable));
    }

    #[test]
    fn stdin_on_the_terminal_of_aegis_is_accepted() {
        assert!(input_is_own_terminal(&[Terminal(B)], Some(B)));
    }

    #[test]
    fn stdin_on_another_device_is_rejected() {
        assert!(!input_is_own_terminal(&[Terminal(B)], Some(A)));
    }

    #[test]
    fn stdin_that_is_not_a_device_is_rejected() {
        assert!(!input_is_own_terminal(&[Terminal(B)], None));
    }

    #[test]
    fn stdin_with_aegis_holding_no_terminal_is_rejected() {
        assert!(!input_is_own_terminal(&[NoTerminal], Some(B)));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn tty_nr_and_rdev_name_the_same_device_beyond_minor_255() {
        let (major, minor) = (136, 300);
        let tty_nr = u64::from((minor & 0xff) | (major << 8) | ((minor & !0xff) << 12));
        let rdev = libc::makedev(major, minor);
        assert_eq!(device_id_from_tty_nr(tty_nr), device_id_from_rdev(rdev));
    }

    #[test]
    fn ac6_safe_command_does_no_lineage_walk() {
        let channel = resolve_channel(false, true, || panic!("lineage walked"));
        assert_eq!(channel, Channel::Human);
    }

    #[test]
    fn ac6_no_terminal_does_no_lineage_walk() {
        let channel = resolve_channel(true, false, || panic!("lineage walked"));
        assert_eq!(channel, Channel::NoTerminal);
    }

    #[test]
    fn failed_check_gives_agent_made_terminal() {
        assert_eq!(
            resolve_channel(true, true, || false),
            Channel::AgentMadeTerminal
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn parse_stat_reads_fields_after_the_last_paren() {
        let info = parse_stat("42 (a) b (c d) S 17 42 42 34816 42 0").unwrap();
        assert_eq!((info.ppid, info.terminal.is_some()), (17, true));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn parse_stat_reads_a_negative_tty_nr_as_a_unix98_pty_beyond_minor_524287() {
        let info = parse_stat("42 (x) S 17 42 42 -2147448832 42 0").unwrap();
        assert_eq!(info.terminal, Some(136 << 32 | 524_288));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn parse_stat_reads_no_terminal_as_zero() {
        let info = parse_stat("42 (x) S 1 42 42 0 -1 0").unwrap();
        assert_eq!((info.ppid, info.terminal.is_some()), (1, false));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn parse_stat_reads_session_zero_as_outside_every_session() {
        let info = parse_stat("2 (init) S 1 0 0 58624 0").unwrap();
        assert!(!info.in_session);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn parse_stat_rejects_garbage() {
        assert!(parse_stat("garbage").is_none());
    }

    #[test]
    fn current_process_lineage_is_readable() {
        assert!(!walk(read_process).contains(&Unreadable));
    }
}
