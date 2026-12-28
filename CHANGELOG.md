# Changelog

What changed between versions, in plain words. The newest version is first. This file is shown in the app under More > What's new, so write for the person using the app, not for developers.

Rules: add a line under `## Unreleased` for every change you would notice as a user. The release workflow turns that heading into the version number and date.

## Unreleased

### Added
- A sign-in page with your password, replacing the browser's pop-up login. You stay signed in on a device for a while after you last open the app.
- Passkeys: sign in with your phone's or computer's fingerprint, face or screen lock (needs an https address). Add and remove them in Settings > Sign-in.
- Two-step verification with an authenticator app, plus recovery codes in case you lose the app.
- Sign in another device by scanning a QR code from a device you are already signed in on.
- Sign out on this device, or on all devices at once.

### Changed
- After updating you have to sign in once with your password, because the old browser login no longer applies.

## 0.0.4 - 2026-12-28

### Added
- What's new page (More > What's new) with this changelog and the version you are running.
- Chats can be named, pinned and tagged. Tags give the coach extra context for that chat.
- The message box in a chat grows while you type, and the coach's answer appears live as it is written.

### Changed
- Page headers stay at the top while you scroll.

### Fixed
- Sync only writes summaries for nights and workouts from the last two weeks, so an old import no longer floods you with summaries.
- The chat message box sits right above the bottom navigation bar.

## 0.0.3 - 2026-12-28

### Added
- Today: a morning check-in, sleep and feel insights, a personal message about last night, and an "Ask your coach" box with suggested questions.
- Sleep stages (deep, light, REM, awake) with a stage bar. Deep sleep now counts in the readiness score.
- "Log by hand" for nights your watch has not synced.

### Notes
- Sleep stage field names have not been checked against real Garmin data yet.

## 0.0.2 - 2026-12-27

### Added
- One page per activity, with tabs you can link to (laps, feel).
- Weeks in activity lists are labelled with their number (W01 to W52).
- App icons and the install manifest follow the theme you chose.

## 0.0.1 - 2026-12-27

First tagged release.

### Added
- Today with readiness, sleep, activities and the coach's summaries; sync from the Garmin Personal API.
- Coach chat with Markdown answers, pending recommendations you can approve or decline, and memory of the last four weeks.
- Several goals at once, with a planner and a "Which goal should I focus on first?" button.
- Life events and injuries that soften the plan while they are open.
- Six themes (Classic, Aurora, Paper, Orbit, Pearl, Cockpit), chosen in Settings.
- AI through Claude or ChatGPT (API key) or through the Claude Code or Codex command-line tools.
- Optional outside access (MCP), push notifications and install as an app (PWA).
- Docker image published to ghcr.io (amd64).
