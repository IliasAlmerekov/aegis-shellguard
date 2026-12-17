use std::borrow::Cow;

use crate::{effective_program_starts, environment_assignment, program_basename};

pub const EXECUTOR_ENV_VARS: &[&str] = &[
    "PAGER",
    "GIT_PAGER",
    "MANPAGER",
    "EDITOR",
    "VISUAL",
    "GIT_EDITOR",
    "GIT_SSH_COMMAND",
    "GIT_SSH",
    "GIT_ASKPASS",
    "SSH_ASKPASS",
    "GIT_EXTERNAL_DIFF",
    "GIT_SEQUENCE_EDITOR",
    "GIT_PROXY_COMMAND",
    "BROWSER",
    "LESSOPEN",
    "LESSCLOSE",
    "RSYNC_RSH",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExecutorOption<'a> {
    pub value: &'a str,
    pub names_env_var: bool,
    pub separate_token: Option<&'a str>,
    pub git_alias: bool,
}

impl<'a> ExecutorOption<'a> {
    pub fn command_string(&self, value: &'a str) -> Cow<'a, str> {
        if self.git_alias && !value.starts_with('!') {
            Cow::Owned(format!("git {value}"))
        } else {
            Cow::Borrowed(value)
        }
    }
}

pub fn env_executor_values<'a>(tokens: &[&'a str]) -> Vec<&'a str> {
    tokens
        .iter()
        .filter_map(|token| environment_assignment(token))
        .filter(|(name, _)| EXECUTOR_ENV_VARS.contains(name))
        .map(|(_, value)| value)
        .collect()
}

pub fn assignment_keyword_args<'a, 'b>(tokens: &'b [&'a str]) -> Option<&'b [&'a str]> {
    let (keyword, rest) = tokens.split_first()?;
    if !matches!(
        program_basename(keyword),
        "export" | "readonly" | "declare" | "typeset" | "local"
    ) {
        return None;
    }
    let flags = rest.iter().take_while(|tok| tok.starts_with('-')).count();
    Some(&rest[flags..])
}

pub fn prefix_assignment_values<'a>(tokens: &[&'a str], name: &str) -> Vec<&'a str> {
    let end = effective_program_starts(tokens)
        .first()
        .copied()
        .unwrap_or(tokens.len());
    assignment_values_before(tokens, end, name)
}

pub fn prefix_executor_values<'a>(tokens: &[&'a str]) -> Vec<&'a str> {
    if !tokens.iter().any(|token| is_executor_assignment(token)) {
        return Vec::new();
    }
    effective_program_starts(tokens)
        .first()
        .map_or_else(Vec::new, |&start| env_executor_values(&tokens[..start]))
}

fn is_executor_assignment(token: &str) -> bool {
    environment_assignment(token).is_some_and(|(name, _)| EXECUTOR_ENV_VARS.contains(&name))
}

fn assignment_values_before<'a>(tokens: &[&'a str], end: usize, name: &str) -> Vec<&'a str> {
    tokens[..end]
        .iter()
        .filter_map(|token| environment_assignment(token))
        .filter_map(|(defined, value)| (defined == name).then_some(value))
        .collect()
}

pub fn option_executor_values<'a>(program: &str, args: &[&'a str]) -> Vec<ExecutorOption<'a>> {
    match program_basename(program) {
        "git" => {
            let mut found = git_config_values(args);
            if let Some(rebase) = args.iter().position(|&tok| tok == "rebase") {
                found.extend(git_rebase_exec_values(&args[rebase + 1..]));
            }
            found
        }
        "flock" => flock_values(args),
        "script" => script_values(args),
        "tar" => tar_values(args),
        "man" => man_values(args),
        "ssh" | "scp" | "sftp" => ssh_option_values(args),
        "rsync" => rsync_values(args),
        "rg" => long_option_values("--pre", "--pre", args),
        "ag" => long_option_values("--pager", "--pager", args),
        _ => Vec::new(),
    }
}

