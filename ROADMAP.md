# Roadmap

Keep this list current: add items when they come up, move them to Done when shipped. Rules for the code live in `AGENTS.md`.

## Next
- Nothing queued. Add the next item here.

## Later
- Weight, VO2max, body-battery curves, HR zones and per-activity detail endpoints are not synced yet.
- Verify Garmin field names and date parameter names against real responses and the Swagger spec.
- Memory recall is keyword (FTS5) based; consider sqlite-vec embeddings.
- Name setting, so Today can say "Good morning, Yoram".
- TLS / reverse proxy.
- Visual check on a real phone, and a Docker build on the Pi.

## Not planned (and why)
- Unofficial Garmin login, writing zones or settings back to Garmin, syncing gear from Garmin: community login libraries broke in March 2026 and a blind build could lock the account. Revisit when a working flow exists.
- Native app: the PWA is the app for now.

## Done
- What's new page: `CHANGELOG.md` shown in the app (More > What's new), with the running version; the release workflow dates the Unreleased notes (2026-12-28). Release workflow step not yet run.
- Sleep stages (deep/light/REM/awake, `sleep_detail` table, stage bar, deep sleep as a factor) and "Log by hand" for nights the watch hasn't synced (2026-12-28). Stage field names are unverified against real Garmin data.
- Morning check-in, sleep vs. feel insights, personal Last night message, Ask your coach box with suggestions (2026-12-28).
