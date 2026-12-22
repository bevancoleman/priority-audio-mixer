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

CI also runs these, and they are quick to run yourself:

```sh
typos                                   # spelling; cargo install typos-cli
cargo machete --with-metadata crates    # unused dependencies; cargo install cargo-machete
shellcheck scripts/*.sh
actionlint                              # the workflows
npx jscpd@5.4.4 crates scripts --config .jscpd.json   # copy-and-paste detection
```

The window has its own workspace and checks, in `crates/pam-gui` (`cargo clippy --locked --all-targets` and `cargo test --locked`), and `qmllint` on its QML (see the `gui` job in `.github/workflows/ci.yml` for the exact options). Clippy runs with `all` and `pedantic` plus a short list of extra lints, set in `[workspace.lints]` in the root `Cargo.toml` and repeated in `crates/pam-gui/Cargo.toml`; keep the two lists the same. Duplication fails the build above 1% (it is at 0.18%, all in tests); coverage only reports, in the job summary.

## Screenshots

The pictures in `docs/images` are taken by `scripts/screenshots/run.sh`, not by hand. It runs the daemon and the window on a private session bus with stand-in apps, so nothing real is touched and no screen is needed. It uses Plasma's Qt theme (`plasma-integration`) with a fixed Breeze light setup (Noto Sans 10 pt, with an 8 pt small size), so the pictures look like the real app and not the same on every machine. Build `pamd`, `pamctl` and `pam-gui` first, run it after changing a page, and commit the new pictures with the change.

## Dependencies

Declare versions once in `[workspace.dependencies]` in the root `Cargo.toml`. Dependabot opens update pull requests weekly. Patch and minor updates auto-merge when CI passes. Majors, `cxx-qt*` and `pipewire*` need review.

## Reporting security issues

Do not open a public issue. See [SECURITY.md](SECURITY.md).
