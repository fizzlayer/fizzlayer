# Fizzlayer

[![License](https://img.shields.io/badge/License-Apache_2.0-blue.svg)](LICENSE)

**The secure connection layer for AI agents.**

Fizzlayer Gateway is an MCP gateway in front of the servers your agents can call. You allow a tool, deny it, or hold it for a one-time approval. If the tool's description or input schema changes, the gateway hides it until you pin the new hash. Clients use ES256 JWTs. Upstream API keys are stored encrypted.

The data plane is unmodified [agentgateway](https://github.com/agentgateway/agentgateway) v1.7. The policy sidecar is `fizz-guard`, in [`gateway/`](gateway/README.md). fizzlayer.com hosts a shared gateway on every plan: create one at [fizzlayer.com/app](https://fizzlayer.com/app) and agents dial `https://gw.fizzlayer.com/w/<gateway-id>/mcp`. Dedicated gateways on Pro are not provisioned yet. You can also run the whole stack with Docker from this repository. Sensors is no longer offered on fizzlayer.com. A self-hosted instance serves it with `FIZZ_SENSORS=1` (see [Sensors are opt-in](docs/SELF_HOSTING.md#sensors-are-opt-in)).

[Website](https://fizzlayer.com) · [Gateway](https://fizzlayer.com/gateway) · [Gateway docs](https://fizzlayer.com/docs) · [Gateway guides](docs/gateway/README.md) · [Self-hosting](docs/SELF_HOSTING.md) · [CLI guide](docs/CLI.md)

Apache License 2.0. Copyright 2026 Fizzlayer LLC. One X account: [@fizzlayer](https://x.com/fizzlayer).

## Gateway

Standalone mode builds a local image and runs agentgateway, `fizz-guard`, and a sample MCP server. You need Docker and `python3`. The script uses `python3` to write `gateway/compose/.env` and does not print the passwords.

```sh
git clone --depth 1 https://github.com/fizzlayer/fizzlayer.git
cd fizzlayer
gateway/compose/test.sh
```

That command removes the containers when it finishes. To leave the sample listener on `127.0.0.1:3000`:

```sh
cd gateway/compose
docker compose --env-file .env up -d postgres fizz-config fizz-config-watch fizz-guard sample-mcp agentgateway
```

There is no published `fizzlayer/gateway` image to `docker pull`. Tokens for this compose file use audience `http://agentgateway:3000/mcp`.

The control plane is `/api/gateway/*` on the Rust API: gateways, servers, policies, pins, approvals, client JWTs, and `GET /api/gateway/jwks`. Linked mode is `fizz-agent pull`. It polls `GET /api/gateway/agent/config` with a `fizz_reg_…` token, writes the YAML, and lets agentgateway hot-reload it. It reports with `POST /api/gateway/agent/status`. Do not run `fizz-agent` and `fizz-config watch` on the same file. The linked compose check is `gateway/compose/test-linked.sh`. See [gateway/README.md](gateway/README.md), the [gateway docs](https://fizzlayer.com/docs), and the guides in [docs/gateway](docs/gateway/README.md): [getting started](docs/gateway/getting-started.md), [clients](docs/gateway/clients.md), [rules](docs/gateway/rules.md), [phone approvals](docs/gateway/phone-approvals.md), [self-hosting](docs/gateway/self-hosting.md), and [command-line tools](docs/gateway/cli.md).

Phone-call approvals use the same AgentPhone path as sensor alerts. Hobbyist is 0 calls a month, Tinkerer 20, Pro 100, shared across alerts and approvals. Enterprise is unlimited unless a contract sets a cap. The guard reserves the call and returns. `/api/cron` dials it. The provider cannot collect a keypress, so the greeting tells you to approve in the app.

Plan counts live on `fizz_plans`: Hobbyist 1 shared gateway and 3 servers, Tinkerer 1 and 10, Pro 1 dedicated and 25 with stdio allowed in the API, Enterprise custom. Phone-call alerts and phone approvals share one monthly cap: Hobbyist 0, Tinkerer 20, Pro 100, Enterprise unlimited unless a contract sets a cap. The cap resets on the first of each month (UTC). Monthly tool-call totals are stored and not metered. Creating a gateway row does not start a proxy.

## Sensors

Connect sensors, phones, and Linux devices. Readings land in one dashboard. Fizz answers questions about them, and you can set alerts.

## What you can do

- **See your devices in one place.** Stream real readings or explore the dashboard with sample sensors.
- **Connect the hardware you have.** Pair a Linux device with the CLI, share phone sensors from a browser, push entities from Home Assistant, or send readings over HTTP.
- **Give agents access through MCP.** Issue revocable tokens to read sensor data and optionally create alerts.
- **Let a browser agent do it for you.** Every page exposes [WebMCP](docs/REFERENCE.md#webmcp-browser-agents) tools, so an agent pointed at the site can onboard, manage sensors and alerts, and start a plan checkout. Agents that read first can start at [`/llms.txt`](https://fizzlayer.com/llms.txt).
- **Ask Fizz about your readings.** Use typed chat or optional voice conversations to understand measurements and create threshold alerts.
- **Act on changes.** Track alerts in the dashboard. Phone-call alerts and phone approvals are on Tinkerer and Pro, which share one monthly call cap. Tinkerer includes 20 calls a month and Pro includes 100. Enterprise is unlimited unless a contract sets a cap. The cap resets on the first of each month (UTC). Hobbyist ($0) includes dashboard and webhook alerts. Email alerts are included on every plan and stay hidden in the dashboard until mail is configured. On fizzlayer.com that choice is hidden.

Fizzlayer includes a static web app, a Rust API deployed as Vercel Functions, a Supabase database and authentication layer, and a Rust device CLI. It monitors sensor data; physical actuator control is not implemented.

## Get started

[Create a free account](https://fizzlayer.com/app) to set up a gateway: add an MCP server, set a rule per tool, and copy a client config. The [getting started guide](docs/gateway/getting-started.md) walks through it. You can also [deploy your own instance](docs/SELF_HOSTING.md). On an instance with Sensors turned on, the interactive demo at `/demo.html` shows the Sensors dashboard, alerts, and call previews with simulated sensors and no account.

## Fizzlayer CLI

The command-line tool is named `fizz`. Install it on a Linux device, including a Raspberry Pi:

```sh
curl -fsSL https://fizzlayer.com/install.sh | sh
fizz pair
```

Enter the displayed pairing code on the **Sensors** or **Agents** page, or ask a connected agent to claim it. Approve the request at the device, then start streaming:

```sh
fizz run --every 60
```

The CLI reports CPU temperature, system load, memory usage, and disk usage where available. Send custom readings with:

```sh
fizz send temperature_c 22.4 humidity_pct 48
fizz status
```

CLI 0.2.0 can keep one WebSocket open (`fizz run --stream`), publish the same readings over MQTT (`fizz run --mqtt` or `fizz send --mqtt`), and print live readings for this device (`fizz tail`). HTTPS `fizz run` is unchanged. The installer selects the newest `cli-v*` GitHub release, not whichever release GitHub has marked Latest.

For your own deployment, set its origin when pairing:

```sh
FIZZ_API=https://fizz.example.com fizz pair
```

The CLI remembers that origin. The [CLI guide](docs/CLI.md) covers supported architectures, source builds, configuration, systemd installation, and revoking a device.

## Self-hosting

[![fizzlayer-api](https://img.shields.io/docker/v/fizzlayer/fizzlayer-api?label=fizzlayer-api&sort=semver)](https://hub.docker.com/r/fizzlayer/fizzlayer-api)
[![fizzlayer-worker](https://img.shields.io/docker/v/fizzlayer/fizzlayer-worker?label=fizzlayer-worker&sort=semver)](https://hub.docker.com/r/fizzlayer/fizzlayer-worker)

No clone and no compiler. Download the compose file, generate secrets, and start:

```sh
mkdir fizzlayer && cd fizzlayer
curl -fsSL https://raw.githubusercontent.com/fizzlayer/fizzlayer/main/deploy/compose.yml -o compose.yml
curl -fsSL https://raw.githubusercontent.com/fizzlayer/fizzlayer/main/deploy/compose.env.example -o .env.example
docker run --rm --user "$(id -u):$(id -g)" -v "$PWD:/out" fizzlayer/fizzlayer-api:latest init --out /out/.env
docker compose up -d
```

Open `http://localhost:8080` and create an account. The [self-hosting guide](docs/SELF_HOSTING.md) covers every `.env` variable, sending readings over HTTP, WebSocket, and MQTT 1883, HTTPS with Caddy, Supabase Cloud, backups, and logs. The same page is on the website at `/self-host`. Cloning the repo and `docker compose -f deploy/docker-compose.yml up -d --build` is the path for changing the server.

Images: [fizzlayer/fizzlayer-api](https://hub.docker.com/r/fizzlayer/fizzlayer-api) and [fizzlayer/fizzlayer-worker](https://hub.docker.com/r/fizzlayer/fizzlayer-worker). The same tags are on `ghcr.io/fizzlayer/`.

You can still deploy into your own **Vercel and Supabase accounts**. The `api/*.rs` entry points are the Vercel functions; the Docker server calls the same Rust handlers.

1. Clone the repository and install stable Rust, the Vercel CLI, and the Supabase CLI.
2. Create a Supabase project, link it, and apply the database migrations:

   ```sh
   git clone https://github.com/fizzlayer/fizzlayer.git
   cd fizzlayer
   supabase login
   supabase link --project-ref YOUR_PROJECT_REF
   supabase db push --linked
   ```

3. Import the repository into Vercel using the **Other** framework preset and the repository root. Set `SUPABASE_URL` and `SUPABASE_SERVICE_ROLE_KEY` as server-side environment variables.
4. Configure Supabase Auth, email delivery, and redirects for your deployment's domain. Deploy the app and verify that `/api/status` reports `database: "connected"`.
5. Open `/app` on your deployment and create your first account. Anyone who can reach the deployment can sign up; to close a private instance afterwards, run `update public.fizz_instance_settings set sign_up_open = false;` in the Supabase SQL editor.

Every account is a customer account; there is no separate administrator role. Keep the service-role key on the server and out of browser assets.

Follow the [complete self-hosting guide](docs/SELF_HOSTING.md) for domain configuration, local development, email and optional Google/GitHub/passkey setup, environment variables, and production checks. Chat, speech, outbound calls, and paid plans (Stripe) require their respective provider configuration; the core sensor and dashboard flows work independently.

## Connect an AI agent

Create a token on the **Agents** page and configure your MCP client to use your instance's `/api/mcp` endpoint. Tokens can read data and claim pairing requests that require approval at the device. You can optionally allow dashboard alert creation.

For Claude Code:

```sh
claude mcp add --transport http fizz https://fizzlayer.com/api/mcp \
  --header "Authorization: Bearer YOUR_AGENT_TOKEN"
```

A browser agent can also create the token itself with the `create_agent_connection` WebMCP tool; see [WebMCP](docs/REFERENCE.md#webmcp-browser-agents).

Replace the origin for a self-hosted instance. Supported tools include `list_sensors`, `get_readings`, `list_alerts`, `create_alert`, and `pair_device`. See the [agent connection reference](docs/REFERENCE.md#agent-connections-mcp) for protocol details and additional client configuration.

## Home Assistant

Fizzlayer sits on an existing Home Assistant install. Home Assistant pushes `sensor` and `binary_sensor` entities out, so the install does not need to be reachable from the internet. Install the integration before adding it. Without the custom component, Home Assistant shows "This integration does not support configuration via the UI."

### 1. Install via HACS

[![Install via HACS](https://my.home-assistant.io/badges/hacs_repository.svg)](https://my.home-assistant.io/redirect/hacs_repository/?owner=fizzlayer&repository=fizzlayer&category=integration)

This opens HACS, or the Marketplace on Home Assistant 2026.11 and newer, and adds this repository as an Integration. `custom_components/` contains only `fizzlayer`, which is the layout HACS requires. `hacs.json` sets `content_in_root` to false because the integration is not in the repository root, and it does not set `zip_release`, so HACS downloads this repository and copies `custom_components/fizzlayer`.

**Restart Home Assistant** after the install finishes.

### 2. Add the integration

[![Add integration](https://my.home-assistant.io/badges/config_flow_start.svg)](https://my.home-assistant.io/redirect/config_flow_start?domain=fizzlayer)

Home Assistant shows a 6-digit code in the dialog title and in the pairing-code field. Open the Allow page from the link in that dialog and type the code there. The page also names the install. A code from a message is not enough, and there is no device token to copy. Then pick entities. Temperature, humidity, power, door, and leak sensors start selected. Each entity becomes a Fizzlayer sensor and counts toward the plan's device limit. A heartbeat about every 30 seconds keeps silence alerts working. Revoke the connection from the Sensors page or by removing the integration.

The same steps are on the Sensors page and in the Sensors docs of a self-hosted instance with Sensors on.

### Without HACS

```sh
git clone --depth 1 https://github.com/fizzlayer/fizzlayer.git
mkdir -p /config/custom_components
cp -a fizzlayer/custom_components/fizzlayer /config/custom_components/
```

`/config` is the config directory on Home Assistant OS, Supervised, and the official container. Restart, then use Add integration.

Docker, with the container named `homeassistant`:

```sh
git clone --depth 1 https://github.com/fizzlayer/fizzlayer.git
docker exec homeassistant mkdir -p /config/custom_components
docker cp fizzlayer/custom_components/fizzlayer homeassistant:/config/custom_components/fizzlayer
docker restart homeassistant
```

## Send readings over HTTP

Create an API sensor on the **Sensors** page and copy its sensor ID and key. For a Temperature sensor:

```sh
curl https://fizzlayer.com/api/ingest \
  -H 'Authorization: Bearer YOUR_SENSOR_API_KEY' \
  -H 'Content-Type: application/json' \
  -d '{"sensor_id":"YOUR_SENSOR_ID","event_id":"sample-001","metrics":{"temperature_c":27.4}}'
```

Use a new `event_id` for each sample; retrying the same ID is idempotent. Keys are scoped to a single sensor. This endpoint also supports microcontrollers that cannot run the CLI. See the [sensor API reference](docs/REFERENCE.md#sensor-api) for routes, phone pairing, and alert behavior.

The same readings can stay on one connection instead of a request per sample. `fizz run --stream` and `fizz send --stream` use a WebSocket. `fizz run --mqtt` and `fizz send --mqtt` publish MQTT. `fizz tail` prints live readings for the paired sensor. HTTPS ingest keeps working. Clients learn the addresses from `GET /api/stream`. On fizzlayer.com those are WebSockets under `/compute/v1/fizz-worker`, and there is no plain TCP MQTT port, so Arduino PubSubClient and Home Assistant's MQTT integration should keep using HTTPS or the Home Assistant integration. Setup is in the [self-hosting guide](docs/SELF_HOSTING.md#live-stream-and-mqtt).

## Development

After configuring your development Supabase project and local environment as described in the [self-hosting guide](docs/SELF_HOSTING.md):

```sh
scripts/dev.sh             # uses your linked Vercel project's Development variables
scripts/dev.sh --local-db  # or runs Supabase locally in Docker instead
```

The script checks that the API compiles, starts `vercel dev` at `http://localhost:3000`, and reports when `/api/status` shows a connected database. Run `scripts/dev.sh --help` for options.

To test paid plans locally, use Stripe test-mode keys and prices with the local database, and forward webhooks with the [Stripe CLI](https://docs.stripe.com/stripe-cli):

```sh
stripe listen --forward-to localhost:3000/api/stripe-webhook   # in one terminal

STRIPE_SECRET_KEY=sk_test_... STRIPE_WEBHOOK_SECRET=whsec_... \
STRIPE_PRICE_TINKERER=price_... STRIPE_PRICE_PRO=price_... \
scripts/dev.sh --local-db                                      # in another
```

`stripe listen --print-secret` prints the webhook secret. Sign up at `http://localhost:3000`, confirm the email in the local inbox (`http://127.0.0.1:54324`), then upgrade in **Settings** with the test card `4242 4242 4242 4242`. The script refuses live Stripe keys. See [billing with Stripe](docs/REFERENCE.md#billing-with-stripe) for details.

Run the Rust test suites:

```sh
cargo test --locked --all-targets
cargo test --locked --manifest-path cli/Cargo.toml
```

Formatting, Clippy, `cargo deny`, and shellcheck are described in [Code quality](CODE_QUALITY.md). The lint workflow runs them on every pull request.

| Path | Contents |
| --- | --- |
| `public/` | Landing page, gateway docs, dashboard, phone pairing, and CLI installer |
| `gateway/` | fizz-guard, config render, and the local Docker compose file |
| `api/` | Rust Vercel Function entry points |
| `src/` | Authentication, sensor ingestion, MCP, the gateway control plane, chat, and integrations |
| `cli/` | The `fizz` device CLI |
| `supabase/migrations/` | Database schema, access policies, and server functions |
| `supabase/tests/` | SQL checks for ownership and security protections |
| `hardware/` | Device firmware and hardware guides |

## License

Fizzlayer is released under the [Apache License 2.0](LICENSE). Copyright 2026 Fizzlayer LLC.

## Documentation

- [Gateway documentation](https://fizzlayer.com/docs) (`public/gateway-docs.html`, generated from `app/content/docs/gateway/`)
- [Gateway guides](docs/gateway/README.md): getting started, clients, rules, phone approvals, self-hosting, and command-line tools
- [Gateway data plane](gateway/README.md)
- Sensors documentation at `/sensors/docs` on a self-hosted instance with Sensors on (`public/docs.html`; its WebMCP tool table is generated by `node scripts/agent-cards.mjs`)
- [Self-hosting and operations](docs/SELF_HOSTING.md)
- [CLI installation and usage](docs/CLI.md)
- [Accounts, APIs, and integrations](docs/REFERENCE.md)
- [Product architecture](docs/PRODUCT_PLAN.md)
- [Security audit and operational findings](docs/SECURITY_AUDIT.md)
- [Code quality](CODE_QUALITY.md)
