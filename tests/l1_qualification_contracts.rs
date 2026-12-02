#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test helpers fail loudly"
)]
mod support;

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use aegis::analysis::OrchestrationBudget;
#[cfg(feature = "language-analysis")]
use aegis::analysis::queue::QueueBudget;
use aegis::runtime::RuntimeConfig;
use aegis_config::AegisConfig;
use aegis_language::manifest::BUILTIN_MANIFEST;
use support::repo_path;

const QUALIFIED_GRAMMARS: &[(&str, &str, &str)] = &[
    ("python", "tree-sitter-python", "0.25.0"),
    ("javascript", "tree-sitter-javascript", "0.25.0"),
    ("typescript", "tree-sitter-typescript", "0.23.2"),
    ("bash", "tree-sitter-bash", "0.25.1"),
];

const NOTICE_COMPONENTS: &[(&str, &str, &str, &str)] = &[
    (
        "tree-sitter",
        "https://github.com/tree-sitter/tree-sitter",
        "MIT AND Unicode-DFS-2016",
        "Copyright (c) 2018 Max Brunsfeld",
    ),
    (
        "tree-sitter-python",
        "https://github.com/tree-sitter/tree-sitter-python",
        "MIT",
        "Copyright (c) 2016 Max Brunsfeld",
    ),
    (
        "tree-sitter-javascript",
        "https://github.com/tree-sitter/tree-sitter-javascript",
        "MIT",
        "Copyright (c) 2014 Max Brunsfeld",
    ),
    (
        "tree-sitter-typescript",
        "https://github.com/tree-sitter/tree-sitter-typescript",
        "MIT",
        "Copyright (c) 2017 Max Brunsfeld",
    ),
    (
        "tree-sitter-bash",
        "https://github.com/tree-sitter/tree-sitter-bash",
        "MIT",
        "Copyright (c) 2017 Max Brunsfeld",
    ),
    (
        "tree-sitter-language",
        "https://github.com/tree-sitter/tree-sitter",
        "MIT",
        "Copyright (c) 2018 Max Brunsfeld",
    ),
];

const NOT_LINKED_TREE_SITTER_CRATES: &[&str] = &[];

const BUBBLEWRAP_VERSION: &str = "0.11.2";
const BUBBLEWRAP_VENDOR_DIR: &str = "crates/aegis-sandbox/vendor/bubblewrap";

fn read_repo_file(relative: &str) -> String {
    let path = repo_path(relative);
    fs::read_to_string(&path).unwrap_or_else(|error| {
        panic!("{} must be readable: {error}", path.display());
    })
}

fn attribution_row_components(notices: &str) -> Vec<String> {
    notices
        .lines()
        .filter(|line| line.starts_with('|'))
        .filter(|line| {
            let first = line.split('|').nth(1).unwrap_or_default().trim();
            let second = line.split('|').nth(2).unwrap_or_default().trim();
            !first.starts_with('-') && second != "Version"
        })
        .filter_map(|line| line.split('|').nth(1))
        .map(|cell| cell.trim().to_string())
        .filter(|name| !name.is_empty())
        .collect()
}

fn vendored_trees() -> Vec<(String, String, PathBuf)> {
    let crates_root = repo_path("crates");
    let mut trees = Vec::new();
    for crate_dir in fs::read_dir(&crates_root).expect("crates/ must be readable") {
        let crate_dir = crate_dir.expect("crates/ entry must be readable").path();
        let vendor_dir = crate_dir.join("vendor");
        if !vendor_dir.is_dir() {
            continue;
        }
        let crate_name = crate_dir
            .file_name()
            .expect("crate dir must have a name")
            .to_string_lossy()
            .into_owned();
        for tree in fs::read_dir(&vendor_dir).expect("vendor/ must be readable") {
            let tree = tree.expect("vendor/ entry must be readable").path();
            if !tree.is_dir() {
                continue;
            }
            let tree_name = tree
                .file_name()
                .expect("vendored tree must have a name")
                .to_string_lossy()
                .into_owned();
            trees.push((crate_name.clone(), tree_name, tree));
        }
    }
    trees.sort_unstable();
    trees
}

