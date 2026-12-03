# Connecting clients

Any MCP client that speaks streamable HTTP and can send a header can use Fizzlayer Gateway. Every client needs two things:

- **The gateway URL.** On the hosted gateway it is `https://gw.fizzlayer.com/w/<gateway-id>/mcp`. It is on the gateway's **Overview**, **Connect**, and **Settings** tabs. A self-hosted gateway uses the URL you published.
- **A client token.** An ES256 JWT that the client sends as `Authorization: Bearer <token>`. Make one on the **Connect** tab.

The quickest way is the **Connect** tab itself. Pick your app, create a token, and copy the setup. The app fills in your URL and the new token. The snippets below are the same ones, with placeholders.

## Client tokens

- A token is shown once, when you create it. Copy the setup before you leave the page.
- Give each app its own token. You can revoke one under **Connect** → **Tokens** without touching the others. A revoked token is refused from the next call on.
- Tokens made in the app last 30 days. With the API (`POST /api/gateway/gateways/{id}/tokens`), `ttl_seconds` can be 60 seconds to 30 days, and the default is 1 hour.
- A token works only on the gateway it was made for. Its audience (`aud`) is that gateway's URL, so a token for one gateway is rejected on another.

In the snippets, replace `YOUR_GATEWAY_URL` and `YOUR_TOKEN` with your values.

## Claude Code

Run this in a terminal:

```sh
claude mcp add --transport http fizzlayer 'YOUR_GATEWAY_URL' \
  --header 'Authorization: Bearer YOUR_TOKEN'
```

Then run `/mcp` in Claude Code. The `fizzlayer` server lists your gateway's tools.

## Claude (web, desktop, and mobile)

Claude Desktop, claude.ai, and the Claude mobile apps use the same custom connector.

1. In Claude, open **Settings**, then **Connectors**, then **Add custom connector**.
2. Name it Fizzlayer and paste your gateway URL.
3. Under **Request headers**, add `Authorization` with the value `Bearer YOUR_TOKEN`.
4. Save, then turn the connector on in a chat.

Claude connects from Anthropic's servers, so the gateway URL must be public. The hosted URL works. A self-hosted gateway at `127.0.0.1` does not. Use Claude Code or another local client for that.

## Cursor

The **Connect** tab has an **Add to Cursor** button. Cursor asks before it adds the server.

To add it by hand, put this in `~/.cursor/mcp.json`:

```json
{
  "mcpServers": {
    "fizzlayer": {
      "url": "YOUR_GATEWAY_URL",
      "headers": {
        "Authorization": "Bearer YOUR_TOKEN"
      }
    }
  }
}
```

## VS Code

Add this to `.vscode/mcp.json` in a project, or to the file that **MCP: Open User Configuration** opens:

```json
{
  "servers": {
    "fizzlayer": {
      "type": "http",
      "url": "YOUR_GATEWAY_URL",
      "headers": {
        "Authorization": "Bearer YOUR_TOKEN"
      }
    }
  }
}
```

Then start `fizzlayer` from the MCP servers list in VS Code.

## Codex

Codex reads the token from an environment variable, so the token never lands in its `config.toml`:

```sh
export FIZZLAYER_TOKEN='YOUR_TOKEN'
codex mcp add fizzlayer --url 'YOUR_GATEWAY_URL' --bearer-token-env-var FIZZLAYER_TOKEN
```

Add the `export` line to your shell profile too, so Codex has the token in new terminals.

## Gemini CLI

```sh
gemini mcp add --transport http fizzlayer 'YOUR_GATEWAY_URL' \
  --header 'Authorization: Bearer YOUR_TOKEN'
```

In Gemini CLI, run `/mcp` to check that `fizzlayer` is connected.

## Hermes Agent

Add this to `~/.hermes/config.yaml`:

```yaml
mcp_servers:
  fizzlayer:
    url: "YOUR_GATEWAY_URL"
    headers:
      Authorization: "Bearer YOUR_TOKEN"
```

Then run `/reload-mcp` in a Hermes chat.

## Any other MCP client

Use the streamable HTTP transport with these settings:

```text
URL: YOUR_GATEWAY_URL
Header: Authorization: Bearer YOUR_TOKEN
Accept: application/json, text/event-stream
```

To check the connection without a client:

```sh
curl 'YOUR_GATEWAY_URL' \
  -H 'Authorization: Bearer YOUR_TOKEN' \
  -H 'Content-Type: application/json' \
  -H 'Accept: application/json, text/event-stream' \
  -d '{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}'
```

## ChatGPT

Not supported yet. ChatGPT's connector form signs in with OAuth or with nothing, and has no place for the token the gateway checks. Codex, OpenAI's coding agent, can connect today.

## Tool names

On a gateway with one server, tools keep their own names. On a gateway with more than one server, each tool is named `<server>_<tool>`, such as `github_create_issue`, so the agent can tell them apart.

## Troubleshooting

**The client connects, but the token is rejected (401).** Check that the token has not expired or been revoked, and that it was made for this gateway. Create a new token on **Connect** if you are not sure.

**A self-hosted gateway on your own machine rejects a token.** The token's audience is the gateway's configured public URL, which can differ from the address you dial. On the local Docker stack you dial `http://127.0.0.1:3000/mcp`, and tokens use the audience `http://agentgateway:3000/mcp`. See [Self-hosting the gateway](self-hosting.md).

**Claude cannot reach the gateway.** Claude's custom connector needs a public URL. `127.0.0.1` and other local addresses do not work.

**A tool is missing from the list.** Its description probably changed, and it is waiting on **Tool changes** for you to approve the new text. See [Rules and tool pinning](rules.md#tool-pinning). A tool set to Block still shows in the list, but calling it is refused.

**A long-running stream on the hosted gateway closes.** Hosted traffic passes through a platform with a time limit on open connections. The gateway is still running. Reconnect.
