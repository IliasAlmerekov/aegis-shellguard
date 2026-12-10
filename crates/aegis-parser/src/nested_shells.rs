use std::collections::HashSet;

use super::{effective_program_starts, program_basename, split_tokens};

pub fn extract_nested_commands(cmd: &str) -> Vec<String> {
    let tokens = split_tokens(cmd);
    try_unwrap_shell_tokens(&tokens, &mut HashSet::new()).unwrap_or_default()
}

fn try_unwrap_shell_tokens(
    tokens: &[String],
    visited: &mut HashSet<String>,
) -> Option<Vec<String>> {
    let refs: Vec<&str> = tokens.iter().map(String::as_str).collect();
    let mut inners: Vec<String> = Vec::new();
    let mut ssh_seen = false;
    for start in effective_program_starts(&refs) {
        if program_basename(refs[start]) != "ssh" {
            inners.extend(command_strings_at(&refs, start));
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
        if visited.insert(inner.clone()) {
            result.extend(split_inner_commands(&inner, visited));
        }
    }
    Some(result)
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

fn split_inner_commands(inner: &str, visited: &mut HashSet<String>) -> Vec<String> {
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
        if let Some(nested) = try_unwrap_shell_tokens(&cmd_tokens, visited) {
            result.extend(nested);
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
