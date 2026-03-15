# nox

`nox` is a local developer workflow CLI for creating isolated git sessions and running parallel work safely.

## Install

```powershell
scripts\cargo.cmd install --path crates/nox --force
```

Verify install:

```powershell
nox --help
nox session --help
```

## Quick Start

From inside a git repository:

```powershell
nox session start
```

Expected behavior:
- infers repo root from current directory
- generates a session id automatically
- creates session branch + worktree

List active sessions for the current repo:

```powershell
nox session status
```

## Output Modes

`nox` supports two output modes:
- human-rich (default in interactive terminal)
- plain-deterministic (script/CI-safe)

Force plain deterministic mode:

```powershell
nox --plain session status
```

Or use:

```powershell
nox --no-color session status
```

Plain deterministic mode guarantees line-based stable output contracts and disables rich table/progress rendering.

Progress behavior by mode:
- human-rich: scoped progress messages for bootstrap and pipeline stages
- plain-deterministic: line-based summaries in exact shape  
  `scope=<bootstrap|pipeline> unit=<step_or_stage> status=<running|done|failed|timed_out> duration_ms=<n>`

## Session Lifecycle

Start a session with inferred defaults:

```powershell
nox session start
```

Start a session with explicit repo/id:

```powershell
nox session start --id feat-123 --repo C:\path\to\repo
```

Check one session in detail:

```powershell
nox session status --id feat-123 --repo C:\path\to\repo
```

List active sessions in the current repo:

```powershell
nox session status
```

Quit session and keep branch (default):

```powershell
nox session quit --id feat-123 --repo C:\path\to\repo
```

Quit session and delete session branch:

```powershell
nox session quit --id feat-123 --repo C:\path\to\repo --delete-branch
```

## Session Config

Optional bootstrap config lives at `.nox/session.yaml` in the target repo:

```yaml
secrets_copy:
  command: "echo no-secrets-step"
dependency_install:
  command: "echo no-deps-step"
```

Bootstrap default behavior when config is absent:
- if `.nox/session.yaml` does not exist, session start runs zero bootstrap steps
- start output includes `bootstrap_status=skipped bootstrap_steps=0`
- session state remains `active` with empty `bootstrap_steps`

Fail-fast behavior:
- required bootstrap steps run in locked order: `secrets_copy` then `dependency_install`
- first non-zero exit (or timeout) stops remaining required steps
- session state is written as `failed` with deterministic remediation text

Gitignored handoff caveat on quit:
- nox applies allowlisted handoff before worktree cleanup
- if handoff has a conflict, cleanup is aborted and session state is set to `failed`
- resolve the conflict, then rerun `nox session quit --id <session_id>`

## Troubleshooting

### Windows: `.git` ACL / `index.lock` / worktree errors

If you see errors like:
- `fatal: could not create directory of '.git/worktrees/...': Permission denied`
- `Access is denied` under `.git`
- `ACCESS DENIED` creating `.git\index.lock`

Run:

```powershell
scripts\check-git-acl.ps1
scripts\fix-git-acl.ps1
```

Then verify:

```powershell
git worktree add --detach .nox\runs\acl-repro\worktree
```

Re-check ACL state after remediation:

```powershell
scripts\check-git-acl.ps1
```

If ACLs keep returning, capture the process with ProcMon:
- `Operation` = `SetSecurityFile`
- `Path` contains `\MyRepositories\nox\.git`
- `Result` = `SUCCESS`
