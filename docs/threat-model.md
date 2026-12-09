# Aegis threat model

This document explains what Aegis is designed to protect against, what it does
to reduce risk, and where its protection intentionally stops.

It is a companion to:

- `docs/how-it-works.md` — user-facing security model and limitations
- `ARCHITECTURE.md` — crate map, fail-closed rule, and the project config ratchet
- `docs/config-schema.md` — runtime policy, allowlist, snapshot, and audit settings

## Security posture

Aegis is a **heuristic command guardrail** for shell execution.

It is designed to reduce damage from:

- accidental destructive commands issued by AI agents
- well-intentioned but mistaken human commands
- unattended non-interactive execution of risky commands

Aegis is **not**:

- a sandbox
- a privilege boundary
- a complete shell interpreter
- a defense against a determined adversary actively trying to evade detection

Approved commands still run with the operator's normal OS permissions.

## Assets Aegis tries to protect

1. **User data and workstation state** from common destructive shell commands
2. **Execution intent** by requiring explicit approval for risky commands
3. **Audit history** of what was approved, denied, blocked, or auto-approved
4. **Recoverability** through ordinary best-effort Snapshots and bounded
   effect-opaque Required recovery

## Trust boundaries

### Trusted only with validation

- project `.aegis.toml`
- global config under `~/.config/aegis/`
- allowlist rules after runtime validation
- audit log entries when integrity mode is enabled and verified

### Untrusted inputs

- raw command text passed to `aegis -c ...`
- NDJSON frames passed to `aegis watch`
- current working directory and surrounding repo/container state
- shell semantics that happen after parsing, such as aliases or runtime expansion

### External dependencies outside Aegis control

- the real shell executed after approval
- `git` and `docker` subprocesses used by snapshot providers
- the terminal/TTY used for confirmation

## Main attack and failure scenarios

### 1. Direct destructive commands

**Threat:** An agent or operator runs a recognisable destructive command such as
`rm -rf`, `git reset --hard`, destructive package/database/cloud actions, or a
network-to-shell pipeline.

**Mitigations:**

- synchronous parser + scanner pipeline on the hot path
- `Safe` / `Warn` / `Danger` / `Block` risk model
- `Warn` and `Danger` require confirmation in normal interactive use
- `Block` commands are hard-stopped

**Residual risk:** Coverage is heuristic. Commands outside the current pattern
set may still execute.

### 2. Silent approval in CI or other non-interactive contexts

**Threat:** A risky command runs without a human present because stdin is closed,
piped, or the caller is an automated agent runner.

**Mitigations:**

- non-interactive `Warn` and `Danger` commands are denied fail-closed, except under
  Restore-first approval (the default, `restore_first_approval = "permissive"`): in a
  run with no terminal outside CI, Aegis approves them by policy, takes the Snapshot
  first and runs them in the Sandbox. See "Restore-first approval" below
- `Block` remains blocked
- `Protect` mode can additionally hard-block non-safe commands in CI via
  `ci_policy = "Block"`
- watch-mode confirmation uses `/dev/tty` rather than the NDJSON control stream
- a confirmation is accepted only from a Human terminal. Aegis must hold a
  controlling terminal, the `aegis -c` prompt reads its answer only when stdin
  is that terminal, and above the processes that share it every ancestor must
  have no controlling terminal at all. A terminal that an agent creates with
  `script`, Python `pty` or `expect` fails this check, whether or not the agent
  itself holds a terminal, and the run takes the non-interactive path. A lineage
  Aegis cannot read also fails the check.

**Residual risk:** Safe commands still auto-approve by design. A deliberately
over-broad allowlist can also permit risky commands. Any process running as the
same user can drive a terminal that passes the Human terminal check: a terminal
held by a detached process (`tmux new -d`, `setsid -f`, a double fork), or any
terminal on a host where no process in the lineage has a controlling terminal
(a daemon, a container, a cloud agent host). Aegis cannot tell such a terminal
from a person at a keyboard. The check also denies a person whose terminal
emulator or IDE is itself a child of a shell that holds another terminal (for
example `xterm &` or `code .` run from a terminal), or who records a session with
`script`; such a person runs the emulator detached instead.

