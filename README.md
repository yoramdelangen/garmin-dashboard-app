# Garmin Coach

Personal Garmin dashboard + AI coach. Rust (axum) · Datastar · maud · SQLite · Claude/ChatGPT (optional).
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
- `src/db` SQLite layer; `migrations/` (001 schema, 002 features, 003 push)
- `src/vault.rs` + `src/secrets.rs` encryption of stored secrets
- `src/ai` provider adapter (anthropic | openai) with tool calling + live model listing
- `src/coach` agent: system prompt + memory + tools (metrics, activities, goals, readiness, predict, plan, remember, recall)
- `src/web` axum routes, setup wizard, maud views (mobile-first)

## Releases and the Docker image

Images are built only when you release (`.github/workflows/release.yml`, source in `deploy/release-workflow.yml`), never on ordinary pushes. Only `linux/amd64` is built for now (ARM64 is skipped, so it won't run on a Raspberry Pi until that is added back). Images go to `ghcr.io/<owner>/<repo>`.

- **GitHub release:** create a release with tag `vX.Y.Z` (target `main`) and publish it.
- **Manual:** Actions > Release > Run workflow, enter the version `X.Y.Z`. The workflow creates the tag and the GitHub release.
- Either way the workflow bumps `version` in `Cargo.toml` and `Cargo.lock`, commits that to `main` (`chore(release): vX.Y.Z`), runs the tests, builds and publishes `:X.Y.Z`, `:X.Y`, `:X` (from 1.0) and `:latest`. If `main` is branch-protected, allow `github-actions[bot]` to push.
- Each release image ships the latest Codex and Claude Code command-line tools as of build time.
- On the Pi: put `GARMIN_COACH_IMAGE=ghcr.io/<owner>/<repo>:latest` in a `.env` next to `docker-compose.yml`, then `docker compose pull && docker compose up -d`. If the package is private: `echo <token with read:packages> | docker login ghcr.io -u <user> --password-stdin`.
