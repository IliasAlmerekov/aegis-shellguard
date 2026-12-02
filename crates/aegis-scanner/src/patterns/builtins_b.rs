use std::borrow::Cow;

use aegis_types::RiskLevel;

use super::{Category, PatternSource, PatternToken, PrefixRule, a, any_star, s};

pub(super) fn cloud_b() -> Vec<PrefixRule> {
    vec![
        PrefixRule {
            id: Cow::Borrowed("CL-005"),
            category: Category::Cloud,
            pattern: vec![
                s("aws"),
                any_star(),
                s("s3"),
                s("rm"),
                PatternToken::AnyStar,
                s("--recursive"),
            ],
            risk: RiskLevel::Danger,
            description: Cow::Borrowed(
                "aws s3 rm --recursive — recursively deletes all objects under an S3 prefix",
            ),
            safe_alt: Some(Cow::Borrowed(
                "List objects first: 'aws s3 ls <path>' and enable versioning before bulk deletes",
            )),
            justification: Some(Cow::Borrowed(
                "Bulk deletion in S3 is fast and permanent unless versioning is enabled. There is no trash or undo.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &["aws s3 rm s3://my-bucket/data --recursive"],
            not_match_examples: &["aws s3 rm s3://bucket/file.txt"],
        },
        PrefixRule {
            id: Cow::Borrowed("CL-006"),
            category: Category::Cloud,
            pattern: vec![s("aws"), s("rds"), s("delete-db-instance")],
            risk: RiskLevel::Danger,
            description: Cow::Borrowed(
                "aws rds delete-db-instance — permanently deletes an RDS database instance",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Enable deletion protection and take a final snapshot before deleting",
            )),
            justification: Some(Cow::Borrowed(
                "Deleting an RDS instance removes the instance and optionally its automated backups. Final snapshots are your only safety net.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &[
                "aws rds delete-db-instance --db-instance-identifier mydb --skip-final-snapshot",
            ],
            not_match_examples: &["aws rds describe-db-instances"],
        },
        PrefixRule {
            id: Cow::Borrowed("CL-007"),
            category: Category::Cloud,
            pattern: vec![s("gcloud"), s("compute"), s("instances"), s("delete")],
            risk: RiskLevel::Danger,
            description: Cow::Borrowed(
                "gcloud compute instances delete — permanently deletes GCP Compute Engine VM instances",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Create a snapshot of the boot disk before deletion for recovery",
            )),
            justification: Some(Cow::Borrowed(
                "VM deletion is permanent. Unless you kept the boot disk, the instance and its local state are gone.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &["gcloud compute instances delete my-vm --zone us-east1-b"],
            not_match_examples: &["gcloud compute instances list"],
        },
        PrefixRule {
            id: Cow::Borrowed("CL-008"),
            category: Category::Cloud,
            pattern: vec![s("az"), s("vm"), s("delete")],
            risk: RiskLevel::Danger,
            description: Cow::Borrowed(
                "az vm delete — permanently deletes an Azure virtual machine",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Deallocate first: 'az vm deallocate' and capture an image before deleting",
            )),
            justification: Some(Cow::Borrowed(
                "Azure VM deletion removes the VM. Attached disks may persist, but the VM configuration is lost.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &["az vm delete --name myvm --resource-group rg1 --yes"],
            not_match_examples: &["az vm list"],
        },
    ]
}

pub(super) fn cloud_c() -> Vec<PrefixRule> {
    vec![
        PrefixRule {
            id: Cow::Borrowed("CL-009"),
            category: Category::Cloud,
            pattern: vec![
                s("aws"),
                s("iam"),
                a(&[
                    "delete-role",
                    "delete-policy",
                    "delete-user",
                    "delete-group",
                ]),
            ],
            risk: RiskLevel::Warn,
            description: Cow::Borrowed(
                "aws iam delete — removes IAM identity or policy; can break permissions for dependent services",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Detach all policies and verify no services depend on the role before deleting",
            )),
            justification: Some(Cow::Borrowed(
                "Deleting IAM roles or policies can break running services and pipelines that depend on them. Audit dependencies first.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &[
                "aws iam delete-role my-service-role",
                "aws iam delete-policy my-policy",
                "aws iam delete-user my-user",
                "aws iam delete-group my-group",
            ],
            not_match_examples: &["aws iam list-roles"],
        },
        PrefixRule {
            id: Cow::Borrowed("CL-010"),
            category: Category::Cloud,
            pattern: vec![s("kubectl"), s("delete"), s("namespace")],
            risk: RiskLevel::Danger,
            description: Cow::Borrowed(
                "kubectl delete namespace — deletes a Kubernetes namespace and every resource inside it",
            ),
            safe_alt: Some(Cow::Borrowed(
                "List all resources in the namespace first: 'kubectl get all -n <ns>'",
            )),
            justification: Some(Cow::Borrowed(
                "Deletes every resource in the namespace, including secrets, config maps, and potentially persistent volumes.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &["kubectl delete namespace staging"],
            not_match_examples: &["kubectl get namespace staging"],
        },
        PrefixRule {
            id: Cow::Borrowed("CL-011"),
            category: Category::Cloud,
            pattern: vec![
                s("aws"),
                any_star(),
                s("s3"),
                s("rb"),
                any_star(),
                s("--force"),
            ],
            risk: RiskLevel::Danger,
            description: Cow::Borrowed(
                "aws s3 rb --force — deletes an S3 bucket and every object in it, bypassing the non-empty guard",
            ),
            safe_alt: Some(Cow::Borrowed(
                "List the bucket first: 'aws s3 ls s3://<bucket>' and enable versioning before force-removing",
            )),
            justification: Some(Cow::Borrowed(
                "The --force flag empties and removes the bucket in one step. Deletion is permanent unless versioning is enabled; there is no trash or undo.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &[
                "aws s3 rb s3://my-bucket --force",
                "aws --profile prod s3 rb s3://my-bucket --force",
            ],
            not_match_examples: &["aws s3 rb s3://my-bucket"],
        },
    ]
}

pub(super) fn cloud_d() -> Vec<PrefixRule> {
    vec![
        PrefixRule {
            id: Cow::Borrowed("CL-012"),
            category: Category::Cloud,
            pattern: vec![
                s("aws"),
                any_star(),
                s("s3"),
                s("sync"),
                any_star(),
                s("--delete"),
            ],
            risk: RiskLevel::Warn,
            description: Cow::Borrowed(
                "aws s3 sync --delete — removes destination objects that are absent from the source, deleting remote data",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Dry-run first: 'aws s3 sync … --delete --dryrun' and enable bucket versioning before syncing",
            )),
            justification: Some(Cow::Borrowed(
                "With --delete, files missing from the source are deleted from the destination. A wrong source path can wipe the target; versioning is your only undo.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &[
                "aws s3 sync ./dist s3://my-bucket --delete",
                "aws --region us-east-1 s3 sync ./dist s3://my-bucket --delete",
            ],
            not_match_examples: &["aws s3 sync ./dist s3://my-bucket"],
        },
        PrefixRule {
            id: Cow::Borrowed("CL-013"),
            category: Category::Cloud,
            pattern: vec![
                s("gsutil"),
                any_star(),
                s("rm"),
                any_star(),
                a(&["-r", "-R", "--recursive"]),
            ],
            risk: RiskLevel::Danger,
            description: Cow::Borrowed(
                "gsutil rm -r — recursively deletes all objects under a Cloud Storage prefix (GCS twin of aws s3 rm --recursive)",
            ),
            safe_alt: Some(Cow::Borrowed(
                "List objects first: 'gsutil ls gs://<bucket>/<prefix>' and enable object versioning before recursive deletes",
            )),
            justification: Some(Cow::Borrowed(
                "Recursive deletion in GCS is fast and permanent unless object versioning is enabled. There is no trash or undo.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &[
                "gsutil rm -r gs://my-bucket/data",
                "gsutil -m rm -r gs://my-bucket/data",
                "gsutil rm -R gs://my-bucket/data",
            ],
            not_match_examples: &["gsutil rm gs://my-bucket/file.txt"],
        },
        PrefixRule {
            id: Cow::Borrowed("CL-014"),
            category: Category::Cloud,
            pattern: vec![
                s("gcloud"),
                any_star(),
                s("storage"),
                s("rm"),
                any_star(),
                a(&["-r", "-R", "--recursive"]),
            ],
            risk: RiskLevel::Danger,
            description: Cow::Borrowed(
                "gcloud storage rm --recursive — recursively deletes Cloud Storage objects or buckets",
            ),
            safe_alt: Some(Cow::Borrowed(
                "List objects first: 'gcloud storage ls gs://<bucket>/<prefix>' and enable object versioning before recursive deletes",
            )),
            justification: Some(Cow::Borrowed(
                "Recursive Cloud Storage deletion can remove all objects under a prefix and may delete the bucket when aimed at a bucket URL. Versioning is the primary recovery path.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &[
                "gcloud storage rm -r gs://my-bucket/data",
                "gcloud storage rm --recursive gs://my-bucket",
                "gcloud --project prod storage rm gs://my-bucket --recursive",
            ],
            not_match_examples: &["gcloud storage rm gs://my-bucket/file.txt"],
        },
    ]
}

pub(super) fn git_d() -> Vec<PrefixRule> {
    vec![
        PrefixRule {
            id: Cow::Borrowed("GIT-009"),
            category: Category::Git,
            pattern: vec![s("git"), s("push")],
            risk: RiskLevel::Warn,
            description: Cow::Borrowed(
                "git push --delete / :<ref> / --prune / --mirror — deletes branches or tags on the remote",
            ),
            safe_alt: Some(Cow::Borrowed(
                "List the remote refs first with 'git ls-remote <remote>' and delete them one at a time",
            )),
            justification: Some(Cow::Borrowed(
                "Deleted remote refs are gone for every collaborator. Commits reachable from no other ref remain only in local clones or the host's reflog.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &[
                "git push origin --delete old-branch",
                "git push origin -d old-branch",
                "git push origin :old-branch",
                "git push --prune origin",
                "git push --mirror backup",
            ],
            not_match_examples: &[
                "git push origin main",
                "git push origin feature:feature",
                "git push origin :",
            ],
        },
        PrefixRule {
            id: Cow::Borrowed("GIT-010"),
            category: Category::Git,
            pattern: vec![
                s("git"),
                s("commit"),
                any_star(),
                a(&["--amend", "--amen", "--ame", "--am"]),
            ],
            risk: RiskLevel::Warn,
            description: Cow::Borrowed(
                "git commit --amend — replaces the last commit with a rewritten one",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Make a new commit instead, or note the current SHA with 'git rev-parse HEAD' before amending",
            )),
            justification: Some(Cow::Borrowed(
                "Amending changes the SHA of the last commit. If that commit was already pushed, the branch diverges from the remote. The old commit survives only in the reflog.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &[
                "git commit --amend --no-edit",
                "git commit -q --amend --no-edit -a",
            ],
            not_match_examples: &["git commit -m 'fix typo'", "git commit -am x"],
        },
    ]
}

pub(super) fn docker_a() -> Vec<PrefixRule> {
    vec![
        PrefixRule {
            id: Cow::Borrowed("DK-001"),
            category: Category::Docker,
            pattern: vec![s("docker"), s("system"), s("prune")],
            risk: RiskLevel::Warn,
            description: Cow::Borrowed(
                "docker system prune — removes all stopped containers, dangling images, unused networks, and build cache",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Use '--filter until=24h' to limit pruning to older resources only",
            )),
            justification: Some(Cow::Borrowed(
                "Removes stopped containers, dangling images, networks, and build cache. Some of these may be needed for rollback or debugging.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &["docker system prune -f"],
            not_match_examples: &["docker system info"],
        },
        PrefixRule {
            id: Cow::Borrowed("DK-002"),
            category: Category::Docker,
            pattern: vec![s("docker"), s("volume"), s("prune")],
            risk: RiskLevel::Warn,
            description: Cow::Borrowed(
                "docker volume prune — removes all unused Docker volumes including any persistent data they hold",
            ),
            safe_alt: Some(Cow::Borrowed(
                "List volumes first: 'docker volume ls' and back up data before pruning",
            )),
            justification: Some(Cow::Borrowed(
                "Deletes all unused volumes. If a volume is unmounted but contains important data, it will be lost permanently.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &["docker volume prune -f"],
            not_match_examples: &["docker volume ls"],
        },
        PrefixRule {
            id: Cow::Borrowed("DK-003"),
            category: Category::Docker,
            pattern: vec![
                s("docker-compose"),
                s("down"),
                PatternToken::AnyStar,
                s("-v"),
            ],
            risk: RiskLevel::Warn,
            description: Cow::Borrowed(
                "docker-compose down -v — stops services and removes named volumes, deleting persistent data",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Omit '-v' to keep volumes: 'docker-compose down' preserves volume data",
            )),
            justification: Some(Cow::Borrowed(
                "The -v flag removes named volumes, deleting persistent data that would otherwise survive container restarts.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &["docker-compose down -v"],
            not_match_examples: &["docker-compose up"],
        },
        PrefixRule {
            id: Cow::Borrowed("DK-003"),
            category: Category::Docker,
            pattern: vec![
                s("docker"),
                s("compose"),
                s("down"),
                PatternToken::AnyStar,
                s("-v"),
            ],
            risk: RiskLevel::Warn,
            description: Cow::Borrowed(
                "docker compose down -v — stops services and removes named volumes, deleting persistent data",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Omit '-v' to keep volumes: 'docker compose down' preserves volume data",
            )),
            justification: Some(Cow::Borrowed(
                "The -v flag removes named volumes, deleting persistent data that would otherwise survive container restarts.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &["docker compose down -v"],
            not_match_examples: &["docker compose up"],
        },
    ]
}

pub(super) fn docker_b() -> Vec<PrefixRule> {
    vec![
        PrefixRule {
            id: Cow::Borrowed("DK-004"),
            category: Category::Docker,
            pattern: vec![s("docker"), s("rmi")],
            risk: RiskLevel::Warn,
            description: Cow::Borrowed(
                "docker rmi — removes Docker images; rebuild time is lost if image is deleted unintentionally",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Tag images you want to keep before running bulk rmi commands",
            )),
            justification: Some(Cow::Borrowed(
                "Deleting images forces rebuilds and removes layers that other images may depend on.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &["docker rmi my-image:latest"],
            not_match_examples: &["docker image ls"],
        },
        PrefixRule {
            id: Cow::Borrowed("DK-005"),
            category: Category::Docker,
            pattern: vec![s("docker"), s("container"), s("prune")],
            risk: RiskLevel::Warn,
            description: Cow::Borrowed(
                "docker container prune — removes all stopped containers, including those with useful logs or data",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Inspect stopped containers first: 'docker ps -a' before pruning",
            )),
            justification: Some(Cow::Borrowed(
                "Removes all stopped containers, including those with useful logs or forensic evidence.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &["docker container prune -f"],
            not_match_examples: &["docker container ls"],
        },
        PrefixRule {
            id: Cow::Borrowed("DK-006"),
            category: Category::Docker,
            pattern: vec![s("docker"), s("network"), s("prune")],
            risk: RiskLevel::Warn,
            description: Cow::Borrowed(
                "docker network prune — removes all unused Docker networks; can break containers that reconnect",
            ),
            safe_alt: Some(Cow::Borrowed(
                "List networks in use: 'docker network ls' before pruning",
            )),
            justification: Some(Cow::Borrowed(
                "Removes networks that disconnected containers may still reference, causing reconnection failures.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &["docker network prune -f"],
            not_match_examples: &["docker network ls"],
        },
        PrefixRule {
            id: Cow::Borrowed("DK-007"),
            category: Category::Docker,
            pattern: vec![s("docker"), s("volume"), s("rm")],
            risk: RiskLevel::Danger,
            description: Cow::Borrowed(
                "docker volume rm — deletes a named Docker volume, usually the only copy of a database's data",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Back up the volume first: 'docker run --rm -v pgdata:/data -v $PWD:/backup alpine tar czf /backup/pgdata.tgz -C /data .'",
            )),
            justification: Some(Cow::Borrowed(
                "Danger, deliberately breaking parity with the six other DK-* rules (all Warn): prune collects garbage, rm <name> destroys the volume the user named. Equating them would understate the second. docker rm -v (removing anonymous volumes alongside a container) is not folded in — a different argument model and false-positive profile.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &["docker volume rm pgdata", "docker volume rm -f pgdata"],
            not_match_examples: &["docker volume ls", "docker volume inspect pgdata"],
        },
    ]
}

pub(super) fn process_a() -> Vec<PrefixRule> {
    vec![
        PrefixRule {
            id: Cow::Borrowed("PS-001"),
            category: Category::Process,
            pattern: vec![
                s("kill"),
                PatternToken::Alts(vec![
                    Cow::Borrowed("-9"),
                    Cow::Borrowed("-KILL"),
                    Cow::Borrowed("-SIGKILL"),
                ]),
                s("1"),
            ],
            risk: RiskLevel::Block,
            description: Cow::Borrowed(
                "kill -9 1 — sends SIGKILL to PID 1 (init/systemd), immediately crashing the entire system",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Use 'systemctl stop <service>' to stop individual services safely",
            )),
            justification: Some(Cow::Borrowed(
                "SIGKILL to PID 1 crashes the entire system immediately. There is no graceful shutdown of services or sync of data.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &["kill -9 1"],
            not_match_examples: &["kill -15 1"],
        },
        PrefixRule {
            id: Cow::Borrowed("PS-002"),
            category: Category::Process,
            pattern: vec![s("pkill"), PatternToken::AnyStar, s("-9")],
            risk: RiskLevel::Warn,
            description: Cow::Borrowed(
                "pkill -9 — sends SIGKILL to all matching processes with no chance for cleanup or graceful shutdown",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Use 'pkill -15' (SIGTERM) first to allow graceful shutdown before escalating",
            )),
            justification: Some(Cow::Borrowed(
                "SIGKILL prevents cleanup. Databases, editors, and services may leave corrupted files or lose unsaved work.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &["pkill -9 nginx"],
            not_match_examples: &["pkill -15 nginx"],
        },
        PrefixRule {
            id: Cow::Borrowed("PS-008"),
            category: Category::Process,
            pattern: vec![s("rm"), any_star(), s("/")],
            risk: RiskLevel::Block,
            description: Cow::Borrowed(
                "rm -r / — recursively deletes the root filesystem regardless of flag order; unrecoverable system destruction",
            ),
            safe_alt: Some(Cow::Borrowed(
                "There is no safe alternative; this command must not be run",
            )),
            justification: Some(Cow::Borrowed(
                "This recursively deletes everything on the root filesystem. Flag order and -f do not change the result: the machine stops working and the data is gone.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &[
                "rm -v -rf /",
                "rm / -rf",
                "rm -r /",
                "rm --no-preserve-root -rf /",
                "rm -v -rf --no-preserve-root /",
                "rm -r -- /",
                "rm -rf //",
                "rm -rf /.",
                "rm -r /..",
            ],
            not_match_examples: &[
                "rm file",
                "rm -r /home",
                "rm -rf /*",
                "rm -- -r /",
                "rm /",
                "rm -rf //home",
                "rm -rf /.git",
            ],
        },
    ]
}
