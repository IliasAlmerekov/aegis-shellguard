# Aegis

A `$SHELL` proxy that intercepts AI-agent commands and requires human confirmation
before destructive operations. This file is the **domain glossary** — the ubiquitous
language for the project. It is the single source of truth that humans, AI agents, and
the code itself (type names, fields, config keys, audit fields) must all use for the
same concept. It is maintained by the `domain-modeling` skill and contains no
implementation details. Keep definitions tight and opinionated.

## Command

**Parsed command**:
The canonical token-level representation the scanner consumes (`ParsedCommand`). Carries
`program`, `argv`, the `normalized` form, extracted `inline_scripts`, and the original
`raw` string. Every scanner stage works on this, never on the raw string.
_Avoid_: tokenized command, command struct

**Normalized command**:
The de-quoted, space-joined token sequence (`ParsedCommand.normalized`) — the scanner's
primary match target, free of shell quoting and escape noise.
_Avoid_: cleaned command, sanitized command

**Inline script**:
A script body extracted from an interpreter invocation (`python -c`, `node -e`),
scanned in its own right so risky code hidden behind an interpreter flag is still caught.
_Avoid_: embedded script, subcommand

**Indirect execution**:
Running commands through an interpreter or another layer (inline scripts, piping into a
shell) rather than invoking the program directly. `Strict` mode blocks it.
_Avoid_: nested execution, eval

**Script-file execution**:
Running an interpreter against a script _file_ named in argv (`sh ./cleanup.sh`,
`python3 ./x.py`, `node ./x.js`, `source ./x`) — the destructive effect lives in the file,
which Aegis does not read at classification time. A sub-case of `Indirect execution` and
the sibling of `Inline script`: an inline body (`-c` / `-e`) is extracted and scanned, but
a referenced file is not.
_Avoid_: external script, script bypass, file exec

**Effect-opaque execution**:
A command shape whose text reveals that another execution layer will decide the eventual
filesystem, database, or network effect, but does not reveal that effect directly.
`Script-file execution` is effect-opaque; an `Inline script` may stop being
effect-opaque once its body is extracted and assessed. Orthogonal to `RiskLevel`.
_Avoid_: hidden effect, opaque command, unknown execution

**Launcher prefix**:
A leading token that launches another program rather than being the target itself
(`sudo`, `env`, `nice`, `timeout`, `command`, `exec`, `builtin`, `coproc`, the
site-specific `rtk`, …). It can span several tokens (`docker exec <container>`,
`ssh <host>`) and can run the program in another environment: a container, a
remote host or another user's session. Stripped to expose the real program for
**detection matching only** (never for execution): a single-token launcher with its
options, and after a multi-token launcher every later token may be the real program.
`setsid`, `stdbuf`, `ionice`, `taskset`, `unshare`, `chrt`, `flock` and `parallel`
are read the same way, and so are `find` with `-exec`, `-execdir`, `-ok` or `-okdir`
and `git bisect … run`. `watch` and `parallel` also read their operands as a command
string, like `bash -c STR`.
Built-in launchers are trusted and include the local `rtk` execution wrapper. Distinct from the `Wrapper` (`$SHELL` proxy) and
from a `Hook`.
_Avoid_: wrapper, command wrapper, exec prefix

**Command runner**:
A recognized `Launcher prefix` that names a child program in its visible argv,
such as `uv run` or `npx` (`aegis_parser::Runner`). Its supported prefix exposes
the child as the `Effective program` for scanner matching and source routing.
It does not resolve package manifests or prove which package provides an
executable; that uncertainty remains `Analysis degradation` even when visible
source produces a `Match`.
_Avoid_: package resolver, manifest expansion

**Effective program**:
The real program token a scan target resolves to after stripping launcher prefixes and
taking the basename of an absolute path (`/usr/bin/git` → `git`, `sudo rtk git` → `git`).
Computed per scan target and used as the lookup key for `Token-prefix rule`s and the
by-program regex index — so prefixes and absolute paths cannot bypass a rule keyed on the
first token. Distinct from `ParsedCommand.program`, which preserves the raw leading token.
_Avoid_: real program, resolved command, normalized program

**Git global option**:
An option between `git` and its subcommand (`-C <path>`, `-c <name>=<value>`, `--git-dir`,
`--no-pager`) that changes how git runs, not which subcommand runs. The scanner skips it
before `GIT-*` rules match. Not a `Launcher prefix`: the `Effective program` stays `git`.
_Avoid_: git flag, pre-subcommand option

**Logical segment**:
A scan-oriented command unit produced by `logical_segments` — the raw string cut at
top-level `Command separator`s and normalized, so each independent command is assessed
on its own. A scan-time boundary, not an execution unit: fork semantics of a background
`&` are ignored; it only marks where one command ends. Leading grouping syntax,
reserved words, case-arm patterns, and function headers cannot hide the program:
an additional Logical segment starts at that program.
_Avoid_: segment, sub-command, command part

**List segment**:
A top-level command unit produced by `aegis-parser`'s `list_segments`
(`ListSegment`/`ListSeparator`) — the command cut at `;`, `&&`, `||`, a standalone
background `&`, and newline, with each segment keeping its own pipeline chain intact.
Unlike `Logical segment`, `|` never starts a new List segment: a pipeline's stages stay
grouped under one, so the source router can track cwd state and route
every stage of that pipeline in turn without losing the pipeline's own shape.
_Avoid_: segment, list group, top-level segment

**Command separator**:
A top-level shell control operator that ends one `Logical segment` and starts the next:
`;`, `&&`, `||`, `|`, newline, and a standalone background `&`. A `&` that is part of a
redirect (`&>`, `>&`, `2>&1`) is not a separator.
_Avoid_: delimiter, control operator

**Short flag bundle**:
A single shell token that combines multiple one-letter CLI flags (for example `-af` as
`-a` + `-f`). Aegis treats bundle semantics as command-specific unless a rule explicitly
models them; exact flag tokens remain the default for `Token-prefix rule`s.
_Avoid_: combined flags, packed flags

**Outbound irreversible action**:
A command that destroys nothing locally but, once directed outward, cannot be undone —
`npm publish` (republishing a version is forbidden) and `npm unpublish` (breaks consumers
already depending on it). Distinct from `destructive` (destruction of local state). Sets
the precedent for future candidates such as `gh release create` or `terraform apply`.
_Avoid_: publish (too narrow — only package registries), deploy (not every deployment is
irreversible), destructive (already means destruction of local state)

