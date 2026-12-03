#![cfg(feature = "language-analysis")]
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test helpers fail loudly"
)]

mod support;

use std::time::Duration;

use aegis::analysis::{OrchestrationBudget, Outcome, run_with_budget};
use aegis_types::{AnalysisStatus, Assessment, DegradationReason, MatchEvidence, RiskLevel};
use support::{safe_baseline, write_executable};

#[path = "analysis_orchestrate/cli_deadline_parity.rs"]
mod cli_deadline_parity;

fn budget_with_timeout(total_timeout: Duration) -> OrchestrationBudget {
    OrchestrationBudget {
        total_timeout,
        ..OrchestrationBudget::L1_DEFAULT
    }
}

#[tokio::test]
async fn run_returns_baseline_unchanged_when_route_yields_no_inline_target() {
    let baseline = safe_baseline();
    let outcome = run_with_budget(
        "ls -la",
        &baseline,
        Some(env!("CARGO_BIN_EXE_aegis")),
        &[],
        budget_with_timeout(Duration::from_secs(2)),
    )
    .await;
    match outcome {
        Outcome::NotStarted { baseline: b } => assert!(
            b.analysis.is_none(),
            "no-source baseline must be returned with no language analysis"
        ),
        other @ Outcome::Analyzed { .. } => {
            panic!("no inline target must not start a worker: {other:?}")
        }
    }
}

#[tokio::test]
async fn run_analyzes_inline_python_and_merges_a_recursive_delete_match() {
    let baseline = safe_baseline();
    let outcome = run_with_budget(
        "python3 -c \"shutil.rmtree('x')\"",
        &baseline,
        Some(env!("CARGO_BIN_EXE_aegis")),
        &[],
        budget_with_timeout(Duration::from_secs(5)),
    )
    .await;
    let assessment = match outcome {
        Outcome::Analyzed {
            assessment,
            target_count,
        } => {
            assert_eq!(target_count, 1, "one inline target must be analyzed");
            assessment
        }
        other @ Outcome::NotStarted { .. } => {
            panic!("inline python must spawn the worker: {other:?}")
        }
    };
    assert!(
        assessment.risk >= RiskLevel::Danger,
        "risk must lift to Danger: {:?}",
        assessment.risk
    );
    assert!(
        assessment
            .matched
            .iter()
            .any(|m| m.pattern.id.as_ref() == "LANG-FS-DEL-R"),
        "must carry a LANG-FS-DEL-R match: {:?}",
        assessment
            .matched
            .iter()
            .map(|m| m.pattern.id.as_ref().to_string())
            .collect::<Vec<_>>()
    );
    let summary = assessment.analysis.as_ref().expect("analysis must be set");
    assert_eq!(
        summary.status,
        AnalysisStatus::Complete,
        "a clean recursive delete must complete without degradation"
    );
}

#[tokio::test]
async fn run_analyzes_inline_python_after_a_semicolon_the_same_as_leading() {
    let baseline = safe_baseline();
    let outcome = run_with_budget(
        "true; python3 -c \"shutil.rmtree('x')\"",
        &baseline,
        Some(env!("CARGO_BIN_EXE_aegis")),
        &[],
        budget_with_timeout(Duration::from_secs(5)),
    )
    .await;
    let assessment = match outcome {
        Outcome::Analyzed {
            assessment,
            target_count,
        } => {
            assert_eq!(target_count, 1, "one inline target must be analyzed");
            assessment
        }
        other @ Outcome::NotStarted { .. } => {
            panic!("python3 after `true;` must spawn the worker: {other:?}")
        }
    };
    assert!(
        assessment.risk >= RiskLevel::Danger,
        "risk must lift to Danger: {:?}",
        assessment.risk
    );
    assert!(
        assessment
            .matched
            .iter()
            .any(|m| m.pattern.id.as_ref() == "LANG-FS-DEL-R"),
        "must carry a LANG-FS-DEL-R match: {:?}",
        assessment
            .matched
            .iter()
            .map(|m| m.pattern.id.as_ref().to_string())
            .collect::<Vec<_>>()
    );
}

#[tokio::test]
async fn run_analyzes_a_safe_inline_bash_body_without_degradation() {
    let baseline = safe_baseline();
    let outcome = run_with_budget(
        "bash -c \"echo 1\"",
        &baseline,
        Some(env!("CARGO_BIN_EXE_aegis")),
        &[],
        budget_with_timeout(Duration::from_secs(5)),
    )
    .await;
    let assessment = match outcome {
        Outcome::Analyzed { assessment, .. } => assessment,
        other @ Outcome::NotStarted { .. } => {
            panic!("a bash inline body must spawn the worker: {other:?}")
        }
    };
    let summary = assessment.analysis.as_ref().expect("analysis must be set");
    assert_eq!(
        summary.status,
        AnalysisStatus::NotApplicable,
        "a safe shell body must neither degrade nor produce Matches: {:?}",
        summary.degradation_reasons
    );
    assert_eq!(assessment.risk, RiskLevel::Safe);
}

