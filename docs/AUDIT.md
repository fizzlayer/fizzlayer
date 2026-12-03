# Code quality and security audit — 2026-12-03

This is the task list from the December audit of the whole repository: the Rust API and self-host server, the gateway and `fizz-guard`, the worker, the CLI, the Gleam app, the SQL migrations, the Home Assistant integration, CI, and the docs. It builds on [SECURITY_AUDIT.md](SECURITY_AUDIT.md) (October) rather than repeating it.

Each item is fixed in its own pull request, inside the 500-line, 12-file limit (#77). Tick an item when its pull request merges, and link the pull request.

## Security

Security findings are not listed here while the fix is unreleased, because this repository is public and the hosted gateway is running. An item is added to this section, with its pull request, once the fix is merged and deployed. To report a vulnerability, use GitHub's private vulnerability reporting on this repository.

| Severity | Area | Fix | State |
| --- | --- | --- | --- |
| High | App sign-in | Ask before signing in with an emailed link (#78) | Open |

## Lint and static analysis

- [ ] Give the `gateway` crate `rust-version = "1.94"` and the same `[lints]` table as the other three crates, and run rustfmt, Clippy and `cargo deny` on it in `lint.yml`.
- [ ] Pin the gateway workflow's toolchain instead of `stable`.
- [ ] Run the worker's and the gateway's tests, and `cargo audit` on their lockfiles, in `security.yml`.
- [ ] Fail the Gleam build on warnings (`gleam build --warnings-as-errors`).
- [ ] Run the Home Assistant tests in CI, and pin the HACS and hassfest actions to commit hashes.
- [ ] Pin every third-party action in `docker-publish.yml` to a commit hash, move `packages: write` from the workflow to the publishing job, and pin `cargo-zigbuild` in the CLI release.
- [ ] Turn on the lints listed under "Intentionally not failing the build yet" in [CODE_QUALITY.md](../CODE_QUALITY.md). Open pull requests #36 to #43 cover most of these; rebase them onto `main` rather than redoing them.

## Robustness

- [ ] Worker: require MQTT `CONNECT` within a deadline, close idle connections by the client's keep-alive, and cap WebSocket message and frame sizes before authentication.
- [ ] Worker: re-check a live subscriber's credentials while the socket stays open.
- [ ] Self-host server and gateway API: stop reading a request body once it passes the size limit, and time out slow request headers.
- [ ] Gateway database: use a connection pool with a statement timeout instead of one shared connection.
- [ ] Replace the remaining `unwrap` and `panic!` calls in library code (`phone.rs`, `voice.rs`, `call_phones.rs`, `pin.rs`) with errors.

## Dead code

Remove, after checking each has no caller:

- Rust: `notify::approval_from_keypress` and its constants and test; the Home Assistant `redirect_url`; `MESSAGE_CHANNELS_ON_ALL_PLANS`; `memory.rs` `insert_trusted_server` and `set_quota`; test-only items in `limits.rs` that sit outside `#[cfg(test)]`.
- Gleam: `route.preview_path`, `browser.page_origin`, `ui.choices`, `ui.choice`, `ui.steps`, `ui.list`, `ui.list_row`, `site.feature_grid`, `site.feature`, `site.band`, `api.github_enabled`.
- Assets that no page references: `landing.js`, `landing.css`, `docs.css`, `og-gateway.svg`, `fizz-logo-120.png`, the demo video with its poster and captions, and `og.png` with `tools/og/` if nothing links them.

## Duplication

- [ ] One public-address check shared by webhooks, server discovery and gateway upstreams.
- [ ] One UUID validator and one constant-time compare instead of five each.
- [ ] One JSON response builder and one error-code mapping for `mcp.rs` and `voice.rs`.
- [ ] Plan names and prices defined once (they appear in six places).
- [ ] Redirects defined once for `vercel.json` and `serve.rs`, or a test that checks they match.
- [ ] Gleam: one `providers_decoder` and one `link_body`.
- [ ] The shared socket protocol as a real crate instead of a `#[path]` include (#35).

## Gleam structure

- [ ] Split `app/src/gateway.gleam` (about 3,400 lines) by domain.
- [ ] Replace stringly write kinds and `#(Int, String)` HTTP results with types.
- [ ] Remove `let assert` from `prerender.gleam` and qualify imported functions, as the Gleam conventions ask.

## Tests

- [ ] Test `fizz-guard`'s decision function, and the gateway admin and JWT paths.
- [ ] Add tests for the stream, phone and agent routes.
- [ ] Split `fizz_spa_test.gleam` by page and table-drive the copy tests.
- [ ] Share the mock HTTP servers and probe helpers between test modules.

## Documentation

- [ ] Gateway getting started: create a gateway, add a server, connect a client.
- [ ] Connecting Claude Desktop and other MCP clients.
- [ ] Rules: Allow, Block and Ask first, and how new tools are treated.
- [ ] Phone approvals.
- [ ] Self-hosting the gateway.
- [ ] `fizz-agent` CLI reference.
- [ ] Make the README, pricing and docs agree on whether the gateway is hosted; update `app/README.md`, `docs/PRODUCT_PLAN.md` and the stale Gleam and asset notes in `CODE_QUALITY.md`; remove links to `/app.html`.
