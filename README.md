# Garmin Coach

Personal Garmin dashboard + AI coach. Rust (axum) · HTMX · maud · SQLite · Claude/ChatGPT (optional).
One binary, one database file, no server to run, no `.env` needed.

## Run it
```bash
BIND_ADDR=127.0.0.1:3000 cargo run        # local only; then open http://localhost:3000
# or, on the Pi / anywhere with Docker:
docker compose up -d --build              # http://<host>:3000
```
Open the page: a **setup wizard** guides you through
1. a dashboard password (user `coach`),
2. your Garmin Personal API key (required, tested live),
3. an AI key for Claude or ChatGPT (**optional**, tested live, skippable). The app asks the provider which models your key can use, preselects one, and lets you switch any time on the Setup page,
4. importing your last 30 days.

## Where things live
| What | Where |
|---|---|
| All data (health, activities, goals, plans, coach memory + chat) | one SQLite file: `data/coach.db` (Docker: `./data/db/coach.db`) |
| Garmin key, AI keys, dashboard password | same file, **AES-256-GCM encrypted** (`secret` table, never exported) |
| Vault master key | `secrets/master_key` (Docker: `./data/app/secrets/master_key`), owner-only, **separate from the database** |

A copy of the database alone reveals nothing. Back up the database and the master key **separately**
(a backup that holds both is a plaintext backup). `cargo run -- backup <file>` makes a consistent copy while the app runs.

If the master key is lost the app locks itself (HTTP 503) instead of opening the setup page. Restore `master_key`, or
start fresh by removing the secrets: `sqlite3 data/coach.db "DELETE FROM secret; DELETE FROM setting;"` and restart.

Encryption protects dumps and backups, not a compromised host (the running app has to decrypt). The first visit can set
the password for whoever reaches the page first: do the first setup on your LAN, and put it behind Tailscale or a TLS
reverse proxy before exposing it further.

## CLI (works while the app is running)
```bash
cargo run -- sync 30      # backfill 30 days from Garmin
cargo run -- seed 90      # demo data (optional)
cargo run -- export       # exports/{daily,activities,memory}.json (never includes secrets) for analysis in a Claude chat
cargo run -- backup out.db
```

## Garmin Personal API
Create a key in Garmin Connect (web) and paste it into the wizard (never into chat or git). The app exchanges it for a
24h bearer token and polls read-only endpoints every 3h. Date-parameter names for some endpoints are not fully documented;
if a sync logs HTTP 400, check Swagger and adjust `src/garmin/sync.rs`.

## Advanced overrides
Optional env vars (all listed, commented out, in `.env.example`) win over the wizard: `BIND_ADDR`, `DB_PATH`, `SECRETS_DIR`,
`AI_PROVIDER`, `ANTHROPIC_MODEL`, `OPENAI_MODEL`, `GARMIN_BASE_URL`, `*_API_KEY` / `*_API_KEY_FILE` for Docker secrets.

## Layout
- `src/garmin` client + sync + tolerant field extraction
- `src/db` SQLite layer; `migrations/001_schema.sql`
- `src/vault.rs` + `src/secrets.rs` encryption of stored secrets
- `src/ai` provider adapter (anthropic | openai) with tool calling + live model listing
- `src/coach` agent: system prompt + memory + tools (metrics, activities, goals, readiness, predict, plan, remember, recall)
- `src/web` axum routes, setup wizard, maud views (mobile-first)

## Releases and the Docker image

Images are built by GitHub Actions (`.github/workflows/docker.yml`, a copy lives in `deploy/docker-workflow.yml`) for `linux/amd64` and `linux/arm64` and published to `ghcr.io/<owner>/<repo>`.

- Push to `main` -> `:edge`. Pull request -> tests + a build that is not published.
- Release: set `version` in `Cargo.toml` (e.g. `0.2.0`), commit, then `git tag v0.2.0 && git push origin v0.2.0`. The tag must match `Cargo.toml`. That publishes `:0.2.0`, `:0.2` (and `:0` from 1.0 on), `:latest` and creates a GitHub release.
- Each release image ships the latest Codex and Claude Code command-line tools as of build time.
- On the Pi: put `GARMIN_COACH_IMAGE=ghcr.io/<owner>/<repo>:latest` in a `.env` next to `docker-compose.yml`, then `docker compose pull && docker compose up -d`. If the package is private: `echo <token with read:packages> | docker login ghcr.io -u <user> --password-stdin`.