#[tokio::test]
async fn run_analyzes_inline_javascript_and_merges_a_filesystem_delete_match() {
    let baseline = safe_baseline();
    let outcome = run_with_budget(
        "node -e \"fs.unlinkSync('data.txt')\"",
        &baseline,
        Some(env!("CARGO_BIN_EXE_aegis")),
        &[],
        budget_with_timeout(Duration::from_secs(5)),
    )
    .await;
    let assessment = match outcome {
        Outcome::Analyzed {
            assessment,
            target_count,
        } => {
            assert_eq!(target_count, 1, "one inline target, no recursion");
            assessment
        }
        other @ Outcome::NotStarted { .. } => {
            panic!("inline javascript must spawn the worker: {other:?}")
        }
    };
    assert!(
        assessment.risk >= RiskLevel::Warn,
        "risk must lift to at least Warn: {:?}",
        assessment.risk
    );
    assert!(
        assessment
            .matched
            .iter()
            .any(|m| m.pattern.id.as_ref() == "LANG-FS-DEL"),
        "must carry a LANG-FS-DEL match: {:?}",
        assessment
            .matched
            .iter()
            .map(|m| m.pattern.id.as_ref().to_string())
            .collect::<Vec<_>>()
    );
    let summary = assessment.analysis.as_ref().expect("analysis must be set");
    assert_eq!(
        summary.status,
        AnalysisStatus::Complete,
        "a clean non-recursive delete must complete without degradation"
    );
}

#[tokio::test]
async fn run_analyzes_a_javascript_exec_payload_and_its_recursive_bash_target() {
    let baseline = safe_baseline();
    let outcome = run_with_budget(
        "node -e \"child_process.exec('rm -rf /tmp/x')\"",
        &baseline,
        Some(env!("CARGO_BIN_EXE_aegis")),
        &[],
        budget_with_timeout(Duration::from_secs(5)),
    )
    .await;
    let assessment = match outcome {
        Outcome::Analyzed {
            assessment,
            target_count,
        } => {
            assert!(
                target_count >= 2,
                "top-level + recursive target must be analyzed: {target_count}"
            );
            assessment
        }
        other @ Outcome::NotStarted { .. } => {
            panic!("a javascript exec inline body must spawn the worker: {other:?}")
        }
    };
    let ids: Vec<&str> = assessment
        .matched
        .iter()
        .map(|m| m.pattern.id.as_ref())
        .collect();
    assert!(
        ids.contains(&"LANG-EXEC"),
        "top-level child_process.exec must match LANG-EXEC: {ids:?}"
    );
    assert!(
        ids.contains(&"LANG-FS-DEL-RF"),
        "the Bash adapter must match the recursive `rm -rf` as LANG-FS-DEL-RF: {ids:?}"
    );
    assert!(
        ids.contains(&"FS-001"),
        "the shell Scanner pass must match the recursive `rm -rf` as FS-001: {ids:?}"
    );
    assert!(
        assessment.risk >= RiskLevel::Danger,
        "risk must lift to Danger: {:?}",
        assessment.risk
    );
    let summary = assessment.analysis.as_ref().expect("analysis must be set");
    assert!(
        !summary
            .degradation_reasons
            .contains(&DegradationReason::GrammarUnavailable),
        "the recursive Bash target must not degrade as GrammarUnavailable: {:?}",
        summary.degradation_reasons
    );
}

#[tokio::test]
async fn run_analyzes_a_recursive_exec_payload_and_surfaces_the_nested_match() {
    let baseline = safe_baseline();
    let outcome = run_with_budget(
        "python3 -c \"exec('shutil.rmtree(x)')\"",
        &baseline,
        Some(env!("CARGO_BIN_EXE_aegis")),
        &[],
        budget_with_timeout(Duration::from_secs(5)),
    )
    .await;
    let assessment = match outcome {
        Outcome::Analyzed {
            assessment,
            target_count,
        } => {
            assert!(
                target_count >= 2,
                "top-level + recursive target must be analyzed: {target_count}"
            );
            assessment
        }
        other @ Outcome::NotStarted { .. } => {
            panic!("an exec inline body must spawn the worker: {other:?}")
        }
    };
    let ids: Vec<&str> = assessment
        .matched
        .iter()
        .map(|m| m.pattern.id.as_ref())
        .collect();
    assert!(
        ids.contains(&"LANG-EXEC"),
        "top-level exec must match LANG-EXEC: {ids:?}"
    );
    assert!(
        ids.contains(&"LANG-FS-DEL-R"),
        "recursive shutil.rmtree must match LANG-FS-DEL-R: {ids:?}"
    );
    assert!(
        assessment.risk >= RiskLevel::Danger,
        "risk must lift to Danger: {:?}",
        assessment.risk
    );
}

