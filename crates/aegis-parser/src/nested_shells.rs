use std::borrow::Cow;
use std::collections::HashSet;

use super::{
    COMMAND_STARTING_KEYWORDS, EnvSplit, ProgramResolution, effective_program_resolution,
    effective_program_starts, program_basename, split_tokens,
};
use crate::executor_values::{
    abbreviates, attached_short_c_value, executor_values_at_starts, is_short_c_bundle,
    short_value_option,
};

const MAX_NESTED_DEPTH: usize = 8;

struct OperandSyntax {
    value_letters: &'static str,
    value_flags: &'static [&'static str],
    abbreviable: &'static [(&'static str, &'static str)],
    ends: &'static [&'static str],
    argv_option: Option<(char, &'static str)>,
}

const WATCH: OperandSyntax = OperandSyntax {
    value_letters: "nq",
    value_flags: &["--interval", "--equexit"],
    abbreviable: &[
        ("--interval", "--i"),
        ("--equexit", "--eq"),
        ("--exec", "--ex"),
    ],
    ends: &[],
    argv_option: Some(('x', "--exec")),
};

const PARALLEL: OperandSyntax = OperandSyntax {
    value_letters: "jSIad",
    value_flags: &[
        "--jobs",
        "--sshlogin",
        "--colsep",
        "--arg-file",
        "--delimiter",
    ],
    abbreviable: &[],
    ends: &[":::", "::::"],
    argv_option: None,
};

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
    keeps_leaf: bool,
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
    let keeps_leaf = !executor_values.is_empty()
        || starts
            .iter()
            .any(|&start| program_basename(refs[start]) == "parallel");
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
        keeps_leaf,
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
        "su" => su_command_strings(rest, "cgGsw"),
        "runuser" => su_command_strings(rest, "cgGswu"),
        "watch" => operand_command_strings(rest, &WATCH),
        "parallel" => operand_command_strings(rest, &PARALLEL),
        _ => Vec::new(),
    }
}

fn operand_command_strings(args: &[&str], syntax: &OperandSyntax) -> Vec<String> {
    let mut keeps_argv = false;
    let mut index = 0;
    while let Some(&token) = args.get(index) {
        if token == "--" {
            index += 1;
            break;
        }
        if !token.starts_with('-') {
            break;
        }
        let name = syntax
            .abbreviable
            .iter()
            .find(|(flag, shortest)| abbreviates(token, flag, shortest))
            .map_or(token, |&(flag, _)| flag);
        if let Some((letter, long)) = syntax.argv_option {
            let flags = token
                .strip_prefix('-')
                .filter(|group| !group.starts_with('-'))
                .and_then(|group| group.split(|c| syntax.value_letters.contains(c)).next());
            keeps_argv |= name == long || flags.is_some_and(|flags| flags.contains(letter));
        }
        let takes_next = syntax.value_flags.contains(&name)
            || short_value_option(token, syntax.value_letters)
                .is_some_and(|(_, rest)| rest.is_empty());
        index += if takes_next { 2 } else { 1 };
    }
    let operands: Vec<&str> = args
        .get(index..)
        .unwrap_or_default()
        .iter()
        .take_while(|token| !syntax.ends.contains(token))
        .copied()
        .collect();
    let commands = if keeps_argv {
        let words: Vec<_> = operands.iter().map(|token| shell_word(token)).collect();
        std::iter::once(0)
            .chain(
                effective_program_starts(&operands)
                    .into_iter()
                    .filter(|&start| start > 0),
            )
            .filter_map(|start| words.get(start..))
            .map(|words| words.join(" "))
            .collect()
    } else {
        vec![operands.join(" ")]
    };
    commands
        .into_iter()
        .filter(|command| !command.trim().is_empty())
        .collect()
}

fn shell_command_string<'a>(args: &[&'a str]) -> Option<&'a str> {
    let rel_c = args.iter().position(|t| is_short_c_bundle(t))?;
    args.get(rel_c + 1).copied()
}

fn su_command_strings(args: &[&str], value_letters: &str) -> Vec<String> {
    let mut commands = Vec::new();
    let mut tokens = args.iter().copied();
    while let Some(token) = tokens.next() {
        if token == "--" {
            let tail: Vec<&str> = tokens.collect();
            commands.extend(target_shell_command_strings(&tail));
            break;
        }
        if let Some(value) = long_command_value(token) {
            commands.push(value.to_owned());
            continue;
        }
        let option = if is_long_command(token) {
            Some(('c', ""))
        } else {
            short_value_option(token, value_letters)
        };
        let Some((letter, rest)) = option else {
            continue;
        };
        let value = if rest.is_empty() {
            tokens.next()
        } else {
            Some(rest)
        };
        if letter == 'c' {
            commands.extend(value.map(str::to_owned));
        }
    }
    commands
}

fn target_shell_command_strings(args: &[&str]) -> Vec<String> {
    let mut commands = Vec::new();
    for (index, &token) in args.iter().enumerate() {
        let short_c = token
            .strip_prefix('-')
            .is_some_and(|letters| !letters.starts_with('-') && letters.contains('c'));
        if short_c || is_long_command(token) {
            commands.extend(args.get(index + 1).map(|&next| next.to_owned()));
        }
        commands.extend(
            long_command_value(token)
                .or_else(|| attached_short_c_value(token))
                .map(str::to_owned),
        );
    }
    commands
}

fn is_long_command(token: &str) -> bool {
    matches!(token, "--command" | "--session-command")
}

fn long_command_value(token: &str) -> Option<&str> {
    token
        .strip_prefix("--command=")
        .or_else(|| token.strip_prefix("--session-command="))
}

fn needs_remote_reparse(token: &str) -> bool {
    !token
        .chars()
        .all(|c| c.is_alphanumeric() || "_-.,/:@%+=".contains(c))
}

pub(crate) fn quoted_leaf_word(token: &str) -> Cow<'_, str> {
    if needs_remote_reparse(token) {
        Cow::Owned(format!(
            "\"{}\"",
            token.replace('\\', "\\\\").replace('"', "\\\"")
        ))
    } else {
        Cow::Borrowed(token)
    }
}

fn push_leaf(leaves: &mut Vec<String>, tokens: &[String]) {
    leaves.push(tokens.join(" "));
    if tokens.iter().any(|token| needs_remote_reparse(token)) {
        let words: Vec<_> = tokens.iter().map(|token| quoted_leaf_word(token)).collect();
        leaves.push(words.join(" "));
    }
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
            if unwrapped.keeps_leaf {
                push_leaf(&mut result, &cmd_tokens);
            }
            result.extend(unwrapped.nested);
        } else {
            push_leaf(&mut result, &cmd_tokens);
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
