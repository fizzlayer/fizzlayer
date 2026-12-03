# Contributing

Thanks for helping with Fizzlayer. This page covers how a change gets in. The coding rules are in [CODE_QUALITY.md](CODE_QUALITY.md).

## Keep pull requests small

Every pull request has at most **500 changed lines** (added plus deleted) and at most **12 files**. CI enforces this with `scripts/check-pr-size.sh`, and it applies to everyone, people and AI agents alike.

- Lockfiles and the pages that `scripts/build-spa.sh` pre-renders are marked `linguist-generated` in `.gitattributes` and don't count. Add a path there only when a tool writes it and CI checks that it is up to date.
- When a change is bigger, split it into a series of pull requests that each build and pass tests on their own. Typical seams: a refactor with no behavior change first, then the behavior change; one module or one crate per pull request; a new migration on its own.
- When one pull request depends on another, open it against the other's branch and say so in the description.
- Don't mix a repository-wide reformat with a behavior change.

Check the size before you push:

```sh
git fetch origin main
bash scripts/check-pr-size.sh origin/main
```

## Before you open a pull request

Run the checks for the parts you changed. The full list is in [CODE_QUALITY.md](CODE_QUALITY.md#what-ci-runs).

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
(cd app && gleam format --check && gleam test)
```

- A behavior change ships with a test in the same pull request.
- Never edit a migration that has shipped. Add a new one in `supabase/migrations/`.
- Describe the change in plain language: what someone saw before, what they see after, and how you tested it.

## Reporting a security issue

Please don't open a public issue for a vulnerability. Use GitHub's private vulnerability reporting on this repository instead.

## License

By contributing, you agree that your contribution is licensed under the Apache License 2.0, the same as the rest of the project.