#[tokio::test]
async fn run_analyzes_inline_chmod_and_lifts_to_danger() {
    let baseline = safe_baseline();
    let outcome = run_with_budget(
        "python3 -c \"os.chmod('x', 0o777)\"",
        &baseline,
        Some(env!("CARGO_BIN_EXE_aegis")),
        &[],
        budget_with_timeout(Duration::from_secs(5)),
    )
    .await;
    let assessment = match outcome {
        Outcome::Analyzed {
            assessment,
            target_count,
        } => {
            assert_eq!(target_count, 1, "one inline target, no recursion");
            assessment
        }
        other @ Outcome::NotStarted { .. } => {
            panic!("inline python chmod must spawn the worker: {other:?}")
        }
    };
    assert!(
        assessment.risk >= RiskLevel::Danger,
        "chmod must lift to Danger: {:?}",
        assessment.risk
    );
    assert!(
        assessment
            .matched
            .iter()
            .any(|m| m.pattern.id.as_ref() == "LANG-FS-CHMOD"),
        "must carry LANG-FS-CHMOD: {:?}",
        assessment
            .matched
            .iter()
            .map(|m| m.pattern.id.as_ref().to_string())
            .collect::<Vec<_>>()
    );
    let summary = assessment.analysis.as_ref().expect("analysis must be set");
    assert_eq!(
        summary.status,
        AnalysisStatus::Complete,
        "a clean chmod must complete without degradation"
    );
}

#[tokio::test]
async fn run_analyzes_inline_open_write_and_lifts_to_warn() {
    let baseline = safe_baseline();
    let outcome = run_with_budget(
        "python3 -c \"open('x','w')\"",
        &baseline,
        Some(env!("CARGO_BIN_EXE_aegis")),
        &[],
        budget_with_timeout(Duration::from_secs(5)),
    )
    .await;
    let assessment = match outcome {
        Outcome::Analyzed {
            assessment,
            target_count,
        } => {
            assert_eq!(target_count, 1, "one inline target, no recursion");
            assessment
        }
        other @ Outcome::NotStarted { .. } => {
            panic!("inline python open-w must spawn the worker: {other:?}")
        }
    };
    assert!(
        assessment.risk >= RiskLevel::Warn,
        "open-w must lift Safe → Warn: {:?}",
        assessment.risk
    );
    assert!(
        assessment
            .matched
            .iter()
            .any(|m| m.pattern.id.as_ref() == "LANG-FS-OVR-W"),
        "must carry LANG-FS-OVR-W: {:?}",
        assessment
            .matched
            .iter()
            .map(|m| m.pattern.id.as_ref().to_string())
            .collect::<Vec<_>>()
    );
    let summary = assessment.analysis.as_ref().expect("analysis must be set");
    assert_eq!(
        summary.status,
        AnalysisStatus::Complete,
        "a clean open-w must complete without degradation"
    );
}

#[tokio::test]
async fn run_scans_a_cross_language_shell_payload_like_a_typed_command() {
    let baseline = safe_baseline();
    let outcome = run_with_budget(
        "python3 -c \"os.system('git push --force origin main')\"",
        &baseline,
        Some(env!("CARGO_BIN_EXE_aegis")),
        &[],
        budget_with_timeout(Duration::from_secs(5)),
    )
    .await;
    let assessment = match outcome {
        Outcome::Analyzed {
            assessment,
            target_count,
        } => {
            assert!(
                target_count >= 2,
                "top-level + recursive Bash target: {target_count}"
            );
            assessment
        }
        other @ Outcome::NotStarted { .. } => {
            panic!("inline python os.system must spawn the worker: {other:?}")
        }
    };
    let ids: Vec<&str> = assessment
        .matched
        .iter()
        .map(|m| m.pattern.id.as_ref())
        .collect();
    assert!(
        ids.contains(&"LANG-EXEC"),
        "top-level os.system must match LANG-EXEC: {ids:?}"
    );
    assert!(
        ids.contains(&"GIT-003"),
        "the recursive shell payload must be scanned for GIT-003: {ids:?}"
    );
    let summary = assessment.analysis.as_ref().expect("analysis must be set");
    assert!(
        !summary
            .degradation_reasons
            .contains(&DegradationReason::GrammarUnavailable),
        "the recursive Bash target must not degrade as GrammarUnavailable: {:?}",
        summary.degradation_reasons
    );
}

