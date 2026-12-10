# Config schema

## Schema evolution

Aegis config uses an explicit `config_version` field.

This section is the repository's explicit `schema evolution` and `migration` reference.

- `config_version = 1` is the current schema.
- omitted `config_version` means the current version
- unsupported future versions are rejected explicitly

This document describes the current runtime contract for schema version `1`.

## Layered merge order

Effective config is merged in this order:

1. built-in defaults
2. global config: `~/.config/aegis/config.toml`
3. project config: `.aegis.toml`

Merge behavior:

- scalar fields: later layers override earlier layers
- vector fields such as `custom_patterns` and `allowlist`: layers are concatenated
- for merged vectors, global entries come first and project entries come after
- for allowlist precedence at runtime, project rules are checked before global rules

## Current schema version

```toml
config_version = 1
```

Current defaults:

```toml
config_version = 1
mode = "Protect"
allowlist_override_level = "Warn"
snapshot_policy = "Selective"
auto_snapshot_git = true
auto_snapshot_docker = false
auto_snapshot_postgres = false
auto_snapshot_mysql = false
auto_snapshot_sqlite = false
auto_snapshot_supabase = false
sqlite_snapshot_path = ""
ci_policy = "Block"
restore_first_approval = "permissive"
```

## Mode semantics

Current runtime modes are `Protect`, `Audit`, and `Strict`.

This `mode semantics` section documents the current runtime behavior.

### Protect

- `Safe` auto-approves
- `Warn` prompts unless an allowlist override makes it effective
- `Danger` prompts unless an allowlist override makes it effective
- `Block` always blocks
- bounded `Effect-opaque execution` uses Required recovery independently of its
  `RiskLevel`

### Audit

- `Safe`, `Warn`, `Danger`, and `Block` all remain non-blocking at runtime
- Audit mode does not prompt
- Audit mode does not request snapshots
- Audit mode is an intentional observe-only opt-out from Required recovery

### Strict

- `Safe` auto-approves
- `Warn` and `Danger` block unless an allowlist override makes them effective
- `Block` always blocks
- allowlist and policy-rule approval cannot waive effect-opaque Required recovery

### Prompt semantics

- interactive approval accepts only `y` / `yes`
- `Y` and `YES` are accepted after lowercase normalization
- empty input denies
- any other input denies
- read failure denies
- non-interactive prompt-required flows deny
- default is deny
- a Recovery degradation has a separate focused prompt: type `yes` to
  `Run once without recovery`, anything else denies; it never offers a
  persistent rule

## Allowlist semantics

Allowlist rules use the structured array-of-tables form:

```toml
[[allow]]
pattern = "terraform destroy -target=module.test.*"
cwd = "/srv/infra"
user = "ci"
expires_at = "2030-01-01T00:00:00Z"
reason = "ephemeral test teardown"
```

Runtime rules:

- every runtime-effective allowlist rule must declare `cwd or user scope`
- every runtime-effective allowlist rule must declare `cwd` or `user` scope
- `pattern` and `reason` must not be empty
- if present, `cwd` and `user` must not be empty
- expired rules are invalid for runtime use
- patterns are matched against the trimmed command string
- `*` and `?` behave as glob wildcards
- exact rules match only the same command
- scoped rules match only when the current `cwd` and/or `user` also match
- project allowlist rules beat global allowlist rules when both match
- within the same layer, the first declared matching rule wins

Legacy compatibility:

- `[[allowlist]]` is an alias for `[[allow]]` and requires the same scope.
- Legacy string arrays are rejected; replace each entry with an `[[allow]]` table declaring `cwd` or `user` scope.

`allowlist_override_level` controls when allowlist matches change policy outcomes in `Protect` and `Strict`:

- `Warn`: allowlisted `Warn` commands may auto-approve
- `Danger`: allowlisted `Warn` and `Danger` commands may auto-approve
- `Never`: non-safe allowlist auto-approval is disabled
- `Block` never bypasses in `Protect` or `Strict`

## Pattern length limit

