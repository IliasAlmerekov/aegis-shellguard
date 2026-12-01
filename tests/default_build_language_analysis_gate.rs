#![cfg(not(feature = "language-analysis"))]
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test helpers fail loudly"
)]

mod support;

use std::fs;
use std::path::Path;

use aegis::analysis::{
    AnalysisCwd, AnalysisRequest, OrchestrationBudget, Outcome, run_with_budget_in_cwd,
};
use aegis_config::AegisConfig;
use aegis_types::{AnalysisStatus, DegradationReason};
use tempfile::TempDir;

use support::{base_command, read_audit_entries, safe_baseline, write_global_config};

#[test]
fn project_language_analysis_config_parses_and_tightening_applies_on_default_build() {
    let home = TempDir::new().unwrap();
    let project = TempDir::new().unwrap();

    write_global_config(
        home.path(),
        "[language_analysis]\nmax_depth = 4\nmax_targets = 10\n",
    );
    fs::write(
        project.path().join(".aegis.toml"),
        "[language_analysis]\nmax_depth = 16\nmax_targets = 4\n",
    )
    .unwrap();

    let loaded = AegisConfig::load_for(project.path(), Some(home.path())).unwrap();
    assert_eq!(loaded.language_analysis.max_depth, 4);
    assert_eq!(loaded.language_analysis.max_targets, 4);
}