pub(crate) fn executor_values_at_starts<'a>(
    tokens: &[&'a str],
    starts: &[usize],
) -> Vec<Cow<'a, str>> {
    let mut values: Vec<Cow<'a, str>> = Vec::new();
    let mut add = |value: Cow<'a, str>| {
        let command = match value {
            Cow::Borrowed(value) => Cow::Borrowed(value.trim_start_matches(['|', '!', '-']).trim()),
            owned @ Cow::Owned(_) => owned,
        };
        if !command.is_empty() {
            values.push(command);
        }
    };
    if starts.is_empty() {
        for value in env_executor_values(tokens) {
            add(Cow::Borrowed(value));
        }
    }
    for &start in starts {
        let before = &tokens[..start];
        let after = &tokens[start + 1..];
        for value in env_executor_values(before) {
            add(Cow::Borrowed(value));
        }
        if let Some(args) = assignment_keyword_args(&tokens[start..]) {
            for value in env_executor_values(args) {
                add(Cow::Borrowed(value));
            }
        }
        for option in option_executor_values(tokens[start], after) {
            if !option.names_env_var {
                add(option.command_string(option.value));
            } else {
                for resolved in assignment_values_before(tokens, start, option.value) {
                    add(option.command_string(resolved));
                }
            }
        }
    }
    values
}

fn ssh_option_values<'a>(args: &[&'a str]) -> Vec<ExecutorOption<'a>> {
    let mut found = Vec::new();
    for (idx, token) in args.iter().enumerate() {
        let Some(group) = token.strip_prefix('-').filter(|g| !g.starts_with('-')) else {
            continue;
        };
        let Some((_, glued)) = group.split_once('o') else {
            continue;
        };
        let separate_token = if glued.is_empty() {
            args.get(idx + 1).copied()
        } else {
            None
        };
        let option = separate_token.or(Some(glued).filter(|g| !g.is_empty()));
        if let Some((key, value)) = option.and_then(ssh_option_key_value)
            && ["ProxyCommand", "LocalCommand", "KnownHostsCommand"]
                .into_iter()
                .any(|executor_key| key.eq_ignore_ascii_case(executor_key))
        {
            found.push(ExecutorOption {
                value,
                names_env_var: false,
                separate_token,
                git_alias: false,
            });
        }
    }
    found
}

fn ssh_option_key_value(option: &str) -> Option<(&str, &str)> {
    let option = option.trim_start();
    let key_end = option.find(|c: char| c == '=' || c.is_whitespace())?;
    let (key, rest) = option.split_at(key_end);
    let rest = rest.trim_start();
    let value = rest.strip_prefix('=').unwrap_or(rest).trim_start();
    Some((key, value))
}

const EXACT_CONFIG_KEYS: [&str; 12] = [
    "core.pager",
    "core.editor",
    "core.sshcommand",
    "core.askpass",
    "core.gitproxy",
    "core.fsmonitor",
    "diff.external",
    "credential.helper",
    "sequence.editor",
    "gpg.program",
    "uploadpack.packobjectshook",
    "sendemail.sendmailcmd",
];

const CONFIG_KEY_PREFIXES: [&str; 2] = ["alias.", "pager."];

const CONFIG_KEY_FAMILIES: [(&str, &str); 8] = [
    ("credential.", ".helper"),
    ("gpg.", ".program"),
    ("filter.", ".clean"),
    ("filter.", ".smudge"),
    ("filter.", ".process"),
    ("diff.", ".command"),
    ("diff.", ".textconv"),
    ("merge.", ".driver"),
];

fn is_executor_config_key(key: &str) -> bool {
    EXACT_CONFIG_KEYS
        .iter()
        .any(|exact| key.eq_ignore_ascii_case(exact))
        || CONFIG_KEY_PREFIXES
            .iter()
            .any(|prefix| starts_with_ignore_case(key, prefix))
        || CONFIG_KEY_FAMILIES.iter().any(|(prefix, suffix)| {
            key.len() >= prefix.len() + suffix.len()
                && starts_with_ignore_case(key, prefix)
                && key.as_bytes()[key.len() - suffix.len()..]
                    .eq_ignore_ascii_case(suffix.as_bytes())
        })
}

fn starts_with_ignore_case(text: &str, prefix: &str) -> bool {
    text.as_bytes()
        .get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix.as_bytes()))
}

fn git_config_values<'a>(args: &[&'a str]) -> Vec<ExecutorOption<'a>> {
    let mut found = Vec::new();
    for (index, &tok) in args.iter().enumerate() {
        let next = args.get(index + 1).copied();
        let (assignment, names_env_var, separate) = if tok == "-c" {
            (next, false, true)
        } else if tok == "--config-env" {
            (next, true, true)
        } else if let Some(rest) = tok.strip_prefix("-c") {
            (Some(rest), false, false)
        } else {
            (tok.strip_prefix("--config-env="), true, false)
        };
        if let Some((key, value)) = assignment.and_then(|a| a.split_once('='))
            && is_executor_config_key(key)
        {
            found.push(ExecutorOption {
                value,
                names_env_var,
                separate_token: assignment.filter(|_| separate),
                git_alias: starts_with_ignore_case(key, "alias."),
            });
        }
    }
    found
}

