use super::*;

fn programs(command: &str) -> Vec<String> {
    let tokens = split_tokens(command);
    let refs: Vec<&str> = tokens.iter().map(String::as_str).collect();
    effective_token_slices(&refs)
        .into_iter()
        .map(|slice| slice.tokens.join(" "))
        .collect()
}

fn reaches(command: &str, effective: &str) -> bool {
    programs(command)
        .iter()
        .any(|candidate| candidate == effective)
}

#[test]
fn recognized_heads_make_every_later_token_a_candidate() {
    for command in [
        "docker exec pg dropdb d",
        "docker -H tcp://h:2375 exec pg dropdb d",
        "docker container exec pg dropdb d",
        "docker compose -f f.yml exec db dropdb d",
        "docker-compose run db dropdb d",
        "podman-compose exec db dropdb d",
        "kubectl -n ns exec p -- dropdb d",
        "lxc exec c -- dropdb d",
        "nsenter -t 1 -m dropdb d",
        "chroot /mnt dropdb d",
        "machinectl shell c /usr/bin/dropdb d",
        "runuser -u postgres -- dropdb d",
        "su postgres dropdb d",
        "ssh host -p 22 dropdb d",
        "docker exec -e \"\" c dropdb d",
        "docker exec --new-flag v pg dropdb d",
        "docker exec c -- dropdb d",
        "kubectl exec p dropdb d",
    ] {
        assert!(reaches(command, "dropdb d"), "{command:?}");
    }
}

#[test]
fn launcher_keeps_its_own_start() {
    assert!(reaches(
        "docker exec pg dropdb d",
        "docker exec pg dropdb d"
    ));
    assert!(reaches("kubectl exec p -- ls", "kubectl exec p -- ls"));
}

#[test]
fn subcommands_that_are_not_launcher_heads_return_none() {
    for command in [
        "docker rmi x",
        "docker ps",
        "docker system prune",
        "docker compose up",
        "kubectl delete pod p",
        "kubectl get pods",
        "lxc list",
        "machinectl list",
        "docker",
        "kubectl",
    ] {
        assert_eq!(programs(command).len(), 1, "{command:?}");
    }
}

#[test]
fn launcher_without_inner_program_does_not_panic() {
    for command in [
        "docker exec",
        "kubectl exec",
        "nsenter",
        "chroot",
        "su",
        "ssh",
    ] {
        assert!(!programs(command).is_empty(), "{command:?}");
    }
}

#[test]
fn nested_launchers_resolve_through_every_layer() {
    assert!(reaches("sudo docker exec c dropdb d", "dropdb d"));
    assert!(reaches("docker exec c sudo dropdb d", "dropdb d"));
    assert!(reaches("kubectl exec p -- sudo -u pg dropdb d", "dropdb d"));
}

#[test]
fn option_values_after_equals_are_candidate_programs() {
    assert!(reaches(
        "docker run --entrypoint=dropdb pg d",
        "dropdb pg d"
    ));
    assert!(reaches(
        "podman run --rm --entrypoint=/usr/bin/dropdb pg d",
        "dropdb pg d"
    ));
    assert!(reaches(
        "docker run --entrypoint dropdb pg d",
        "dropdb pg d"
    ));
}

#[test]
fn candidate_resolution_expands_each_start_once() {
    let command = format!("{}dropdb d", "nsenter -Q ".repeat(200));
    let started = std::time::Instant::now();
    assert!(reaches(&command, "dropdb d"));
    assert!(started.elapsed() < std::time::Duration::from_millis(500));
}

#[test]
fn nested_su_and_runuser_command_strings_are_extracted() {
    for command in [
        "su postgres -c 'dropdb d'",
        "su - postgres -c 'dropdb d'",
        "su -c 'dropdb d' postgres",
        "su --command='dropdb d'",
        "su --command 'dropdb d'",
        "su --session-command 'dropdb d'",
        "su -lc 'dropdb d' postgres",
        "su postgres -c'dropdb d'",
        "su -- postgres -c 'dropdb d'",
        "su bob -- -c 'dropdb d'",
        "runuser postgres -c 'dropdb d'",
        "sudo su postgres -c 'dropdb d'",
    ] {
        assert_eq!(
            extract_nested_commands(command),
            ["dropdb d"],
            "{command:?}"
        );
    }
    assert_eq!(
        extract_nested_commands("su -c 'dropdb a; dropdb b'"),
        ["dropdb a", "dropdb b"]
    );
}

#[test]
fn su_without_a_command_string_extracts_nothing() {
    assert!(extract_nested_commands("su").is_empty());
    assert!(extract_nested_commands("su postgres").is_empty());
    assert!(extract_nested_commands("su -c").is_empty());
}

#[test]
fn ssh_plain_operands_are_candidate_programs() {
    for command in [
        "ssh host dropdb d",
        "ssh -p 2222 -i key host dropdb d",
        "ssh host -p 22 dropdb d",
        "ssh host -- dropdb d",
        "sudo ssh host dropdb d",
        "nice ssh host dropdb d",
        "docker exec c ssh h dropdb d",
    ] {
        assert!(reaches(command, "dropdb d"), "{command:?}");
    }
}

#[test]
fn ssh_quoted_operands_are_analysed_as_the_remote_shell_receives_them() {
    for command in [
        "ssh host 'dropdb d'",
        "ssh host -p 22 'dropdb d'",
        "sudo ssh host 'dropdb d'",
        "ssh host \"dropdb d\"",
    ] {
        assert!(
            extract_nested_commands(command)
                .iter()
                .any(|nested| nested == "dropdb d"),
            "{command:?}"
        );
    }
    assert_eq!(
        extract_nested_commands("ssh user@host 'git reset --hard'")
            .last()
            .map(String::as_str),
        Some("git reset --hard")
    );
}

#[test]
fn ssh_chain_of_plain_operands_extracts_nothing() {
    let command = format!("{}ls", "ssh -Q h ".repeat(40));
    assert!(extract_nested_commands(&command).is_empty());
}

#[test]
fn ssh_without_operands_extracts_nothing() {
    assert!(extract_nested_commands("ssh").is_empty());
}

#[test]
fn shell_behind_a_launcher_is_unwrapped() {
    for command in [
        "docker exec c sh -c 'dropdb d'",
        "kubectl exec p -- bash -c 'dropdb d'",
        "sudo bash -c 'dropdb d'",
        "env A=1 bash -c 'dropdb d'",
    ] {
        assert_eq!(
            extract_nested_commands(command),
            ["dropdb d"],
            "{command:?}"
        );
    }
}

#[test]
fn launcher_without_a_shell_extracts_nothing() {
    assert!(extract_nested_commands("docker exec c ls").is_empty());
    assert!(extract_nested_commands("docker exec c").is_empty());
}

#[test]
fn nested_ssh_chain_yields_each_distinct_command_once() {
    let command = format!("{}ls", "ssh -Q h ".repeat(40));
    let started = std::time::Instant::now();
    let nested = extract_nested_commands(&command);
    assert!(started.elapsed() < std::time::Duration::from_millis(500));
    let distinct: std::collections::HashSet<_> = nested.iter().collect();
    assert_eq!(nested.len(), distinct.len());
}
