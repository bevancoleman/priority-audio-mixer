# Contributing

Read [`docs/design.md`](docs/design.md) first. It is the design of record. Changing behavior means changing the design in the same pull request.

## Workflow

1. Fork or branch from `main`. `main` is protected: all changes arrive by pull request and need the `ci-success` check.
2. Use a [Conventional Commit](https://www.conventionalcommits.org/) as the **pull request title** (`feat: ...`, `fix: ...`, `docs: ...`, `feat!: ...` for breaking changes). Pull requests are squash-merged, so the title becomes the commit and drives the changelog and version bump.
3. Keep the engine pure. `crates/pam-engine` must not depend on PipeWire, D-Bus, portal or Qt types.
4. Every lifecycle scenario in the design (A1 to F2) gets a test whose name carries the scenario ID.

## Checks to run locally

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked
cargo test --workspace --locked
cargo deny check        # cargo install cargo-deny
```

## Dependencies

Declare versions once in `[workspace.dependencies]` in the root `Cargo.toml`. Dependabot opens update pull requests weekly. Patch and minor updates auto-merge when CI passes. Majors, `cxx-qt*` and `pipewire*` need review.

## Reporting security issues

Do not open a public issue. See [SECURITY.md](SECURITY.md).