#[tokio::test]
async fn run_analyzes_inline_javascript_chmod_and_lifts_to_danger() {
    let baseline = safe_baseline();
    let outcome = run_with_budget(
        "node -e \"fs.chmodSync('x', 0o777)\"",
        &baseline,
        Some(env!("CARGO_BIN_EXE_aegis")),
        &[],
        budget_with_timeout(Duration::from_secs(5)),
    )
    .await;
    let assessment = match outcome {
        Outcome::Analyzed {
            assessment,
            target_count,
        } => {
            assert_eq!(target_count, 1, "one inline target, no recursion");
            assessment
        }
        other @ Outcome::NotStarted { .. } => {
            panic!("inline javascript chmod must spawn the worker: {other:?}")
        }
    };
    assert!(
        assessment.risk >= RiskLevel::Danger,
        "chmod must lift to Danger: {:?}",
        assessment.risk
    );
    assert!(
        assessment
            .matched
            .iter()
            .any(|m| m.pattern.id.as_ref() == "LANG-FS-CHMOD"),
        "must carry LANG-FS-CHMOD: {:?}",
        assessment
            .matched
            .iter()
            .map(|m| m.pattern.id.as_ref().to_string())
            .collect::<Vec<_>>()
    );
    let summary = assessment.analysis.as_ref().expect("analysis must be set");
    assert_eq!(
        summary.status,
        AnalysisStatus::Complete,
        "a clean chmod must complete without degradation"
    );
}

#[tokio::test]
async fn run_analyzes_inline_javascript_writefilesync_and_lifts_to_warn() {
    let baseline = safe_baseline();
    let outcome = run_with_budget(
        "node -e \"fs.writeFileSync('x', 'y')\"",
        &baseline,
        Some(env!("CARGO_BIN_EXE_aegis")),
        &[],
        budget_with_timeout(Duration::from_secs(5)),
    )
    .await;
    let assessment = match outcome {
        Outcome::Analyzed {
            assessment,
            target_count,
        } => {
            assert_eq!(target_count, 1, "one inline target, no recursion");
            assessment
        }
        other @ Outcome::NotStarted { .. } => {
            panic!("inline javascript writeFileSync must spawn the worker: {other:?}")
        }
    };
    assert!(
        assessment.risk >= RiskLevel::Warn,
        "writeFileSync must lift Safe → Warn: {:?}",
        assessment.risk
    );
    assert!(
        assessment
            .matched
            .iter()
            .any(|m| m.pattern.id.as_ref() == "LANG-FS-OVR-W"),
        "must carry LANG-FS-OVR-W: {:?}",
        assessment
            .matched
            .iter()
            .map(|m| m.pattern.id.as_ref().to_string())
            .collect::<Vec<_>>()
    );
    let summary = assessment.analysis.as_ref().expect("analysis must be set");
    assert_eq!(
        summary.status,
        AnalysisStatus::Complete,
        "a clean writeFileSync must complete without degradation"
    );
}

#[tokio::test]
async fn run_analyzes_javascript_exec_and_surfaces_the_recursive_javascript_target() {
    let baseline = safe_baseline();
    let outcome = run_with_budget(
        "node -e \"eval('fs.unlinkSync(x)')\"",
        &baseline,
        Some(env!("CARGO_BIN_EXE_aegis")),
        &[],
        budget_with_timeout(Duration::from_secs(5)),
    )
    .await;
    let assessment = match outcome {
        Outcome::Analyzed {
            assessment,
            target_count,
        } => {
            assert!(
                target_count >= 2,
                "top-level + recursive JS target must be analyzed: {target_count}"
            );
            assessment
        }
        other @ Outcome::NotStarted { .. } => {
            panic!("a javascript eval inline body must spawn the worker: {other:?}")
        }
    };
    let ids: Vec<&str> = assessment
        .matched
        .iter()
        .map(|m| m.pattern.id.as_ref())
        .collect();
    assert!(
        ids.contains(&"LANG-EXEC"),
        "top-level eval must match LANG-EXEC: {ids:?}"
    );
    assert!(
        ids.contains(&"LANG-FS-DEL"),
        "recursive fs.unlinkSync must match LANG-FS-DEL: {ids:?}"
    );
    assert!(
        assessment.risk >= RiskLevel::Danger,
        "risk must lift to Danger: {:?}",
        assessment.risk
    );
    let summary = assessment.analysis.as_ref().expect("analysis must be set");
    assert_eq!(
        summary.status,
        AnalysisStatus::Complete,
        "both JS targets are supported; the recursive target must NOT degrade: {:?}",
        summary.status
    );
    assert!(
        !summary
            .degradation_reasons
            .contains(&DegradationReason::GrammarUnavailable),
        "a JS→JS recursive target must not record GrammarUnavailable: {:?}",
        summary.degradation_reasons
    );
}

