# Rules and tool pinning

Every tool call an agent makes through Fizzlayer Gateway is checked before it reaches the MCP server. Two things decide what happens: your **rules**, and the tool's **pin**.

- A rule says whether a tool may run: **Allow**, **Block**, or **Ask first**.
- A pin records what a tool looked like when you accepted it. If the server changes the tool, it is hidden until you approve the new version.

## The three rules

| In the app | In the API | What happens |
| --- | --- | --- |
| **Allow** | `allow` | The call goes to the server. |
| **Block** | `deny` | The call is refused. The agent sees `Tool … is not allowed.` |
| **Ask first** | `approve` | The call is held until you approve it, then the agent retries. See [Ask first](#ask-first). |

A call that matches no rule is refused, the same as Block.

## Set rules in the app

Open your gateway and choose **Rules**.

1. If the gateway has more than one server, pick the server at the top.
2. Choose where to send Ask first requests, under **When a tool asks first, notify by**. See [Notifications](#notifications).
3. Use the switch on each row to pick **Allow**, **Block**, or **Ask first**.
   - **Every tool (default)** is the rule for any tool of that server that has no rule of its own.
   - Each tool the server listed has its own row, with its description.
4. To set a rule for a tool that is not listed, type its name under **Rule for a tool by name**, choose the rule, and choose **Save rule**.

Each row shows the rule in effect. A tool with no rule of its own shows the default, for example "Allow, from Every tool". If there is no default either, the row says the tool is blocked.

A rule change applies to the next tool call. Nothing has to restart.

## Which rule wins

A rule can name one server or every server on the gateway, and one tool or `*` (every tool). When more than one rule matches a call, the most specific one wins:

1. This server and this tool
2. This server and `*`
3. Every server and this tool
4. Every server and `*`

For example, with Ask first on `*` for the `github` server and Allow on `github`'s `search_issues`, searching runs right away and everything else on `github` asks first.

The app sets rules for one server at a time. The API can also set a rule for every server, by leaving out `server_id`.

## Defaults for new servers and new tools

**A new server starts open.** When you add a server, Fizzlayer adds an **Allow** rule for every tool on that server. Its tools are listed and callable right away. Narrow the default before you connect an agent if you want something stricter.

**New tools are trusted the first time they are seen.** On a server added from the app or the API, a tool the gateway has not seen before is pinned and accepted the first time the server lists it. Your rules still apply to it. With the open default above, a brand-new tool is allowed. If you set **Every tool (default)** to Ask first or Block, a new tool follows that rule instead.

**Older servers review new tools first.** Servers added before this default, and servers in the local Docker test stack, keep new tools as *unreviewed*. An unreviewed tool cannot be called until you approve it. The gateway's `unreviewed_tools` setting decides whether unreviewed tools are hidden from the tool list (`hide`, the default) or shown (`show`). You can change it with the API:

```sh
curl -X PATCH https://fizzlayer.com/api/gateway/gateways/GATEWAY_ID \
  -H 'Authorization: Bearer YOUR_SESSION_TOKEN' \
  -H 'Content-Type: application/json' \
  -d '{"unreviewed_tools":"show"}'
```

## Ask first

When a call hits an Ask first rule:

1. The gateway records the server, the tool, a SHA-256 hash of the arguments, and the argument names. It does not store argument values.
2. It refuses the call at once, with this message to the agent:

   ```text
   Approval required: an approver was notified (id 1a2b3c4d). Ask the user to approve, then retry the same call.
   ```

3. It notifies you through the rule's channel.
4. You approve or reject the request on the **Approvals** tab. Pending requests also show on **Overview** under **Waiting for you**. Each row shows the server, the tool, and the argument names.
5. After you approve, the agent retries the same call with the same arguments, and it goes through.

Things to know:

- **One approval, one call.** An approved request lets that exact call through once. Calling it again asks again.
- **Same arguments only.** The approval matches the hash of the arguments. A retry with different arguments is a new request.
- **Retries while you decide are free.** If the agent retries before you decide, it gets the same request id, and you are not notified again.
- **Requests expire.** A request lasts 10 minutes by default. Approve it, and let the agent retry, before then. After it expires, the next try is a new request. On a gateway you run yourself, `FIZZ_APPROVAL_TTL_SECS` on `fizz-guard` sets the time, from 60 seconds to 24 hours.
- **The agent does not wait.** The call returns right away instead of hanging. Tell your agent to ask you and retry, or retry when you say so.
- **Rejecting is final for that request.** If the agent tries again afterwards, that is a new request.

Owners and admins of a gateway can decide approvals. Members can see them.

## Notifications

Each rule has a notification channel. It matters only for Ask first.

| Channel | What happens |
| --- | --- |
| **Log** | The gateway writes one log line with the channel, tool, server, short request id, and result. No argument values. This is the default. |
| **Webhook** | The gateway POSTs a short JSON summary to the URL set as `FIZZ_APPROVAL_WEBHOOK_URL` on its `fizz-guard`, with a 2-second timeout. If that variable is not set, it writes a log line instead. The app has no per-account webhook URL, so this channel is for gateways you run yourself. |
| **Phone** | Fizzlayer calls your paired phone and reads the request. Tinkerer, Pro, and Enterprise. See [Phone approvals](phone-approvals.md). |

The webhook body has `id`, `short_id`, `gateway_id`, `server`, `tool`, `args_hash`, `args_preview` (argument names only), and `ttl_secs`. If the POST fails, the request still exists and you can decide it in the app.

## Tool pinning

Every time a server answers `tools/list`, the gateway hashes each tool's name, description, and input schema, and compares the hash with the tool's pin. A pin is *approved*, *unreviewed*, or *changed*.

If a tool's hash changes:

- The tool is removed from the tool list the agent sees.
- Calls to it are refused with `Tool … was blocked because its description changed. Approve the new description, then retry.`
- An alert appears on the **Tool changes** tab, with up to 200 characters of the new description.

On **Tool changes**, choose **Approve the new description** to accept it. The tool comes back and its rule applies again. **Dismiss** only hides the alert. The tool stays blocked until you approve it. The same tab lists every pinned tool and its status.

The description preview is text from the MCP server. Read it as you would any untrusted input, and approve it only if the new behaviour is something you want your agent to have.

## Rules with the API

The app uses the same API. Signed-in calls take your session's Supabase access token as `Authorization: Bearer`.

Set a rule. A second `PUT` for the same server and tool updates it:

```sh
curl -X PUT https://fizzlayer.com/api/gateway/gateways/GATEWAY_ID/policies \
  -H 'Authorization: Bearer YOUR_SESSION_TOKEN' \
  -H 'Content-Type: application/json' \
  -d '{"server_id":"SERVER_ID","tool_name":"*","effect":"approve","notify_channel":"phone"}'
```

- `tool_name` is `*` or a tool name of up to 128 letters, digits, `_`, `.`, `:`, or `-`.
- `effect` is `allow`, `deny`, or `approve`.
- `server_id` is optional. Leave it out for a rule on every server.
- `notify_channel` is `log`, `webhook`, or `phone`. A new rule defaults to `log`. Leave it out on an update to keep the current value.

Other routes:

| Method and path | Use |
| --- | --- |
| `GET /api/gateway/gateways/{id}/policies` | List rules |
| `DELETE /api/gateway/gateways/{id}/policies/{policy_id}` | Remove a rule |
| `GET /api/gateway/gateways/{id}/approvals` | List approval requests |
| `POST /api/gateway/gateways/{id}/approvals/{approval_id}/decision` | Decide with `{"status":"approved"}` or `{"status":"denied"}` while the request is pending |
| `GET /api/gateway/gateways/{id}/pins` | List pins |
| `POST /api/gateway/gateways/{id}/pins/approve` | Approve a tool's current version with `{"server":"github","tool":"create_issue"}` |
| `GET /api/gateway/gateways/{id}/pin-alerts` | List tool-change alerts |
| `POST /api/gateway/gateways/{id}/pin-alerts/{alert_id}/ack` | Dismiss an alert |

## Audit log

The gateway keeps one audit row for each tool-call decision: server, tool, the token's user and id, the argument hash and names, the decision, and a reason. Argument values are not stored. Rows are kept for your plan's audit period: 7 days on Hobbyist, 30 on Tinkerer, and 90 on Pro.