### Restore-first approval

**Threat:** In an agent run no human can answer a dialog. Under `restore_first_approval`
Aegis approves a `Warn` or `Danger` command with no human decision, so a wrong
command that the agent platform's own prompt let through runs.

**Mitigations:**

- the approval needs all of: the setting not `off`, no terminal, CI not detected,
  `Mode::Protect`, a command that would otherwise prompt. `Block`, an allowlist or
  `Policy rule` outcome, `Mode::Strict` and `Mode::Audit` keep their result
- `Effect-opaque execution` is denied in both strengths, and so is a command the scanner
  could not analyse (over a length or nesting limit, the `SCAN-` fallbacks)
- a command whose rule marks an irreversible external effect (force push, remote
  branch or tag deletion, a database drop, cloud resource deletion, an npm publish) is
  denied without a terminal in both strengths, because a local Snapshot cannot undo it
- a command that changes Aegis' own enforcement state (`aegis off`, `uninstall`,
  `snapshot prune`, `rollback`, config and hook changes) is denied the same way: the
  guard never approves its own removal, and a rollback cannot undo it
- a terminal made inside an agent run is not "no terminal"; it keeps denying
- a `Danger` command gets a Snapshot first. `strict` runs it only when `Required
  recovery` is met. `permissive` (the default) also runs it without recovery, prints a
  warning that it cannot be rolled back, and records the missing recovery in the audit
  entry
- the audit entry is `AutoApproved` with the rationale `RestoreFirstApproval`; `aegis
  audit` shows "approved by: restore-first approval"
- the setting is global-only; a project `.aegis.toml` cannot turn it on or off

**Residual risk:** Under `permissive`, a `Danger` command with no applicable Snapshot
provider (for example `rm -rf` outside a git repository) runs and cannot be restored.
Operators who want the guarantee set `strict`; operators who want no approval without
a human set `off`. The irreversible-effect mark is a rule list, not an analysis of the
target: a database rule marks a local database drop too.

### Effect-opaque execution without Required recovery

**Threat:** A bounded **Effect-opaque execution** shape, such as
`sh ./cleanup.sh`, interpreter stdin, or pipe-to-shell, hands control to another
execution layer whose eventual filesystem, database, or network effect is not
visible in the assessed command text.

**Mitigations:**

- Aegis marks only the bounded effect-opaque shapes; it does not inspect the referenced
  script file or raise `RiskLevel` solely because the shape is effect-opaque.
- In Protect and Strict with `SnapshotPolicy::Selective` or
  `SnapshotPolicy::Full`, **Required recovery** means every applicable Snapshot
  plugin must create its Snapshot before execution, independently of how many
  plugins apply.
- If no Snapshot is created, or an applicable plugin fails while another
  succeeds, non-interactive execution denies. Interactive execution explains
  which of the two happened and can proceed only through a one-time Recovery
  override (`Run once without recovery`), which cannot be persisted as an
  allowlist rule.
- Audit records `no_snapshot_available` or `partial_snapshot_coverage` together
  with the final `Denied` or human `Approved` decision.
- The Sandbox adds confinement but is not the primary Required recovery backstop. It is
  mandatory in 1.0 on its own ground, not because Required recovery
  demands it; the two obligations are independent, and satisfying one never
  satisfies the other.

**Trusted opt-outs:** `Mode::Audit` remains observe-only and
`SnapshotPolicy::None` is the trusted global recovery opt-out. Neither is a
Recovery degradation.

**Residual risk:** Detection remains heuristic. Aegis does not classify every
dynamic evaluation, encoded payload, interpreter library call, package runner,
or TOCTOU change, and does not read referenced scripts during classification.

### Sandbox unavailability and read exposure

**Threat:** The platform cannot prepare confinement, or an operator assumes
confinement hides every readable file and secret.