async fn assert_recursive_delete_found(command: &str) {
    let baseline = safe_baseline();
    let outcome = run_with_budget(
        command,
        &baseline,
        Some(env!("CARGO_BIN_EXE_aegis")),
        &[],
        budget_with_timeout(Duration::from_secs(5)),
    )
    .await;
    let assessment = match outcome {
        Outcome::Analyzed { assessment, .. } => assessment,
        other @ Outcome::NotStarted { .. } => panic!("{command} must spawn the worker: {other:?}"),
    };
    assert!(
        assessment.risk >= RiskLevel::Danger,
        "{command}: risk must lift to Danger: {:?}",
        assessment.risk
    );
    assert!(
        assessment
            .matched
            .iter()
            .any(|m| m.pattern.id.as_ref() == "LANG-FS-DEL-R"),
        "{command}: must carry a LANG-FS-DEL-R match: {:?}",
        assessment
            .matched
            .iter()
            .map(|m| m.pattern.id.as_ref().to_string())
            .collect::<Vec<_>>()
    );
}

#[tokio::test]
async fn run_finds_an_inline_python_delete_inside_an_if_then_wrapper() {
    assert_recursive_delete_found("if true; then python3 -c \"shutil.rmtree('x')\"; fi").await;
}

#[tokio::test]
async fn run_finds_an_inline_python_delete_inside_a_subshell() {
    assert_recursive_delete_found("(true; python3 -c \"shutil.rmtree('x')\")").await;
}

#[tokio::test]
async fn run_finds_an_inline_python_delete_inside_a_command_substitution() {
    assert_recursive_delete_found("echo $(python3 -c \"shutil.rmtree('x')\")").await;
}

#[tokio::test]
async fn run_finds_an_open_write_inside_a_subshell_with_a_trailing_redirect() {
    let baseline = safe_baseline();
    let outcome = run_with_budget(
        "(python3 -c \"open('x','w')\") > out.txt",
        &baseline,
        Some(env!("CARGO_BIN_EXE_aegis")),
        &[],
        budget_with_timeout(Duration::from_secs(5)),
    )
    .await;
    let assessment = match outcome {
        Outcome::Analyzed { assessment, .. } => assessment,
        other @ Outcome::NotStarted { .. } => {
            panic!("subshell-wrapped python open-w must spawn the worker: {other:?}")
        }
    };
    assert!(
        assessment.risk >= RiskLevel::Warn,
        "open-w inside a subshell must lift Safe → Warn: {:?}",
        assessment.risk
    );
    assert!(
        assessment
            .matched
            .iter()
            .any(|m| m.pattern.id.as_ref() == "LANG-FS-OVR-W"),
        "must carry LANG-FS-OVR-W: {:?}",
        assessment
            .matched
            .iter()
            .map(|m| m.pattern.id.as_ref().to_string())
            .collect::<Vec<_>>()
    );
}

#[path = "analysis_orchestrate/runner.rs"]
mod runner;

#[tokio::test]
async fn bom_script_match_on_the_first_line_maps_column_back_to_original_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bom.py");
    std::fs::write(&path, b"\xEF\xBB\xBFimport os; os.remove('victim')\n").unwrap();
    let command = format!("python3 {}", path.display());

    let analyzed = run_with_budget(
        &command,
        &safe_baseline(),
        Some(env!("CARGO_BIN_EXE_aegis")),
        &[],
        budget_with_timeout(Duration::from_secs(2)),
    )
    .await;
    let analyzed = match analyzed {
        Outcome::Analyzed { assessment, .. } => assessment,
        other @ Outcome::NotStarted { .. } => panic!("BOM script must be analyzed: {other:?}"),
    };
    let span = analyzed
        .matched
        .iter()
        .find_map(|matched| match &matched.evidence {
            MatchEvidence::LanguageRule { provenance, .. } => provenance.span,
            _ => None,
        })
        .expect("language match span");
    assert_eq!(
        (span.line, span.column, span.byte_start),
        (1, 15, 14),
        "a first-line span must shift its column by the BOM length"
    );
}
