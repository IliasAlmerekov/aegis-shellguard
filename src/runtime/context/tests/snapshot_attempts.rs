use super::*;
use aegis_snapshot::{ArtifactReadiness, Liveness, SnapshotError, SnapshotPlugin};
use aegis_types::SnapshotAttemptReadiness;

struct Fake {
    name: &'static str,
    snapshot_ok: bool,
}

#[async_trait::async_trait]
impl SnapshotPlugin for Fake {
    fn name(&self) -> &'static str {
        self.name
    }
    async fn is_applicable(&self, _cwd: &Path) -> bool {
        true
    }
    async fn snapshot(&self, _cwd: &Path, _cmd: &str) -> Result<String, SnapshotError> {
        if self.snapshot_ok {
            Ok("id".to_string())
        } else {
            Err(SnapshotError::Snapshot("scripted failure".to_string()))
        }
    }
    async fn rollback(&self, _id: &str) -> Result<(), SnapshotError> {
        Ok(())
    }
    async fn delete(&self, _id: &str) -> Result<(), SnapshotError> {
        Ok(())
    }
    async fn liveness(&self, _id: &str) -> Result<Liveness, SnapshotError> {
        Ok(Liveness::Present)
    }
    async fn readiness(&self, _id: &str) -> ArtifactReadiness {
        ArtifactReadiness::EMPTY
    }
}

fn explanation(context: &RuntimeContext, assessment: &Assessment) -> CommandExplanation {
    CommandExplanation {
        scan: ScanExplanation {
            highest_risk: assessment.risk,
            decision_source: assessment.decision_source(),
            basis: assessment.basis(),
            matched_patterns: Vec::new(),
        },
        policy: PolicyExplanation {
            action: PolicyAction::Prompt,
            rationale: PolicyRationale::RequiresConfirmation,
            requires_confirmation: true,
            snapshots_required: true,
            allowlist_effective: false,
            block_reason: None,
        },
        context: ExecutionContextExplanation {
            mode: context.config().mode,
            transport: ExecutionTransport::Shell,
            ci_detected: false,
            allowlist_match: None,
            applicable_snapshot_plugins: Vec::new(),
            git_targets: Vec::new(),
            recovery_opt_out: false,
            no_rollback_disclosure: None,
        },
        outcome: None,
    }
}

#[test]
fn both_audit_writers_record_the_same_attempts_slice() {
    let dir = TempDir::new().unwrap();
    let audit_path = dir.path().join("audit.jsonl");
    let context = RuntimeContext::new_with_audit_path(
        AegisConfig::default(),
        test_handle(),
        audit_path.clone(),
    )
    .unwrap();
    context.set_snapshot_registry_for_tests(aegis_snapshot::SnapshotRegistry::new_with_plugins(
        vec![
            Box::new(Fake {
                name: "recorded",
                snapshot_ok: true,
            }),
            Box::new(Fake {
                name: "failed",
                snapshot_ok: false,
            }),
        ],
    ));
    let assessment = context.assess("sh ./cleanup.sh");
    let explanation = explanation(&context, &assessment);

    let coverage = context
        .async_handle
        .block_on(context.create_snapshots_async(Path::new("."), "sh ./cleanup.sh"));
    let attempts = coverage.snapshot_attempts();
    context
        .append_audit_entry(
            &assessment,
            Decision::Approved,
            &explanation,
            &AuditWriteOptions {
                snapshots: &coverage.records,
                allowlist_match: None,
                allowlist_effective: false,
                ci_detected: false,
                sandbox_status: SandboxStatus::NotConfigured,
                snapshot_attempts: &attempts,
                recovery_degradation: None,
                watch: None,
            },
        )
        .unwrap();
    context
        .append_audit_entry(
            &assessment,
            Decision::Approved,
            &explanation,
            &AuditWriteOptions {
                snapshots: &coverage.records,
                allowlist_match: None,
                allowlist_effective: false,
                ci_detected: false,
                sandbox_status: SandboxStatus::NotConfigured,
                snapshot_attempts: &attempts,
                recovery_degradation: None,
                watch: Some(WatchAuditContext {
                    source: None,
                    cwd: None,
                    id: None,
                }),
            },
        )
        .unwrap();

    let entries = AuditLogger::new(audit_path).read_all().unwrap();
    let recorded: Vec<_> = entries
        .iter()
        .map(|entry| entry.as_base().snapshot_attempts.clone())
        .collect();
    assert_eq!(recorded.len(), 2);
    assert_eq!(recorded[0], recorded[1]);
    assert_eq!(
        recorded[0]
            .as_ref()
            .unwrap()
            .iter()
            .map(|a| (a.plugin.as_str(), a.readiness))
            .collect::<Vec<_>>(),
        vec![
            ("recorded", SnapshotAttemptReadiness::Invalid),
            ("failed", SnapshotAttemptReadiness::Unavailable),
        ]
    );
}

#[test]
fn an_entry_written_without_a_snapshot_pass_has_no_snapshot_attempts() {
    let dir = TempDir::new().unwrap();
    let audit_path = dir.path().join("audit.jsonl");
    let context = RuntimeContext::new_with_audit_path(
        AegisConfig::default(),
        test_handle(),
        audit_path.clone(),
    )
    .unwrap();
    let assessment = context.assess("rm -rf target");

    context
        .append_audit_entry(
            &assessment,
            Decision::Denied,
            &explanation(&context, &assessment),
            &AuditWriteOptions {
                snapshots: &[],
                allowlist_match: None,
                allowlist_effective: false,
                ci_detected: false,
                sandbox_status: SandboxStatus::NotConfigured,
                snapshot_attempts: &[],
                recovery_degradation: None,
                watch: None,
            },
        )
        .unwrap();

    let entries = AuditLogger::new(audit_path).read_all().unwrap();
    assert_eq!(entries[0].as_base().snapshot_attempts, None);
}