**Mitigations (1.0 contract):** The Sandbox is a write/network guardrail,
not a confidentiality boundary and not a privilege boundary. The layer is
mandatory: confinement is attempted for every executed command outside
`Mode::Audit`, and when it cannot be established the command is **blocked** — the
recorded `sandbox_status = "unavailable"` accompanies `Decision::Blocked` as one
event rather than a warning followed by an unconfined run. Invalid profiles and
unexpected setup errors fail closed. There is no flag that trades the block for an
unconfined run: `sandbox.enabled` and `sandbox.required` are removed, and a config
that still sets either fails to load.

**Current pre-1.0 implementation (0.x):** the shipped code still warns and falls
back. Shell warns on stderr and Watch emits a protocol warning before an
unconfined fallback; the same command Audit entry records
`sandbox_status = "unavailable"`. Until
[#229](https://github.com/IliasAlmerekov/aegis-shellguard/issues/229) and
[#230](https://github.com/IliasAlmerekov/aegis-shellguard/issues/230) land, treat
the mandatory-layer paragraph above as the promise and this one as the behaviour.

**Residual risk:** macOS permits `file-read*`; Linux exposes read-only system
mounts plus configured writable binds. A confined command may still read files
or secrets visible through those profiles. The 1.0 contract does not narrow all
read access, and the existing Audit integrity payload still does not hash
`sandbox_status`.

### 3. Allowlist abuse or overreach

**Threat:** An allowlist rule unintentionally suppresses approval for commands
that should still require operator attention.

**Mitigations:**

- structured allowlist matching supports `cwd`, `user`, and expiry scoping
- project rules take precedence over global rules
- `allowlist_override_level` limits what non-safe risks can auto-approve
- `RiskLevel::Block` is never bypassable by allowlist
- allowlist decisions are recorded in the audit log when effective

**Residual risk:** `Warn`/`Danger` commands can still be auto-approved if the
operator explicitly configures a matching rule. Misconfiguration is therefore a
meaningful operational risk.

### 4. Audit-log tampering or ambiguity

**Threat:** Someone modifies audit entries after the fact or operators cannot
tell whether the log remained intact across rotation.

**Mitigations:**

- audit log is append-only JSONL
- on Unix, Aegis-created Audit directories use mode `0700`, while the active
  log, lock, rotated segments, and gzip staging artifact use mode `0600`
- Unix artifact opens reject final-component symlinks, non-regular objects, and
  other-owner files; owner-owned broad files are tightened through the opened
  descriptor before use
- rotation validates every managed active/archive/staging slot before archive
  mutation and commits gzip output from a fresh staging artifact before removing
  the active log
- entries carry timestamps and in-process sequence numbers
- optional chained SHA-256 integrity mode records `prev_hash` and `entry_hash`
- `aegis audit --verify-integrity` checks active and rotated segments

**Residual risk:** Integrity mode is configurable, not universal. If it is off,
the log is still useful operationally but has no integrity chain.

Unix no-follow applies to the Audit artifact itself, not a component-by-component
directory walk. A pre-existing custom-path parent remains caller-owned and may
be writable or owned by another user, so an actor able to rename entries there
retains races between separate open, rename, remove, and lock operations. Use a
dedicated owner-only directory for custom audit paths. Compressed rotation adds
no `fsync` or power-loss durability guarantee. Non-Unix builds retain compatible
I/O but make no mode, owner, ACL, no-follow, or Windows reparse-point guarantee.

**Known limitation:** the `sandbox_status` field (which records a sandbox
bypass, `unavailable`) is intentionally outside the hash-chain payload for
backwards compatibility with logs chained before the field existed. An attacker
with write access to `audit.jsonl` could flip a recorded `unavailable` back to
`active` without invalidating the chain. Closing this requires versioning
`chain_alg` so new entries hash `sandbox_status` while old entries keep
verifying under the original layout. See the note on `AuditIntegrityPayload` in
`crates/aegis-audit/src/logger/integrity.rs`.

**Audit v2 fields are covered by the chain.** The Audit schema v2 additions — Assessment `basis`, language-aware `analysis` summary, typed
Match `evidence`, and stable `detection_id` — were added to
`AuditIntegrityPayload` with `skip_serializing_if = "Option::is_none"`. A legacy
v1 entry (all v2 fields `None`) serializes the payload byte-for-byte identical
to the pre-v2 form, so its hash is unchanged and mixed v1/v2 logs verify without
rewriting old lines or versioning `chain_alg`. A v2 entry includes the fields in
the payload, so tampering `basis`, `analysis`, or any per-pattern `evidence` /
`detection_id` invalidates the chain. The v2 fields carry metadata only
(language, source origin, rule id, operation, file path, source hash, span,
certainty, status, degradation reason) — never script contents, full snippets,
imported source, variable values, or syntax trees (pinned by the audit privacy
tests in `crates/aegis-audit/tests/audit_v2.rs`).

**Iteration-2 surface scope.** The v2 fields flow only to the audit JSONL
surface this iteration (`AuditEntry` via `RuntimeContext::build_audit_entry`).
The Watch NDJSON `OutputFrame` carries only the decision, exit code, sandbox
status, and base64 child stdout/stderr chunks — it does not project
`matched_patterns`, `evidence`, `basis`, `analysis`, or `explanation`, so there
is no v2 leak path to Watch output today. Error-report frames and `tracing`
events likewise do not project the v2 fields. The multi-surface
review gate ("no source content reaches JSONL, Watch output, error reports, or
tracing") is therefore satisfied for the v2 additions by construction; the
Watch / TUI / error / tracing surfaces only become v2-aware in Iteration 9
(policy + UX integration), at which point per-surface privacy guards are added
alongside the projection. A short in-memory source snippet for TUI display
("TUI-only") is likewise deferred to Iteration 9 — it must never
reach the audit log, and the audit privacy tests pin that invariant now.

### 5. Snapshot failure or false recovery expectations

**Threat:** Operators assume every dangerous command is recoverable or confuse
Required recovery with a general backup guarantee.

**Mitigations:**

- Snapshots for a human-confirmed, non-effect-opaque `Danger` remain
  best-effort
- bounded Effect-opaque execution and auto-approved `Danger` under active
  recovery policy must create at least one Snapshot, receive a
  one-time Recovery override (the user types `yes`), or deny; unattended runs
  deny
- providers are applicability-checked per environment
- snapshot records are written to the audit log
- rollback resolves snapshot targets from the audit log

**Residual risk:** A successful Snapshot captures only what its plugin supports;
it is not a complete backup or universal undo. Rollback can still fail or
conflict. Required recovery proves only that at least one Snapshot record was
created before this execution.

### 6. Evasion through shell tricks or deferred execution

**Threat:** A caller avoids detection by encoding, assembling, or deferring the
dangerous behavior until after Aegis has finished scanning raw command text.

**Known examples:**

- encoded or obfuscated shell
- `eval "$(some_function)"`
- one command writes a script and a later command runs it
- alias/function expansion that changes behavior after parsing
- indirect payloads outside the current recognisable pattern set

**Mitigations:**

- nested and pipeline-aware scanning for some common cases
- explicit documentation of these gaps so operators do not over-trust the tool

**Residual risk:** This is a core non-goal. Aegis is not meant to stop a
determined adversary trying to bypass heuristic detection.

### 7. Watch-mode input abuse

**Threat:** A caller feeds malformed or oversized NDJSON frames to `aegis watch`
to cause unsafe behavior or resource exhaustion.

**Mitigations:**

- per-frame size cap (`1 MiB`) enforced before allocation
- invalid frames are rejected with structured errors
- fatal stdout/control-channel failure terminates watch mode fail-closed

**Residual risk:** Watch mode still trusts the host process boundary and the
real shell once a command is approved.

### 8. Agent handoff after deny

**Threat:** An agent treats a denied risky command as a workflow obstacle and
coaches the operator to bypass the guardrail manually through shell escapes or
equivalent out-of-band execution paths.

**Mitigations:**

- agent-facing instructions require denied decisions to be respected
- runtime hook guidance forbids bypass framing and shell-escape workaround
  suggestions
- agents may still explain the block, suggest verification steps, and hand the
  final decision to the operator in neutral language

**Residual risk:** A human operator can still act manually outside Aegis. This
policy reduces agent-assisted bypass coaching; it does not turn Aegis into a
sandbox or prevent deliberate manual execution.

### 9. Hook panic or abnormal termination

**Threat:** The Aegis `Hook` is the component that decides whether a command may
proceed. If it dies without emitting a structured decision — a Rust panic that
unwinds before any response, an `abort`, a stack-overflow SIGSEGV, or an
OOM-kill — the agent may read the empty stdout as "nothing objected" and run the
command unscanned. The one moment a guardrail must be loudest is the moment it
goes silent.

**Mitigations:**

- an in-process unwind guard at the `Hook` boundary converts a contained panic
  into the ordinary deny response with one fixed, detail-free reason
- the installed per-agent `Hook` script runs the binary (not `exec`) and emits
  its own deny response when the binary terminates with a non-zero exit status
- both layers exit 0 so the agent parses the JSON decision rather than treating
  it as a non-blocking hook error

**Residual risk (non-goals, stated honestly):** external SIGKILL, an OOM-kill of
the agent process itself, and a corrupted `Hook` script are not covered — the
only signal the outer layer has is a non-zero exit status. The shell-proxy path
already fails closed structurally; the `watch` NDJSON path has a different
streaming contract and is not hardened here.

## Security invariants

The following properties are part of Aegis' intended contract:

- deny paths must not silently fall through to allow
- policy/setup failures must remain fail-closed
- `Block` commands must never be bypassed by allowlist or CI behavior
- non-interactive risky commands must not auto-approve
- approved commands must be audited
- ordinary Snapshot behavior must be described honestly as best-effort, while
  Required recovery must fail closed or receive a one-time override

## Explicit non-goals

Aegis does not aim to provide:

- OS-level isolation
- mandatory syscall, filesystem, or network confinement after approval
- perfect shell understanding
- complete detection of obfuscated or deferred execution
- guaranteed rollback fidelity
- protection against a malicious root user or a compromised host

## Verification maturity note

Current fuzzing coverage includes parser and scanner harnesses under:

- `fuzz/fuzz_targets/parser.rs`
- `fuzz/fuzz_targets/scanner.rs`

Both targets are integrated into CI with bounded runs and corpus-backed seed inputs.

## Aegis's own outbound network use

Aegis itself makes exactly one outbound network call, and only with explicit,
persisted opt-in: the update check (`aegis update enable`). It is an
HTTPS GET to the npm registry for the `latest` version of
`@iliasalmerekov/aegis`, bounded in time and response size, never executed
without consent, never rendered outside an interactive TTY, and never used to
self-update or to run `npm`. This is distinct from — and does not relax — the
guardrail's own detection of outbound irreversible actions in commands it
intercepts.

## Operational guidance

Use Aegis as one layer in a larger safety posture:

- run risky automation with least-privilege accounts where possible
- keep allowlists narrow and scoped
- enable and verify audit integrity mode for stronger audit assurances
- treat snapshots as recovery aids, not guarantees
- combine Aegis with containers, VM isolation, or other OS-level controls when
  stronger containment is required

## Code and test references

- `crates/aegis-policy/`
- `src/planning/core.rs`
- `src/runtime/`
- `crates/aegis-tui/src/confirm_screen.rs`
- `crates/aegis-tui/src/lineage.rs`
- `src/watch/`
- `crates/aegis-snapshot/src/lib.rs`
- `crates/aegis-snapshot/src/git/`
- `crates/aegis-snapshot/src/docker/`
- `crates/aegis-audit/src/logger.rs`
- `tests/full_pipeline_policy.rs`
- `tests/full_pipeline_audit.rs`
- `tests/full_pipeline_snapshot.rs`
- `tests/human_terminal.rs`
- `tests/audit_integrity.rs`
- `tests/snapshot_integration.rs`
- `README.md`
- `docs/how-it-works.md`
- `ARCHITECTURE.md`