## Scanner

**Assessment**:
The result of scanning one command — a `RiskLevel` plus the patterns it matched and
the parsed command.
_Avoid_: result, verdict, scan output

**RiskLevel**:
The severity a command is classified as, ordered by escalation: `Safe`, `Warn`,
`Danger`, `Block`. The order is semantic — never reorder it. Each level names
what the command does when it runs:

- `Safe`: reads state, changes it in a way that is undone trivially and stays
  inside the project, or publishes new work without overwriting anything
  (ls, git status, cargo build, git push, gh issue create).
- `Warn`: changes state that ordinary effort can restore (git commit --amend,
  npm install -g, git push --force-with-lease).
- `Danger`: destroys or overwrites data, history, or remote state; recovery needs
  a Snapshot or a backup (recursive delete of a directory, git reset --hard,
  git push --force, DROP TABLE, docker volume rm).
- `Block`: destroys at system or home scope with no realistic recovery (wiping
  `/` or `~`, formatting a disk, a fork bomb). Matches the Intrinsic Block set.

These describe intended classification. Where the scanner disagrees, the gap is
a bug in the scanner, not in this definition.
_Avoid_: severity level, threat level

**Intrinsic Block**:
A hard-coded, unbypassable `Block` decision checked before allowlist, rules, and mode.
The product's core guarantee that certain commands never execute.
_Avoid_: hard block, force block

**Pattern**:
A regex-based detection rule (built-in or user-defined) matched against the
normalized command string; matches **anywhere** in the string. Embedded database
operations (SQL verbs such as `DROP TABLE`, `DROP ROLE` / `DROP USER`, and
`dropDatabase`) are regex `Pattern`s (match-anywhere): they arrive inside
`psql -c` / `mysql -e` / `mongosh --eval` / heredoc / stdin, not as a leading
program token. Database client programs
(`dropdb`, `dropuser`, `mysqladmin ... drop`) are `Token-prefix rule`s instead.
_Avoid_: rule, signature (reserve "rule" for prefix rules)

**Data consumer**:
`cat` or `jq`, written as that bare word or as `/bin/<name>` or
`/usr/bin/<name>` with no leading assignment, as the program that reads a
quoted-delimiter heredoc (nowdoc). Any other path (`./cat`, `/usr/local/bin/cat`)
stays untrusted. None of them executes its stdin. Every command before the marker must come from a
fixed inert set (`git`, `gh`, `cd`, `echo` and a few more), so nothing there can
change which program the name runs. A consumer
that writes a file never earns data trust, because that file may run implicitly
later. `tee` always writes a file, so it is not a Data consumer. The body counts as data, and neither
the scanner nor the unclaimed-interpreter net reads it, only when no shell can
reach the consumer's output: no pipe or process substitution on the marker
line, no quote, backtick or `$` after the delimiter, no line continuation, no write to a descriptor above 2, a variable
descriptor, or a `/dev/fd/` or `/proc/` path, no compound-command keyword
(`case`, `do`, `if`, `while` and the like), `exec`, `#` comment, ANSI-C `$'...'` quote
or still-open quote before the marker, and the heredoc sits at top level or in
the `$(...)` value of a `git`/`gh` message flag (`-m`, `--message`, `-t`,
`--title`, `-b`, `--body`) with no subshell, process-substitution `(` or
`{ ...; }` group open around it. A heredoc captured into a variable
(`name=$(...)`) is not a Data consumer target. The body also needs an exact closing delimiter with no earlier
delimiter-prefixed line. Any other shape keeps the body scanned.
_Avoid_: inert heredoc, safe heredoc target

**Token-prefix rule**:
A detection rule keyed on a command's `Effective program` token (e.g. `git`, `docker`) and
matched against the token sequence — distinct from a regex `Pattern`. Git, Cloud,
Docker, some Process, and some Filesystem rules (`wipefs`, `unlink` — where the
destructive verb *is* the effective program) are token-prefix rules, and so are the
Database rules for client programs whose own name or subcommand destroys a database
or deletes a role (`dropdb`, `dropuser`, `mysqladmin drop`, `mariadb-admin drop`).
`rm`'s own recursive-flag checks (`FS-020`, `PS-008`) are token-prefix rules too, so they
find `-r`/`-R`/`--recursive` anywhere in the invocation, not only in the
position right after `rm` that the `FS-001`/`PS-006` regexes are anchored to
(GHSA-7gcj-4f7x-7fxj). A destructive operation that arrives embedded
mid-command instead (SQL verbs, a redirect to a sensitive path) stays a regex
`Pattern`.
_Avoid_: prefix pattern, first-token rule

**Quick scan**:
The fast first pass — an Aho-Corasick multi-pattern scan with no allocations, inside
the `Assessment budget`. Never uses regex.
_Avoid_: prefilter, fast match

**Pattern length limit**:
The longest a user-supplied pattern may be: 256 bytes of UTF-8. It applies to custom
`Pattern`s and to allowlist and blocklist rule patterns, never to built-in ones. A longer
pattern makes the config fail to load.
_Avoid_: pattern size cap, regex limit

**Assessment budget**:
The upper bound on what one `assess` call may cost, on any input including the worst
one. It bounds classification only, not the process that performs it. The
number lives in `PRD.md` and is enforced per row in `perf/scanner_bench_baseline.toml`.
_Avoid_: hot-path budget, scan budget

**Startup cost**:
What one process invocation costs from process start to the decision, before exec.
Because Aegis is a `$SHELL` proxy, an agent pays it on every command; there is no warm
variant of it. It is dominated by construction — the `Scanner`, the runtime context,
the async runtime — rather than by classification.
_Avoid_: cold start, warm start, init time

**Full scan**:
The verification pass that runs regex `Pattern`s and token-prefix rules after the
quick scan flags a candidate.
_Avoid_: deep scan, second pass

**Category**:
The domain a detection rule belongs to: `Filesystem`, `Git`, `Database`, `Cloud`,
`Docker`, `Process`, `Package`, `Aegis`. The `Aegis` category holds `Self-management
command` rules and is the only category whose subject is Aegis itself.

