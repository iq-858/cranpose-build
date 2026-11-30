# Contribute to Cranpose Build

This repository accepts pull requests from forks. [AGENTS.md](AGENTS.md) holds the repository rules.

## Setup

The workspace requires stable Rust with `rustfmt` and `clippy`.

```console
git clone https://github.com/samoylenkodmitry/cranpose-build.git
cd cranpose-build
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
```

## Rules

- The workspace forbids `unsafe` code and denies `clippy::unwrap_used`.
- Integration tests live under `tests/`.
- Commands preserve application source files and release configuration.
- Platform code keeps target support explicit.
- Pull requests must pass [.github/workflows/build.yml](.github/workflows/build.yml).
- Each pull request addresses one issue or fix.

## Pull request process

1. A large change starts with a comment on an open issue or a new issue.
2. The contributor creates a branch from `main` in a fork.
3. The contributor runs the workspace checks listed under Setup.
4. The contributor opens a pull request against `main` and links the tracked issue.
5. GitHub Actions runs the test and build jobs in [.github/workflows/build.yml](.github/workflows/build.yml) on the pull request.
