use crate::program_basename;

fn is_launcher_head(tokens: &[&str]) -> bool {
    let Some(&first) = tokens.first() else {
        return false;
    };
    let later = |words: &[&str]| tokens[1..].iter().any(|token| words.contains(token));
    match program_basename(first) {
        "docker" | "podman" | "docker-compose" | "podman-compose" => later(&["exec", "run"]),
        "kubectl" | "lxc" => later(&["exec"]),
        "machinectl" => later(&["shell"]),
        "find" => later(&["-exec", "-execdir", "-ok", "-okdir"]),
        "git" => tokens[1..]
            .iter()
            .skip_while(|token| **token != "bisect")
            .any(|token| *token == "run"),
        "nsenter" | "chroot" | "runuser" | "su" | "ssh" | "setsid" | "stdbuf" | "ionice"
        | "taskset" | "unshare" | "chrt" | "flock" | "parallel" => true,
        _ => false,
    }
}

pub(crate) fn inner_prefix_lengths(tokens: &[&str]) -> Option<Vec<usize>> {
    is_launcher_head(tokens).then(|| (0..tokens.len()).collect())
}

pub(crate) fn option_value_programs<'a>(tokens: &[&'a str]) -> Vec<Vec<&'a str>> {
    if !is_launcher_head(tokens) {
        return Vec::new();
    }
    let mut programs = Vec::new();
    for (index, token) in tokens.iter().enumerate().skip(1) {
        let Some((option, value)) = token.split_once('=') else {
            continue;
        };
        if !option.starts_with("--") || value.is_empty() {
            continue;
        }
        let mut effective = vec![program_basename(value)];
        effective.extend(tokens[index + 1..].iter().copied());
        programs.push(effective);
    }
    programs
}
