# How Aegis works

This page holds the detail the [README](../README.md) leaves out: how a command is judged, what
happens to each risk level, and what the Sandbox and Snapshots do and do not
promise. Terms follow [`CONTEXT.md`](../CONTEXT.md). For the security scope, see the
[threat model](threat-model.md).

## Command flow

```
AI agent command
      │
      ▼
 Aegis parses and classifies it
      │
      ├──▶ Safe   ──▶ run immediately
      ├──▶ Warn   ──▶ ask first ──▶ run
      │              (no terminal: runs, see below)
      ├──▶ Danger ──▶ ask first ──▶ Snapshot ──▶ run
      │              (no terminal: Snapshot, then run, see below)
      └──▶ Block  ──▶ refuse

 command broke something?
      │
      ▼
 aegis rollback --last ──▶ restore the git Snapshot of the latest command here
```

![Aegis command flow](../src/assets/howitwork.png)

In a run with no terminal outside CI (for example a Claude Code or Codex Bash call), no
human can answer the "ask first" step. By default (`restore_first_approval =
"permissive"`) Aegis then approves `Warn` and `Danger` commands itself: a `Danger`
command gets its Snapshot first, runs in the Sandbox, and `aegis rollback --last`
restores it. `Block`, effect-opaque commands, commands the scanner could not analyse, force pushes, remote deletions, database
drops, cloud deletions, npm publishes and commands that change Aegis itself (`aegis off`,
`uninstall`) are still denied. See "Restore-first approval" below.

## Risk levels

| Level | What happens |
|-------|-------------|
| Safe | Runs immediately unless bounded effect-opaque Required recovery degrades |
| Warn | Pauses and asks for your approval |
| Danger | Asks first, then attempts configured Snapshots before execution |
| Block | Refused outright, with no prompt |

## Effect opacity and Required recovery

Bounded Effect-opaque execution such as `sh ./cleanup.sh` stays on its normal
`RiskLevel`, but Protect/Strict requires at least one configured Snapshot before
it runs. An auto-approved `Danger` command (an allowlist or `Allow` policy rule
hit) needs a Ready Snapshot too, because no human confirmed it. This is Required
recovery. A `Danger` command that a human confirms stays best-effort: Snapshots
are attempted, and the run goes ahead if none is created.

If no Snapshot is created for a run that requires one, Unattended destructive
execution denies. An interactive user can type `yes` to
"Run once without recovery", or deny.
Aegis does not inspect the referenced script, and a successful Snapshot is
still not a complete backup or universal undo.

Effect opacity is a separate axis from the risk level: a bounded effect-opaque
command that would otherwise execute must create a required Snapshot, receive a
one-time Recovery override, or deny.

## Restore-first approval

The agent platform already asks the human before a dangerous command. Aegis adds the
restore. The global setting `restore_first_approval` controls what happens when a
`Warn` or `Danger` command arrives with no terminal and CI is not detected:

| Value | Behavior |
|-------|----------|
| `permissive` (default) | Approve and run. A `Danger` command gets a Snapshot first; if none is ready it still runs, with a warning that it cannot be rolled back, and the audit entry records the missing recovery. |
| `strict` | Approve and run. A `Danger` command runs only when Required recovery is met; otherwise it is denied. |
| `off` | Deny, as before. |

It never changes `Block`, an effect-opaque command, a command whose rule marks an
irreversible external effect or changes Aegis itself, a terminal an agent made, an allowlist or policy-rule
outcome, `Mode::Strict` or `Mode::Audit`. The audit entry is `AutoApproved` with the
rationale `RestoreFirstApproval`, shown by `aegis audit` as "approved by: restore-first
approval". To bring the old behavior back, set `restore_first_approval = "off"` in
`~/.config/aegis/config.toml`; a project `.aegis.toml` cannot set it.

## Snapshots and rollback

Where a Snapshot plugin applies (git, Docker, and the database plugins), Aegis
captures state before a Danger command runs. `aegis rollback --last` looks at the
latest command recorded at the current location. It restores that command's git
Snapshot, and its sqlite Snapshot when sqlite is the configured database. It never
restores Docker, postgres, mysql, or supabase Snapshots. It lists each with the
`aegis rollback <id>` line to run instead. When no plugin applies, Aegis says so
instead of implying an undo it cannot perform.

## The Sandbox

The Sandbox is a write/network guardrail.
It is not a confidentiality boundary and not a privilege boundary. It does not
promise to hide readable files or secrets, and it does not stop a command from
doing anything your own user could do within the paths it is allowed to write.

In Aegis 1.0 this layer is mandatory. Confinement is attempted for every
executed command, and failure to establish it blocks the command instead of
running it unconfined (`PRD.md` §5.5). `sandbox.enabled` and `sandbox.required` are removed: a config
that still sets either fails to load, and Aegis never rewrites your config to remove them.

Current pre-1.0 implementation (0.x): the shipped binary still implements
the optional model. If confinement is unavailable it records
`sandbox_status = "unavailable"` and warns on the active Shell or Watch channel
before running unconfined. Closing that gap is
[#229](https://github.com/IliasAlmerekov/aegis-shellguard/issues/229) and
[#230](https://github.com/IliasAlmerekov/aegis-shellguard/issues/230).