fn man_values<'a>(args: &[&'a str]) -> Vec<ExecutorOption<'a>> {
    let mut found = Vec::new();
    for (index, &tok) in args.iter().enumerate() {
        let separate = tok == "-P" || tok == "--pager";
        let value = if separate {
            args.get(index + 1).copied()
        } else {
            tok.strip_prefix("--pager=")
                .or_else(|| tok.strip_prefix("-P").filter(|v| !v.is_empty()))
        };
        if let Some(value) = value {
            found.push(ExecutorOption {
                value,
                names_env_var: false,
                separate_token: separate.then_some(value),
                git_alias: false,
            });
        }
    }
    found
}

fn rsync_values<'a>(args: &[&'a str]) -> Vec<ExecutorOption<'a>> {
    let mut found = Vec::new();
    for (index, &tok) in args.iter().enumerate() {
        let next = args.get(index + 1).copied();
        let (value, separate) = if tok == "--rsh" {
            (next, true)
        } else if let Some(value) = tok.strip_prefix("--rsh=") {
            (Some(value), false)
        } else if let Some(group) = tok.strip_prefix('-').filter(|g| !g.starts_with('-'))
            && let Some((_, glued)) = group.split_once('e')
        {
            if glued.is_empty() {
                (next, true)
            } else {
                (Some(glued), false)
            }
        } else {
            continue;
        };
        if let Some(value) = value {
            found.push(ExecutorOption {
                value,
                names_env_var: false,
                separate_token: separate.then_some(value),
                git_alias: false,
            });
        }
    }
    found
}

fn executor_option<'a>(value: &'a str, separate_token: Option<&'a str>) -> ExecutorOption<'a> {
    ExecutorOption {
        value,
        names_env_var: false,
        separate_token,
        git_alias: false,
    }
}

/// Whether getopt reads `name` as the long option `flag`; `shortest` is the
/// shortest prefix that no other option of the program shares.
fn abbreviates(name: &str, flag: &str, shortest: &str) -> bool {
    name.starts_with(shortest) && flag.starts_with(name)
}

/// The first letter of a short bundle that takes a value, and the rest of the bundle.
pub(crate) fn short_value_option<'a>(
    token: &'a str,
    value_letters: &str,
) -> Option<(char, &'a str)> {
    let group = token.strip_prefix('-').filter(|g| !g.starts_with('-'))?;
    let mut rest = group[group.find(|c| value_letters.contains(c))?..].chars();
    Some((rest.next()?, rest.as_str()))
}

/// The value of a short option: the rest of its bundle, else the next token.
fn short_option_value<'a>(glued: &'a str, next: Option<&'a str>) -> Option<ExecutorOption<'a>> {
    if glued.is_empty() {
        next.map(|next| executor_option(next, Some(next)))
    } else {
        Some(executor_option(glued, None))
    }
}

pub(crate) fn is_short_c_bundle(token: &str) -> bool {
    token.starts_with('-') && !token.starts_with("--") && token.ends_with('c')
}

pub(crate) fn attached_short_c_value(token: &str) -> Option<&str> {
    let letters = token.strip_prefix('-').filter(|l| !l.starts_with('-'))?;
    let (_, value) = letters.split_once('c')?;
    (!value.is_empty()).then_some(value)
}

/// The `-c`/`--command` value of `flock` or `script` that starts at `token`.
fn c_option_value<'a>(
    token: &'a str,
    shortest: &str,
    next: Option<&'a str>,
) -> Option<ExecutorOption<'a>> {
    let long_glued = token
        .split_once('=')
        .filter(|(name, _)| abbreviates(name, "--command", shortest))
        .map(|(_, value)| value);
    if let Some(value) = long_glued.or_else(|| attached_short_c_value(token)) {
        return Some(executor_option(value, None));
    }
    next.filter(|_| abbreviates(token, "--command", shortest) || is_short_c_bundle(token))
        .map(|next| executor_option(next, Some(next)))
}

fn script_values<'a>(args: &[&'a str]) -> Vec<ExecutorOption<'a>> {
    args.iter()
        .enumerate()
        .filter_map(|(index, &tok)| c_option_value(tok, "--c", args.get(index + 1).copied()))
        .collect()
}