**Self-management command**:
An `aegis` invocation that changes Aegis' own `Effective enforcement state`, recovery
artifacts, or installed integration points: `off`, `rollback`, `snapshot prune --yes`,
`config init`, `install-hooks`, `setup-shell`, `uninstall`. The scanner classifies these under
`Category::Aegis` so every spelling is covered, including an absolute path, a launcher
prefix, and any position inside a compound command. An `aegis` command that
only reads state or only tightens enforcement (`on`, `status`, `audit`,
`snapshot list`, `config show`, `config validate`) is not one.
_Avoid_: self-modify, aegis meta command, kill-switch command

**Match**:
One pattern hit (`MatchResult`) — the `Pattern` that fired, matched text, and the
highlight span in the original command. For a regex or Token-prefix rule Match the
matched text is the actual text fragment that triggered it; production-created
Language-aware Matches use only a stable, source-free label
(`public_matched_text`'s `LANGUAGE_AWARE_MATCH_LABEL`) and typically no highlight
span. Any hand-built Language-aware Match receives that same label on rendered,
persisted, machine-readable, and `Debug` surfaces — the detected operation and its
metadata-only provenance describe it instead of the source bytes.
_Avoid_: hit, finding

**Decision source**:
What produced an assessment (`DecisionSource`): `BuiltinPattern`, `CustomPattern`, or
`Fallback` (nothing matched → assessed `Safe`). Distinct from the final `Decision`.
It is one live label that policy output, the TUI and the audit explanation read.
`Assessment basis` keeps every decisive `Match`, not one label.
_Avoid_: origin, cause

## Language-aware analysis

**Detection rule**:
The common contract every detection mechanism exposes before 1.0 — a regex
`Pattern`, a `Token-prefix rule`, or a built-in Language-aware rule. Each `Match`
identifies which mechanism fired and whether the rule is built in or custom.
_Avoid_: detection signature, rule (reserve "rule" for `Token-prefix rule` / `Policy rule`)

**Detection mechanism**:
Which of the three mechanisms produced a `Match` — regex `Pattern`,
`Token-prefix rule`, or Language-aware rule (`DetectionMechanism`).
_Avoid_: match type, rule kind

**Detection source**:
Whether a `Detection rule` is built into Aegis or came from user config
(`DetectionSource`). Distinct from `PatternSource`, which lives on the legacy
`Pattern` struct.
_Avoid_: rule origin

**Match evidence**:
The typed record every `Match` carries — its `Detection mechanism`,
`Detection source`, and (for Language-aware rules) the `Detected operation` and
`Analysis provenance` (`MatchEvidence`).
_Avoid_: match detail, match info

**Detected operation**:
A language-neutral operation a language adapter emits — operation kind (delete,
overwrite, code execution, …), modifiers (recursive / forced / destructive),
and `Operand certainty` — rather than assigning `RiskLevel` directly from an API
spelling. A shared classifier maps it to `Category` / `RiskLevel`.
_Avoid_: detected action, finding

**Operand certainty**:
How completely a `Detected operation`'s operand is statically known: `Known`,
`Partial`, or `Dynamic` (`OperandCertainty`). A `Dynamic` operand is never
evidence of safety — it records `Analysis degradation` in addition to the
visible operation.
_Avoid_: operand confidence, resolution level

**Analysis status**:
The per-target state of language-aware analysis: `NotApplicable`, `Complete`, or
`Degraded` (`AnalysisStatus`). Ordered by increasing degradation, so the worst
target drives the merged `Assessment`. Distinct from an **absent**
`AnalysisSummary`, which means the stage never ran — not built into this binary,
or not reached; `NotApplicable` means it ran and found no analyzable source.
Absence is the ordinary case while the stage is not `Default-on`, and it is never
evidence about the command.
_Avoid_: analysis state, result status

**Analysis degradation**:
Source routing or language-aware analysis could not fully resolve a target —
typed by a `Degradation reason` and never authorizing auto-execution. Prior
`Match`es and earlier target results are retained.
_Avoid_: analysis warning, analysis failure

**Degradation reason**:
A typed reason `Analysis degradation` occurred — unsupported or unavailable
grammar, incomplete syntax, unsafe or unavailable source, unsupported
encoding, a size/count/depth/timeout limit, dynamic source or cwd, or a
worker/protocol failure (`DegradationReason`).
_Avoid_: degradation cause

**Analysis provenance**:
The metadata record of where a language-aware result came from — language,
`Source origin`, rule ID, `Detected operation`, file path, source hash, span,
`Operand certainty`, `Analysis status`, `Degradation reason`. Metadata only: it
must never persist source body, full snippet, imported source, variable value,
or syntax tree.
_Avoid_: analysis metadata, evidence origin

**Source origin**:
Where a language-aware analysis target's source came from — `Inline`,
`Heredoc`, `ScriptFile`, `Stdin`, or `Pipe` (`SourceOrigin`).
_Avoid_: source type, input kind

**Target analysis**:
The per-target language-aware result — `Analysis status`, `Degradation
reason`s, and `Analysis provenance` (`TargetAnalysis`).
_Avoid_: target result, per-file analysis

**Assessment basis**:
What produced the final interception decision, expressed as the decisive
`Match`es — every `Match` at the `Assessment`'s maximum `RiskLevel`, or
`Fallback` when nothing matched (`AssessmentBasis`). Replaces the singular
`Decision source`.
_Avoid_: decision basis

**Decisive Match**:
A `Match` whose `RiskLevel` equals the `Assessment`'s maximum; the `Assessment
basis` retains every such `Match`, not just one.
_Avoid_: primary match, winning match

**Source router**:
The grammar-free step (built on `aegis-parser` alone) that inspects argv to find
analysis targets — script files, inline bodies, runner children, executor
values, launcher operands, and dynamic shell words. It runs in every build,
independent of the `language-analysis` cargo feature: on the default build it
folds resolved targets into `Effect-opaque execution` and records
`Analysis degradation` for unresolved ones without linking Tree-sitter or
starting the worker.
_Avoid_: language router, AST router, Tree-sitter router

**Unclaimed stage**:
A pipeline stage (or a single-stage `List segment`) that reaches the end of source
routing having produced no `RoutedTarget` from any other path — the condition that
feeds the fail-closed `unclaimed_interpreter_net` (issue
#384/#430). It degrades to `Unresolved`/`Dynamic source` once a later token names a
known registry interpreter, or resolves as a `Launcher operand` candidate for each
path-like operand it carries, including every split of a no-`=` short-flag
token's own glued value; a program on the net's `NAME_ONLY_PROGRAMS`
exclusion list is exempt from both, but not from an `Executor value` it carries.
A `for`/`select` loop header's own list routes the same way, unconditionally,
whatever the body does with the loop variable: each path-like list item is an
operand of a stage whose program names no interpreter (GHSA-xj54).
_Avoid_: unrouted stage, unmatched stage

**Executor value**:
An option argument (git's `-c core.pager=...`, man's `-P`, ssh's `-o ProxyCommand`,
`flock` and `script` `-c`/`--command`, git `rebase -x`/`--exec`, and GNU tar's
`--to-command`, `-I`/`--use-compress-program`, `--checkpoint-action=exec=`,
`-F`/`--info-script`/`--new-volume-script`, `--rsh-command` and `--rmt-command`)
or environment-variable
assignment (`LESSOPEN`, `GIT_SSH_COMMAND`, and others in that family) that names a
command a program runs rather than data it reads. Degrades the `Unclaimed stage`
net even for a program on `NAME_ONLY_PROGRAMS`, since the value runs regardless of
the program's other arguments (issue #384/#430). A path-like
value that names no interpreter routes as its own `Launcher operand`, so `resolve`
checks its shebang (`EDITOR=/dev/null setsid ./pyx`) the same way `setsid ./pyx`
does; every distinct `Executor value` on a stage gets its own candidate this way,
not only the first (GHSA-xj54). Nested shell analysis also reads each value, with a
leading `|`, `||`, `!` or `-` stripped (`less` reads a `-` after the pipe marker as
a flag), as a command string, like `bash -c STR`, at every `Effective program`
start, so a `Token-prefix rule` matches the program inside it and the dynamic
command word check runs on it, whether or not the program that follows consumes
the value (GHSA-5w84). The key list lives once, in `aegis-parser`, and includes
`rsync -e`/`--rsh`, `RSYNC_RSH` and git `pager.<cmd>`. A git `alias.<name>` value
without a leading `!` runs as `git <value>`, so it is read as that command string.
_Avoid_: executor option, executor env var

**Trusted global alias**:
A wrapper program name (e.g. a `py` shim) that the trusted global config layer
maps to the canonical registry interpreter it stands in for
(`language_analysis.trusted_aliases`, `TrustedAlias`). Global-layer only — a
project `.aegis.toml` can never add or narrow this list; project-supplied
entries are dropped entirely rather than merged.
_Avoid_: interpreter alias, program alias

**Script-file limit**:
The maximum bytes read from a routed script file
(`language_analysis.script_file_limit_bytes`), bounded by a non-configurable
1 MiB hard ceiling at every config layer. Project config may only lower it,
never raise it.
_Avoid_: script budget, file-size limit

**Language-analysis budget**:
A hard-bounded limit on inline bytes, script-file count/bytes, recursion depth,
target count, aggregate bytes, or total session time. Trusted global config may
tune within the hard ceiling; project config may only tighten it.
_Avoid_: analysis toggle, semantic-rule override

**Analysis confirmation**:
The Protect-mode one-time human decision required for a non-`Block`
Language-aware `Match` or Analysis degradation. It cannot be persisted as an
allowlist or policy-rule grant.
_Avoid_: allowlist approval, permanent approval

**Analysis override**:
The Strict-mode one-time human decision narrowly attached to a non-`Block`
semantic `Match`, or to a Safe assessment with Analysis degradation. It cannot
authorize an unrelated Strict denial and cannot be persisted.
_Avoid_: strict bypass, allowlist override

**Adapter qualification**:
The evidence gate one language adapter must pass before it may be linked and
trusted — its corpus, degradation, ABI, supply-chain, and all-target release
checks (recorded in `docs/language-qualification.md`). It is a
property of the adapter's evidence and says nothing about whether the stage is
switched on for users.
_Avoid_: adapter readiness, certification

**Default-on**:
Whether language-aware analysis runs for a user without opting in. A release
decision, held separately from `Adapter qualification` — a qualified adapter is
not thereby default-on, and none is in 1.0. The two must never be
stated as one condition.
_Avoid_: enabled, production-enabled, shipped

## Policy

**Mode**:
The top-level posture: `Protect` (default — prompt on `Warn`/`Danger`), `Audit`
(non-blocking, log only), `Strict` (block non-safe and indirect execution).
_Avoid_: level, profile

**Allowlist / Blocklist**:
User-configured exceptions. Blocklist always wins over allowlist; an allowlist entry
only downgrades up to `allowlist_override_level`.
_Avoid_: whitelist, blacklist

**Override level**:
The ceiling an allowlist entry may downgrade to (`AllowlistOverrideLevel`): `Warn`
(default), `Danger`, or `Never`. Above the ceiling, the allowlist does not auto-approve.
_Avoid_: allow ceiling, max downgrade

**Ratchet**:
The rule that a project-local `.aegis.toml` may only **tighten** a security-critical
field, never **weaken** it. Global config stays the user's trusted layer; a project
layer that asks for a weaker value keeps the more restrictive one and `config validate`
warns. "Tighten" and "weaken" are the canonical directions, and the stricter
direction is field-specific — more confinement, more Snapshot coverage, fewer
write paths, and a `Snapshot target` left where trusted config put it are all
tightenings regardless of the underlying boolean.
_Avoid_: override, downgrade, merge (reserve "override" for `Override level`), loosen

**Ratchet direction**:
How a project layer may change one config field. Every field has exactly one:
**Tighten** (keep the stricter of trusted and requested), **Global-only** (the project
value is ignored), **Append** (project entries are added after trusted ones),
**Unratcheted** (the last layer wins, by recorded decision), or a named **Custom**
rule when "stricter" needs its own definition, such as a Snapshot target that stays
pinned once trusted config enables it.
_Avoid_: ratchet mode, merge strategy

**Policy rule**:
A typed `[[rules]]` entry in config whose outcome is a `PolicyRuleDecision` — `Allow`,
`Prompt`, or `Block`. A rule `Allow` auto-approves the command ahead of `Mode` and with
no `allowlist_override_level` ceiling — unlike an `[[allow]]` allowlist entry, which is
capped by the override level. Because that makes a project-layer `Allow` a silent
auto-approve of a `Warn`/`Danger` command, project-layer `[[rules]] Allow` is untrusted:
the ratchet drops it and `config validate` warns; a project that needs an
auto-approve must declare it in global config. This `Block` is a *rule outcome*, distinct
from the `Block` `RiskLevel` and from a blocklist entry.
_Avoid_: custom rule (reserve "rule" wording for prefix rules / Patterns)

**CI policy**:
What Aegis does in a detected CI environment (default `Block`, since no TTY exists to
prompt). Distinct from `Mode`.
_Avoid_: CI mode

**Snapshot policy**:
When snapshot plugins run (`SnapshotPolicy`): `None`, `Selective` (honour per-plugin
flags — default), or `Full` (run every registered plugin). Distinct from `Mode` and
`CI policy`.
_Avoid_: backup policy

## Decision & Execution

**Decision**:
The recorded outcome of the interception flow: `Approved`, `Denied`, `AutoApproved`,
`Blocked`, `Pruned`. The final human-or-auto verdict the audit log stores — distinct
from the scanner's `Assessment`.
_Avoid_: result, outcome, verdict (those belong to the scanner stage)

**Evaluation**:
The result of running one command through `aegis -c <command> --output json`: Aegis
assesses and decides but never executes the command.
_Avoid_: dry run, simulation

**Evaluation golden**:
The committed file that pins the `Evaluation` of a fixed command corpus in `Protect` and
`Strict`. A change to it is a change of behaviour; a cleanup never edits it.
_Avoid_: snapshot file, baseline, expected output

**Toggle**:
The global on/off switch checked at command boundaries; when off, Aegis passes commands
through unguarded.
_Avoid_: enable flag, kill switch

**CI override**:
The rule that a continuous-integration environment keeps enforcement on regardless of a
`Toggle` that is off, so an operator's local escape hatch cannot silently travel into
automation. It only ever tightens: it cannot turn enforcement off.
_Avoid_: CI mode, CI bypass, forced mode

**Effective enforcement state**:
Whether Aegis actually inspects commands right now, after resolving the `Toggle` against
the `CI override` — as opposed to what the `Toggle` alone says. `aegis status` is the
authoritative surface for it; every other surface reports it rather than deciding it.
The three states are enforcing, enforcing by `CI override`, and disabled passthrough.
_Avoid_: toggle state, effective mode, actual state

**Disabled passthrough**:
The `Effective enforcement state` in which Aegis runs commands without inspecting them.
Intentional and operator-chosen — not a failure and not a `Decision`. Nothing is
classified, confirmed, or snapshotted while it holds.
_Avoid_: bypass, off mode, unguarded mode

**Session-start notice**:
The message an agent integration emits when a session begins, reporting the
`Effective enforcement state` so a new session cannot inherit `Disabled passthrough`
unseen. Informational only: it is not a `Decision` and produces no audit entry — only
`Toggle` transitions are auditable. It travels inside the agent's own protocol envelope
and never as loose output that would corrupt it.
_Avoid_: session warning, startup banner, session audit

**Sandbox**:
The OS-level layer that restricts what an executed command may write and whether it
may reach the network. Mandatory on Linux and macOS outside `Mode::Audit`:
confinement is attempted for every executed command (outside `Mode::Audit`,
`Disabled passthrough`, and a shell session without `-c`), and unavailability
blocks rather than degrading to an unconfined run. Not a security or
confidentiality boundary; it does not promise that file reads or secrets are hidden
from the command.
_Avoid_: jail, container, confinement profile (the profile is the
`Effective confinement profile`; the Sandbox is the layer that applies it)

**Trusted ceiling**:
The upper bound on the authority any command may receive, resolved from
configuration before classification: writable roots plus network. Nothing later in
the flow may exceed it. Its default admits the workspace tree and `/tmp` with the
network off, because a mandatory `Sandbox` whose default forbids all writes cannot
run ordinary work.
_Avoid_: static profile, base profile, session profile

**Workspace**:
The directory tree a command works in, admitted by the default `Trusted ceiling`. It
is the root of the git worktree that contains the command's working directory. There
is no workspace when no worktree encloses that directory, or when the root is `/`,
the user's home, or an ancestor of the home: the default ceiling then admits only
the temporary directory.
_Avoid_: project root, repo root, cwd

**Confinement restriction**:
An optional declaration on a Rule stating how the `Trusted ceiling` narrows when that
Rule matches. It can only subtract. Targets are located by a named
program-specific extractor, never by argv position and never by `Category`
inference. A Rule that declares none is the identity — the ceiling passes through
unchanged.
Target state: 1.x.
_Avoid_: permission grant, capability, sandbox rule

**Effective confinement profile**:
The writable roots and network permission actually applied to one command: the
`Trusted ceiling` intersected with project tightening and with any outer agent
sandbox. In 1.x it is also intersected with every matched `Confinement
restriction`, and it is recorded in the `AuditEntry`, because `Sandbox status`
alone no longer says what was confined once the profile varies per command.
_Avoid_: derived profile, computed profile, final profile

**Confinement degradation**:
The state where a `Confinement restriction` was declared but its extractor resolved
no target, so the command runs under the `Trusted ceiling` instead of a narrowed
profile. Like `Recovery degradation` it must never be silent: it is visible in the
confirmation dialog, not only in the `Audit log`.
Target state: 1.x.
_Avoid_: extractor failure, profile fallback

**Sandbox status**:
The confinement path selected during command preparation (`SandboxStatus`),
recorded in every audit entry: `Active`, `NotConfigured`, `NotAttempted`, or
(for pre-0.9.0 entries only) `Unavailable`. `Active` means the confined launch path
was prepared, not that a later OS-level exec or spawn succeeded. `NotConfigured`
means the command ran in `Mode::Audit` (no Sandbox was built); `NotAttempted` means
confinement was configured but not launched, including fail-closed preparation
errors.
_Avoid_: sandbox state

**Config fault**:
An error caused by invalid or unreadable user configuration, something a user
fixes by editing `aegis.toml`, not a fault in Aegis itself. Distinguishes, for
example, a bad policy rule from a corrupted Audit log or an unreachable Docker
daemon, so the two never share a hint telling the user to fix a config file
that was never the problem.
_Avoid_: config error, invalid config

## Snapshot & Audit

**Snapshot**:
A best-effort pre-execution capture (e.g. `git stash`) produced by an applicable
`Snapshot plugin`. It preserves only the state that plugin captures at that
moment; it is not a complete backup and does not promise to reverse every later
command effect. Taking one is invisible in the captured state: the git plugin
leaves the working tree exactly as it found it.
_Avoid_: backup, checkpoint

**Snapshot plugin**:
A per-backend snapshotter (`git`, `docker`, `postgres`, `mysql`, `supabase`, `sqlite`)
that knows how to capture and restore state for its domain. Each successful run yields a
`SnapshotRecord` (`plugin` + opaque `snapshot_id`).
_Avoid_: snapshotter, driver, backend

**Git target**:
The working tree a Danger stage changes once the `cd` steps before it and its
git global options (`-C`, `--work-tree`, `--git-dir`) are applied; the git
`Snapshot plugin` captures and restores this tree. It is unresolved when Aegis
cannot determine it statically (a variable, glob, brace expansion or `~` in a
path, a missing path, a directory that is not a git repository, a `--git-dir`
that is not `<work tree>/.git`, a `--work-tree` without `--git-dir`, `GIT_DIR=`
or `GIT_WORK_TREE=` in the stage's env prefix, a launcher that changes the
directory such as `env -C`, an unlisted option read two ways, or a `cd` that is
`cd -`, `pushd`, takes an option, is `cd +N` or `cd -N` under zsh, may not have
run, hides behind `eval` or `source`, meets a set `CDPATH`, or follows an `ln` or
`mv` earlier in the line); `chdir` is followed like `cd`; no Snapshot covers an unresolved Git target
and the dialog and audit entry say so.
_Avoid_: Snapshot target (reserved for database plugins and the ratchet)

**Opportunistic directory**:
The directory a non-git Danger stage runs in after a `cd`. It gets a git Snapshot
only if it lies inside a repository the git provider covers; anywhere else the
stage behaves as if run there directly, with no Snapshot and no disclosure. A git stage has no such leniency: it needs a Git target.
_Avoid_: soft directory

**Snapshot target**:
The state a database `Snapshot plugin` captures and a Rollback restores into: a
database with its host, port, and user, or a SQLite file path. The manifest
records it when the Snapshot is taken, and Rollback restores into that recorded
target. Once trusted config enables a target, the ratchet keeps a project layer
from repointing it.
_Avoid_: destination, connection, decoy

**Snapshot store**:
The trusted directory a `Snapshot plugin` owns for reading and writing its
artifacts. A filesystem artifact must resolve beneath this directory before a
rollback or deletion may use it.
_Avoid_: snapshots dir, bundle root, snapshot root

**Snapshot artifact**:
The concrete filesystem object in a `Snapshot store` addressed by a
`snapshot_id`.
_Avoid_: dump, blob

**Path containment**:
The invariant that a resolved `Snapshot artifact` is provably beneath its
`Snapshot store`, including after symlink resolution.
_Avoid_: path validation, path sanitization

**Owner-only artifact permissions**:
The Unix invariant that a `Snapshot store` and its directory artifacts use mode
`0700`, while file `Snapshot artifact`s use mode `0600`; an unsafe store leaf
is tightened only when the current owner owns it, otherwise rejected before a
sensitive write.
_Avoid_: private snapshot, chmod security

**Human terminal**:
The terminal Aegis accepts as the channel for a human `Decision`. It is Aegis's own
controlling terminal, the answer comes from that terminal, and no process above the ones
sharing it holds a terminal. A terminal made by a process inside the run, or made under a
process that holds another terminal, is not a Human terminal, and a run whose only
terminal is not one has no terminal for the purpose of confirmation.
_Avoid_: interactive, TTY present

**Unattended destructive execution**:
The execution of a `Danger` command or an `Effect-opaque execution` for which no
human decision was taken in the current run — auto-approval by an allowlist
override, a `Policy rule`, a previously persisted always-allow, or a
`Restore-first approval`. Defined by the
missing decision, never by a missing terminal: a terminal can be present while
the command is auto-approved, and absent while a persisted approval applies.
_Avoid_: non-interactive execution, CI execution, headless run

**Restore-first approval**:
The automatic approval of a `Warn` or `Danger` command that a run without a terminal
gets outside CI, when the global setting is on. No human decides. A `Danger` command
gets a `Snapshot` attempt first. In the `strict` strength it runs only under
`Required recovery`; in the `permissive` strength it also runs without recovery, with a
loud warning. A `Warn` command runs with its `Snapshot` taken by the usual rules. A
`Block` outcome, an `Effect-opaque execution`, a command the scanner could not
analyse, a CI run and a command with an
`Irreversible external effect` keep their own result: denied without a terminal in both
strengths. A terminal an agent made is not "no terminal". Audited as `AutoApproved`
with the rationale `RestoreFirstApproval`.
_Avoid_: agent mode, auto mode (`Mode` is a different setting)

**Irreversible external effect**:
The mark on a built-in `Warn` or `Danger` rule whose effect lands outside the machine,
so a local `Snapshot` cannot undo it: the Cloud and Database rules, the git force push
and the remote branch or tag deletion, and the npm publish and unpublish. The whole
Aegis category carries it too, though those rules change Aegis' own enforcement state
rather than something external: the guard never approves its own removal. A
`Restore-first approval` never approves a marked command.
_Avoid_: remote effect, destructive rule

**Required recovery**:
The obligation to hold, before an `Unattended destructive execution` proceeds,
at least one `Snapshot`, and a `Snapshot attempt readiness` of `Ready` for the
attempt of every applicable `Snapshot plugin`. The obligation
is independent of whether any `Snapshot plugin` is available or succeeds; a
`Recovery opt-out` means recovery is not required rather than degraded. An
interactive `Danger` command is not subject to it — the human decides in the
moment and is told when no provider applies.
_Avoid_: mandatory backup, available snapshot

**Snapshot attempt readiness**:
The result of the local check of the expected artifact after one `Snapshot
plugin` attempt: `Ready` when the artifact passed the `Validation level`
reached, or when the attempt recorded that there was nothing to capture,
`Invalid` when it was found but failed a minimal check, `Unavailable` when the
artifact is missing or unreadable, its presence could not be confirmed within
the budget, or the attempt produced no `SnapshotRecord` at all. A property of the attempt, not of the artifact — an
attempt can be recorded when no artifact exists. It is not a liveness check and
proves nothing about whether a `Rollback` would succeed.
_Avoid_: snapshot verification, artifact validity, snapshot health

**Validation level**:
The depth of local checking a `Snapshot attempt readiness` result actually
reached: `PresenceOnly` when only existence, readability, and non-emptiness were
established, or `Structural` when a local tool additionally parsed the artifact.
An absent or unresponsive checking tool yields `PresenceOnly`, never `Invalid`.
_Avoid_: verification strength, check depth

**Snapshot liveness**:
Whether a recorded Snapshot can still be restored right now, as judged from its
artifact: `Present`, `Absent` when the artifact is confirmed gone,
`Inconclusive` when the check could not finish, or `Nothing captured` when the
Snapshot recorded that there was nothing to capture. Checked on demand by
`aegis snapshot verify` and by `aegis rollback` before it restores; never cached
and never part of the pre-command path. It is a property of the artifact now,
unlike `Snapshot attempt readiness`, which belongs to one attempt.
_Avoid_: snapshot health, availability, snapshot status

**No-rollback disclosure**:
The warning, shown in red at the confirmation of a `Danger` command, that the
command cannot be rolled back because no `Snapshot plugin` applies. It is shown
only when no `Recovery opt-out` is in effect, and approval then requires the
full word `yes`. The same text without colour reaches stderr and the `Audit
log`. An unresolved Git target alongside an applicable plugin is not a
no-rollback disclosure.
_Avoid_: irreversible warning, snapshot gap

**Recovery opt-out**:
The trusted, deliberate declining of `Required recovery`, from either of two
sources: `Mode::Audit`, which declines all enforcement, or a global
`SnapshotPolicy::None`, which declines recovery while enforcement continues.
Neither is a `Recovery degradation` and neither may be recorded as one; a project
config cannot introduce either, and both are visible in the `Audit log`. One
exception: a `Restore-first approval` of a `Danger` command under an opt-out still
records `no_snapshot_available` in the entry, because the setting itself judges the
missing Snapshot (`strict` denies, `permissive` runs with a warning) and the entry
must disclose it.
_Avoid_: recovery disabled, snapshot off, degraded recovery

**Recovery degradation**:
The state where `Required recovery` applies and the snapshot pass did not cover
every applicable `Snapshot plugin`. It has two reasons: no attempt reached
`Ready` at all, or some attempts did while others failed. It is distinct from a
`Recovery opt-out` and must never silently become permission to execute. It is
never recorded while `Recovery status` is `Ready`; a plugin that reported itself
inapplicable is not a failure and never produces one.
_Avoid_: snapshot warning, best-effort failure

**Recovery status**:
The post-attempt state of `Required recovery`: `Ready` when every applicable
`Snapshot plugin` reached `Snapshot attempt readiness::Ready`, or `Degraded`
when any of them did not. Both counts come from the same snapshot pass.
Execution surfaces derive their deny or `Recovery override` behavior from this
shared fact.
_Avoid_: snapshot result, recovery verdict

**Snapshot coverage**:
What one snapshot pass produced (`SnapshotCoverage`): the `SnapshotRecord`s
created, and how many `Snapshot plugin`s reported themselves applicable during
that same pass. Fewer records than applicable plugins means partial coverage.
Both numbers must come from one pass — a second applicability sample can
disagree with the first, and `Recovery status` must not rest on two samples.
_Avoid_: snapshot results, plugin coverage

**Recovery override**:
A one-time human approval to execute despite a visible `Recovery degradation`.
It cannot be persisted as an allowlist entry because it applies to the observed
failure to create a `Snapshot`, not to the command prefix.
_Avoid_: always allow, recovery bypass

**Rollback**:
Restoring the state captured by a previous `Snapshot`, addressed by its
`snapshot_id` or chosen by `aegis rollback --last` from the `Command location`.
It restores captured state; it is not a general undo of the command that ran
afterward.
_Avoid_: undo, revert

**Command location**:
The recorded `cwd` and Git target that tie an `AuditEntry` to a place. Every new
entry records its `cwd`; a git `Snapshot` also records its Git target. A
`Snapshot` is bound to the current location when its Git target is the
repository top level there, or its sqlite file lies beneath it; docker and
database `Snapshot`s are never bound.
_Avoid_: working directory (for the recorded field), project

**Unavailable working directory**:
The state where Aegis cannot determine the directory a command runs in: the process
`current_dir()` failed and no explicit `cwd` was given. Aegis never replaces it with
`.`. Snapshot, allowlist scope and Approve-always all treat it as unknown.

**Snapshot ledger**:
The single reading of the `Audit log` that answers which `Snapshot`s exist, which
were pruned, and which record a `snapshot_id` resolves to.
_Avoid_: snapshot index, snapshot history

**Audit log**:
The append-only JSONL record at `~/.aegis/audit.jsonl`. One `AuditEntry` per line;
never rewritten. The format is part of the public contract.
_Avoid_: history, journal

**Audit directory**:
A directory Aegis creates while materializing the configured `Audit log` path.
A pre-existing parent remains a caller-owned container, not an Audit directory.
_Avoid_: audit parent, log folder

**Audit artifact**:
An owner-only filesystem object used by the audit subsystem: the active `Audit
log`, its lock file, a rotated segment, or the managed gzip rotation staging
object.
_Avoid_: audit file, log artifact

**Audit integrity chain**:
The optional unkeyed SHA-256 link between consecutive `AuditEntry` values and
rotated segments (`ChainSha256`). It detects corruption and inconsistent edits,
but has no keyed or external anchor and therefore does not prove adversarial
tamper-evidence against an actor who can rewrite the whole local log.
_Avoid_: tamper-evident log, tamper-proof audit

**AuditEntry**:
One JSONL line in the audit log — the structured record of a single intercepted command,
its `Decision`, and its `Sandbox status`.
_Avoid_: log line, event

**Diagnostic stream**:
The ephemeral `tracing` output the binary writes to stderr for the operator, covering
plugin failures, degraded paths, and migration notices. It is not persisted, not
machine-readable, and not a contract. Its events, levels, and wording may change at any
time. Only the `AEGIS_LOG` switch and a few named message constants are contractual.
It never substitutes for the `Audit log`, which is persisted and _is_ a public contract.
_Avoid_: log, logging, debug log, telemetry

## Surfaces

**Wrapper / `$SHELL` proxy**:
The aegis binary acting as the user's `$SHELL`, intercepting commands launched via
`$SHELL -c`. The shell-level surface, distinct from a per-agent `Hook`.
_Avoid_: shim (reserve "shim"/"hook" for per-agent routing)

**Hook**:
A per-agent shim (`claude-code.sh`, the Codex hook) that routes a tool call through
Aegis. Must fail **closed** (deny) on missing dependencies or invalid input. A
panic or abnormal termination of the Hook is contained as a deny — see
**Contained Hook Panic**.
_Avoid_: wrapper, plugin (reserve "wrapper" for the shell `$SHELL` proxy itself)

**Claude Code plugin**:
The package Claude Code installs from a plugin catalog to register the Aegis `Hook`s and the `/aegis:rollback` slash command. It does not ship the aegis binary; while enforcement is on and the binary is not on `PATH`, the `Hook` it registers denies every Bash call. It registers that `Hook` only when it is both enabled in `enabledPlugins` and installed in `~/.claude/plugins/installed_plugins.json`. Always write the full name: the bare word "plugin" also names a Snapshot provider.
_Avoid_: plugin (alone), extension, integration

**Contained Hook Panic**:
A panic or abnormal termination of the `Hook` that is converted into the ordinary
deny response instead of dying silently, so the agent never mistakes a crash for
permission to run the command. Two layers provide it: an in-process unwind guard
at the `Hook` boundary (fixed, detail-free deny reason) and the installed per-agent
`Hook` script, which survives the binary's death and denies on a non-zero exit
status. External SIGKILL, an OOM-kill of the agent process itself, and a corrupted
`Hook` script are not covered.
_Avoid_: crash handling, panic recovery (reserve "recovery" for snapshot rollback)

**Execution renderer**:
The seam between one transport's shared execution steps (Snapshot, recovery gate,
Sandbox, Audit, spawn) and how it shows a dialog or writes a warning or error
(`ExecutionRenderer` trait). `TerminalRenderer` draws on the real terminal;
`TestRenderer` records calls instead, for assertions. Lives in `crates/aegis-tui`
so `Wrapper` and `Watch` can share one implementation without depending on each
other.
_Avoid_: adapter (reserved for `Adapter qualification`, a per-language code
adapter — a different domain), surface (this file's `## Surfaces` are
Wrapper/Hook, not this seam)

