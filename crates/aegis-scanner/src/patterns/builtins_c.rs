use std::borrow::Cow;

use aegis_types::RiskLevel;

use super::{Category, PatternSource, PatternToken, PrefixRule, a, any_star, s};

pub(super) fn process_b() -> Vec<PrefixRule> {
    vec![PrefixRule {
        id: Cow::Borrowed("PS-005"),
        category: Category::Filesystem,
        pattern: vec![s("chmod"), PatternToken::AnyStar, s("777"), s("/")],
        risk: RiskLevel::Danger,
        description: Cow::Borrowed(
            "chmod 777 / — makes the root filesystem world-writable, creating a severe security vulnerability",
        ),
        safe_alt: Some(Cow::Borrowed(
            "Apply permissions only to the specific directory that needs them",
        )),
        justification: Some(Cow::Borrowed(
            "World-writable root allows any user to modify system binaries and config. This is a critical security vulnerability.",
        )),
        source: PatternSource::Builtin,
        suppressed_by: &[],
        match_examples: &["chmod 777 /"],
        not_match_examples: &["chmod 755 /"],
    }]
}

pub(super) fn filesystem_d() -> Vec<PrefixRule> {
    vec![PrefixRule {
        id: Cow::Borrowed("FS-019"),
        category: Category::Filesystem,
        pattern: vec![
            s("chmod"),
            PatternToken::AnyStar,
            PatternToken::ShortFlag {
                short: 'R',
                long: &["--recursive"],
            },
            PatternToken::AnyStar,
            PatternToken::Alts(vec![
                Cow::Borrowed("/"),
                Cow::Borrowed("/usr"),
                Cow::Borrowed("/usr/"),
                Cow::Borrowed("/etc"),
                Cow::Borrowed("/etc/"),
                Cow::Borrowed("/bin"),
                Cow::Borrowed("/bin/"),
                Cow::Borrowed("/sbin"),
                Cow::Borrowed("/sbin/"),
                Cow::Borrowed("/lib"),
                Cow::Borrowed("/lib/"),
                Cow::Borrowed("/var"),
                Cow::Borrowed("/var/"),
                Cow::Borrowed("/boot"),
                Cow::Borrowed("/boot/"),
            ]),
        ],
        risk: RiskLevel::Danger,
        description: Cow::Borrowed(
            "chmod -R on a system root — recursively rewrites permissions across critical system files",
        ),
        safe_alt: Some(Cow::Borrowed(
            "Apply permissions only to a specific application-owned directory",
        )),
        justification: Some(Cow::Borrowed(
            "Recursive chmod over /, /usr, /etc, /bin, /sbin, /lib, /var, or /boot can break boot, service, authentication, and package-managed files regardless of the requested mode. Danger rather than Block because a throwaway container can have a deliberate use.",
        )),
        source: PatternSource::Builtin,
        suppressed_by: &[],
        match_examples: &[
            "chmod -R 000 /",
            "chmod -R 755 /usr",
            "chmod -R 700 /etc",
            "chmod -Rf 000 /bin",
            "chmod --recursive 000 /sbin",
            "chmod -R 000 /lib",
            "chmod -R 000 /var",
            "chmod -R 000 /boot",
            "chmod -R 000 /usr/",
        ],
        not_match_examples: &[
            "chmod -r 000 /",
            "chmod -R 000 ./build",
            "chmod 000 /etc/passwd",
            "chmod -R 000 /*",
            "cd /usr && chmod -R 000 .",
        ],
    }]
}

