# Changelog

What changed between versions, in plain words. The newest version is first. This file is shown in the app under More > What's new, so write for the person using the app, not for developers.

Rules: add a line under `## Unreleased` for every change you would notice as a user. The release workflow turns that heading into the version number and date.

## Unreleased

### Added
- Laps and splits now show on the Overview page of a run, under the key numbers, as well as on the Laps tab.
- When a run followed a planned session, the Overview shows "Planned vs actual" (time, distance, zone and bpm, pace) and every work lap is marked against the planned zone and pace: ✓ on target, ↑ above, ↓ below. Warm-up, recovery and cool-down laps are shown but not judged.
- When Garmin cannot give the laps of a run, the page now says why instead of "fetched on the next sync".
- You can send photos to the coach: tap the picture button in the chat box (or paste a screenshot on a computer), add up to 3, and ask about them, for example a screenshot of your Garmin zones or a meal. Photos are shrunk on your device first, shown in the chat and kept with it (deleted with the chat). Works with the Claude API and ChatGPT API providers; the command-line providers can only read text, so the button is hidden for them.
- Your average heart rate during sleep is now synced from Garmin: it shows on the Sleep page (tile and 4-week comparison) and the coach can read it. Nights already synced are filled in automatically.
- Zones fill themselves from your Garmin data: the threshold heart rate comes from the newest run where Garmin reports it, the max heart rate from your highest run heart rate of the past year, and the zones follow from those. The Zones page says where each number came from; type a value only if you want to override it.
- Heart-rate zones can follow Garmin's default setup: enter your lactate threshold heart rate on the Zones page and tap "Garmin zones from threshold" to get Z1 64-75%, Z2 76-85%, Z3 86-97%, Z4 98-102% and Z5 above 103%. The coach and the plan use these bpm ranges, and the zones are now named like Garmin's (Warm-up, Easy, Aerobic, Threshold, Maximum).

### Changed
- On iPhone the page scrolls under the clock and notch, with no coloured strip; the page title bar stays solid so text never shows through it. If the blur behind the clock comes back, tell us.
- The message box in chats and on the plan looks like the Claude app: one rounded box that grows while you type, with a round send button inside it, in the style of your theme. On a phone the tab bar steps aside while the keyboard is open and the chat stays scrolled to the newest message.
- On phones the version number is only shown at the bottom of the More pages, no longer under every page.
- Text is a bit smaller on phones, in chats and tables most of all. The message box and the Send button line up, nothing shows below the floating tab bar in a chat, and the "..." button of a chat no longer jumps up when its menu opens.

### Fixed
- Laps and splits were never synced: Garmin does not offer them as plain data to personal keys, only inside each activity's file. The sync now reads the laps from that file (warm-up, intervals, recoveries, cool-down, with distance, time, heart rate, cadence and climb). Runs without laps are asked for again after a day, not on every sync. You need to rebuild and sync once; up to 25 runs are filled in per sync, newest first.

## 0.1.0 - 2026-12-29

### Added
- Training plans now work in heart-rate zones and tempos: every run has a zone (Z1-Z5 with your bpm range), a target pace and, for quality sessions, a structure such as warm-up, 4x4 min Z4, cool-down. The coach is told your zones and must follow them.
- Tap a session in the plan calendar (or in Coming up) to see its details: duration, distance, zone and bpm, tempo, structure, and your zone table.
- Ask the coach straight from the Training page and from every session: type in the box (it grows with your text), send, and you land in a chat that already knows your plan, with your question in it and the answer coming in. Empty chats about the plan show quick starter questions.
- Chats can be deleted: tap the "..." on a chat in the Chats list, or right-click / long-press the chat. You are asked to confirm first.
- A sign-in page with your password, replacing the browser's pop-up login. You stay signed in on a device for a while after you last open the app.
- Passkeys: sign in with your phone's or computer's fingerprint, face or screen lock (needs an https address). Add and remove them in Settings > Sign-in.
- Two-step verification with an authenticator app, plus recovery codes in case you lose the app.
- Sign in another device by scanning a QR code from a device you are already signed in on.
- Sign out on this device, or on all devices at once.
- A "new version is ready" bar with a Refresh button when the installed app has an update, and a "Check for updates" button in Settings.
- The version number shows at the bottom of the sidebar and of every page. Development builds also show the build number and time.
- Rename a chat in place: hover the title, click the pencil, then Save or Discard.
- The coach can now add and finish goals and put workouts on your weekly schedule when you ask or agree.
- Training plans with dates: ask the coach (or use the form on the Training page) for an 8 to 12 week plan. It is saved as a draft first and changes nothing until you activate it. An active plan replaces your weekly schedule on the days it covers, shows on Today, and is matched with your Garmin activities.
- Pick your training days. Plans only use those days.
- The coach suggests adjusting your plan after three short nights, three low-readiness days, a new injury or missed sessions. It only suggests: you say yes, review the before and after, and approve again.

### Changed
- On iPhone the page now scrolls edge to edge under the clock and notch, with no coloured strip. If the blur behind the clock comes back, tell us.
- The Plan tab and "AI training plans" are now one Training tab. It shows your plan as a table (your training days across, four weeks down, with week numbers). The weekly schedule is still there as "Weekly routine". The old addresses /plans and /schedule open the same page.
- On a desktop or tablet the text and spacing are smaller so more fits on screen.
- Sleep shows as hours and minutes (6 h 36) instead of decimals.
- When you need to sign in, the sign-in form appears on the page you asked for instead of redirecting. The username is always asked and is filled in when this device has signed in before.
- Buttons stacked in a card now have spacing between them.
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
