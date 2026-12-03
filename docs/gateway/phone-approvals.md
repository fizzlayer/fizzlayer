# Phone approvals

With phone approvals, Fizzlayer calls you when an agent wants to run a tool you set to **Ask first**. The call tells you which gateway and tool it is about. You then approve or reject the request in the app, and the agent retries.

## What you need

- **A plan with phone calls.** Tinkerer includes 20 calls a month, Pro 100, and Enterprise is unlimited unless a contract sets a cap. Hobbyist has no calls. On Hobbyist, Ask first rules can log the request or send a webhook instead.
- **A paired US phone number.** Fizzlayer only calls a number you have confirmed.
- **An Ask first rule that notifies by phone.**

The monthly call cap is shared with Sensors phone alerts and resets on the first of each month (UTC). Pairing calls do not count against it.

## 1. Pair your phone

1. Open **Settings** at [fizzlayer.com/settings.html#phones](https://fizzlayer.com/settings.html#phones). The **Rules** tab links there too.
2. Under **Phone for approval calls**, enter a US phone number and choose **Call me with a code**.
3. Fizzlayer calls the number and reads a 6-digit code.
4. Enter the code and choose **Confirm**. If you missed it, choose **Call again**. A code allows only a few tries.

Approval calls go to the number you paired most recently.

## 2. Turn on phone notifications for a rule

1. Open your gateway and choose **Rules**.
2. Under **When a tool asks first, notify by**, choose **Phone**.
3. Set the tools you want to hear about to **Ask first**. For everything on a server, set **Every tool (default)**.

The row then reads "Ask first · notify by phone". The channel is saved with each rule, so choose **Phone** before you set the rules that should use it.

With the API, send `"notify_channel":"phone"` with an `approve` rule. See [Rules with the API](rules.md#rules-with-the-api).

## What happens when an agent calls the tool

1. The agent calls a tool whose rule is Ask first.
2. The gateway stores the request and refuses the call right away, with `Approval required: an approver was notified (id …). Ask the user to approve, then retry the same call.` It does not keep the agent waiting.
3. The gateway reserves one call against your monthly cap.
4. Fizzlayer's scheduler places queued calls about once a minute, so your phone rings within a minute or two.
5. The call says: "Fizzlayer needs your approval. Gateway …. Tool …. Summary …. Approval …. Open the Fizzlayer app to approve or deny this request." The summary is the argument names, never their values. The approval is the short id the agent saw.
6. Open the gateway's **Approvals** tab and choose **Approve** or **Reject**.
7. Tell the agent to retry. The same call with the same arguments now goes through, once.

The call does not take a keypress. Pressing keys during the call does not approve or reject anything. Decide in the app.

## Timing

- A request lasts 10 minutes by default. Approve it and let the agent retry before then. On a gateway you run yourself, `FIZZ_APPROVAL_TTL_SECS` on `fizz-guard` changes it, from 60 seconds to 24 hours.
- The phone rings after the scheduler's next run, about a minute after the agent's call. Short-lived requests leave less time to answer.
- If the agent retries while the request is still pending, it gets the same request id and you are not called again.
- If the request expires or you reject it, the agent's next try is a new request, with a new call.

## When no call is placed

The gateway skips the call, and does not count it against your cap, when:

- your plan has no phone calls,
- this month's calls are used up,
- no phone number is paired on the account, or
- your plan could not be checked at that moment.

The request still exists, and you can decide it on the **Approvals** tab. The gateway falls back to the approval webhook if one is set on its `fizz-guard`, and otherwise to a log line.

## Troubleshooting

**The phone did not ring.** Check that your plan includes calls, that you have calls left this month, and that a number is paired in Settings. The call is placed about a minute after the agent's request, not at once.

**The agent says approval is required, but nothing is on the Approvals tab.** Choose **Refresh** on the Approvals tab. Check that you are looking at the same gateway the agent uses.

**I approved, but the call was refused again.** An approval works once, for the same arguments, before the request expires. If the agent changed any argument, it made a new request.

## Running the control plane yourself

On your own deployment, phone calls need an AgentPhone account. Set `AGENTPHONE_API_KEY` on the API, and `AGENTPHONE_AGENT_ID` too if the AgentPhone account has more than one agent. Calls are placed by the API's scheduler (`/api/cron`). The [self-hosting guide](../SELF_HOSTING.md) covers both.
