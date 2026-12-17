use super::*;

fn assert_db010(cmd: &str) {
    assert_assessment_matches_pattern(cmd, RiskLevel::Danger, "DB-010");
}

pub(super) fn assert_same_as_inner(outer: &str, inner: &str) {
    let inner_assessment = scanner().assess(inner);
    let outer_assessment = scanner().assess(outer);
    assert_ne!(inner_assessment.risk, RiskLevel::Safe, "inner {inner:?}");
    assert_eq!(
        outer_assessment.risk, inner_assessment.risk,
        "command {outer:?} must carry the risk of {inner:?}"
    );
    for pattern in &inner_assessment.matched {
        assert!(
            outer_assessment
                .matched
                .iter()
                .any(|m| m.pattern.id == pattern.pattern.id),
            "command {outer:?} must match {} like {inner:?}",
            pattern.pattern.id
        );
    }
}

pub(super) fn assert_safe(cmd: &str) {
    let assessment = scanner().assess(cmd);
    assert_eq!(assessment.risk, RiskLevel::Safe, "command {cmd:?}");
}

#[test]
fn ac1_dropdb_behind_a_launcher_is_danger_via_db010() {
    for cmd in [
        "docker exec pg dropdb d",
        "docker exec -u postgres -w /tmp pg dropdb d",
        "podman exec c dropdb d",
        "docker run --rm img dropdb d",
        "docker compose exec db dropdb d",
        "kubectl exec p -- dropdb d",
        "runuser -u postgres -- dropdb d",
        "nsenter -t 1 -m dropdb d",
        "chroot /mnt dropdb d",
        "lxc exec c -- dropdb d",
        "machinectl shell c /usr/bin/dropdb d",
    ] {
        assert_db010(cmd);
    }
}

#[test]
fn ac2_other_program_keyed_rules_behind_a_launcher_match_like_the_inner_command() {
    assert_same_as_inner("docker exec r redis-cli FLUSHALL", "redis-cli FLUSHALL");
    assert_same_as_inner("docker exec c git reset --hard", "git reset --hard");
    assert_same_as_inner("kubectl exec p -- terraform destroy", "terraform destroy");
}

#[test]
fn ac3_global_options_before_the_subcommand_do_not_hide_the_program() {
    for cmd in [
        "kubectl -n ns exec p -- dropdb d",
        "docker -H tcp://h:2375 exec pg dropdb d",
        "docker --context x exec pg dropdb d",
        "docker compose -f f.yml exec db dropdb d",
    ] {
        assert_db010(cmd);
    }
}

#[test]
fn ac4_an_unknown_option_does_not_hide_the_program() {
    assert_db010("docker exec --new-flag v pg dropdb d");
    assert_db010("docker exec --new-flag pg dropdb d");
}

#[test]
fn ac5_docker_run_entrypoint_names_the_program() {
    for cmd in [
        "docker run --entrypoint dropdb pg d",
        "docker run --entrypoint=dropdb pg d",
        "podman run --entrypoint dropdb pg d",
    ] {
        assert_db010(cmd);
    }
}

#[test]
fn ac6_command_strings_behind_su_runuser_ssh_and_a_container_shell_are_analysed() {
    for cmd in [
        "su postgres -c 'dropdb d'",
        "su - postgres -c 'dropdb d'",
        "runuser postgres -c 'dropdb d'",
        "ssh host dropdb d",
        "ssh host 'dropdb d'",
        "ssh -p 2222 -i key host dropdb d",
        "docker exec c sh -c 'dropdb d'",
        "kubectl exec p -- bash -c 'dropdb d'",
    ] {
        assert_db010(cmd);
    }
    assert_same_as_inner("su -c 'git reset --hard'", "git reset --hard");
    assert_same_as_inner("ssh host 'git reset --hard'", "git reset --hard");
}

#[test]
fn ac7_harmless_inner_programs_stay_safe() {
    for cmd in [
        "docker exec c ls",
        "kubectl exec p -- ls",
        "ssh host uptime",
        "su -c 'id'",
        "docker ps",
    ] {
        assert_safe(cmd);
    }
}

#[test]
fn ac7_launcher_own_rules_keep_their_matches() {
    assert_assessment_matches_pattern("docker rmi x", RiskLevel::Warn, "DK-004");
    assert_assessment_matches_pattern("kubectl delete pod p", RiskLevel::Warn, "CL-003");
}

#[test]
fn ac12_launcher_forms_that_hid_the_program_are_danger_via_db010() {
    for cmd in [
        "sudo ssh host dropdb d",
        "nice ssh host dropdb d",
        "docker exec c ssh h dropdb d",
        "ssh host -p 22 dropdb d",
        "ssh host -t dropdb d",
        "ssh host -- dropdb d",
        "nsenter -S 0 dropdb d",
        "nsenter --setgid 0 dropdb d",
        "su postgres -c'dropdb d'",
        "su -- postgres -c 'dropdb d'",
        "su bob -- -c 'dropdb d'",
        "docker exec -e \"\" c dropdb d",
        "docker run --entrypoint '' img dropdb d",
        "docker compose run --entrypoint dropdb db d",
        "docker-compose run --entrypoint dropdb db d",
        "kubectl exec p dropdb d",
        "lxc exec c dropdb d",
        "docker exec c -- dropdb d",
    ] {
        assert_db010(cmd);
    }
}

fn nested_chain(unit: &str, depth: usize, tail: &str) -> String {
    format!("{}{tail}", unit.repeat(depth))
}

#[test]
fn ac13_deeply_nested_launchers_are_assessed_in_polynomial_time() {
    let scanner = scanner();
    for unit in ["nsenter -Q ", "su -Q ", "ssh -Q h ", "docker exec -Q c "] {
        let command = nested_chain(unit, 30, "ls");
        let (assessment, elapsed) = (0..3)
            .map(|_| {
                let started = std::time::Instant::now();
                let assessment = scanner.assess(&command);
                (assessment, started.elapsed())
            })
            .min_by_key(|(_, elapsed)| *elapsed)
            .unwrap();
        assert_eq!(assessment.risk, RiskLevel::Safe, "unit {unit:?}");
        assert!(
            elapsed < std::time::Duration::from_millis(200),
            "unit {unit:?} took {elapsed:?}"
        );
        assert_db010(&nested_chain(unit, 30, "dropdb d"));
    }
}

#[test]
fn ac14_an_argument_that_repeats_a_destructive_command_is_assessed_like_it() {
    assert_same_as_inner("docker exec c echo git reset --hard", "git reset --hard");
}
