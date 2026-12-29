# Garmin Coach — working notes for Claude

Rust (axum 0.8) + maud + Datastar 1.0 (vendored `static/datastar.js`) + SQLite (rusqlite, bundled, WAL) + provider-agnostic LLM adapter.
Target: Raspberry Pi (arm64, docker compose, single container). Mobile-first server-rendered HTML; NO JS framework, NO build step.

## Rules
- One database file (`DB_PATH`), no server. All SQL lives in `src/db/mod.rs` with bound parameters only (never format user/LLM/Garmin text into SQL). Schema in `migrations/001_schema.sql` (core), `002_features.sql` (redesign) and `003_push.sql` (web push); all idempotent, applied in order on start from `src/db/mod.rs`. New tables go in a new numbered file that is added there.
- Secrets: entered via the in-app setup wizard (`src/web/setup.rs`), AES-256-GCM encrypted by `src/vault.rs` (secret name bound as AAD) and stored in the `secret` table; master key in its own 0600 file (`$SECRETS_DIR/master_key`), never in the DB. Env/file overrides in `src/config.rs::secret` win. Fail CLOSED if stored secrets can't be decrypted. `Config` must not derive Debug. Never log/echo keys. Setup POSTs stay gated on the dashboard password. Never ask the user to paste secrets into chat. Never include the `secret` table in exports.
- No `.env` needed: provider/model are chosen in the wizard (settings `ai_provider`, `<provider>_model`, `models_<provider>`); env vars are optional overrides only. Never hardcode model names.
- Garmin Personal API is READ-ONLY and loosely typed: store raw JSON, extract numbers tolerantly (`src/garmin/extract.rs`). Upserts never erase a stored value with null (COALESCE).
- Keep dependencies light (Pi compile times).
- New agent capability = a `ToolDef` + a match arm in `src/coach/mod.rs::run_tool`. Tools must return compact JSON.
- Coach must never invent metrics; always fetch via tools. Durable user facts go to `memory` via `remember` (searched with SQLite FTS5).
- UI: handlers return maud `Markup` fragments (each with a stable `id`); `datastar_sse` middleware in `web/mod.rs` turns them into `datastar-patch-elements` SSE events when the request has `Datastar-Request` (redirects become a navigation event); keep touch targets >= 44px; verify at 390px width.
- **Changelog is mandatory**: every change a user could notice (feature, behaviour change, fix, new setting or page) gets a line in `CHANGELOG.md` under `## Unreleased` in the same commit, in plain words. Pure refactors, tests and docs are exempt. Never finish a task without checking this.
- Before finishing: update `CHANGELOG.md` (see above), then `cargo check && cargo test`.

## Redesign (2026-12-24)
- New tables live in `migrations/002_features.sql`; their SQL is in `src/db/features.rs`. Logic that needs no pages is in `src/insights.rs` (summaries, recommendation rules, goal progress/planner, zones, 4-week memory).
- Pages are plain forms that POST and redirect (works without JS): `src/web/pages.rs`, `src/web/pages2.rs`. Datastar drives the setup wizard, sync, summary chips and plan generation; navigation uses CSS view transitions. Client JS only runs in a real browser: verified in jsdom, never on a phone.
- The coach (or any outside client) can never change the schedule: it calls `recommend_change`, which only creates a pending recommendation. Approving changes the plan view in this app only (Garmin API is read-only).
- AI is optional everywhere: summaries and recommendations have rule-based versions; a model only rewrites the summary text. Summary prompts are kept in a hidden background session.
- Outside access (`/mcp`) is OFF by default, opt-in in Settings, bearer token (stored encrypted), read tools + `recommend_change` only.
- Light/dark follow the system (`static/app.css` uses CSS variables + `prefers-color-scheme`).
- Tests: `cargo test`, then `bash scripts/smoke.sh` (every page + the whole first run + MCP) and `bash scripts/smoke_ai.sh` (AI paths against `scripts/fake_ai.py`).
- No Rust on the dev box? conda-forge `rust` works; use `CARGO_TARGET_DIR` outside the project folder.

