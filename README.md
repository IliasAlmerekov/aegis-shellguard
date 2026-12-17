<div align="center">

# Aegis

**Roll back what your AI agent broke.**

[![CI](https://github.com/IliasAlmerekov/aegis-shellguard/actions/workflows/ci.yml/badge.svg)](https://github.com/IliasAlmerekov/aegis-shellguard/actions/workflows/ci.yml)
[![license](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

</div>

Claude Code and Codex run shell commands on your computer. One wrong `rm -rf`
or `git reset --hard` deletes your work, and the agent's own checkpoints do not
track files changed by shell commands.

Aegis checks every command before it runs. Safe commands such as `ls` or
`cargo test` run at once. A destructive command stops and waits for you, and
Aegis tries to save a Snapshot of your project first. If the command still
breaks something and the Snapshot was saved, `aegis rollback --last` brings
the files back.

![Aegis asks before rm -rf src runs, then aegis rollback --last restores the deleted files](src/assets/rollback.gif)

## Install

```bash
npm i -g @iliasalmerekov/aegis
```

Then add the plugin inside Claude Code:

```text
/plugin marketplace add IliasAlmerekov/aegis-shellguard
/plugin install aegis@aegis-shellguard
```

Aegis runs on Linux, macOS, and WSL2. There is no native Windows build, and
PowerShell and `cmd.exe` are not supported. Homebrew, Codex, other agents, and uninstall are in the
[install guide](docs/install.md).

## What Aegis does

- Pauses recognized destructive commands, such as `rm -rf`,
  `git reset --hard`, `git push --force`, or `DROP TABLE`, until you approve
  or deny them.
- Saves a git Snapshot of tracked and untracked files before a command that
  can destroy local work, such as `rm -rf` or `git reset --hard`, runs. Docker and database Snapshots (PostgreSQL, MySQL, SQLite, Supabase)
  are opt-in.
- Writes every decision to a local Audit log, `~/.aegis/audit.jsonl`.
- Fails closed: if Aegis crashes or its binary is missing, the agent's
  commands are denied, not run unchecked.
- Classifies a typical safe command in about 2.6 µs
  ([performance baseline](docs/performance-baseline.md)).

## What Aegis does not do

- It does not guarantee a Snapshot. For a `Danger` command that you confirm,
  the Snapshot is best-effort: if Aegis cannot save one, the command still runs.
- It does not save gitignored files such as `.env` or `node_modules`.
- It cannot undo what leaves your machine, such as a `git push --force` to a
  remote.
- It recognizes commands by known patterns. It misses obfuscated or encoded
  commands and commands built at runtime, such as `eval "$(...)"`.
- It does not read the scripts a command runs, such as `sh ./cleanup.sh`, so
  it requires a Snapshot before such a script runs.
- It is not a confidentiality boundary and not a privilege boundary: it does
  not hide your files or secrets from a command, and it does not stop code
  that already runs as you.

The full list of limits is in [how it works](docs/how-it-works.md) and the
[threat model](docs/threat-model.md).

## Security

If Aegis lets a dangerous command through, report it privately as described
in [SECURITY.md](SECURITY.md), not in a public issue. Fixed bypasses are
published as
[security advisories](https://github.com/IliasAlmerekov/aegis-shellguard/security/advisories).

## Docs

| Document | Description |
|----------|-------------|
| [Install guide](docs/install.md) | Every install channel, agent hooks, uninstall |
| [How it works](docs/how-it-works.md) | Risk levels, Snapshots, the Sandbox, limits |
| [Threat model](docs/threat-model.md) | Security scope and assumptions |
| [Config schema](docs/config-schema.md) | `config.toml` and `.aegis.toml` reference |
| [Platform support](docs/platform-support.md) | Linux, macOS, WSL2 details |
| [Troubleshooting](docs/troubleshooting.md) | Install, hook, and integrity problems |
| [Architecture](ARCHITECTURE.md) | Crate map and the fail-closed rule |
| [Release readiness](docs/release-readiness.md) | Release-verification evidence |

MIT licensed. Questions and ideas go to
[Discussions](https://github.com/IliasAlmerekov/aegis-shellguard/discussions).
