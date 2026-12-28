# Roadmap

Keep this list current: add items when they come up, move them to Done when shipped. Rules for the code live in `CLAUDE.md`.

## Next
- **Sleep stages.** Store deep / light / REM / awake per night (new columns or a `sleep_stage` table in a new numbered migration, tolerant extraction in `src/garmin/extract.rs`, COALESCE upserts). Verify the field names against a real Garmin response first. Then show the stage bar on the Last night card and add deep sleep to the factors compared in `src/feel.rs`, so "why does 5 h feel better than 8 h" can look at deep sleep and not only hours.
- **"Log by hand" on the night card.** For when the watch hasn't synced: enter bedtime, wake time and (optionally) a quality guess. Stored as a manual night that Garmin data never overwrites with null, and flagged as manual in the UI. It should count towards the 10 check-ins for a first read in Sleep & feel, but be marked so manual hours are not mixed up with watch hours silently.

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
- Morning check-in, sleep vs. feel insights, personal Last night message, Ask your coach box with suggestions (2026-12-28).