## Release automation

**Tag admission check**:
The set of conditions a commit must already satisfy before a pushed `v*` tag is
allowed to produce any release artifact: the commit is reachable from `main`,
the workspace passes formatting, lint, tests, the CVE audit and the dependency
policy check, and `CHANGELOG.md` carries a non-empty section for the version.
It answers "may this commit be published at all", and is evaluated afresh at
tag time rather than inherited from the commit's earlier history. It is not the
1.0 release gate, which is milestone membership and lives in the issue tracker.
_Avoid_: release gate, quality gate, publish gate, CI gate

**Merge admission check**:
The combined result of every CI job for one commit. It decides whether a pull
request may land on `main`, and on a push to `main` it records that the landed
commit itself passed every job, including every `Heavy job`. A `Heavy job` that
was skipped counts as a failure whenever heavy jobs were due. The
`Tag admission check` relies on it: reachability from `main` means the commit
passed the Merge admission check.
_Avoid_: aggregate job, required check, CI gate, all-green

**Heavy job**:
A CI job too slow or costly to run on every pull request (macOS builds, the
cross-build matrix, the performance baseline, live installer and live Snapshot
tests, fuzzing). It runs for every commit bound for or landed on `main`, on the
weekly schedule, and on manual runs; it is skipped only for pull requests into
other branches.
_Avoid_: slow job, optional job