#[test]
fn audit_omits_analysis_for_resolved_script_target_and_marks_effect_opaque() {
    let home = TempDir::new().unwrap();
    let workspace = TempDir::new().unwrap();
    write_global_config(home.path(), "mode = \"Audit\"\n");
    fs::write(workspace.path().join("script.py"), "print('hi')\n").unwrap();

    let output = base_command(home.path())
        .current_dir(workspace.path())
        .args(["-c", "python3 script.py"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "audit mode should allow execution; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let entries = read_audit_entries(home.path());
    assert_eq!(entries.len(), 1);
    let entry = &entries[0];
    assert!(
        entry.get("analysis").is_none(),
        "default build must omit `analysis` for resolved targets: {entry}"
    );
    assert_eq!(entry["effect_opaque"], true, "{entry}");
    let patterns = entry["matched_patterns"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    assert!(
        !patterns
            .iter()
            .any(|p| p.as_str().is_some_and(|id| id.starts_with("LANG-"))),
        "default build must never emit grammar LANG-* matches: {entry}"
    );
}

#[test]
fn audit_records_degraded_analysis_for_dynamic_source_on_default_build() {
    let home = TempDir::new().unwrap();
    let workspace = TempDir::new().unwrap();

    let output = base_command(home.path())
        .current_dir(workspace.path())
        .env("AEGIS_FORCE_NO_TTY", "1")
        .args(["-c", "$X -rf /"])
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(2),
        "dynamic command word must be denied without TTY; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let entries = read_audit_entries(home.path());
    assert_eq!(entries.len(), 1);
    let entry = &entries[0];
    assert_eq!(entry["decision"], "Denied", "{entry}");
    assert_eq!(entry["analysis"]["status"], "degraded", "{entry}");
    let reasons = entry["analysis"]["degradation_reasons"]
        .as_array()
        .expect("degraded analysis must list degradation_reasons");
    assert!(
        reasons.iter().any(|r| r == "dynamic_source"),
        "expected dynamic_source in degradation_reasons: {entry}"
    );
    assert_ne!(entry["analysis"]["status"], "complete", "{entry}");
    let patterns = entry["matched_patterns"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    assert!(
        !patterns
            .iter()
            .any(|p| p.as_str().is_some_and(|id| id.starts_with("LANG-"))),
        "default build must never emit grammar LANG-* matches: {entry}"
    );
}

#[tokio::test]
async fn inline_source_limit_boundary_degrades_only_above_limit_on_default_build() {
    let mut budget = OrchestrationBudget::L1_DEFAULT;
    budget.inline_source_limit_bytes = 8;
    let baseline = safe_baseline();

    let at_limit = run_with_budget_in_cwd(
        AnalysisRequest {
            command: "python3 -c '12345678'",
            baseline: &baseline,
            aegis_path: None,
            trusted_aliases: &[],
            budget,
        },
        AnalysisCwd::Resolved(Path::new(".")),
        None,
    )
    .await;
    match at_limit {
        Outcome::Analyzed { assessment, .. } => {
            assert!(assessment.effect_opaque);
            assert!(assessment.analysis.is_none());
        }
        other => panic!("expected Analyzed at exact inline limit, got {other:?}"),
    }

    let over_limit = run_with_budget_in_cwd(
        AnalysisRequest {
            command: "python3 -c '123456789'",
            baseline: &baseline,
            aegis_path: None,
            trusted_aliases: &[],
            budget,
        },
        AnalysisCwd::Resolved(Path::new(".")),
        None,
    )
    .await;
    match over_limit {
        Outcome::Analyzed { assessment, .. } => {
            let analysis = assessment
                .analysis
                .expect("oversized inline target must degrade");
            assert_eq!(analysis.status, AnalysisStatus::Degraded);
            assert_eq!(
                analysis.degradation_reasons,
                vec![DegradationReason::LimitExceeded]
            );
        }
        other => panic!("expected degraded Analyzed over inline limit, got {other:?}"),
    }
}

async fn analyzed_in(
    command: &str,
    cwd: AnalysisCwd<'_>,
    max_script_files: usize,
) -> (aegis_types::Assessment, usize) {
    let baseline = safe_baseline();
    let outcome = run_with_budget_in_cwd(
        AnalysisRequest {
            command,
            baseline: &baseline,
            aegis_path: None,
            trusted_aliases: &[],
            budget: OrchestrationBudget {
                max_script_files,
                total_timeout: std::time::Duration::from_secs(5),
                ..OrchestrationBudget::L1_DEFAULT
            },
        },
        cwd,
        None,
    )
    .await;
    match outcome {
        Outcome::Analyzed {
            assessment,
            target_count,
        } => (assessment, target_count),
        other => panic!("expected Analyzed, got {other:?}"),
    }
}

fn workspace_with(names: &[&str], dirs: bool) -> (TempDir, String) {
    let workspace = TempDir::new().unwrap();
    let mut operands = String::new();
    for name in names {
        let path = workspace.path().join(name);
        if dirs {
            fs::create_dir(&path).unwrap();
        } else {
            fs::write(&path, "#!/usr/bin/env python3\nprint('hi')\n").unwrap();
        }
        operands.push_str(&format!(" {}", path.display()));
    }
    (workspace, operands)
}

#[tokio::test]
async fn launcher_operand_candidates_past_four_times_max_script_files_degrade_on_default_build() {
    let (workspace, operands) = workspace_with(&["d1", "d2", "d3", "d4", "d5", "d6"], true);
    let command = format!("du -sh{operands}");

    let (assessment, target_count) =
        analyzed_in(&command, AnalysisCwd::Resolved(workspace.path()), 1).await;

    assert_eq!(target_count, 2, "{assessment:?}");
    assert!(
        assessment
            .analysis
            .is_some_and(|a| a.degradation_reasons == vec![DegradationReason::LimitExceeded])
    );
}

#[tokio::test]
async fn script_file_targets_past_max_script_files_degrade_on_default_build() {
    let (workspace, _) = workspace_with(&["a.py", "b.py", "c.py"], false);
    let command = "python3 a.py; python3 b.py; python3 c.py";

    let (assessment, target_count) =
        analyzed_in(command, AnalysisCwd::Resolved(workspace.path()), 1).await;

    assert_eq!(target_count, 2, "{assessment:?}");
    assert!(
        assessment
            .analysis
            .as_ref()
            .is_some_and(|a| a.degradation_reasons.contains(&DegradationReason::LimitExceeded)),
        "{assessment:?}"
    );
}

#[tokio::test]
async fn resolved_launcher_operand_scripts_past_max_script_files_degrade_on_default_build() {
    let (workspace, operands) = workspace_with(&["s1.py", "s2.py", "s3.py"], false);
    let command = format!("du -sh{operands}");

    let (assessment, target_count) =
        analyzed_in(&command, AnalysisCwd::Resolved(workspace.path()), 1).await;

    assert_eq!(target_count, 2, "{assessment:?}");
    assert!(
        assessment
            .analysis
            .as_ref()
            .is_some_and(|a| a.degradation_reasons.contains(&DegradationReason::LimitExceeded)),
        "{assessment:?}"
    );
}

#[tokio::test]
async fn script_without_a_resolvable_cwd_is_effect_opaque_on_default_build() {
    let (assessment, target_count) =
        analyzed_in("python3 script.py", AnalysisCwd::Unavailable, 8).await;

    assert_eq!(target_count, 1, "{assessment:?}");
    assert!(assessment.effect_opaque, "{assessment:?}");
}
