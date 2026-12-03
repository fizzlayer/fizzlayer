# Fizzlayer Gateway guides

Fizzlayer Gateway is one MCP URL between your AI agents and the MCP servers they use. Every tool call is checked against your rules first: **Allow** runs it, **Block** stops it, and **Ask first** holds it until you approve. If a server changes a tool's description, the gateway hides that tool until you look at the new text.

Start here:

1. [Getting started](getting-started.md): create an account and a gateway, add a server, and make your first tool call.
2. [Connecting clients](clients.md): Claude Code, Claude, Cursor, VS Code, Codex, Gemini CLI, Hermes Agent, and any other MCP client.
3. [Rules and tool pinning](rules.md): Allow, Block, Ask first, the defaults for new servers and tools, and what happens when a tool changes.
4. [Phone approvals](phone-approvals.md): get a phone call when an agent wants to run an Ask first tool.
5. [Self-hosting the gateway](self-hosting.md): run the gateway with Docker, on its own or linked to an account.
6. [Gateway command-line tools](cli.md): `fizz-agent`, `fizz-config`, and `fizz-guard`.

More detail:

- The website's [gateway docs](https://fizzlayer.com/docs) cover the same ground plus the full control-plane API. Their source is `app/content/docs/gateway/`.
- [gateway/README.md](../../gateway/README.md) describes the data plane in this repository: agentgateway, `fizz-guard`, and the config tools.
- [public/openapi.json](../../public/openapi.json) describes the `/api/gateway` routes.

The `fizz` command in the [CLI guide](../CLI.md) is the Sensors device CLI. It is not part of the gateway.
