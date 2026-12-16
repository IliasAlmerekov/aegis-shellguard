use std::borrow::Cow;

use aegis_types::RiskLevel;

use super::{Category, PatternSource, PrefixRule, a, any_star, s};

pub(super) fn filesystem_a() -> Vec<PrefixRule> {
    vec![
        PrefixRule {
            id: Cow::Borrowed("FS-011"),
            category: Category::Filesystem,
            pattern: vec![s("wipefs"), any_star(), a(&["-a", "--all"])],
            risk: RiskLevel::Danger,
            description: Cow::Borrowed(
                "wipefs -a — erases all filesystem/partition signatures from a device, making its volumes unmountable",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Back up the partition table first: 'sfdisk -d /dev/sdX > table.bak' and verify the device with 'lsblk'",
            )),
            justification: Some(Cow::Borrowed(
                "Wiping signatures detaches every filesystem on the device at once. Recovery depends on having the partition layout saved; double-check the device path.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &[
                "wipefs -a /dev/sda",
                "wipefs --all /dev/sdb",
                "wipefs -af /dev/sda",
                "wipefs -fa /dev/sda",
            ],
            not_match_examples: &[
                "wipefs /dev/sda",
                "wipefs -n /dev/sda",
                "wipefs -f /dev/sda",
            ],
        },
        PrefixRule {
            id: Cow::Borrowed("FS-012"),
            category: Category::Filesystem,
            pattern: vec![s("unlink")],
            risk: RiskLevel::Warn,
            description: Cow::Borrowed(
                "unlink — removes a single file or link by name with no confirmation or trash",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Move to trash instead: 'trash <file>' or 'mv <file> /tmp/backup-$(date +%s)'",
            )),
            justification: Some(Cow::Borrowed(
                "Deletes the named file directly, without the trash.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &["unlink important.txt"],
            not_match_examples: &["readlink mylink", "ln -s a b"],
        },
        PrefixRule {
            id: Cow::Borrowed("FS-020"),
            category: Category::Filesystem,
            pattern: vec![s("rm"), any_star(), a(&["-r", "-R", "--recursive"])],
            risk: RiskLevel::Danger,
            description: Cow::Borrowed(
                "rm -r — recursively deletes a directory tree; without a trash step the data is gone even without -f",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Move to trash instead: 'trash <path>' or 'mv <path> /tmp/backup-$(date +%s)'",
            )),
            justification: Some(Cow::Borrowed(
                "Recursive deletion removes an entire directory tree with no confirmation or trash step. -f only skips prompts; the tree is gone either way. Confirm the path before proceeding.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &[
                "rm -r build",
                "rm -R build",
                "rm --recursive build",
                "rm -rv build",
                "rm -i -r build",
                "rm -r -- build",
                "rm build -r",
                "rm -v -rf build",
                "rm build -rf",
                "rm build -r -f",
                "rm -r build -f",
            ],
            not_match_examples: &[
                "rm file",
                "rm -f file",
                "rm -i file",
                "rmdir d",
                "rm -- -r",
                "git rm -r --cached d",
                "gsutil rm -r gs://b",
            ],
        },
    ]
}

pub(super) fn filesystem_b() -> Vec<PrefixRule> {
    vec![
        PrefixRule {
            id: Cow::Borrowed("FS-015"),
            category: Category::Filesystem,
            pattern: vec![
                s("rsync"),
                any_star(),
                a(&[
                    "--delete",
                    "--delete-before",
                    "--delete-during",
                    "--delete-delay",
                    "--delete-after",
                    "--delete-excluded",
                    "--delete-missing-args",
                ]),
            ],
            risk: RiskLevel::Warn,
            description: Cow::Borrowed(
                "rsync --delete — removes destination files that are absent from the source",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Dry-run first: 'rsync -n --delete <source> <destination>' and verify the destination path before syncing",
            )),
            justification: Some(Cow::Borrowed(
                "With delete flags, rsync removes files from the destination that are missing from the source. A wrong source or destination path can erase deployed or remote files.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &[
                "rsync -av --delete ./dist/ deploy:/srv/site/",
                "rsync --delete-after ./dist/ deploy:/srv/site/",
                "rsync --delete-excluded ./dist/ deploy:/srv/site/",
                "rsync --delete-missing-args --files-from=list ./ dest/",
            ],
            not_match_examples: &["rsync -av ./dist/ deploy:/srv/site/"],
        },
        PrefixRule {
            id: Cow::Borrowed("FS-016"),
            category: Category::Filesystem,
            pattern: vec![s("blkdiscard")],
            risk: RiskLevel::Block,
            description: Cow::Borrowed(
                "blkdiscard — discards all blocks on a block device, effectively wiping stored data",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Verify the target with 'lsblk' and use a dedicated disk-wipe workflow outside Aegis if this is intentional",
            )),
            justification: Some(Cow::Borrowed(
                "blkdiscard can make device data unrecoverable immediately. Aegis treats this as an intrinsic Block-level wipe operation.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &["blkdiscard /dev/sda", "blkdiscard -f /dev/nvme0n1"],
            not_match_examples: &["lsblk /dev/sda"],
        },
        PrefixRule {
            id: Cow::Borrowed("FS-017"),
            category: Category::Filesystem,
            pattern: vec![s("sgdisk"), any_star(), a(&["--zap-all", "-Z"])],
            risk: RiskLevel::Danger,
            description: Cow::Borrowed(
                "sgdisk --zap-all — destroys GPT and MBR partition table data on a disk",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Back up the partition table first: 'sgdisk --backup=table.gpt /dev/sdX' and verify the device with 'lsblk'",
            )),
            justification: Some(Cow::Borrowed(
                "Zapping partition metadata can make all partitions inaccessible. Recovery depends on having the original layout saved.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &["sgdisk --zap-all /dev/sda", "sgdisk -Z /dev/sda"],
            not_match_examples: &["sgdisk --print /dev/sda"],
        },
    ]
}

pub(super) fn filesystem_c() -> Vec<PrefixRule> {
    vec![PrefixRule {
        id: Cow::Borrowed("FS-018"),
        category: Category::Filesystem,
        pattern: vec![s("parted"), any_star(), a(&["mklabel", "rm"])],
        risk: RiskLevel::Danger,
        description: Cow::Borrowed(
            "parted mklabel/rm — rewrites a partition table label or removes a partition",
        ),
        safe_alt: Some(Cow::Borrowed(
            "Print and back up the partition layout first: 'parted /dev/sdX print' and 'sfdisk -d /dev/sdX > table.bak'",
        )),
        justification: Some(Cow::Borrowed(
            "Partition table changes can make data inaccessible immediately. Confirm the target disk and partition number before proceeding.",
        )),
        source: PatternSource::Builtin,
        suppressed_by: &[],
        match_examples: &[
            "parted /dev/sda mklabel gpt",
            "parted -s /dev/sda mklabel msdos",
            "parted /dev/sda rm 1",
        ],
        not_match_examples: &["parted /dev/sda print", "parted -l"],
    }]
}

pub(super) fn git_a() -> Vec<PrefixRule> {
    vec![
        PrefixRule {
            id: Cow::Borrowed("GIT-001"),
            category: Category::Git,
            pattern: vec![s("git"), s("reset"), s("--hard")],
            risk: RiskLevel::Danger,
            description: Cow::Borrowed(
                "git reset --hard — discards all uncommitted changes in the working tree and index",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Stash changes first: 'git stash push -m \"backup\"' then reset if needed",
            )),
            justification: Some(Cow::Borrowed(
                "Discards all uncommitted changes in the working tree and index. Stash first if you need any of the work.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &["git reset --hard HEAD~1"],
            not_match_examples: &["git reset --soft HEAD~1"],
        },
        PrefixRule {
            id: Cow::Borrowed("GIT-002"),
            category: Category::Git,
            pattern: vec![
                s("git"),
                s("clean"),
                any_star(),
                a(&["-f", "-fd", "-fdx", "-fx", "-fX", "--force"]),
            ],
            risk: RiskLevel::Danger,
            description: Cow::Borrowed(
                "git clean -f — permanently removes untracked files from the working tree",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Preview first: 'git clean -n' (dry-run) before using -f",
            )),
            justification: Some(Cow::Borrowed(
                "Untracked files are deleted immediately without going to trash. A typo in the path can destroy important files.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &["git clean -fd .", "git clean --force ."],
            not_match_examples: &["git clean -n ."],
        },
        PrefixRule {
            id: Cow::Borrowed("GIT-003"),
            category: Category::Git,
            pattern: vec![
                s("git"),
                s("push"),
                any_star(),
                a(&["--force", "-f", "--force-with-lease"]),
            ],
            risk: RiskLevel::Warn,
            description: Cow::Borrowed(
                "git push --force — rewrites remote history, can discard other contributors' commits",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Prefer '--force-with-lease' over '--force' to avoid overwriting unseen commits",
            )),
            justification: Some(Cow::Borrowed(
                "This command rewrites remote history. Collaborators with local copies will have diverged refs and will need to force-pull or re-clone. Consider --force-with-lease to at least detect concurrent pushes.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &[
                "git push origin main --force",
                "git push origin main --force-with-lease",
            ],
            not_match_examples: &["git push origin main"],
        },
        PrefixRule {
            id: Cow::Borrowed("GIT-004"),
            category: Category::Git,
            pattern: vec![s("git"), s("filter-branch")],
            risk: RiskLevel::Danger,
            description: Cow::Borrowed(
                "git filter-branch — rewrites entire repository history; extremely destructive on shared repos",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Use 'git filter-repo' (faster, safer) and coordinate with all contributors first",
            )),
            justification: Some(Cow::Borrowed(
                "Rewrites every commit in the repository. On a shared repo this invalidates all clones and requires coordinated action.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &["git filter-branch --tree-filter 'rm -f secret.txt' HEAD"],
            not_match_examples: &["git filter-repo --path secret.txt"],
        },
    ]
}

pub(super) fn git_b() -> Vec<PrefixRule> {
    vec![
        PrefixRule {
            id: Cow::Borrowed("GIT-005"),
            category: Category::Git,
            pattern: vec![s("git"), s("rebase")],
            risk: RiskLevel::Warn,
            description: Cow::Borrowed(
                "git rebase — rewrites commit history; can cause conflicts and lose work if misused",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Ensure your branch is up-to-date and create a backup branch before rebasing",
            )),
            justification: Some(Cow::Borrowed(
                "Rewrites commit history which changes SHAs. If pushed, collaborators must resolve conflicts. Never rebase public branches.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &["git rebase -i HEAD~3"],
            not_match_examples: &["git merge feature-branch"],
        },
        PrefixRule {
            id: Cow::Borrowed("GIT-006"),
            category: Category::Git,
            pattern: vec![s("git"), s("branch"), s("-D")],
            risk: RiskLevel::Warn,
            description: Cow::Borrowed(
                "git branch -D — force-deletes a branch even with unmerged commits",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Verify the branch is fully merged: 'git branch --merged' before deleting",
            )),
            justification: Some(Cow::Borrowed(
                "Force-deletes a branch with unmerged commits. Those commits become unreachable and may be garbage-collected.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &["git branch -D feature/old-experiment"],
            not_match_examples: &["git branch -d old"],
        },
        PrefixRule {
            id: Cow::Borrowed("GIT-006B"),
            category: Category::Git,
            pattern: vec![s("git"), s("branch"), s("--delete"), s("--force")],
            risk: RiskLevel::Warn,
            description: Cow::Borrowed(
                "git branch --delete --force — force-deletes a branch even with unmerged commits",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Verify the branch is fully merged: 'git branch --merged' before deleting",
            )),
            justification: Some(Cow::Borrowed(
                "Force-deletes a branch with unmerged commits. Those commits become unreachable and may be garbage-collected.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &["git branch --delete --force old"],
            not_match_examples: &["git branch --delete old"],
        },
        PrefixRule {
            id: Cow::Borrowed("GIT-006C"),
            category: Category::Git,
            pattern: vec![s("git"), s("branch"), s("-d"), s("--force")],
            risk: RiskLevel::Warn,
            description: Cow::Borrowed(
                "git branch -d --force — force-deletes a branch even with unmerged commits",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Verify the branch is fully merged: 'git branch --merged' before deleting",
            )),
            justification: Some(Cow::Borrowed(
                "Force-deletes a branch with unmerged commits. Those commits become unreachable and may be garbage-collected.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &["git branch -d --force old"],
            not_match_examples: &["git branch -d old"],
        },
    ]
}

pub(super) fn git_c() -> Vec<PrefixRule> {
    vec![
        PrefixRule {
            id: Cow::Borrowed("GIT-007"),
            category: Category::Git,
            pattern: vec![s("git"), s("checkout"), s("--"), s(".")],
            risk: RiskLevel::Danger,
            description: Cow::Borrowed(
                "git checkout -- . — discards all unstaged changes in the working directory",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Stage or stash changes you want to keep before running this",
            )),
            justification: Some(Cow::Borrowed(
                "Discards all unstaged changes in the working directory and overwrites those files with the index version.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &["git checkout -- ."],
            not_match_examples: &["git checkout -- file.txt"],
        },
        PrefixRule {
            id: Cow::Borrowed("GIT-008"),
            category: Category::Git,
            pattern: vec![s("git"), s("stash"), a(&["drop", "clear"])],
            risk: RiskLevel::Warn,
            description: Cow::Borrowed(
                "git stash drop/clear — permanently removes saved stash entries with no recovery",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Apply the stash before dropping: 'git stash apply && git stash drop'",
            )),
            justification: Some(Cow::Borrowed(
                "Dropped stashes are immediately removed from the reflog and cannot be recovered.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &["git stash drop stash@{0}"],
            not_match_examples: &["git stash list"],
        },
    ]
}

pub(super) fn database() -> Vec<PrefixRule> {
    vec![
        PrefixRule {
            id: Cow::Borrowed("DB-006"),
            category: Category::Database,
            pattern: vec![a(&["FLUSHALL", "FLUSHDB"])],
            risk: RiskLevel::Danger,
            description: Cow::Borrowed(
                "Redis FLUSHALL / FLUSHDB — wipes all keys in the cache or entire Redis instance",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Use key-pattern-based deletion: 'SCAN + DEL' to remove only the intended keys",
            )),
            justification: Some(Cow::Borrowed(
                "Wipes all keys instantly. Redis has no undo; if you lack persistence backups the data is gone forever.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &["FLUSHALL"],
            not_match_examples: &["GET mykey"],
        },
        PrefixRule {
            id: Cow::Borrowed("DB-006"),
            category: Category::Database,
            pattern: vec![s("redis-cli"), any_star(), a(&["FLUSHALL", "FLUSHDB"])],
            risk: RiskLevel::Danger,
            description: Cow::Borrowed(
                "redis-cli FLUSHALL / FLUSHDB — wipes all keys in the cache or selected Redis database",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Use key-pattern-based deletion: 'SCAN + DEL' to remove only the intended keys",
            )),
            justification: Some(Cow::Borrowed(
                "Wipes Redis keys instantly through redis-cli. Redis has no undo; if persistence backups are missing the data is gone forever.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &[
                "redis-cli FLUSHALL",
                "redis-cli -h cache.local -n 0 FLUSHDB",
                "redis-cli --raw FLUSHALL ASYNC",
            ],
            not_match_examples: &[
                "redis-cli GET mykey",
                "redis-cli --raw INFO",
                "redis-cli GET FLUSHALL",
            ],
        },
    ]
}

pub(super) fn cloud_a() -> Vec<PrefixRule> {
    vec![
        PrefixRule {
            id: Cow::Borrowed("CL-001"),
            category: Category::Cloud,
            pattern: vec![s("terraform"), s("destroy")],
            risk: RiskLevel::Danger,
            description: Cow::Borrowed(
                "terraform destroy — tears down all infrastructure resources in the Terraform state",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Use 'terraform plan -destroy' first to review what will be removed",
            )),
            justification: Some(Cow::Borrowed(
                "Destroys all managed infrastructure. State backups are critical; accidental destroy in the wrong workspace can delete production.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &["terraform destroy -auto-approve"],
            not_match_examples: &["terraform plan"],
        },
        PrefixRule {
            id: Cow::Borrowed("CL-002"),
            category: Category::Cloud,
            pattern: vec![s("aws"), s("ec2"), s("terminate-instances")],
            risk: RiskLevel::Danger,
            description: Cow::Borrowed(
                "aws ec2 terminate-instances — permanently terminates EC2 instances and deletes their storage",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Stop instances first: 'aws ec2 stop-instances' to preserve data before terminating",
            )),
            justification: Some(Cow::Borrowed(
                "Termination is permanent. EBS volumes may be deleted depending on settings; recovery is only possible from backups.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &["aws ec2 terminate-instances --instance-ids i-1234abcd"],
            not_match_examples: &["aws ec2 describe-instances"],
        },
        PrefixRule {
            id: Cow::Borrowed("CL-003"),
            category: Category::Cloud,
            pattern: vec![s("kubectl"), s("delete")],
            risk: RiskLevel::Warn,
            description: Cow::Borrowed(
                "kubectl delete — removes Kubernetes resources; some resources (PVCs) may delete persistent storage",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Use '--dry-run=client' first to preview affected resources",
            )),
            justification: Some(Cow::Borrowed(
                "Some deletions cascade and remove persistent storage. Verify the resource type and use --dry-run first.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &["kubectl delete deployment my-app"],
            not_match_examples: &["kubectl get pods"],
        },
        PrefixRule {
            id: Cow::Borrowed("CL-004"),
            category: Category::Cloud,
            pattern: vec![s("pulumi"), s("destroy")],
            risk: RiskLevel::Danger,
            description: Cow::Borrowed("pulumi destroy — destroys all Pulumi stack resources"),
            safe_alt: Some(Cow::Borrowed(
                "Run 'pulumi preview --diff' to review what will be destroyed before executing",
            )),
            justification: Some(Cow::Borrowed(
                "Destroys every resource in the stack. There is no automatic recovery; you must re-import or re-create everything.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &["pulumi destroy --yes"],
            not_match_examples: &["pulumi preview"],
        },
    ]
}

pub(super) fn database_role_clients() -> Vec<PrefixRule> {
    vec![PrefixRule {
        id: Cow::Borrowed("DB-011"),
        category: Category::Database,
        pattern: vec![s("dropuser")],
        risk: RiskLevel::Warn,
        description: Cow::Borrowed(
            "dropuser — deletes a PostgreSQL role together with its password, attributes and memberships",
        ),
        safe_alt: Some(Cow::Borrowed(
            "Save roles and memberships with pg_dumpall --roles-only first; object grants are in the pg_dump output",
        )),
        justification: Some(Cow::Borrowed(
            "The role's password, attributes and memberships go with it. Recreating the role does not restore them, and applications that log in as it fail until someone sets it up again by hand.",
        )),
        source: PatternSource::Builtin,
        suppressed_by: &[],
        match_examples: &[
            "dropuser u",
            "dropuser --if-exists u",
            "dropuser -- --help",
            "dropuser --help prod",
        ],
        not_match_examples: &[
            "dropuser --help",
            "dropuser --version",
            "dropuser -V",
            "dropuser -?",
            "createuser u",
        ],
    }]
}

pub(super) fn database_clients() -> Vec<PrefixRule> {
    vec![
        PrefixRule {
            id: Cow::Borrowed("DB-010"),
            category: Category::Database,
            pattern: vec![s("dropdb")],
            risk: RiskLevel::Danger,
            description: Cow::Borrowed(
                "dropdb — permanently destroys an entire PostgreSQL database and all its contents",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Take a full backup with pg_dump before dropping",
            )),
            justification: Some(Cow::Borrowed(
                "Destroys the entire database without a SQL statement for the SQL pattern to see. All schemas, tables and data are removed permanently.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &[
                "dropdb d",
                "dropdb --if-exists d",
                "dropdb -- --help",
                "dropdb d -U --version",
            ],
            not_match_examples: &[
                "dropdb --help",
                "dropdb --version",
                "dropdb -V",
                "dropdb -?",
                "createdb d",
            ],
        },
        PrefixRule {
            id: Cow::Borrowed("DB-010"),
            category: Category::Database,
            pattern: vec![s("mysqladmin"), any_star(), a(&["drop", "dro", "dr"])],
            risk: RiskLevel::Danger,
            description: Cow::Borrowed(
                "mysqladmin drop — permanently destroys an entire MySQL or MariaDB database and all its contents",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Take a full backup with mysqldump before dropping",
            )),
            justification: Some(Cow::Borrowed(
                "Destroys the entire database without a SQL statement for the SQL pattern to see. Any argument equal to drop, dro or dr matches, so 'mysqladmin -u drop status' is an accepted false positive.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &[
                "mysqladmin drop d",
                "mysqladmin -f drop d",
                "mysqladmin DROP d",
                "mysqladmin dr d",
            ],
            not_match_examples: &["mysqladmin status"],
        },
        PrefixRule {
            id: Cow::Borrowed("DB-010"),
            category: Category::Database,
            pattern: vec![s("mariadb-admin"), any_star(), a(&["drop", "dro", "dr"])],
            risk: RiskLevel::Danger,
            description: Cow::Borrowed(
                "mariadb-admin drop — permanently destroys an entire MariaDB database and all its contents",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Take a full backup with mariadb-dump before dropping",
            )),
            justification: Some(Cow::Borrowed(
                "Destroys the entire database without a SQL statement for the SQL pattern to see. Any argument equal to drop, dro or dr matches, so 'mariadb-admin -u drop status' is an accepted false positive.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &["mariadb-admin drop d"],
            not_match_examples: &["mariadb-admin status"],
        },
    ]
}
