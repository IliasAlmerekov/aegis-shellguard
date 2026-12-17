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
        "git" => git_config_values(args),
        "man" => man_values(args),
        "ssh" | "scp" | "sftp" => ssh_option_values(args),
        "rsync" => rsync_values(args),
        "rg" => long_option_values("--pre", args),
        "ag" => long_option_values("--pager", args),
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

fn long_option_values<'a>(flag: &str, args: &[&'a str]) -> Vec<ExecutorOption<'a>> {
    let mut found = Vec::new();
    for (index, &tok) in args.iter().enumerate() {
        if tok == "--"
            && !index
                .checked_sub(1)
                .is_some_and(|prev| args[prev].starts_with('-'))
        {
            break;
        }
        let separate = tok == flag;
        let value = if separate {
            args.get(index + 1).copied()
        } else {
            tok.strip_prefix(flag)
                .and_then(|rest| rest.strip_prefix('='))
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
