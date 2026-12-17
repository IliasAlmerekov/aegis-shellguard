use std::borrow::Cow;
use std::collections::HashSet;

use super::{
    COMMAND_STARTING_KEYWORDS, EnvSplit, ProgramResolution, effective_program_resolution,
    program_basename, split_tokens,
};
use crate::executor_values::executor_values_at_starts;

const MAX_NESTED_DEPTH: usize = 8;

#[derive(Default)]
struct Walk {
    visited: HashSet<String>,
    depth_exceeded: bool,
}

pub fn extract_nested_commands(cmd: &str) -> Vec<String> {
    extract_nested_commands_checked(cmd).0
}

pub fn extract_nested_commands_checked(cmd: &str) -> (Vec<String>, bool) {
    let tokens = split_tokens(cmd);
    let mut walk = Walk::default();
    let nested = try_unwrap_shell_tokens(&tokens, &mut walk, 0)
        .map(|unwrapped| unwrapped.nested)
        .unwrap_or_default();
    (nested, walk.depth_exceeded)
}

struct Unwrapped {
    nested: Vec<String>,
    carries_executor_values: bool,
}

fn try_unwrap_shell_tokens(tokens: &[String], walk: &mut Walk, depth: usize) -> Option<Unwrapped> {
    let refs: Vec<&str> = tokens.iter().map(String::as_str).collect();
    let leading_keywords = refs
        .iter()
        .take_while(|token| **token == "{" || COMMAND_STARTING_KEYWORDS.contains(token))
        .count();
    let refs = &refs[leading_keywords..];
    let mut inners: Vec<String> = Vec::new();
    let mut ssh_seen = false;
    let ProgramResolution { starts, env_split } = effective_program_resolution(refs);
    let executor_values = executor_values_at_starts(refs, &starts);
    let carries_executor_values = !executor_values.is_empty();
    inners.extend(executor_values.into_iter().map(Cow::into_owned));
    inners.extend(env_split.splits.iter().map(env_split_command));
    for start in starts {
        if program_basename(refs[start]) != "ssh" {
            inners.extend(command_strings_at(refs, start));
        } else if !ssh_seen {
            ssh_seen = true;
            let end = refs
                .iter()
                .rposition(|token| needs_remote_reparse(token))
                .map_or(0, |last| last + 1);
            inners.extend((start + 1..end).map(|from| refs[from..].join(" ")));
        }
    }
    inners.dedup();
    if inners.is_empty() {
        return None;
    }

    let mut result = Vec::new();
    for inner in inners {
        if walk.visited.insert(inner.clone()) {
            result.extend(split_inner_commands(&inner, walk, depth + 1));
        }
    }
    Some(Unwrapped {
        nested: result,
        carries_executor_values,
    })
}

fn env_split_command(split: &EnvSplit<'_>) -> String {
    let mut words: Vec<Cow<'_, str>> = split
        .assignments
        .iter()
        .map(|token| shell_word(token))
        .collect();
    let value = split.value.trim();
    if value.starts_with('-') {
        words.push(Cow::Borrowed("env"));
    }
    if !value.is_empty() {
        words.push(Cow::Borrowed(value));
    }
    words.extend(split.rest.iter().map(|token| shell_word(token)));
    words.join(" ")
}

fn shell_word(token: &str) -> Cow<'_, str> {
    if !token.is_empty() && !needs_remote_reparse(token) {
        Cow::Borrowed(token)
    } else {
        Cow::Owned(format!("'{}'", token.replace('\'', "'\\''")))
    }
}

fn command_strings_at(tokens: &[&str], start: usize) -> Vec<String> {
    let rest = &tokens[start + 1..];
    match program_basename(tokens[start]) {
        "bash" | "sh" | "dash" | "zsh" | "ksh" | "fish" => shell_command_string(rest)
            .map(str::to_owned)
            .into_iter()
            .collect(),
        "su" | "runuser" => su_command_string(rest)
            .map(str::to_owned)
            .into_iter()
            .collect(),
        _ => Vec::new(),
    }
}

fn shell_command_string<'a>(args: &[&'a str]) -> Option<&'a str> {
    let rel_c = args.iter().position(|t| is_short_c_bundle(t))?;
    args.get(rel_c + 1).copied()
}

fn su_command_string<'a>(args: &[&'a str]) -> Option<&'a str> {
    for (index, &token) in args.iter().enumerate() {
        for prefix in ["--command=", "--session-command="] {
            if let Some(value) = token.strip_prefix(prefix) {
                return Some(value);
            }
        }
        if matches!(token, "--command" | "--session-command") || is_short_c_bundle(token) {
            return args.get(index + 1).copied();
        }
        if let Some(value) = attached_short_c_value(token) {
            return Some(value);
        }
    }
    None
}

fn needs_remote_reparse(token: &str) -> bool {
    !token
        .chars()
        .all(|c| c.is_alphanumeric() || "_-.,/:@%+=".contains(c))
}

fn is_short_c_bundle(token: &str) -> bool {
    token.starts_with('-') && !token.starts_with("--") && token.ends_with('c')
}

fn attached_short_c_value(token: &str) -> Option<&str> {
    let letters = token.strip_prefix('-').filter(|l| !l.starts_with('-'))?;
    let (_, value) = letters.split_once('c')?;
    (!value.is_empty()).then_some(value)
}

fn split_inner_commands(inner: &str, walk: &mut Walk, depth: usize) -> Vec<String> {
    if depth > MAX_NESTED_DEPTH {
        walk.depth_exceeded = true;
        return Vec::new();
    }
    let mut all_sub_cmds: Vec<Vec<String>> = Vec::new();
    for line in inner.split('\n') {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let line_tokens = split_tokens(line);
        all_sub_cmds.extend(split_by_separators(line_tokens));
    }

    let mut result = Vec::new();
    for cmd_tokens in all_sub_cmds {
        if let Some(unwrapped) = try_unwrap_shell_tokens(&cmd_tokens, walk, depth) {
            if unwrapped.carries_executor_values {
                result.push(cmd_tokens.join(" "));
            }
            result.extend(unwrapped.nested);
        } else {
            result.push(cmd_tokens.join(" "));
        }
    }
    result
}

fn split_by_separators(tokens: Vec<String>) -> Vec<Vec<String>> {
    let mut commands: Vec<Vec<String>> = Vec::new();
    let mut current: Vec<String> = Vec::new();
    for tok in tokens {
        if matches!(tok.as_str(), ";" | "&&" | "||" | "|") {
            if !current.is_empty() {
                commands.push(current);
                current = Vec::new();
            }
        } else {
            current.push(tok);
        }
    }
    if !current.is_empty() {
        commands.push(current);
    }
    commands
}