fn locked_version(lockfile: &str, package: &str) -> String {
    let name_line = format!("name = \"{package}\"");
    let mut lines = lockfile.lines().peekable();
    let mut versions = Vec::new();

    while let Some(line) = lines.next() {
        if line.trim() != name_line {
            continue;
        }
        let version = lines
            .peek()
            .and_then(|next| next.trim().strip_prefix("version = \""))
            .and_then(|rest| rest.strip_suffix('"'))
            .unwrap_or_else(|| {
                panic!("Cargo.lock entry for `{package}` must be followed by its version")
            });
        versions.push(version.to_owned());
    }

    match versions.as_slice() {
        [version] => version.clone(),
        [] => panic!("Cargo.lock must resolve a version for `{package}`"),
        many => panic!(
            "Cargo.lock resolves {} versions of `{package}` ({}); attribution must name the \
             version actually linked, so deduplicate the graph or pin the row explicitly",
            many.len(),
            many.join(", ")
        ),
    }
}

#[test]
fn qualified_grammar_metadata_matches_cargo_pins() {
    let cargo_toml = read_repo_file("crates/aegis-language/Cargo.toml");
    let lockfile = read_repo_file("Cargo.lock");

    assert_eq!(BUILTIN_MANIFEST.len(), QUALIFIED_GRAMMARS.len());
    for &(language, crate_name, version) in QUALIFIED_GRAMMARS {
        let entry = BUILTIN_MANIFEST
            .iter()
            .find(|entry| entry.language == language)
            .unwrap_or_else(|| panic!("manifest must qualify `{language}`"));
        assert_eq!(entry.crate_name, crate_name);
        assert_eq!(entry.version, version);
        assert_eq!(entry.license_spdx, "MIT");

        let cargo_pin = format!(r#"{crate_name} = {{ version = "={version}", optional = true }}"#);
        assert!(
            cargo_toml.contains(&cargo_pin),
            "Cargo must pin `{crate_name}` exactly at {version}"
        );
    }

    let runtime_version = locked_version(&lockfile, "tree-sitter");
    assert!(
        cargo_toml.contains(&format!(
            r#"tree-sitter = {{ version = "={runtime_version}", optional = true }}"#
        )),
        "Cargo must pin the Tree-sitter runtime exactly at the locked {runtime_version}"
    );
}

#[test]
fn third_party_notices_attribute_locked_crates_and_vendored_icu() {
    let lockfile = read_repo_file("Cargo.lock");
    let notices = read_repo_file("THIRD_PARTY_NOTICES.md");

    for &(crate_name, upstream, spdx, copyright) in NOTICE_COMPONENTS {
        let version = locked_version(&lockfile, crate_name);
        let row = format!("| `{crate_name}` | `{version}` | <{upstream}> | {spdx} | {copyright} |");
        assert!(
            notices.contains(&row),
            "third-party notices must attribute `{crate_name}` at the locked {version}: \
             expected row `{row}`"
        );
    }
    assert!(
        notices.contains("Permission is hereby granted, free of charge"),
        "third-party notices must include the MIT permission notice"
    );

    assert!(
        notices.contains("COPYRIGHT AND PERMISSION NOTICE (ICU 58 and later)")
            && notices.contains("Copyright © 1991-2019 Unicode, Inc. All rights reserved."),
        "third-party notices must reproduce the Unicode notice for the ICU subset vendored \
         by the tree-sitter runtime"
    );
    assert!(
        notices.contains("Copyright (C) 1999-2015, International Business Machines"),
        "third-party notices must name IBM, the second copyright holder carried by the \
         vendored ICU headers"
    );
    for icu_header in ["utf8.h", "utf16.h", "umachine.h"] {
        assert!(
            notices.contains(icu_header),
            "third-party notices must identify the vendored ICU header `{icu_header}`"
        );
    }
    assert!(
        notices.contains("552b01f61127d30d6589aa4bf99468224979b661"),
        "third-party notices must pin the vendored ICU commit"
    );
}

#[test]
fn lockfile_has_no_untriaged_tree_sitter_crates() {
    let lockfile = read_repo_file("Cargo.lock");

    let mut untriaged: Vec<&str> = lockfile
        .lines()
        .filter_map(|line| line.trim().strip_prefix("name = \""))
        .filter_map(|rest| rest.strip_suffix('"'))
        .filter(|name| name.starts_with("tree-sitter"))
        .filter(|name| {
            !NOTICE_COMPONENTS
                .iter()
                .any(|&(crate_name, ..)| crate_name == *name)
                && !NOT_LINKED_TREE_SITTER_CRATES.contains(name)
        })
        .collect();
    untriaged.sort_unstable();
    untriaged.dedup();
    assert!(
        untriaged.is_empty(),
        "Cargo.lock resolves untriaged Tree-sitter crate(s) {untriaged:?}. Check whether they \
         reach the release binary (`cargo tree --edges normal -p aegis`): if so, attribute them \
         in THIRD_PARTY_NOTICES.md and in NOTICE_COMPONENTS; if they are only dev/build \
         dependencies, list them in NOT_LINKED_TREE_SITTER_CRATES — do not add an attribution \
         row for a crate the binary does not link"
    );
}

#[test]
fn config_defaults_and_public_budget_constants_agree_with_adr022() {
    let orchestration = OrchestrationBudget::L1_DEFAULT;
    assert_eq!(orchestration.inline_source_limit_bytes, 16 * 1024);
    assert_eq!(orchestration.script_file_limit_bytes, 256 * 1024);
    assert_eq!(orchestration.max_script_files, 8);
    assert_eq!(orchestration.max_aggregate_bytes, 1024 * 1024);
    assert_eq!(orchestration.total_timeout.as_millis(), 100);

    #[cfg(feature = "language-analysis")]
    {
        let queue = QueueBudget::L1_DEFAULT;
        assert_eq!(queue.max_depth, 8);
        assert_eq!(queue.max_targets, 16);
        assert_eq!(queue.max_aggregate_bytes, 1024 * 1024);
    }
}

#[test]
fn effective_default_budget_matches_the_public_budget_constants() {
    let orchestration = OrchestrationBudget::L1_DEFAULT;
    let effective = RuntimeConfig::from(&AegisConfig::default()).language_analysis_budget;
    assert_eq!(
        effective.inline_source_limit_bytes,
        orchestration.inline_source_limit_bytes
    );
    assert_eq!(
        effective.script_file_limit_bytes,
        orchestration.script_file_limit_bytes
    );
    assert_eq!(effective.max_script_files, orchestration.max_script_files);
    assert_eq!(effective.max_depth, orchestration.max_depth);
    assert_eq!(effective.max_targets, orchestration.max_targets);
    assert_eq!(
        effective.max_aggregate_bytes,
        orchestration.max_aggregate_bytes
    );
    assert_eq!(effective.total_timeout, Duration::from_millis(100));
}

#[test]
fn ci_keeps_safe_and_slow_path_qualification_benches_on_the_performance_gate() {
    let workflow = read_repo_file(".github/workflows/ci.yml");
    let baseline = read_repo_file("perf/scanner_bench_baseline.toml");

    let workflow = workflow.replace("\r\n", "\n");
    for command in [
        "cargo bench --bench scanner_bench",
        "cargo bench --bench no_source_bench -p aegis-language --features grammars",
        "cargo bench --bench parse_latency_bench -p aegis-language --features grammars",
        "cargo bench --bench startup_bench",
        "cargo bench --bench router_bench",
    ] {
        assert!(
            workflow.contains(&format!("run: {command}\n")),
            "Performance baseline CI must actually run `{command}`"
        );
    }
    assert!(
        workflow.contains("--baseline perf/scanner_bench_baseline.toml"),
        "Performance baseline CI must evaluate the checked-in benchmark policy"
    );

    let evaluate_step = workflow
        .split("- name: Evaluate benchmark policy")
        .nth(1)
        .expect("Performance baseline CI must keep the benchmark policy step");
    let evaluate_step = evaluate_step
        .split_once("\n      - name:")
        .map_or(evaluate_step, |(step, _)| step);
    let step_lines: Vec<&str> = evaluate_step.lines().map(str::trim).collect();
    assert!(
        step_lines.contains(&"shell: bash"),
        "the benchmark policy step pipes into `tee`, so it must declare `shell: bash`; \
         Actions' implicit shell has no `pipefail` and a failing policy would exit 0"
    );
    assert!(
        step_lines
            .iter()
            .any(|line| line.starts_with("set -") && line.contains("pipefail")),
        "the benchmark policy step must `set -o pipefail` so `tee` cannot mask a failing policy"
    );

    assert!(
        workflow.contains("rm -rf target/criterion"),
        "Performance baseline CI must discard cached Criterion results before benching"
    );

    for benchmark in [
        "no_source_does_not_start_worker",
        "parse_latency_per_grammar/parse/python",
        "parse_latency_per_grammar/parse/javascript",
        "parse_latency_per_grammar/parse/typescript",
        "parse_latency_per_grammar/parse/bash",
        "safe_command_assess",
        "scanner_construction",
        "runtime_context_construction",
        "runtime_context_custom_pattern_construction",
        "startup_safe_command",
        "evaluate_safe_single_git_status",
        "evaluate_safe_compound_git_add_commit_push",
        "evaluate_safe_compound_gh_pr_create",
        "evaluate_long_chain_50_echo",
    ] {
        assert!(
            baseline.contains(&format!("name = \"{benchmark}\"")),
            "benchmark policy must fail slow-path latency regressions for `{benchmark}`"
        );
    }
    assert!(
        !baseline.contains("1000_safe_commands"),
        "the retired batch row must not survive in the benchmark policy"
    );

    assert_eq!(
        baseline.matches("budget_ns = 2_000_000").count(),
        2,
        "safe_command_assess and heredoc_worst_case must each carry the 2 ms assessment budget"
    );
    assert_eq!(
        baseline.matches("budget_ns = 30_000_000").count(),
        1,
        "startup_safe_command must carry the 30 ms startup budget"
    );
}

#[test]
fn production_qualification_record_covers_all_remaining_iteration_10_measurements() {
    let performance = read_repo_file("docs/performance-baseline.md");
    for row in [
        "| No-source safe path | `cargo bench --bench no_source_bench -p aegis-language` | 1.01 µs for the ten-command corpus (about 101 ns/command) | Worker-free and below the 2.5 µs policy ceiling. |",
        "| Per-grammar parse | `cargo bench --bench parse_latency_bench -p aegis-language` | Python 28.7 µs; JavaScript 21.8 µs; TypeScript 24.5 µs; Bash 14.6 µs | Every row is below its checked-in Criterion ceiling. |",
        "| Worker cold-session latency | `/usr/bin/time` around one framed `--internal-language-worker` Python parse | below the tool's 10 ms display resolution | This is process start + one bounded request on the release binary; use the 100 ms total deadline, not this host measurement, as the enforced bound. |",
        "| Worker warm-session latency | Not applicable to the production orchestration | no reusable session | `orchestrate` deliberately spawns, closes, and reaps one ephemeral worker per queued target. The protocol can carry a bounded sequence, but production does not reuse a warm worker; a future reuse optimization needs its own benchmark and review. |",
        "| Peak worker RSS | five cold worker samples with `/usr/bin/time` | 4.1–4.3 MiB | The direct worker process stayed within this observed host range; it is evidence only, not a cross-platform memory promise. |",
        "| Aggregate-timeout boundary | `tests/analysis_orchestrate_runtime.rs::run_records_target_aggregate_and_total_time_budget_exhaustion` | enforced at the configured total deadline | The default is 100 ms. The regression asserts typed `LimitExceeded` while retaining prior target results; no timer-derived throughput claim is made. |",
        "| Per-target release-binary size | native `target/release/aegis` | 6.9 MiB (default); 9.7 MiB (`--features language-analysis`) | Local native size is recorded for drift detection. Default build (6.87 MiB) excludes Tree-sitter and the four grammars (#212); `--features language-analysis` is 9.7 MiB (up from 9.5 MiB when the ~116 KiB embedded bubblewrap fallback was added). Exact sizes for Linux musl x86_64/aarch64 and macOS x86_64/aarch64 must come from the required CI contexts; local cross-target sizes are not substituted for release artifacts. |",
    ] {
        assert!(
            performance.contains(row),
            "performance record must retain a complete Iteration 10 evidence row `{row}`"
        );
    }

    let unwrapped_qualification = read_repo_file("docs/language-qualification.md")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    for needle in ["**not** release enablement", "required CI contexts"] {
        assert!(
            unwrapped_qualification.contains(needle),
            "language qualification must state the Iteration 10 qualification boundary `{needle}`"
        );
    }
}

#[test]
fn each_foundation_adapter_has_a_checked_in_qualification_record() {
    let record = read_repo_file("docs/language-qualification.md");

    for (language, corpus, fuzz_target, parse_row) in [
        (
            "Python",
            "crates/aegis-language/tests/python_corpus.rs",
            "language_python",
            "parse_latency_per_grammar/parse/python",
        ),
        (
            "JavaScript",
            "crates/aegis-language/tests/javascript_corpus.rs",
            "language_javascript",
            "parse_latency_per_grammar/parse/javascript",
        ),
        (
            "TypeScript",
            "crates/aegis-language/tests/typescript_corpus.rs",
            "language_typescript",
            "parse_latency_per_grammar/parse/typescript",
        ),
        (
            "Shell/Bash",
            "crates/aegis-language/tests/bash_corpus.rs",
            "language_bash",
            "parse_latency_per_grammar/parse/bash",
        ),
    ] {
        for evidence in [language, corpus, fuzz_target, parse_row] {
            assert!(
                record.contains(evidence),
                "qualification record must retain {language}'s evidence `{evidence}`"
            );
        }
    }

    assert!(
        record.contains("30907622035"),
        "qualification record must link the all-four-target CI evidence"
    );
}

#[test]
fn bubblewrap_vendored_sources_and_lgpl_notice_are_pinned() {
    let notices = read_repo_file("THIRD_PARTY_NOTICES.md").replace("\r\n", "\n");

    let version_marker = read_repo_file(&format!("{BUBBLEWRAP_VENDOR_DIR}/VERSION"));
    assert!(
        version_marker.contains(BUBBLEWRAP_VERSION),
        "vendored bubblewrap VERSION must pin {BUBBLEWRAP_VERSION}, got: {version_marker}"
    );

    let tree = repo_path(BUBBLEWRAP_VENDOR_DIR);
    let mut empty: Vec<String> = Vec::new();
    for entry in fs::read_dir(&tree).expect("vendored bubblewrap tree must be readable") {
        let entry = entry
            .expect("vendored bubblewrap entry must be readable")
            .path();
        if entry.is_dir() {
            continue;
        }
        let content = fs::read_to_string(&entry).unwrap_or_else(|error| {
            panic!("{} must be readable: {error}", entry.display());
        });
        if content.trim().is_empty() {
            empty.push(
                entry
                    .file_name()
                    .expect("vendored file must have a name")
                    .to_string_lossy()
                    .into_owned(),
            );
        }
    }
    assert!(
        empty.is_empty(),
        "vendored bubblewrap source file(s) {empty:?} must be non-empty"
    );

    let row = format!(
        "| bubblewrap | `{BUBBLEWRAP_VERSION}` | <https://github.com/containers/bubblewrap> | LGPL-2.0-or-later |"
    );
    assert!(
        notices.contains(&row),
        "third-party notices must attribute bubblewrap at {BUBBLEWRAP_VERSION}: expected row `{row}`"
    );
    let bubblewrap_c = read_repo_file(&format!("{BUBBLEWRAP_VENDOR_DIR}/bubblewrap.c"));
    let expected_copyright = bubblewrap_c
        .lines()
        .find(|line| line.contains("Copyright (C)"))
        .expect("vendored bubblewrap.c must carry a Copyright (C) header line")
        .trim()
        .trim_start_matches("* ")
        .trim()
        .to_string();
    assert!(
        notices.contains(&format!(
            "| bubblewrap | `{BUBBLEWRAP_VERSION}` | <https://github.com/containers/bubblewrap> | LGPL-2.0-or-later | {expected_copyright} |"
        )),
        "third-party notices must carry bubblewrap's own copyright line \
         `{expected_copyright}` in the attribution row, not a restated range"
    );
    assert!(
        notices.contains("GNU Library General Public License"),
        "third-party notices must include the LGPL notice for bubblewrap"
    );
    assert!(
        notices.contains("LGPL-2.0-or-later"),
        "third-party notices must name the LGPL-2.0-or-later SPDX expression for bubblewrap"
    );
    let unwrapped = notices.replace('\n', " ");
    assert!(
        unwrapped.contains("replace the covered component"),
        "third-party notices must state the LGPL relink/replace obligation deliberately"
    );
    assert!(
        unwrapped.contains("prefers any usable `bwrap` found on `PATH`"),
        "third-party notices must frame the PATH preference as the LGPL replace mechanism"
    );
    let copying = read_repo_file(&format!("{BUBBLEWRAP_VENDOR_DIR}/COPYING")).replace("\r\n", "\n");
    assert!(
        notices.contains(&copying),
        "third-party notices must reproduce the vendored LGPL-2.0 COPYING verbatim \
         so every distribution channel carries the licence with the binary"
    );
}

#[test]
fn every_vendored_third_party_tree_has_a_notice_entry() {
    let notices = read_repo_file("THIRD_PARTY_NOTICES.md");

    let listed_components = attribution_row_components(&notices);
    let mut unlisted: Vec<String> = vendored_trees()
        .iter()
        .filter(|(_, tree_name, _)| {
            !listed_components
                .iter()
                .any(|component| component == tree_name)
        })
        .map(|(_, tree_name, _)| tree_name.clone())
        .collect();
    unlisted.sort_unstable();
    unlisted.dedup();
    assert!(
        unlisted.is_empty(),
        "vendored third-party source tree(s) {unlisted:?} have no attribution row in \
         THIRD_PARTY_NOTICES.md; add a row and a notice section for each before merging"
    );
}

#[test]
fn attribution_row_components_ignores_separator_header_and_prose_mentions() {
    let notices = "\
# Notices

Prose mentions bubblewrap without a row: bubblewrap is vendored, and this
sentence alone must not satisfy the notice contract.

| Component | Version | Upstream | SPDX license | Copyright notice |
|---|---:|---|---|---|
| bubblewrap | `0.11.2` | <https://github.com/containers/bubblewrap> | LGPL-2.0-or-later | Copyright (C) Example |
";
    let components = attribution_row_components(notices);
    assert_eq!(
        components,
        ["bubblewrap"],
        "only table-row first cells count; prose and header/separator rows do not"
    );
}

#[test]
fn deny_toml_keeps_the_cargo_graph_strict_and_declares_the_vendored_lgpl_exception() {
    let deny = read_repo_file("deny.toml").replace("\r\n", "\n");

    let licenses_section = deny
        .split("\n[licenses]\n")
        .nth(1)
        .expect("deny.toml must define a [licenses] section");
    let allow_list = licenses_section
        .split("allow = [")
        .nth(1)
        .and_then(|rest| rest.split_once(']'))
        .map(|(entries, _)| entries)
        .expect("deny.toml [licenses] must define an allow list");
    assert!(
        !allow_list.contains("LGPL-2.0-or-later"),
        "deny.toml [licenses] allow must stay permissive-only: cargo-deny cannot scope an \
         exception to vendored C, so an allow entry would silently admit a future LGPL cargo \
         dependency instead of triaging it"
    );
    assert!(
        deny.contains("LGPL-2.0-or-later"),
        "deny.toml must still declare the vendored bubblewrap LGPL-2.0-or-later exception \
         in its comments"
    );
}

#[test]
fn cross_musl_dockerfile_verifies_the_libcap_tarball_checksum() {
    let dockerfile = read_repo_file("docker/cross-musl/Dockerfile");

    let verifying = dockerfile
        .lines()
        .find(|line| line.contains("sha256sum -c"))
        .expect(
            "the cross-musl Dockerfile must verify the libcap tarball against a \
             pinned SHA256 before building with it",
        );
    assert!(
        verifying
            .split_whitespace()
            .any(|token| { token.len() == 64 && token.chars().all(|c| c.is_ascii_hexdigit()) }),
        "the libcap verification must pin a full 64-hex SHA256 digest, got: {verifying}"
    );
}

#[test]
fn convention_documents_lgpl_exception_and_sandbox_build_dependencies() {
    let convention = read_repo_file("CONVENTION.md");

    assert!(
        convention.contains("second sanctioned native-C build input"),
        "CONVENTION.md §6 must name bubblewrap as the second sanctioned native-C build input"
    );
    assert!(
        convention.contains("bubblewrap") && convention.contains("LGPL-2.0-or-later"),
        "CONVENTION.md §6 must document bubblewrap's LGPL-2.0-or-later exception"
    );

    assert!(
        convention.contains("`cc`") && convention.contains("`pkg-config`"),
        "CONVENTION.md §6 must list `cc` and `pkg-config` as approved build-dependencies"
    );
    assert!(
        convention.contains("aegis-sandbox"),
        "CONVENTION.md §6 must scope the `cc`/`pkg-config` build-dependencies to aegis-sandbox"
    );
}