**Finding ID**:
The `C<n>`/`H<n>`/`M<n>`/`P3-<n>` identifiers assigned by the 2026-06-23
security audit and the 2026-06-24 crash-test of `aegis 0.5.9`. The letter is
the reviewer's original severity judgement, not a release verdict: `C` critical,
`H` high, `M` medium, `P3` low/informational. A trailing letter splits one
finding into independently closable parts (`H7a`/`H7b`); a trailing `.<n>`
names an implementation slice of one finding (`M5.3` is the third slice of
`M5`, not a separate finding). This namespace is frozen: no new finding ID is
minted, and new work cites its GitHub issue number instead. The historical
registry that once explained each ID now lives at the permalink
https://github.com/IliasAlmerekov/aegis-shellguard/blob/500aaf5a808b5083ec8b9bdb85f76c398c646302/TASKS.md.
_Avoid_: task ID, audit ID

**Roadmap milestone ID**:
The `Phase <n>` and `L<n>` identifiers found in old commits and issues,
a namespace disjoint from `Finding ID` — neither ever reuses the other's letter
or number (`CONVENTION.md` §11). Also frozen: no new phase or `L<n>` is minted,
and new work cites its GitHub issue number instead.
_Avoid_: phase ID, milestone number

## Update notice

**Installation channel**:
The distribution Aegis was installed from and should check for a newer release
on (`Channel::Npm` in v1). Stored in `Update state`, never inferred
from how the running binary happens to be invoked.
_Avoid_: distribution channel, package source

**Removal channel**:
The channel whose binary-removal command `aegis uninstall` prints. It comes from
the canonical path of the running binary, or from an explicit `--channel`. It is
a hint for the operator, not proof of package ownership, and is never written to
`Update state`. `aegis uninstall` prints the command and never runs a package
manager.
_Avoid_: Installation channel, uninstall channel

**Update check**:
One request to the installation channel's registry for its `latest` version,
made only with consent and bounded in time and response size. Never confused
with `aegis update check`, the CLI command that runs one on demand regardless
of consent: an explicit invocation is its own
authorization.
_Avoid_: version check, registry poll

**Update state**:
The consent, selected `Installation channel`, cached latest version, and
notice-throttling timestamps persisted at `~/.aegis/update.json`, global and
never read from a project `.aegis.toml` layer. A project must not be
able to turn on an outbound request on a developer's machine.
_Avoid_: update config, update cache

**Update notice**:
The one-line "a newer version is available" message printed to stderr by the
`$SHELL proxy`'s text path, gated to an interactive TTY, non-CI, and at most
once per day per distinct available version. Never printed by `Watch`, JSON
output, or a `Hook`; never triggers a self-update or runs `npm`.
_Avoid_: update prompt, version banner
