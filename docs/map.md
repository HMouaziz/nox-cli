# Nox Repo Map

This map is generated locally and kept in the repo for quick visual context.

## Generate

```powershell
scripts\generate-map.ps1
```

Outputs are written to `docs/map/`.

## Workspace Dependencies

![Workspace dependency graph](map/workspace.svg)

## Crate Module Maps

Each crate has a module dependency graph.

- `docs/map/crates/nox.svg`
- `docs/map/crates/nox-worktree.svg`
- `docs/map/crates/nox-core.svg`
- `docs/map/crates/noxd.svg`

Note: the current workspace members are defined in `Cargo.toml`. Only those crates
appear in the generated graphs.

If a crate graph is missing, re-run the generator and check warnings.
