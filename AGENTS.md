# AGENTS.md

Instructions for coding agents working in this repository. Canonical architecture
reference: [ARCHITECTURE.md](ARCHITECTURE.md).

## Product

Asteria renders astronomical star charts: it computes sky positions from catalogs
(`asteria-core`), rasterizes/vectorizes them (`asteria-render`), shows them in a GUI
(`asteria-app`) and exports them headlessly (`asteria-cli`). Architectural boundaries:
core has no rendering or I/O dependencies; render depends only on core; app and cli are
the two consumers. Do not add workspace members or cross-dependencies.

## Development environment

- Development happens on Linux; Windows 11 is the manual QA target.
- Rust stable toolchain; `rustfmt.toml` and `clippy.toml` are authoritative for style.
- Toolchain policy: CI validates latest stable. The declared MSRV (1.85) is below
  the egui 0.38 stack's declared `rust-version = 1.95`. Do not change `rust-version`
  or downgrade/upgrade dependencies over it.

## Standard commands

```sh
cargo fmt --all
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Run the full battery before handing work to the operator. CLI integration tests use the
committed catalogs under `data/catalogs/` and are offline by design.

## Cross-platform

Code must compile and behave identically on Linux, macOS and Windows. Build paths with
`std::path`, never string concatenation. Platform-specific code must be `cfg`-isolated
(currently one site: the app's config directory). Tests must not assume Unix-only
semantics (paths, permissions, line endings).

## Git conventions

- Work on a dedicated branch per task (`chore/…`, `feat/…`, `fix/…`), never on `main`
  or `develop`.
- Atomic commits: one logical change per commit, conventional prefixes
  (`feat:`, `fix:`, `docs:`, `chore:`, `test:`, `ci:`). No empty commits.
- Open descriptive draft pull requests targeting `develop`, using
  `.github/pull_request_template.md`.
- Manual QA, merging and releases are operator-controlled. Agents never merge PRs,
  never push to protected branches, never publish releases or tags.

## Prohibited without explicit operator authorization

- Speculative refactoring, large-file restructuring, astronomical data restructuring,
  `unsafe` changes, new shared or laboratory crates, additional repositories.
- Destructive Git operations: force-push, `reset --hard`, `clean`, history rewrites,
  tag or branch deletion.
- Dependency additions or upgrades unrelated to the current task.

## Reporting

Report actual command output and test counts; never present planned or unverified
checks as results. State omissions, blockers and risks explicitly.
