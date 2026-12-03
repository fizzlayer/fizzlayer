# Gateway command-line tools

The gateway's own tools are built from [gateway/](../../gateway/README.md). They are all configured with environment variables. None of them prints a token, a password, or the rendered config.

| Tool | Job |
| --- | --- |
| [`fizz-agent`](#fizz-agent) | Linked mode. Pulls the gateway config from a Fizzlayer control plane and writes it for agentgateway. |
| [`fizz-config`](#fizz-config) | Standalone mode. Renders the config from a Postgres you run, and mints client tokens. |
| [`fizz-guard`](#fizz-guard) | Checks every tool call and tool list for agentgateway. |

The `fizz` command in the [CLI guide](../CLI.md) is a different tool, for Sensors devices.

## Getting the binaries

There is no published image for these tools. Build the image from a clone of the repository:

```sh
docker build -f gateway/docker/Dockerfile --target runtime -t fizzlayer-gateway:local gateway
```

It contains `fizz-agent`, `fizz-config`, and `fizz-guard` in `/usr/local/bin`, and runs `fizz-agent pull` by default. The [standalone compose file](../../gateway/compose/compose.yaml) builds the same image for you.

To build the binaries without Docker, install the Rust toolchain from [rust-toolchain.toml](../../rust-toolchain.toml) and `protoc` with its include files (`protobuf-compiler` and `libprotobuf-dev` on Debian), then run:

```sh
cargo build --release --locked --manifest-path gateway/Cargo.toml \
  --bin fizz-agent --bin fizz-config --bin fizz-guard
```

## fizz-agent

```text
fizz-agent pull
fizz-agent help
```

`pull` is the default. It runs until it gets `SIGTERM` or Ctrl-C.

Each poll sends the registration token, the last ETag, and the last revision. A `304` leaves the file alone. A new config is checked before it replaces the file: it must be YAML with an MCP listener and one target kind per server. A config that fails the check is not written. The last good file keeps serving, and the agent reports `rejected` with a short reason to `POST /api/gateway/agent/status`. Network errors, `401`, and `5xx` also leave the file in place, and the agent backs off up to 60 seconds. When a config is applied, the agent reports `applied`.

| Variable | Default | Meaning |
| --- | --- | --- |
| `FIZZ_API_URL` | required | Origin of the control plane, such as `https://fizzlayer.com`. `http` or `https`, with no path, user, password, query, or fragment. |
| `FIZZ_REGISTRATION_TOKEN_FILE` | | File holding the registration token (`fizz_reg_…`). Preferred. Keep it at mode `0600`. |
| `FIZZ_REGISTRATION_TOKEN` | | The token itself, when you are not using the file. |
| `FIZZ_CONFIG_OUT` | `/config/config.yaml` | The file agentgateway was started with (`-f`). |
| `FIZZ_POLL_SECS` | `5` | Seconds between polls, 1 to 300. |
| `FIZZ_AGENT_STATE` | `.fizz-agent-state` next to the config | Where the last ETag and revision are kept between restarts. |
| `FIZZ_ADMIN_URL` | unset | Origin of agentgateway's admin listener. When set and answering, the agent checks whether agentgateway accepted the new file and puts the previous file back if it did not. Leave it unset unless the agent can reach that listener without publishing it on the host. |

Example:

```sh
export FIZZ_API_URL=https://fizzlayer.com
export FIZZ_REGISTRATION_TOKEN_FILE=/run/secrets/fizz-registration
export FIZZ_CONFIG_OUT=/config/config.yaml
fizz-agent pull
```

The hosted fleet uses `fizz-agent` with a fleet token (`FIZZ_FLEET_TOKEN` or `FIZZ_FLEET_TOKEN_FILE`, and `FIZZ_LISTEN_PORT`). Those settings are for Fizzlayer's own shared gateway. Set either a fleet token or a registration token, not both.

Get a registration token by creating a self-hosted gateway in the app, or by rotating it on the **Connect** tab. The control-plane route is `POST /api/gateway/gateways/{id}/registration-token`. A new token replaces the old one.

## fizz-config

```text
fizz-config render [--gateway <uuid>]
fizz-config watch
fizz-config token --out <file> [--name <label>] [--ttl-secs <n>] [--gateway <uuid>]
fizz-config help
```

- `render` writes the agentgateway config and the JWKS file once. It only rewrites a file whose content changed, so the proxy reloads only on a real change.
- `watch` runs `render` every 2 seconds until stopped. Errors are logged and the loop keeps going.
- `token` mints a client token for the gateway and writes it to `--out` with mode `0600`. `--name` defaults to `client` and is 1 to 80 characters. `--ttl-secs` defaults to 30 days and can be 60 to 2592000. The token's audience is the gateway's stored public URL.
- `--gateway` picks the gateway by id. Without it, the oldest active gateway in the database is used.

| Variable | Meaning |
| --- | --- |
| `DATABASE_URL` | Postgres with the `gateway` schema. |
| `FIZZ_CONFIG_OUT` | Where to write the agentgateway config. |
| `FIZZ_JWKS_FILE` | Where to write the public keys agentgateway uses to check client tokens. |
| `FIZZ_SIGNING_KEY` | Path to the ES256 signing key (PKCS#8 PEM). If the file does not exist, a new key is created there. |
| `FIZZ_GUARD_HOST` | `host:port` where agentgateway reaches `fizz-guard`, such as `fizz-guard:9001`. |

`fizz-config` does not write upstream credentials. A server whose `auth_kind` is not `none`, or a `stdio` server on a shared gateway, stops the render. Do not run `fizz-config watch` and `fizz-agent` on the same file.

Example, inside the standalone compose project:

```sh
cd gateway/compose
docker compose --env-file .env run --rm fizz-config fizz-config token --out /keys/ci.jwt --name ci --ttl-secs 3600
```

## fizz-guard

```text
fizz-guard serve
fizz-guard ready
```

`serve` is the default. `ready` exits 0 when the guard is accepting connections, for container health checks.

For each `tools/call`, the guard checks that the client token is still active and belongs to this gateway, then checks your rules, the tool's pin, and the monthly tool-call limit, and writes an audit row. For each `tools/list`, it pins every tool and removes changed or hidden ones. If the guard is down or answers with an error, agentgateway refuses the call. See [Rules and tool pinning](rules.md).

| Variable | Default | Meaning |
| --- | --- | --- |
| `DATABASE_URL` | required | Postgres with the `gateway` schema. `memory://` keeps rows in the process and loses them on exit; it is for tests. |
| `FIZZ_GUARD_LISTEN` | `0.0.0.0:9001` | Where agentgateway reaches the guard. Only agentgateway needs it, so keep it on the gateway's private network. |
| `FIZZ_APPROVAL_TTL_SECS` | `600` | How long an Ask first request stays open, from 60 seconds to 24 hours. |
| `FIZZ_APPROVAL_WEBHOOK_URL` | unset | Where the `webhook` channel POSTs a request summary. A URL with a username or password is ignored. |
| `DATABASE_CA_CERT` | unset | CA certificate for the database, as PEM text or a file path, for `sslmode=verify-ca` or `verify-full`. |
| `PGSSLROOTCERT` | unset | CA file for the database. `system` uses the bundled public roots. |

If the database connection drops, the guard opens a new one on the next call. The call that saw the drop is refused.

## Exit codes

All three tools exit `0` on success and `1` on an error, with a one-line reason on standard error. `fizz-guard` exits `2` for an unknown command.
