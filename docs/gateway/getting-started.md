# Getting started with Fizzlayer Gateway

This guide takes you from a new account to an agent calling a tool through your gateway. It takes about five minutes. Everything here happens in the web app at [fizzlayer.com/app](https://fizzlayer.com/app). If you would rather run everything on your own machine, see [Self-hosting the gateway](self-hosting.md).

## 1. Create an account

Open [fizzlayer.com/app](https://fizzlayer.com/app) and choose **Create account**. Enter your email and a password, then confirm the email Fizzlayer sends you. Google, GitHub, and passkey buttons appear on the same screen when they are turned on.

New accounts start on the free Hobbyist plan. You can upgrade later from the app or the [pricing page](https://fizzlayer.com/pricing).

## 2. Create a gateway

After you sign in, the app opens gateway setup (`/app/onboarding`). Give the gateway a name and choose where it runs.

- **Name.** Start with a lowercase letter, then use lowercase letters, digits, or hyphens, up to 41 characters, for example `home` or `work`. It cannot end in a hyphen.
- **Hosted by Fizzlayer (shared).** Fizzlayer runs the gateway for you. Its URL is `https://gw.fizzlayer.com/w/<gateway-id>/mcp`, and it is ready as soon as you create it. This is the usual choice.
- **Self-host with Docker.** You run the gateway and link it to your account. You also enter the public URL your agents will dial. See [Self-hosting the gateway](self-hosting.md).
- **Hosted, dedicated (Pro).** A gateway on its own machine. You can create the row on Pro, but dedicated machines are not provisioned yet.

The create screen shows "Hosted gateways are up" when the shared host is answering. The app learns this from `GET /api/gateway/hosted`. If the shared host is not answering, the app still saves your gateway, servers, and rules, and the **Connect** tab shows how to run the gateway yourself.

Each gateway has these tabs: **Overview**, **Servers**, **Rules**, **Approvals**, **Tool changes**, **Connect**, and **Settings**. Overview has a short checklist that follows the next three steps.

## 3. Add an MCP server

Open **Servers**. You can add a server two ways.

- **From the catalog.** The catalog comes from the official MCP Registry. Pick a featured server or search, then choose **Add**. The catalog lists servers that have a remote URL, speak streamable HTTP or SSE, and need one API key or none.
- **By URL.** Choose **Add by URL** and fill in:
  - **Name**: lowercase letters, digits, hyphens, or underscores, starting with a letter. Agents see this name in front of each tool name when a gateway has more than one server.
  - **Server URL**: an `http` or `https` URL with no username or password in it. If the URL has `{…}` parts, replace them with the values the server's docs give.
  - **Credential**: **No credential**, **API key or token** (sent to the server as `Authorization: Bearer`), or **Pass the agent's own token through**.

An API key you enter is encrypted before it is stored and is never shown again. Servers that need an OAuth sign-in cannot be added yet. A shared gateway runs `http` and `sse` servers only. `stdio` servers need a self-hosted or dedicated gateway on a plan that includes them.

As soon as the server is added, the app asks it for its tools and lists them.

## 4. Check the rules

Open **Rules**. A new server starts with one rule, **Allow** for every tool, so its tools work right away. If you want something stricter, change it before you connect an agent. For example, set **Every tool (default)** to **Ask first**, then set the read-only tools you trust to **Allow**.

[Rules and tool pinning](rules.md) explains every option.

## 5. Connect an agent

Open **Connect**.

1. Under **Pick your app**, choose the app your agent runs in.
2. Enter a token name, such as "Claude Code on my laptop", and choose **Create token**.
3. Copy the setup the app fills in with your gateway URL and the new token.

The client token is shown once. Copy the setup before you leave the page. Tokens made in the app last 30 days. Each app should get its own token, so you can revoke one under **Tokens** without breaking the others.

[Connecting clients](clients.md) has the setup for each app.

## 6. Make your first tool call

In Claude Code, after running the command from **Connect**, run `/mcp`. The `fizzlayer` server lists your gateway's tools. Ask the agent to use one.

You can also call the gateway with `curl`. Replace the URL and token with yours:

```sh
export FIZZLAYER_URL='https://gw.fizzlayer.com/w/YOUR_GATEWAY_ID/mcp'
export FIZZLAYER_TOKEN='YOUR_CLIENT_TOKEN'

curl "$FIZZLAYER_URL" \
  -H "Authorization: Bearer $FIZZLAYER_TOKEN" \
  -H 'Content-Type: application/json' \
  -H 'Accept: application/json, text/event-stream' \
  -d '{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}'
```

Pick a tool from the list and call it. Put the tool's own arguments in `arguments`:

```sh
curl "$FIZZLAYER_URL" \
  -H "Authorization: Bearer $FIZZLAYER_TOKEN" \
  -H 'Content-Type: application/json' \
  -H 'Accept: application/json, text/event-stream' \
  -d '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"TOOL_NAME","arguments":{}}}'
```

The answer can come back as plain JSON or as a server-sent event, depending on the server.

What you might see:

| Result | What it means |
| --- | --- |
| The tool's normal result | The rule is Allow. |
| `Tool … is not allowed.` | The rule is Block, or no rule matches the tool. |
| `Approval required: an approver was notified (id …). Ask the user to approve, then retry the same call.` | The rule is Ask first. Approve it on the **Approvals** tab, then retry the same call. See [Rules](rules.md#ask-first). |
| `Tool … was blocked because its description changed. Approve the new description, then retry.` | The server changed the tool. Review it on **Tool changes**. |
| `Monthly tool-call limit is reached.` | Your plan's monthly tool calls are used up. |
| HTTP 401 | The token is missing, expired, revoked, or made for another gateway. |

## Plans

These are the gateway limits for each plan. Monthly counts reset on the first of each month (UTC).

| Plan | Gateways | MCP servers | Tool calls a month | Phone calls a month | Audit log kept |
| --- | --- | --- | --- | --- | --- |
| Hobbyist ($0) | 1 | 3 | 10,000 | none | 7 days |
| Tinkerer ($10 a month) | 1 | 10 | 50,000 | 20 | 30 days |
| Pro ($25 a month) | 1 | 25 | 200,000 | 100 | 90 days |
| Enterprise | custom | custom | custom | by contract | custom |

Phone calls are shared between gateway approvals and Sensors alerts. If you try to add more gateways or servers than your plan allows, the app shows an upgrade prompt. If you move to a smaller plan, the newest gateways and servers over the new limit are paused, not deleted.

## Next steps

- [Connect more clients](clients.md).
- [Tighten your rules](rules.md).
- [Get a phone call for approvals](phone-approvals.md).