A `pattern` from `custom_patterns`, `[[allow]]`, or `[[block]]` is at most 256 bytes, counted as UTF-8 bytes of the pattern as written. The limit is fixed and has no config key. Built-in patterns are exempt.

- A longer pattern makes the config fail to load, at every config layer. `aegis config validate` reports `invalid_custom_pattern` or `invalid_allowlist_rule` with the location, the pattern's byte length, and the limit. At runtime the command does not run.
- Untrusted patterns also compile under the `regex` crate's default size budgets (10 MiB compiled size, 2 MiB lazy-DFA cache). A short pattern that expands past them fails the same way.

## Snapshot policy

Snapshot planning has two distinct contracts:

- human-confirmed, non-effect-opaque `Danger` commands use best-effort Snapshots
  when an applicable plugin is available
- bounded `Effect-opaque execution` and auto-approved `Danger` (allowlist or
  `Allow` rule) in Protect or Strict use **Required recovery** under
  `Selective` / `Full`: at least one Snapshot must be created before execution

- `None` never requests snapshots and is the trusted global recovery opt-out
- `Selective` honors `auto_snapshot_git` / `auto_snapshot_docker`
- `Selective` also honors `auto_snapshot_postgres` / `auto_snapshot_mysql` / `auto_snapshot_sqlite` / `auto_snapshot_supabase`
- `Full` requests all applicable snapshot plugins regardless of per-plugin flags

Important details:

- snapshots are attempted only after the ordinary command decision is approved
  or auto-approved, never for `Block` or a denied ordinary prompt
- snapshots are created before the command is executed; when a sandbox is configured, the snapshot happens before sandbox confinement is applied
- if there is no applicable Snapshot plugin, a human-confirmed
  non-effect-opaque `Danger` stays best-effort and runs. Effect-opaque
  execution and auto-approved `Danger` (allowlist or `Allow` rule) keep
  Required recovery and become a Recovery degradation
- when no required Snapshot is created, non-interactive execution denies;
  interactive execution explains the missing recovery, and the user can type
  `yes` to `Run once without recovery` or deny
- `Mode::Audit` and `SnapshotPolicy::None` are intentional opt-outs and do not
  produce a Recovery degradation
- `Warn` requests no ordinary Danger Snapshot, but can still require recovery
  when the same command is effect-opaque
- blocked commands write an audit entry with an empty `snapshots` array
- denied commands write an audit entry with an empty `snapshots` array

Example:

```toml
snapshot_policy = "Selective"
auto_snapshot_git = true
auto_snapshot_docker = false

[docker_scope]
mode = "Labeled"
label = "aegis.snapshot"
name_patterns = []
```

## Database snapshot options

The per-plugin enable booleans are only honored when `snapshot_policy = "Selective"`.
The connection and path settings are still consumed by the snapshot providers in
`Selective` and `Full` mode, so keep them accurate whenever those providers may run.

### PostgreSQL snapshots

```toml
auto_snapshot_postgres = false

[postgres_snapshot]
database = ""
host = "localhost"
port = 5432
user = ""
```

