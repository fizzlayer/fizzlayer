# Self-hosting the gateway

Everything in Fizzlayer Gateway is in this repository under the Apache 2.0 license, and running it yourself is free. There are three ways to do it:

| Setup | What runs on your machine | Where rules live |
| --- | --- | --- |
| [Standalone](#standalone-gateway) | The gateway, with its own Postgres. No Fizzlayer account. | That Postgres |
| [Your own Fizzlayer](#your-own-fizzlayer-with-gateways) | The whole site and API from [docs/SELF_HOSTING.md](../SELF_HOSTING.md), plus a gateway | Your Fizzlayer database |
| [Linked](#linked-gateway) | The gateway, pulling its config from a Fizzlayer control plane with `fizz-agent` | The database `fizz-guard` reads |

The gateway itself is three processes:

- **agentgateway** v1.7.0, the MCP proxy. It is the upstream image, unmodified and pinned by digest.
- **fizz-guard**, which checks every tool call against your rules and pins every tool.
- **fizz-config** (standalone) or **fizz-agent** (linked), which writes the proxy's config file. The proxy reloads that file when it changes.

The [command-line reference](cli.md) lists every setting of these tools.

## Standalone gateway

You need Docker with the Compose plugin, `git`, and `python3` (the test script uses it to write a `.env` file). There is no published gateway image to pull. The compose file builds it from the repository.

```sh
git clone --depth 1 https://github.com/fizzlayer/fizzlayer.git
cd fizzlayer
gateway/compose/test.sh
```

The script writes `gateway/compose/.env` with random passwords and does not print them. It builds the image, starts Postgres, the gateway, and a sample MCP server, and runs an end-to-end check through the proxy. It removes the containers when it finishes.

To leave the gateway running:

```sh
cd gateway/compose
docker compose --env-file .env up -d postgres fizz-config fizz-config-watch fizz-guard sample-mcp agentgateway
```

The MCP endpoint is `http://127.0.0.1:3000/mcp`.

### Make a client token

`fizz-config token` mints a client token for the gateway in that database and writes it to a file. Run it inside the compose project, then print the file once:

```sh
cd gateway/compose
docker compose --env-file .env run --rm fizz-config fizz-config token --out /keys/laptop.jwt --name laptop
docker compose --env-file .env run --rm fizz-config cat /keys/laptop.jwt
```

The token lasts 30 days unless you pass `--ttl-secs` (60 to 2592000). Its audience is the gateway's stored URL, `http://agentgateway:3000/mcp`, which is the proxy's name inside the compose network. You still dial `http://127.0.0.1:3000/mcp` from your machine.

Connect Claude Code to it:

```sh
claude mcp add --transport http fizzlayer http://127.0.0.1:3000/mcp \
  --header "Authorization: Bearer PASTE_THE_TOKEN"
```

The sample server has four tools that show each rule: `ping` is allowed, `admin_reset` is blocked, `move_funds` asks first, and `note` is allowed.

### Your own servers and rules

Standalone has no web app. `fizz-guard` and `fizz-config` read the `gateway` tables in the compose Postgres: `gateway.servers` for upstream servers, `gateway.policies` for rules, and the pin and approval tables next to them. [gateway/compose/init/30-seed.sql](../../gateway/compose/init/30-seed.sql) creates the sample gateway, server, and rules, so it shows the rows you need. `fizz-config watch` re-renders the proxy config every 2 seconds, and the proxy reloads it, so a new server shows up without a restart. Rules apply from the next call.

Open a SQL shell with:

```sh
cd gateway/compose
docker compose --env-file .env exec postgres psql -U fizz -d fizz
```

`fizz-config` does not write upstream API keys into the config in standalone mode. A server whose `auth_kind` is not `none` stops the render. Use the [linked](#linked-gateway) setup for servers that need a key.

See [Rules and tool pinning](rules.md) for what each rule does, and [gateway/README.md](../../gateway/README.md) for the full standalone notes, including deciding approvals.

## Your own Fizzlayer with gateways

[docs/SELF_HOSTING.md](../SELF_HOSTING.md) runs the Fizzlayer site and API on your machine with Docker, or on your own Vercel and Supabase accounts. After you sign in at `/app`, you land in gateway setup, the same as on fizzlayer.com.

The API needs two keys before you can store an upstream API key or mint a client token:

| Variable | Needed for | Value |
| --- | --- | --- |
| `GATEWAY_SIGNING_KEY` | Client tokens and `GET /api/gateway/jwks` | The ES256 private key as PKCS#8 PEM. A single-line value may use `\n` for line breaks, or be the whole PEM in base64. |
| `GATEWAY_SECRET_KEY` | Storing a server's API key | Base64 of 32 random bytes. |
| `GATEWAY_JWKS_URL` | Optional | The absolute URL of `/api/gateway/jwks`, written into the gateway config. Defaults to the request's origin plus `/api/gateway/jwks`. |
| `GATEWAY_GUARD_HOST` | Optional | `host:port` of `fizz-guard`, written into the gateway config. Default `fizz-guard:9001`. |

Without the signing key, creating a client token answers `503 signing_unavailable`. Without the secret key, adding a server with a key answers `503 encryption_unavailable`.

Generate both with OpenSSL:

```sh
openssl genpkey -algorithm EC -pkeyopt ec_paramgen_curve:P-256 | base64 | tr -d '\n'; echo
openssl rand -base64 32
```

Keep the values out of version control. Changing `GATEWAY_SECRET_KEY` later makes stored server keys unreadable, and changing `GATEWAY_SIGNING_KEY` invalidates every client token.

**On Vercel**, add them to the project's environment variables.

**With Docker**, add them to `.env` next to `compose.yml`. The `api` service in `deploy/compose.yml` lists its environment variables one by one and does not pass these yet, so also add a `compose.override.yml` next to `compose.yml`. Compose reads it automatically:

```yaml
services:
  api:
    environment:
      GATEWAY_SIGNING_KEY: ${GATEWAY_SIGNING_KEY}
      GATEWAY_SECRET_KEY: ${GATEWAY_SECRET_KEY}
```

Then run `docker compose up -d`.

Your instance has no shared hosted gateway, so leave `GATEWAY_HOSTED` unset. Create each gateway with **Self-host with Docker** and the public URL your agents will dial. The **Connect** tab then shows the registration token and how to [link](#linked-gateway) a gateway process to your instance.

## Linked gateway

In linked mode you run agentgateway and `fizz-guard`, and `fizz-agent` pulls the gateway's config from a control plane. Servers and their keys come from the control plane, so you manage them in the app.

1. Create a gateway with **Self-host with Docker** and enter the public URL your agents will dial, such as `https://gateway.example.com/mcp`. Client tokens use that URL as their audience.
2. On **Connect**, copy the registration token (`fizz_reg_…`). It is shown once. If you lose it, choose **Rotate registration token**. The new token replaces the old one.
3. Save the token in a file only you can read:

   ```sh
   umask 077
   printf '%s' 'fizz_reg_PASTE' > fizz-registration
   ```

4. Run `fizz-agent` next to agentgateway, writing the file agentgateway was started with:

   ```sh
   export FIZZ_API_URL=https://fizzlayer.com
   export FIZZ_REGISTRATION_TOKEN_FILE="$PWD/fizz-registration"
   export FIZZ_CONFIG_OUT=/config/config.yaml
   fizz-agent pull
   ```

   For your own deployment, set `FIZZ_API_URL` to its origin, with no path.

The registration token can read the gateway's config, including upstream API keys. Treat it like a password, and do not log the config file.

`fizz-agent` checks each new config before it replaces the file. A document it cannot use is not written, the last good file keeps serving, and the agent reports the problem to the control plane. Do not run `fizz-agent` and `fizz-config watch` on the same file, because they would overwrite each other.

**Rules, pins, and approvals stay with `fizz-guard`.** The config file only points the proxy at `fizz-guard`. The guard reads rules, pins, approvals, and token revocations from its own Postgres (`DATABASE_URL`) on every call, and linked mode does not copy those rows over the registration token. Point `fizz-guard` at the database your control plane writes, which you can do when you [run your own Fizzlayer](#your-own-fizzlayer-with-gateways), or keep those rows in the guard's own database.

[gateway/compose/compose.linked.yaml](../../gateway/compose/compose.linked.yaml) wires the three processes together against a mock control plane, and `gateway/compose/test-linked.sh` runs it end to end. Build the image those services use with:

```sh
docker build -f gateway/docker/Dockerfile --target runtime -t fizzlayer-gateway:local gateway
```

The image contains `fizz-agent`, `fizz-config`, and `fizz-guard`. agentgateway is the upstream image pinned in [gateway/pins/agentgateway.toml](../../gateway/pins/agentgateway.toml).

## Keep the gateway private except for its MCP port

Publish only the proxy's MCP listener, behind HTTPS, to your agents. `fizz-guard`, Postgres, and the proxy's admin listener are for the gateway's own processes. The compose files bind them inside the Docker network or to `127.0.0.1`. Keep it that way when you write your own.