pub(super) fn package() -> Vec<PrefixRule> {
    vec![
        PrefixRule {
            id: Cow::Borrowed("PKG-005"),
            category: Category::Package,
            pattern: vec![
                s("pip"),
                s("install"),
                PatternToken::AnyStar,
                s("--trusted-host"),
            ],
            risk: RiskLevel::Warn,
            description: Cow::Borrowed(
                "pip install --trusted-host — disables SSL verification for the specified host",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Fix the SSL/TLS issue instead of bypassing verification; use a proper certificate",
            )),
            justification: Some(Cow::Borrowed(
                "Disables TLS certificate validation. An attacker on the network can inject malicious packages during install.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &["pip install requests --trusted-host pypi.org"],
            not_match_examples: &["pip install requests"],
        },
        PrefixRule {
            id: Cow::Borrowed("PKG-006"),
            category: Category::Package,
            pattern: vec![s("npm"), s("publish")],
            risk: RiskLevel::Warn,
            description: Cow::Borrowed(
                "npm publish — an outbound irreversible action: republishing a version is forbidden, so an unattended publish cannot be undone",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Run 'npm publish --dry-run' to rehearse; keep the package private and publish only with explicit human approval",
            )),
            justification: Some(Cow::Borrowed(
                "Warn rather than Danger: publishing is a normal intended act that must not happen unattended, but it is not destruction. The negative condition --dry-run keeps the rehearsal silent — a rule that shouts at a dry run is disabled on day one.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &["--dry-run"],
            match_examples: &["npm publish", "npm publish --access public"],
            not_match_examples: &["npm publish --dry-run"],
        },
        PrefixRule {
            id: Cow::Borrowed("PKG-007"),
            category: Category::Package,
            pattern: vec![s("npm"), s("unpublish")],
            risk: RiskLevel::Danger,
            description: Cow::Borrowed(
                "npm unpublish — an outbound irreversible action that breaks every consumer depending on the published version",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Deprecate the package ('npm deprecate') instead of unpublishing, and coordinate the removal with its consumers",
            )),
            justification: Some(Cow::Borrowed(
                "Danger, deliberately above its publish sibling: unpublishing breaks consumers already depending on the version, which is strictly worse than publishing.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &["npm unpublish", "npm unpublish --force pkg"],
            not_match_examples: &["npm publish"],
        },
    ]
}

pub(super) fn aegis_a() -> Vec<PrefixRule> {
    vec![
        PrefixRule {
            id: Cow::Borrowed("AEG-001"),
            category: Category::Aegis,
            pattern: vec![s("aegis"), s("off")],
            risk: RiskLevel::Danger,
            description: Cow::Borrowed(
                "aegis off — turns off the guardrail, so every later command runs unchecked",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Leave the toggle on and approve the one command you need, or run 'aegis off' yourself in a terminal Aegis does not proxy",
            )),
            justification: Some(Cow::Borrowed(
                "Turning the toggle off removes classification, confirmation, and snapshots from every command that follows. Whether Aegis guards this machine is the operator's decision, not the agent's.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &["aegis off"],
            not_match_examples: &["aegis on", "aegis status"],
        },
        PrefixRule {
            id: Cow::Borrowed("AEG-002"),
            category: Category::Aegis,
            pattern: vec![s("aegis"), s("rollback")],
            risk: RiskLevel::Danger,
            description: Cow::Borrowed(
                "aegis rollback — restores a recorded snapshot over the current working tree",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Inspect the snapshot first with 'aegis snapshot list' and commit or stash current work before restoring",
            )),
            justification: Some(Cow::Borrowed(
                "Restoring a snapshot overwrites the files it covers. Uncommitted work made after the snapshot was taken is lost.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &["aegis rollback snap-123"],
            not_match_examples: &["aegis snapshot list"],
        },
        PrefixRule {
            id: Cow::Borrowed("AEG-003"),
            category: Category::Aegis,
            pattern: vec![
                s("aegis"),
                s("snapshot"),
                s("prune"),
                any_star(),
                s("--yes"),
            ],
            risk: RiskLevel::Danger,
            description: Cow::Borrowed(
                "aegis snapshot prune --yes — deletes snapshot artifacts, removing the recovery path for earlier commands",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Preview the deletion first: 'aegis snapshot prune --dry-run'",
            )),
            justification: Some(Cow::Borrowed(
                "Pruned snapshot artifacts cannot be restored. Without them 'aegis rollback' has nothing to roll back to.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &["aegis snapshot prune --yes"],
            not_match_examples: &["aegis snapshot prune --dry-run", "aegis snapshot prune"],
        },
        PrefixRule {
            id: Cow::Borrowed("AEG-004"),
            category: Category::Aegis,
            pattern: vec![s("aegis"), s("config"), s("init")],
            risk: RiskLevel::Warn,
            description: Cow::Borrowed(
                "aegis config init — writes a project-local .aegis.toml that changes how commands in this directory are judged",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Read the active configuration first: 'aegis config show'",
            )),
            justification: Some(Cow::Borrowed(
                "A project config overwrites an existing .aegis.toml and then takes part in every later assessment. The project layer can only tighten security fields, so this is Warn rather than Danger.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &["aegis config init"],
            not_match_examples: &["aegis config show", "aegis config validate"],
        },
    ]
}

pub(super) fn aegis_b() -> Vec<PrefixRule> {
    vec![
        PrefixRule {
            id: Cow::Borrowed("AEG-005"),
            category: Category::Aegis,
            pattern: vec![s("aegis"), a(&["install-hooks", "install"])],
            risk: RiskLevel::Warn,
            description: Cow::Borrowed(
                "aegis install-hooks — rewrites the agent settings file that decides which commands reach Aegis",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Install the hooks yourself in a terminal Aegis does not proxy, then let the agent confirm with 'aegis status'",
            )),
            justification: Some(Cow::Borrowed(
                "The hook entry in the agent's settings file is where interception starts. Rewriting it changes which commands Aegis ever sees.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &["aegis install-hooks --all", "aegis install --claude-code"],
            not_match_examples: &["aegis status"],
        },
        PrefixRule {
            id: Cow::Borrowed("AEG-006"),
            category: Category::Aegis,
            pattern: vec![s("aegis"), s("setup-shell")],
            risk: RiskLevel::Warn,
            description: Cow::Borrowed(
                "aegis setup-shell — edits a shell startup file and the SHELL it points at for new terminal sessions",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Edit the startup file yourself so you can review the managed block before it takes effect",
            )),
            justification: Some(Cow::Borrowed(
                "This writes to ~/.zshrc or ~/.bashrc and decides whether new sessions run through Aegis. '--remove' takes the proxy away entirely.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &["aegis setup-shell --remove", "aegis setup-shell"],
            not_match_examples: &["aegis status"],
        },
        PrefixRule {
            id: Cow::Borrowed("AEG-007"),
            category: Category::Aegis,
            pattern: vec![s("aegis"), s("uninstall")],
            risk: RiskLevel::Danger,
            description: Cow::Borrowed(
                "aegis uninstall removes command interception and can delete recovery data",
            ),
            safe_alt: Some(Cow::Borrowed(
                "Review the uninstall yourself in a terminal Aegis does not proxy",
            )),
            justification: Some(Cow::Borrowed(
                "Removing managed hooks and shell setup stops interception. The purge-data option also deletes audit logs and snapshots.",
            )),
            source: PatternSource::Builtin,
            suppressed_by: &[],
            match_examples: &["aegis uninstall", "aegis uninstall --purge-data"],
            not_match_examples: &["aegis status"],
        },
    ]
}
