# Instructions for AI agents

These rules apply to every agent working in this repository. People follow the same rules in [CONTRIBUTING.md](CONTRIBUTING.md).

- **Pull request size:** at most 500 changed lines and 12 files per pull request, not counting the generated paths in `.gitattributes`. CI fails anything larger (`scripts/check-pr-size.sh`). Plan large work as a series of small pull requests from the start, and run `bash scripts/check-pr-size.sh origin/main` before pushing.
- **Code rules:** follow [CODE_QUALITY.md](CODE_QUALITY.md). Run its checks for the packages you touch before pushing.
- **Migrations:** never edit an applied file in `supabase/migrations/`. Add a forward migration.
- **Releases and production:** don't merge to `main`, deploy, or change the live Supabase or Vercel projects unless a maintainer asks for that specific change.
- **Rust toolchain:** 1.94.0 (`rust-toolchain.toml`). Don't use standard-library APIs newer than that.