- `auto_snapshot_postgres` enables PostgreSQL when a command's Snapshot plan requests it
- `postgres_snapshot.database` is required when PostgreSQL snapshots are enabled
- `postgres_snapshot.host` and `postgres_snapshot.port` select the database endpoint
- `postgres_snapshot.user` may be left empty to use `PGUSER` or the current OS user
- credentials must come from `PGPASSWORD` or `~/.pgpass`; never store passwords in config
- Project-layer ratchet: once the global layer enables PostgreSQL with
  a non-empty `database`, a project config cannot change `database`, `host`,
  `port`, or `user` — every field stays at the global value and `aegis config
  validate` reports a `project_security_ratchet` warning per changed field. A
  project may still enable and configure its own target when the global layer
  leaves PostgreSQL off. (#269)

### MySQL/MariaDB snapshots

```toml
auto_snapshot_mysql = false

[mysql_snapshot]
database = ""
host = "localhost"
port = 3306
user = ""
```

- `auto_snapshot_mysql` enables MySQL/MariaDB when a command's Snapshot plan requests it
- `mysql_snapshot.database` is required when MySQL/MariaDB snapshots are enabled
- `mysql_snapshot.host` and `mysql_snapshot.port` select the database endpoint
- `mysql_snapshot.user` may be left empty to use `MYSQL_USER` or `~/.my.cnf`
- credentials must come from `MYSQL_PWD` or `~/.my.cnf`; never store passwords in config
- Project-layer ratchet: the same rule as PostgreSQL — once the
  global layer enables MySQL with a non-empty `database`, a project config
  cannot change `database`, `host`, `port`, or `user`. (#269)

### SQLite snapshots

```toml
auto_snapshot_sqlite = false
sqlite_snapshot_path = ""
```

- `auto_snapshot_sqlite` enables SQLite when a command's Snapshot plan requests it
- `sqlite_snapshot_path` must point to the `.db` file, either relative to the current working directory or absolute
- SQLite snapshots do not use a username/password block; the database file path is the only required setting
- Project-layer ratchet: once the global layer enables SQLite with a
  non-empty path, a project config cannot repoint `sqlite_snapshot_path` to a
  different path. (#269)

### Supabase snapshots

```toml
auto_snapshot_supabase = false

[supabase_snapshot]
project_ref = ""
require_config_target_match_on_rollback = true

[supabase_snapshot.db]
database = ""
host = "localhost"
port = 5432
user = ""
```

- `auto_snapshot_supabase` enables the project-level Supabase provider when a command's Snapshot plan requests it, but the provider only applies when `supabase_snapshot.db.database` is set and both `pg_dump` and `pg_restore` are available
- in Phase 1, the effective captured scope is a **db-only manifest snapshot**
- `project_ref` is advisory-only metadata stored in the snapshot manifest for future audit/UI use
- `require_config_target_match_on_rollback` fail-closes rollback if current config disagrees with the manifest target
- `supabase_snapshot.db` configures the direct PostgreSQL transport used by Phase 1
- credentials must come from `PGPASSWORD` or `~/.pgpass`; never store passwords in config
- Project-layer ratchet: once the global layer enables Supabase with
  a non-empty `db.database`, a project config cannot change `project_ref`,
  `db.database`, `db.host`, `db.port`, or `db.user` — a project that could
  repoint any of them could aim Rollback at a database it controls. A project
  may still enable and configure its own target when the global layer leaves
  Supabase off. `require_config_target_match_on_rollback` ratchets on its own,
  unconditionally: a project layer can never turn it off, even for a target it
  is otherwise free to configure, because the check exists to catch a target
  that has drifted since the Snapshot was taken. A `false` set in global
  config is trusted and stays in effect — the ratchet only restricts the
  project layer. (#269)

## Sandbox

Effect-level confinement applied before a command executes (bwrap + Landlock on
Linux, `sandbox-exec` on macOS). It is a write/network guardrail and
not a confidentiality boundary, and not a privilege boundary. It complements the
string classifier, which matches how a command is *spelled* rather than what it
*does*.

This section documents **two states**, because they differ today: the 1.0 contract
that `PRD.md` §5.5 promises, and what the shipped 0.x binary does. Where they
disagree, the PRD is the promise and the code is the behaviour; the gap closes with
[#229](https://github.com/IliasAlmerekov/aegis-shellguard/issues/229) and
[#230](https://github.com/IliasAlmerekov/aegis-shellguard/issues/230).

### Current pre-1.0 implementation (0.x)

```toml
[sandbox]
allow_network = false
allow_write = []
```

- `sandbox.allow_write` lists paths the sandboxed process may write to. Default
  empty (no writes outside the sandbox's own scope).
- `sandbox.allow_network` permits network access from the sandboxed process.
  Default `false`.
- Project-layer ratchet: `allow_network` can only be turned off
  at the project layer, never on; and project `allow_write` is intersected with
  the base list — a project `.aegis.toml` can never widen the sandbox.
- These fields also appear in `aegis-schema.json` under `SandboxSettings`.

### The 1.0 contract

- **The layer is mandatory.** Confinement is attempted for every executed command
  outside `Mode::Audit`; when it cannot be established the command is blocked, and
  the recorded `sandbox_status = "unavailable"` accompanies `Decision::Blocked` as
  one event. There is no unconfined continuation to configure.
- **`enabled` and `required` are removed.** A config that still sets either
  fails to load as an unknown field, so delete those lines. Aegis
  **never rewrites a config file** to remove them.
- **`allow_write` becomes an explicit override** of a computed `Trusted ceiling`
  default rather than an addition to an empty base. A "full set" is unexpressible
  because the workspace is resolved at runtime, so the default applies only when
  the field is **absent**. An explicit `allow_write = []` is valid and means
  zero configured writable roots — not an error, and it gets **no fallback**: a
  fallback would be the one place Aegis grants authority the config never asked
  for.
- **Project tightening is a semantic tree intersection**, component-wise at merge
  and canonical at enforcement, applied to **both** the trusted ceiling and the
  effective roots. `..` is never folded lexically — `/workspace/link/../secret`
  with `link -> /etc/subdir` does not resolve to `/workspace/secret`.
- **A bad ceiling entry narrows instead of failing the load**, with its own typed
  outcome `trusted_ceiling_path_omitted` and reason
  `relative` / `parent_dir` / `not_found` / `outside_trusted_ceiling`. This is
  deliberately **not** a `Confinement degradation` (1.x): that term means the profile
  widened to the ceiling, this one means it narrowed. It does not promise "never
  blocks" — a TOCTOU between canonicalisation and `bwrap --bind` remains.
- **`allow_network` keeps its meaning** and stays project-tightenable to `false`
  only.
- Warnings for all of the above are typed diagnostics surfaced by
  `aegis config validate` and `aegis status`, never a per-`$SHELL -c` log line.
  Once Audit records the effective profile (1.x), it records
  that profile, not the causal diagnostics of how it was built.
- macOS permits `file-read*` in the generated Seatbelt profile; it restricts
  writes and network access but does not hide readable files or secrets. On
  Linux, bwrap exposes read-only system mounts plus explicitly bound writable
  paths. Narrowing all read access is outside the 1.0 product contract.
- Audit distinguishes `active`, `unavailable`, `not_configured`, and
  `not_attempted`. `not_configured` means Sandbox was disabled;
  `not_attempted` means it was enabled but no confined or fallback command was
  prepared because execution stopped earlier or setup failed closed.

## Language-aware analysis

Budgets and trusted aliases consumed by the Language-aware analysis source
router. This section does not enable or disable the feature
itself — there is deliberately no `language_analysis.enabled` toggle; the
built-in Language-aware rules cannot be disabled or lowered by any config
layer.

```toml
[language_analysis]
inline_source_limit_bytes = 16384
script_file_limit_bytes = 262144
max_script_files = 8
max_depth = 8
max_targets = 16
max_aggregate_bytes = 1048576
timeout_ms = 100

[[language_analysis.trusted_aliases]]
alias = "py"
canonical = "python3"
```

- `inline_source_limit_bytes` bounds one inline interpreter body. Default and
  non-configurable hard ceiling: 16384 bytes (16 KiB).
- `script_file_limit_bytes` bounds how many bytes are read from a routed
  script file. Default 262144 (256 KiB). Bounded by a non-configurable 1 MiB
  hard ceiling at every layer (`LANGUAGE_ANALYSIS_SCRIPT_FILE_HARD_CEILING_BYTES`).
  Project-layer ratchet: may only lower it, never raise it above the trusted
  global value.
- `max_script_files` bounds top-level script-file reads (default/ceiling 8).
- `max_depth` bounds recursive language-target depth (default/ceiling 8).
- `max_targets` bounds all distinct top-level and recursive targets
  (default/ceiling 16).
- `max_aggregate_bytes` bounds all accepted source held during one session
  (default/ceiling 1048576 bytes / 1 MiB).
- `timeout_ms` bounds the complete session, including source resolution,
  worker request I/O, response processing, and child reaping
  (default/ceiling 100 ms).
- Trusted global config may tune these budgets within their hard ceilings;
  project config may only tighten the effective values.
- `trusted_aliases` maps a wrapper program name (e.g. a `py` shim) to the
  canonical registry interpreter it stands in for (e.g. `python3`). This is a
  Global-layer-only concept ("trusted global aliases only"): a
  project `.aegis.toml` can never add a new trusted interpreter alias —
  project-layer entries are dropped entirely rather than merged.
- These fields also appear in `aegis-schema.json` under `LanguageAnalysisConfig`.

## CI policy

`ci_policy` is a runtime policy input, not the GitHub Actions workflow definition.

Supported values:

- `Block`
- `Allow`

Current runtime behavior:

- in `Protect`, `ci_policy = Block` blocks non-safe commands instead of prompting
- in `Protect`, `ci_policy = Allow` does not short-circuit the normal policy flow
- with `ci_policy = Allow`, non-safe commands still follow the usual prompt path, so non-interactive confirmation surfaces can still deny
- `Strict` is not weakened by CI
- `Audit` remains non-blocking
- `Block` risk remains blocked regardless of CI policy

## Restore-first approval

`restore_first_approval` decides what Aegis does with a `Warn` or `Danger` command in a
run with no terminal (an agent's Bash call, a closed or piped stdin) when CI is not
detected. Global config only: a project `.aegis.toml` cannot set it and gets a
`project_security_ratchet` warning.

Supported values:

- `permissive` (default): approve and run. A `Danger` command gets a Snapshot first. If
  Required recovery is not met, it runs anyway, prints a warning that it cannot be
  rolled back, and the audit entry records the missing recovery.
- `strict`: approve and run, but a `Danger` command whose Required recovery is not met
  is denied.
- `off`: deny, as before.

Current runtime behavior:

- it acts only in `Protect`, and only on a command that would otherwise prompt
- `Block`, an `Effect-opaque execution`, a command the scanner could not analyse, a command whose rule marks an irreversible
  external effect (force push, remote deletion, database drop, cloud deletion, npm
  publish), a command that changes Aegis' own enforcement state (`aegis off`,
  `uninstall`, `snapshot prune`, config and hook changes) and a terminal made inside
  an agent run keep denying
- an allowlist entry, a `Policy rule` and a persisted rule resolve before the setting
- with CI detected (`AEGIS_CI` overrides detection either way), the setting has no effect
- `Strict` and `Audit` modes are unchanged
- the audit entry is `AutoApproved` with the rationale `RestoreFirstApproval`

## Audit integrity mode

The runtime default is `ChainSha256`:

```toml
[audit]
integrity_mode = "ChainSha256"
```

Choose `Off` only when an operator intentionally opts out of integrity checks:

```toml
[audit]
rotation_enabled = true
integrity_mode = "Off"
```

Guidance:

- `Off` disables integrity chaining.
- A confirmation without an applicable Snapshot provider records the uncoloured disclosure in `explanation.context.no_rollback_disclosure`; older entries omit this optional field (#251).
- `ChainSha256` links audit entries and rotated segments to detect corruption
  and inconsistent edits; it is not a keyed or remote anchor.
- verify the active and rotated logs with `aegis audit --verify-integrity`.
- Global config controls the minimum audit retention. A project config may
  disable rotation or raise `max_file_size_bytes` and `retention_files`, but it
  cannot enable globally disabled rotation or lower either limit. `aegis config
  validate` reports a `project_security_ratchet` warning when it drops a
  project value.

## Snapshot prune retention

Model default (what `AegisConfig::defaults()` returns, and what a config file
that omits `[prune]` gets):

```toml
[prune]
enabled = false
# max_count_per_provider and max_age_days are absent — both unset, so
# prune.enabled = true still deletes nothing.
```

The `aegis config init` template writes different values on purpose — `enabled =
false` still, but `max_count_per_provider = 10` and `max_age_days = 30` — as a
tunable starting point instead of the "keeps everything" default:

```toml
[prune]
enabled = false
max_count_per_provider = 10
max_age_days = 30
```

`aegis snapshot prune` keeps a Snapshot if it is newer than `max_age_days` or
among the newest `max_count_per_provider` for its provider. An unset limit keeps
nothing on its own; with both limits unset, prune deletes nothing.

- `prune.enabled` — default `false`. Ratchet direction: Tighten. A project
  config may turn it off but never on when the global layer disables it.
- `prune.max_count_per_provider` — default unset. Ratchet direction: Custom
  (widen-only). A project may raise it above the global value; it cannot
  lower it or set it when the global layer leaves it unset.
- `prune.max_age_days` — default unset. Ratchet direction: Custom (widen-only),
  same rule as `max_count_per_provider`.

`aegis config validate` reports a `project_security_ratchet` warning for each
project value the ratchet drops.

## JSON output contract

`aegis --output json` currently emits schema version `1`.

Top-level fields:

- `schema_version`
- `command`
- `risk`
- `decision`
- `exit_code`
- `mode`
- `ci_state`
- `matched_patterns`
- `allowlist_match`
- `snapshots_created`
- `snapshot_plan`
- `execution`
- optional `block_reason`
- `decision_source`

Current decision labels:

- `auto_approve`
- `prompt`
- `block`

Current execution contract:

- `execution.mode` is `evaluation_only`
- `execution.will_execute` is `false`

Example:

```json
{
  "schema_version": 1,
  "command": "rm -rf /tmp",
  "risk": "danger",
  "decision": "prompt",
  "exit_code": 2,
  "mode": "protect",
  "ci_state": { "detected": false, "policy": "block" },
  "matched_patterns": [],
  "allowlist_match": { "matched": false, "effective": false },
  "snapshots_created": [],
  "snapshot_plan": { "requested": true, "applicable_plugins": [] },
  "execution": { "mode": "evaluation_only", "will_execute": false },
  "decision_source": "builtin_pattern"
}
```

Notes:

- `matched_patterns[*]` includes pattern metadata, matched text, and optional `safe_alternative`
- `allowlist_match.pattern` and `allowlist_match.reason` are optional
- `block_reason` is optional and uses values such as `intrinsic_risk_block`, `strict_policy`, and `protect_ci_policy`
- `decision_source` is one of `builtin_pattern`, `custom_pattern`, or `fallback`

## Exit-code compatibility contract

Exit codes are part of the public contract and should not change without a
release compatibility decision.

Current mapping:

- `0` — command approved/executed successfully or `aegis` command completed successfully
- `2` — user denied in a prompt path (`prompt` decision), or shell-compat `-c` lacks a command
- `3` — hard block (`block` decision)
- `4` — internal/config error (`aegis` error state, validation failure, runtime/setup failure)
- `5` — `aegis snapshot verify` only: a Snapshot liveness check was inconclusive and none was absent
- `1..=255` (except 2, 3, 4, 5) — propagated exit code from the wrapped command

`aegis snapshot verify` and `aegis rollback` reuse `1` and `2` with their own meaning:

- `aegis snapshot verify`: `0` every Snapshot is present or had nothing captured, `1` any is absent,
  `5` any is inconclusive and none is absent, `4` unknown or pruned id, a liveness error, or an internal error
- `aegis rollback`: `1` the Snapshot artifact is confirmed absent (`--yes` does not override), `2` the
  liveness check was inconclusive and the operator refused or no terminal was available without `--yes`,
  `4` unknown or pruned id, a liveness error, or a rollback failure
- `aegis rollback --last`: the same codes per Snapshot (the first failure decides when several fail),
  `2` also when no terminal is available without `--yes` or the operator declines, and `4` when no
  command with a Snapshot is recorded for the current location

These values are also reflected in JSON output:

- `exit_code` in `--output json` always matches the process-level exit for the same run.
- for non-blocking prompt/deny outcomes the JSON exit code matches `2` (prompt) and `3` (block).

## Compatibility policy

- new releases should preserve compatibility for schema version `1`
- known legacy configs may be normalized into the current structured form
- unsupported future schema versions are rejected explicitly
- docs must follow current runtime behavior instead of guessing future semantics

## Deprecated fields

There are no active deprecated fields in schema version `1`.

If future config changes deprecate fields, the migration story must explain:

- what changed
- what replaces it
- whether old inputs are auto-migrated or rejected
- which schema evolution boundary introduced the deprecation
