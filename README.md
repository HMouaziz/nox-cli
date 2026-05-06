# nox

`nox` is a local developer workflow CLI for creating isolated git sessions and running parallel work safely.

## Install

### Windows Installer

Download the Windows installer artifact from the `nox-cli` release or CI
artifact named `nox-windows-x86_64-installer`.

Preferred team install path:

```powershell
nox-windows-x86_64-setup-v0.14.1.exe
```

Double-click the setup executable. It installs `nox.exe` to:

```powershell
%LOCALAPPDATA%\nox\bin
```

The installer prepends that directory to the user `PATH`. Open a new terminal
after installation, then verify:

```powershell
nox --version
nox -v
nox session --help
```

Scriptable install fallback:

```powershell
Expand-Archive .\nox-windows-x86_64-installer-v0.14.1.zip -DestinationPath .\nox-installer
powershell -ExecutionPolicy Bypass -File .\nox-installer\install-nox.ps1
```

Upgrade by running the newest setup executable again. Uninstall with the ZIP
fallback script:

```powershell
powershell -ExecutionPolicy Bypass -File .\nox-installer\uninstall-nox.ps1 -RemovePath
```

### Developer Install

From a source checkout:

```powershell
scripts\cargo.cmd install --path crates/nox --force
```

Verify install:

```powershell
nox --version
nox --help
nox session --help
```

## Distribution Release Gates

The supported release identity for downloadable artifacts is the `nox` package
at `crates/nox/Cargo.toml`. Workspace release metadata is validated before
publishing, and the master release workflow must keep these gates:

- release metadata validation
- duplicate tag/version guard
- SDD file exclusion from exported source
- release metadata/provenance file generation
- release artifact preparation and upload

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

Start activity contract (exact plain line shape):
`stage=<resolver|worktree|bootstrap_plan|bootstrap_run> status=<running|done|failed|skipped> duration_ms=<n>`

Rules:
- key order is fixed exactly as shown
- `duration_ms=0` when `status=running`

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

Recover existing branch with prior inactive session state:

```powershell
nox session start --branch feat-123 --recover
```

Resume existing active session id:

```powershell
nox session start --id feat-123 --resume
```

External worktree root precedence:
- `--worktree-root`
- repo config `.nox/session.yaml`
- global config `~/.config/nox/config.toml`
- default `<repo-parent>/.nox-worktrees/<repo-name>/`

Supported repo-local configuration path:

```powershell
nox session worktree-root --path C:\worktrees\my-repo
nox session worktree-root --path .test-root
nox session worktree-root
nox session worktree-root --reset
```

This writes `worktree_root` into the repo config at `.nox/session.yaml` and
feeds the existing precedence contract used by `nox session start`.

Worktree-root command behavior:
- `--path` accepts absolute paths or paths relative to the current directory
- no args prints the effective worktree root and source
- `--reset` removes the repo-local override and falls back through the precedence chain

Precedence still applies after configuration:
- `nox session start --worktree-root <path>` overrides the persisted repo setting
- if repo config has no `worktree_root`, nox falls back to global config, then default

Canonical worktree path:
- `<worktree-root>/<session_id>/worktree`

Post-create navigation:
- in human-rich mode, successful `nox session start` prints one helper line:
- `cd (nox session path --id <session-id>)`
- branch-targeted navigation avoids remembering generated ids:
  `cd (nox session path --branch <branch>)`
- plain mode does not print this helper line
- `--open-shell` remains optional and secondary to the printed helper line

Common existing-branch behavior:
- existing branch + no active binding + no prior session state -> create path (no `--recover` required)
- existing branch + prior inactive session state -> blocked until explicit `--recover`
- active binding -> blocked; use `--resume --id <session_id>`

## Session Doctor

Run doctor:

```powershell
nox --plain session doctor --id feat-123
```

Plain output lines:
- `doctor_schema_version=1`
- `session_id=<id>`
- `check=<session_binding|worktree_path|git_worktree_integrity|toolchain|env_source_of_truth|env_marker|state_integrity> status=<pass|warn|fail> detail=<message>`

Check line ordering is deterministic and fixed to:
1. `session_binding`
2. `worktree_path`
3. `git_worktree_integrity`
4. `toolchain`
5. `env_source_of_truth`
6. `env_marker`
7. `state_integrity`

Doctor exit semantics:

| Result | Exit code |
|---|---|
| all checks `pass` | `0` |
| one or more `warn` and no `fail` | `0` |
| one or more `fail` | `1` |

## Session Config

Generate the basic bootstrap config without manual editing:

```powershell
nox session wizard
```

Wizard basic path:
- prompts only for env/bootstrap setup fields
- explains that the optional secrets copy command runs first inside each session worktree
- explains that dependency install runs after the secrets copy step
- writes `.nox/session.yaml` deterministically
- updates the supported bootstrap surface in place for the current repo
- does not configure worktree directory; use `nox session worktree-root` for that

Example generated config:

```yaml
secrets_copy:
  command: "copy-secrets.cmd"
dependency_install:
  command: "pnpm install"
install_strategy: "if-missing"
```

Optional bootstrap config lives at `.nox/session.yaml` in the target repo:

```yaml
secrets_copy:
  command: "echo no-secrets-step"
dependency_install:
  command: "echo no-deps-step"
install_strategy: "if-missing"
```

Install strategy values:
- `never`: never run dependency install
- `if-missing`: run only if `node_modules` is missing
- `always`: always run dependency install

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