/// `flock` takes `-c` among its own leading options or right after the lock file.
/// Further on it belongs to the program `flock` runs, such as `grep -c`.
fn flock_values<'a>(args: &[&'a str]) -> Vec<ExecutorOption<'a>> {
    let command_at = |index: usize| {
        let token = args.get(index).copied()?;
        c_option_value(token, "--com", args.get(index + 1).copied())
    };
    let mut found = Vec::new();
    let mut index = 0;
    while let Some(&token) = args.get(index) {
        if token == "--" {
            index += 1;
            break;
        }
        if !token.starts_with('-') {
            break;
        }
        if let Some(option) = command_at(index) {
            index += 1 + usize::from(option.separate_token.is_some());
            found.push(option);
            continue;
        }
        let takes_next = short_value_option(token, "wE").is_some_and(|(_, rest)| rest.is_empty())
            || ["--timeout", "--wait", "--conflict-exit-code"]
                .iter()
                .any(|flag| abbreviates(token, flag, "--"));
        index += if takes_next { 2 } else { 1 };
    }
    found.extend(command_at(index + 1));
    found
}

/// Each GNU `tar` command option with its shortest unambiguous prefix.
const TAR_COMMAND_FLAGS: [(&str, &str); 6] = [
    ("--to-command", "--to-c"),
    ("--use-compress-program", "--use"),
    ("--info-script", "--inf"),
    ("--new-volume-script", "--new-"),
    ("--rsh-command", "--rs"),
    ("--rmt-command", "--rm"),
];

const TAR_VALUE_LETTERS: &str = "fCTXbgKLNVHIF";

fn tar_values<'a>(args: &[&'a str]) -> Vec<ExecutorOption<'a>> {
    let mut found: Vec<_> = TAR_COMMAND_FLAGS
        .iter()
        .flat_map(|&(flag, shortest)| long_option_values(flag, shortest, args))
        .collect();
    found.extend(
        long_option_values("--checkpoint-action", "--checkpoint-", args)
            .into_iter()
            .filter_map(|option| {
                let value = option.value.strip_prefix("exec=")?;
                Some(ExecutorOption { value, ..option })
            }),
    );
    for (index, &tok) in args.iter().enumerate() {
        if let Some(('I' | 'F', glued)) = short_value_option(tok, TAR_VALUE_LETTERS) {
            found.extend(short_option_value(glued, args.get(index + 1).copied()));
        }
    }
    found.extend(tar_old_style_values(args));
    found
}

/// The old syntax, `tar xIf CMD a.tar`: each value letter of the first word takes
/// the next token in turn. `tar` runs only with an operation, so a word without
/// one and with no later option is not that syntax.
fn tar_old_style_values<'a>(args: &[&'a str]) -> Vec<ExecutorOption<'a>> {
    let Some((word, rest)) = args.split_first() else {
        return Vec::new();
    };
    let has_operation = word.contains(['A', 'c', 'd', 't', 'r', 'u', 'x'])
        || rest.iter().any(|token| token.starts_with('-'));
    if word.starts_with('-') || !has_operation {
        return Vec::new();
    }
    word.chars()
        .filter(|&letter| TAR_VALUE_LETTERS.contains(letter))
        .zip(rest)
        .filter(|(letter, _)| matches!(letter, 'I' | 'F'))
        .map(|(_, &value)| executor_option(value, Some(value)))
        .collect()
}

fn git_rebase_exec_values<'a>(args: &[&'a str]) -> Vec<ExecutorOption<'a>> {
    let mut found = long_option_values("--exec", "--ex", args);
    for (index, &tok) in args.iter().enumerate() {
        // `-S` and `-r` take an optional value from the rest of the bundle.
        if let Some(('x', glued)) = short_value_option(tok, "CsSrxX") {
            found.extend(short_option_value(glued, args.get(index + 1).copied()));
        }
    }
    found
}

fn long_option_values<'a>(flag: &str, shortest: &str, args: &[&'a str]) -> Vec<ExecutorOption<'a>> {
    let mut found = Vec::new();
    for (index, &tok) in args.iter().enumerate() {
        if tok == "--"
            && !index
                .checked_sub(1)
                .is_some_and(|prev| args[prev].starts_with('-'))
        {
            break;
        }
        let (name, glued) = tok
            .split_once('=')
            .map_or((tok, None), |(name, value)| (name, Some(value)));
        if !abbreviates(name, flag, shortest) {
            continue;
        }
        let separate = glued.is_none();
        let value = glued.or_else(|| args.get(index + 1).copied());
        if let Some(value) = value {
            found.push(ExecutorOption {
                value,
                names_env_var: false,
                separate_token: separate.then_some(value),
                git_alias: false,
            });
        }
    }
    found
}