## Added after the redesign
- Claude Code CLI provider (`ai_provider=claude_cli`, `src/ai/claude_cli.rs`): spawns `claude -p --strict-mcp-config --tools ""` and lets it call this app's `/mcp` with a per-start internal token (full tool set, accepted even when outside access is off). Tested with `scripts/fake_claude.py`, not with the real CLI.
- MCP Code Mode: `run_script` tool (Rhai sandbox: op/time/size limits, <=30 tool calls, only tools the caller may use). Outside tokens: read tools + `recommend_change` + `run_script`.
- Web push: own RFC 8291/8292 implementation in `src/push.rs` (p256, hkdf, aes-gcm; no push crate). VAPID key encrypted in `secret`. `AppState::notify` = inbox notice + push (respects the notification toggles). Tested end-to-end against a fake push service that decrypts like a browser (`scripts/test_push.py`). NOT tested against real FCM/APNs/Mozilla.
- PWA: manifest with icons, `/sw.js` (offline page + push), `static/push.js` (opt-in per device; iPhone needs Add to Home Screen).
- Exercise page links to a YouTube how-to search (the open database only has photos).

## Not built (and why)
- Unofficial Garmin login, writing zones/settings back to Garmin, syncing gear from Garmin: since March 2026 Garmin's Cloudflare/TLS-fingerprint protection broke the community login libraries (garth is deprecated), so a login built blind would not work and could lock the account. Zones are shown to copy by hand; gear is entered by hand and wear is computed. Revisit when a working flow exists.
- Native app: needs Xcode/Android toolchains; the PWA is the app for now.
- Real-Garmin verification, visual check at 390px, Docker build on the Pi.

## Open items
Planned work is tracked in `ROADMAP.md` (keep it updated). Older notes:
- Verify Garmin field names / date param names against real responses and Swagger.
- Weight, VO2max, body-battery curves, HR zones and per-activity detail endpoints not yet synced.
- Memory recall is keyword (FTS5) based; consider sqlite-vec embeddings later.
- TLS/reverse proxy.

