# Fizzlayer Gleam app

The web app at `/app` and the site's static pages. It is a [Lustre](https://hexdocs.pm/lustre/) single-page app written in Gleam, and it follows the Gleam guide listed in [CODE_QUALITY.md](../CODE_QUALITY.md).

Versions: **Gleam 1.19.2**, **Lustre 5.7.1**, **modem 2.1.3**, **lustre_dev_tools 2.4.0**, **@supabase/supabase-js 2.119.0**. The Gleam packages are locked in `manifest.toml`.

## What it does

- **Sign in.** `/app` and `/app/sign-in` create an account, sign in with a password, Google, GitHub, or a passkey, reset a password, and finish links from Supabase emails. Every request goes to `POST /api/auth`, which sets the session cookie. This replaces the sign-in that used to be on `/app.html`.
- **Gateways.** After sign-in the app shows the gateway list. Each gateway has tabs for Overview, Servers, Rules, Approvals, Tool changes, Connect, and Settings. The app creates gateways, adds MCP servers from the MCP Registry or by URL, sets Allow / Block / Ask first rules, decides approvals, approves changed tool pins, and mints client tokens with copy-paste setup for Claude Code, Claude, Cursor, VS Code, Codex, Gemini CLI, Hermes Agent, and any other MCP client.
- **Secrets are shown once.** The registration token and the client JWT appear on the Connect tab only right after they are made. An upstream API key is not shown after submit. A 402 from the API is an upgrade prompt.
- **Hosted or self-hosted.** The app asks `GET /api/gateway/hosted`, then the static `/gateway-hosted.json`, whether the shared hosted gateway is answering. The API answers `{"available": true}` when `GATEWAY_HOSTED` is `1`, `true`, or `yes`. The static file stays `{"available": false}` as the fallback. When the host is not answering, Connect shows how to run the gateway yourself with the registration token.
- **Checkout.** `/app/checkout` mounts Stripe's embedded Checkout when billing is configured.
- **Sensors.** The app header links to the Sensors pages only when `/app/config.json` has `"sensors": true`, which a self-hosted `fizz-serve` adds when `FIZZ_SENSORS=1`.
- **Sign out** clears the supabase-js session in this browser (`scope: "local"`) and then calls `DELETE /api/session`.
- **Site pages.** `gleam run -m prerender` writes the landing, Gateway, Pricing, Enterprise, Status, Changelog, Self-host, docs, and legal pages as static HTML in `public/`, from `src/site/` and `content/docs/`. Those files are committed, and CI fails if they are out of date. It also pre-renders the app's first screen for each static `/app` URL into `public/app/`, which is build output.

User guides for the gateway screens are in [docs/gateway](../docs/gateway/README.md).

## Routes

| URL | Page |
| --- | --- |
| `/app`, `/app/sign-in` | Create account or sign in |
| `/app/gateways` | Gateway list and plan limits. `/app/start` and `/app/workspace` show the same page |
| `/app/onboarding` | Create a gateway |
| `/app/onboarding/{id}/{step}` | Older setup URLs. `server`, `tools`, `pin`, and `client` open the matching tab |
| `/app/gateways/{id}` | Overview |
| `/app/gateways/{id}/servers` | Servers |
| `/app/gateways/{id}/rules` | Rules |
| `/app/gateways/{id}/approvals` | Approvals |
| `/app/gateways/{id}/alerts` | Tool changes (also `/changes`) |
| `/app/gateways/{id}/connect` | Client setup and tokens (also `/tokens`) |
| `/app/gateways/{id}/settings` | Gateway settings |
| `/app/checkout` | Plan checkout |
| `/app/preview/{name}` | Example screens with sample data |

Links to pages outside `/app` (for example `/settings.html` and `/docs`) are full page loads. modem intercepts same-origin links, and those paths are handed back to the browser.

## Develop

From the repo root, with the API on port 3000 (`scripts/dev.sh`):

```sh
# writes app/assets/config.json from SUPABASE_URL and SUPABASE_ANON_KEY
python3 scripts/write_spa_config.py app/assets/config.json
cd app
npm ci
gleam run -m lustre/dev start
```

The dev server is `http://127.0.0.1:1234`. `/` is the sign-in screen there. `/api/*` is proxied to `http://localhost:3000/api`. Add `http://127.0.0.1:1234/app` to the Supabase redirect allow list (already listed in `supabase/config.toml` for local).

Production-shaped files:

```sh
bash scripts/build-spa.sh
node scripts/preview-spa.mjs
```

Open `http://127.0.0.1:4173/app`. The preview server uses the same rule as Vercel: a real file is served, then a folder's `index.html`, and any other `/app/...` path gets the loading shell.

## Build

`scripts/build-spa.sh` installs Gleam, OTP, and rebar3 when they are not on `PATH`, runs `gleam run -m lustre/dev build --minify`, copies `app/dist` to `public/app`, and then runs `gleam run -m prerender`. `vercel.json` sets that script as the build command. It does not compile the Rust functions; Vercel still builds `api/*.rs` itself.

The generated script tag is rewritten to `/app/fizz_spa.js` so it does not replace `/app.js`.

Public config is `public/app/config.json`:

```json
{ "supabaseUrl": "https://PROJECT.supabase.co", "supabaseAnonKey": "…" }
```

The anon key and the `sb_publishable_…` key are public. The service-role key is refused at build time and again in the client. Leave both values empty and the shell still builds; sign-in stays disabled until they are set.

## Vercel rewrites

- `/app` and `/app/` → `/app/index.html`
- `/app/:path*` → `/app/shell.html`

On Vercel, a file that exists is served before rewrites, so `/app/fizz_spa.js`, `/app/fizz.css`, `/app/config.json`, and the pre-rendered pages such as `/app/sign-in/index.html` are files. The fallback does not match `/api/*`, `/install.sh`, `/.well-known/*`, or the other pages in `public/`. `/app.html` redirects to `/app`.

## Checks

```sh
cd app && gleam format --check && gleam test
bash scripts/build-spa.sh
```

`gleam test` includes the rewrite check against `vercel.json`.

## Deploying

1. Set `SUPABASE_URL` and `SUPABASE_ANON_KEY` (or `SUPABASE_PUBLISHABLE_KEY`) on the Vercel project for Production, Preview, and Development. They are read at **build** time. Do not put the service-role key in either variable.
2. In Supabase Auth → URL configuration, allow `https://<your-domain>/app/sign-in` and the same path on each preview origin you use. The Google and GitHub provider callbacks stay Supabase's `/auth/v1/callback`.
3. Google and GitHub buttons show only for providers turned on in Supabase, which the app checks with `GET /api/auth?providers`.