## UI / layout (matches the Design canvas)
- Fonts are self-hosted in `static/fonts` (Inter, Space Grotesk, variable woff2, SIL OFL). No external requests.
- Phone: bottom tab bar. >=768px: icon rail. >=1100px: 232px sidebar, Today uses two columns (`.dcols`). Same `nav.tabs` markup, CSS only.
- Cards are flat (no border), radius 16, padding 12; list rows get a 44px icon tile (`pages.rs::row_icon`).
- `static/busy.js` shows loaders and disables buttons during requests; API key inputs are `type=text.secret` (no autofill).
- Visual check: `OUT=data/dumpN bash scripts/dump_pages.sh <bin>` then screenshot at 390/820/1280.
- Dev: `bash scripts/dev.sh [watch]`. Claude Code CLI is auto-detected for the AI step.
- Themes: `static/themes.css` (classic + aurora, paper, orbit, pearl, cockpit) are CSS-only overrides keyed on `html[data-theme]`; chosen in Settings > Appearance (`static/theme.js`), stored per device in the `theme` cookie, applied before paint by an inline script in `views.rs` (`?theme=name` also works, for screenshots). Fonts (Manrope, Sora, JetBrains Mono, Instrument Serif) are self-hosted. New components must use the CSS variables (`--bg --card --fg --acc ...`), never hard-coded colours.
- AI providers (`src/ai`): `anthropic`, `openai` (API keys, in the vault) and `claude_cli`, `codex_cli` (command-line tools, no key). The CLIs reach the app's own MCP server with the in-memory internal token and have shell/file/web tools off (Claude: `--tools ""`; Codex: read-only sandbox, `--disable shell_tool` etc., token via env var `COACH_MCP_TOKEN`, prompt via stdin). Setup step 3 is a 4-way picker; CLI sign-in is `src/ai/cli_login.rs`: runs `claude auth login` / `codex login --device-auth` inside a pty (`script`), keeps the process alive in `AppState.login`, shows the URL (and Codex's device code, or a paste box for Claude's code) and polls `/setup/cli/status`. Only fixed commands run; pasted codes are charset-checked. Tool sign-ins live in `$HOME` (`/data/app/home` in Docker, mode 0700): never export or log that folder. Dockerfile downloads the latest tools at build (`--build-arg CLI_REFRESH=$(date +%s)` to refresh).
- Coach chat: `/session/{id}/send` (Datastar) returns a patched `#msgs` (`pages2.rs::chat_block`) with inline pending-recommendation cards; `static/chat.js` adds the optimistic user bubble and typing indicator. Assistant text is rendered as Markdown by `src/web/md.rs` (pulldown-cmark; raw HTML escaped, images dropped, only http/https/mailto links, `rel=noopener nofollow`). Never render model text any other way. Commit `Cargo.lock` (Docker uses `--locked`).
- Goals: several active aims allowed; `parse_target` is forgiving and `aim_add` always reports errors via `?err=`. Events form uses Datastar signals (`kind`, `impact`) to show only relevant fields.
- Release: `.github/workflows/release.yml` (source `deploy/release-workflow.yml`) runs only on a published GitHub release or a manual dispatch with a version; it bumps Cargo.toml/Cargo.lock, commits to main, and publishes linux/amd64 only (ARM64 skipped for now) to ghcr.io. No builds on ordinary pushes.
- Changelog: `CHANGELOG.md` (repo root) is embedded with `include_str!` and shown in the app at `/changelog` (More > What's new, `src/web/changelog.rs`; the Dockerfile copies it into the build stage). Every user-visible change adds a line under `## Unreleased` (Added / Changed / Fixed, plain words for the person using the app). The release workflow renames that heading to `X.Y.Z - date` and leaves a new empty `## Unreleased`, and commits it to main together with the version bump. The release fails if `## Unreleased` is empty, so the notes must be on main before you release.
- PWA icons follow the chosen theme: `scripts/make_icons.py` writes `static/icons/<theme>*.svg` and `static/manifests/<theme>.json` (PNGs are rendered from the SVGs; regenerate when a theme's colours change). The theme boot script in `views.rs` and `static/theme.js` point the manifest, favicon and apple-touch-icon at the current theme. An installed app keeps the icon it was installed with.
- One page per activity: `/activity/{id}` with linkable tabs (`?tab=laps|feel`, plain links). Run parts live in `web/running.rs` (`run_stats/run_zones/run_intervals/run_laps`); other types use `generic_stats`. `/running/{id}` only redirects. Add new type-specific blocks there, not new pages.

## Morning check-in + sleep & feel (2026-12-28)
- `migrations/004_checkin.sql`: table `checkin(date, rested 1-5, legs, tags JSON)`, one per morning, SQL in `src/db/features.rs`. Paired by date with that morning's `daily` row.
- `src/feel.rs` (pure, unit-tested): `pairs`, `read` (Pearson r for hours/HRV/RHR/score/battery + tag effects, needs `NEEDED`=10 synced nights and >=3 nights per tag before claiming anything), `night_message` (personal "Last night" text, works before the night has synced), `together`/`disagree`, `suggestions` (ask box).
- `src/web/today.rs`: Today parts (night card `#night`, Watch/You/Together row, check-in form, Sleep & feel card with server-rendered SVG scatter, Ask box). POST `/checkin` (plain form -> redirect), POST `/ask` (new chat -> 307 to `/session/{id}/ask`). `static/ask.js` only adds the suggestion dropdown. "Recent workouts" list removed from Today (runs: ask the coach / Activity tab).
- Coach tool `get_sleep_feel` (also allowed for outside MCP tokens; read-only).
- Not verified: real Garmin data, a real phone. Smoke activity checks fail on a Monday (demo data has no activity in the current week): pre-existing.
- Sleep stages + hand-logged nights (`migrations/005_sleep_detail.sql`, table `sleep_detail`, source `garmin|manual`): `extract::sleep_stages` reads `deepSleepSeconds` etc. (field names NOT verified against a real response), sync stores them via `sleep_garmin_put`. POST `/sleep/log` (bed/wake time) only works when the watch has no sleep for today; a later sync replaces the manual night. Manual nights are labelled in the UI and counted separately in `feel::Read.manual`.
- Coach answers run as a background task per chat (`src/chatrun.rs`, started by `/session/{id}/send`) and reach the page over SSE (`/session/{id}/events`, applied by Datastar `data-init`). They survive a refresh; a server restart loses an answer in progress. The no-JS fallback `/session/{id}/ask` is synchronous.
- Chats can be named, pinned and tagged (`db/organise.rs`, `web/organise.rs`, migration 006). A chat can have several tags; the context text of each tag is added to the system prompt for that chat (`coach::session_context`, capped 1500 chars per tag / 4000 total). `/sessions` is the list on phones and tablets; on desktop (>=1100px) the same list is a fixed second sidebar next to the nav.

## Sign-in (src/web/login.rs, passkey.rs)
- Browsers sign in on `/login` with the dashboard password and get a random `coach_session` cookie (HttpOnly, SameSite=Lax, Secure behind https). Only its SHA-256 is stored (`login_session`), 30 days sliding. The browser is never sent a Basic prompt; Basic still works for scripts (`curl -u coach:...`). Wrong passwords are slowed down and locked per client for 15 min after 6 tries (in memory).
- `next` must be a local path (`login::safe_next`). Unauthenticated: a page request gets the sign-in form at the same address (401, no redirect; `next` is that address), Datastar requests reload the page, other requests get 401. `/mcp` keeps its own bearer token; `/static`, `/healthz`, `/login`, `/login/link`, `/passkey/login/*` are public.
- QR sign-in: Settings → "Sign in another device" makes a one-time link (2 min, in memory) and draws it as a QR (`qrcode` crate). The GET only shows a button; the POST uses the token, so link previews can't burn it.
- Passkeys: WebAuthn ES256 checked with p256, no WebAuthn crate (webauthn-rs needs OpenSSL). Registration takes the public key from `getPublicKey()` (static/passkey.js). Needs https or localhost; the origin and RP id come from the Host / X-Forwarded-* headers, so the reverse proxy must forward them.
- Two-step verification (`src/web/twofa.rs`): TOTP (RFC 6238, SHA-1, 6 digits) from an authenticator app, secret sealed in the vault as `totp_secret`, a code is good once (`totp_last`), plus 8 one-time recovery codes stored as hashes. After the password, `/login/2fa` asks for the code (5 tries, 5 min). While it is on, Basic auth is refused (a bare password must not be enough) and a passkey must verify the user (PIN/face/fingerprint). A signed-in device that makes a QR link has already passed 2FA. Turning it off or making new recovery codes needs a code.
- PWA updates: `/sw.js` gets a `const BUILD` (app version + hash of everything in `static/`, `pages2::build_id`) put in front of it, so any release or static edit changes the file. `static/update.js` (every page) registers it and, when a new worker is installed while an old one controls the page, shows a "Refresh" bar; the button sends `skip` (the worker has no automatic `skipWaiting`) and the page reloads on `controllerchange`. It re-checks when the app comes back to the foreground and every 30 min. Settings → "App version" shows the build id and a "Check for updates" button (asks the server now and reports "latest" or opens the bar).
- Version label (`src/version.rs`, `build.rs`): releases (optimised builds) show only `Version X.Y.Z`; development (debug) builds add `dev build #<commit count> · built <local time> · commit <sha>` (and "uncommitted changes"). `build.rs` re-runs when `src`, `migrations`, `static/sw.js` or the git HEAD change, so the time is the time of the last build; the Dockerfile must copy `build.rs`. The build time also feeds the service-worker build id, so a rebuilt server offers the Refresh button.
