# timewent — design

> see where your time went.

timewent is a tiny, local-first macOS tracker. You press start (or let auto start do it), work,
and it tells you what you actually spent that time on, without you labelling anything. This
document describes how it works today: what it records, how it turns that into an answer, and
how the app behaves.

## 1. Principles

1. **Lightweight.** Small binary, low memory, about 0% CPU while idle. No framework where none is needed.
2. **A small tool, not a dashboard.** Black, monospace, terminal feel. One glance gives one answer;
   detail is one click away.
3. **Metadata only.** No screenshots, no keystrokes, no clipboard reads, no page or file contents.
   Input is measured as *seconds since the last event* per event type, so the app is
   structurally unable to log keys.
4. **Local only.** Data never leaves the Mac. The only network call is the update check: at launch and
   once a day (on by default; it only announces, never installs), and when you press `Check for updates`.
5. **Raw ≠ interpreted.** Raw samples are stored and never changed. Everything you see is derived
   by a pure, deterministic function `f(samples, config)` and is recomputed whenever the config
   changes — including for past sessions.
6. **Explainable.** Every derived number can answer "why?": segments carry structured evidence that
   renders as plain sentences.
7. **Tested first.** The core crate has no I/O and is unit-tested, including golden tests on
   recorded sample streams.

## 2. Architecture

### 2.1 Crates

```
timewent-probe   (macOS, impure, thin)   one Sample per poll
      ▼
timewent-store   (SQLite)                raw samples, append-only
      ▼
timewent-core    (pure)                  context → presence → segments → attribution → summary → report
      ▼
src-tauri        (glue)                  tracking loop, IPC commands, tray, peek, login item
      ▼
ui/              (vanilla TypeScript)    the pill and the panel
```

| crate / dir | depends on | notes |
|---|---|---|
| `crates/timewent-core` | serde, url | No clock, filesystem, OS or randomness. Time always arrives as data. |
| `crates/timewent-store` | core, rusqlite (bundled) | Migrations by `PRAGMA user_version`. |
| `crates/timewent-probe` | core | `Probe` trait; `MacProbe` (real) and `FakeProbe` (scripted, for tests). Dev binary `timewent-probe-dump` prints samples as JSONL. |
| `src-tauri` | core, store, probe | Tauri 2 app, bundle id `dev.timewent.app`. |
| `ui` | `@tauri-apps/api` | Vite + vanilla TS, no UI framework. `mock.ts` runs the UI in a plain browser. |
| `fixtures` | — | Recorded/synthetic sample streams (`.jsonl`) and expected outputs. |

### 2.2 Data flow

A background thread samples every `poll_interval_ms` on absolute deadlines and appends to the
store. While the screen is off or locked it stores no samples: it only checks the screen state
every 2 s and records each transition as an event (§3.4). Views are computed on request from
raw samples and events. The open session is kept in an
incremental segmenter that re-segments only the open tail; it is property-tested to stay
byte-identical to a full recompute. Closed sessions never change, so their summaries are cached
per config.

## 3. Samples

### 3.1 What a sample holds

| field | meaning |
|---|---|
| `ts_ms` | wall clock at poll time (unix ms) |
| `app_name`, `bundle_id` | the frontmost app |
| `window_title` | focused window title (needs Accessibility permission; empty otherwise) |
| `url` | the active tab's URL, browsers only, when obtainable |
| `idle` | seconds since the last key, mouse move, click and scroll — four numbers, never content |
| `locked` | screen locked, screensaver, or login window frontmost (no sample is stored then, §3.4) |
| `media_active` | something holds the display awake (video playback, a call) |
| `audio` | what is playing sound: `{ bundle_id, app, title, host }`, or nothing |

### 3.2 Where it comes from (macOS)

- **Frontmost app:** `NSWorkspace.frontmostApplication`.
- **Window title:** Accessibility API (`AXFocusedWindow` → `AXTitle`), 0.25 s messaging timeout.
- **URL:** AppleScript to the browser (Chromium family: active tab of the front window; Safari:
  front document; Firefox: not available). Asked only when (app, title) changes, or every 5 s for
  untitled windows. Timeout 750 ms; a timeout backs off 5 s, a denial 30 s.
- **Idle:** `CGEventSourceSecondsSinceLastEventType` for key down, mouse moved, left mouse down
  and scroll wheel. No event tap, no Input Monitoring permission.
- **Locked:** `CGSessionCopyCurrentDictionary`; `loginwindow` / `ScreenSaver.Engine` frontmost also count.
- **Display off:** `CGDisplayIsAsleep(CGMainDisplayID())` — display sleep, `pmset displaysleepnow`,
  a closed lid. Read with the idle times and the lock state in one cheap check, never stored in a
  sample.
- **Media:** any process holding a `PreventUserIdleDisplaySleep` power assertion.
- **Audio:** a `PreventUserIdleSystemSleep` assertion owned by `coreaudiod` with `audio-out`; the
  player is its on-behalf-of process. One source per sample (not-frontmost first, then music
  players, browsers, others). Titles via AppleScript (Spotify/Music: `name — artist`; browsers: the
  first tab on a media host), only when the source changes or every 30 s.

Nothing is read while the screen is off or locked. A sample costs ~1.5 ms; a URL lookup (on
change only) ~110–140 ms.

### 3.3 What is never collected

Keystrokes or their contents, screenshots, clipboard contents, page or file contents, and
anything from other users or the network. The only text recorded is what macOS already shows:
app names, window titles, URLs and now-playing titles.

### 3.4 Screen and power events
While a session records, every screen and power transition is stored as an event
`(ts_ms, kind)`:

| kind | when |
|---|---|
| `screen_off` / `screen_on` | the main display went to sleep / woke |
| `locked` / `unlocked` | the session locked (or the lock screen / screensaver came up) / unlocked |
| `sleep` / `wake` | the Mac slept: wall-clock time passed while the monotonic clock stood still (more than 5 s) |

While the screen is off or locked no samples are stored and nothing is read but the screen state,
every 2 s. Sampling resumes on the tick that sees the screen on and unlocked, at the same instant
as the event.

## 4. Presence

Each sample is **active**, **reading** (passive), **watching** or **away**, from
`idle = min(idle times)`:

| condition | presence |
|---|---|
| `locked` | away |
| `idle < passive_after_s` (45 s) | active |
| `media_active` | watching |
| `idle < away_after_s` (180 s) | reading |
| otherwise | away |

- **Backdating:** within a maximal stretch of non-active samples (a gap breaks it), if any sample
  is away, every reading sample in that stretch becomes away. Reading then walking off is away
  from the start of the stretch; reading then scrolling stays reading. A stretch that ends where
  the screen went off or locked (§6.1) ends in away the same way.
- **Watching:** media playing or a call (`media_active`, not locked) with no input. It is never
  away, however long the idle, and is exempt from backdating: watching stays watching even if you
  walk off afterwards. When the frontmost thing is in category `comms` the same state is named
  `In a call`, otherwise `Watching` (one presence; the label is derived).
- **In use** = active + reading + watching. Away, screen off, asleep and untracked gaps never
  count.

## 5. Context derivation

Each sample gets a context `{ key, label, detail, category }`. First matching rule wins.

### 5.1 Code editors
VS Code, VS Code Insiders, Cursor, Windsurf. The title is parsed: leading dirty markers
(`●`, `•`, `* `) stripped, split on ` — ` (fallback ` - `), trailing app names dropped. Two or
more tokens → detail = file, label = project; one token → label only; none → the app name, and
such an editor (no parsed project) is an ordinary app context, never a project. Key `code:{label}`,
category `code`.

### 5.2 Browsers
Chrome, Arc, Brave, Safari, Edge, Firefox. With a URL, the host is lowercased and `www.` dropped:
- host in `labels` → that label and category (checked first, so explicit labels win);
- host in `docs_domains`, or `docs.*`, or `*.readthedocs.io` → key `web:docs`, label `docs`,
  detail = host, category `docs`;
- otherwise label = host, category `web`.

Detail is the page title. Without a URL: key `app:{app}`, category `web`.

### 5.3 Other apps
Key `app:{app}`, label = app name, detail = window title, category from `app_categories`
(bundle id → category), else `app`.

### 5.4 Categories
`code · ai · docs · web · media · social · comms · design · notes · app`. Rows say *what* (a
project, an activity, an app, a site); categories say *what kind*. Defaults:

| category | apps (`app_categories`) | sites (`labels`) |
|---|---|---|
| code | Terminal, iTerm2, Ghostty, Warp, Xcode, JetBrains IDEs, Postman, TablePlus | localhost |
| ai | — | chatgpt.com, chat.openai.com, claude.ai, gemini.google.com |
| media | Spotify, Music | youtube.com, music.youtube.com, netflix.com, twitch.tv, open.spotify.com, soundcloud.com |
| social | — | x.com, twitter.com, instagram.com, reddit.com, facebook.com, linkedin.com |
| comms | Slack, Mail, Messages, WhatsApp, Discord, Zoom, Teams | mail.google.com, outlook.live.com, app.slack.com, web.whatsapp.com, discord.com, meet.google.com, zoom.us |
| design | Figma | figma.com |
| notes | Notion, Obsidian, Notes | notion.so |
| web | — | github.com, google.com, docs.google.com |

Docs domains: developer.mozilla.org, docs.rs, doc.rust-lang.org, stackoverflow.com,
developer.apple.com, v2.tauri.app, docs.python.org. New built-in labels and app categories are
merged into a saved config on load; the user's own entries win.

### 5.5 Passthrough apps and timewent itself
Launchers and system UI that briefly take focus are never a context of their own:
Spotlight, Raycast, Alfred, Dock, Control Center, Notification Center, screenshot UI,
SecurityAgent, UserNotificationCenter, SystemUIServer, WindowManager and CaptiveNetworkAssistant
(`passthrough_bundle_ids`). timewent's own window follows `count_self` (default off): off, it is
passthrough; on, it is an ordinary app context.

## 6. Segmentation

### 6.1 Runs and gaps
Each sample's effective key is `away` when away, else its context key. Consecutive samples with
the same key form a run. A timestamp jump larger than `gap_after_s` ends the run, and the missing
time is cut by the events (§3.4) into:

- **screen off** — inside a screen_off/locked → screen_on/unlocked interval (locked counts as
  screen off): recording paused;
- **asleep** — inside a sleep → wake interval;
- **gap** (not tracked) — anything else: a crash, the app not running, an opening event without
  its closing one.

Unexplained slivers no longer than `gap_after_s` join a neighbouring piece. A sample lasts until
the next sample in the same gap-free block (the last one lasts `poll_interval_ms`), so segments
tile time exactly.

### 6.2 Absorption
A non-away run shorter than `transient_max_s` is a **transient** and never a segment of its own:
- between two runs with the same key, the three merge; the short run becomes an interruption;
- otherwise it attaches to the previous run, or the next one if there is no previous.

Its time counts toward the host. Hosts are never away and never across a gap; with no host on
either side, the run stays as its own glance, so time is never lost.

### 6.3 Kinds
Away runs → **away**. `transient_max_s ≤ duration < glance_max_s` → **glance**. Everything
else → **focus**. Missing time is **screen_off**, **asleep** or **gap** (§6.1); none of them is
in use or away, and like gaps they break focus stretches, attribution and absorption. Each
segment carries its active, reading and watching time separately.

### 6.4 Passthrough runs
A passthrough run shorter than `glance_max_s` is absorbed like a transient, whatever the
neighbour. A longer one becomes a `pass:{bundle_id}` glance that hosts nothing and is credited to
nobody: it counts toward in-use time but never becomes a row (see §8.5).

### 6.5 Thresholds

| setting | default | meaning |
|---|---|---|
| `poll_interval_ms` | 1000 | sample period (min 250) |
| `passive_after_s` | 45 | idle this long → reading |
| `away_after_s` | 180 | idle this long → away |
| `gap_after_s` | 5 | clock jump longer than this → not tracked |
| `transient_max_s` | 3 | runs shorter than this are absorbed |
| `glance_max_s` | 10 | runs shorter than this are glances; passthrough cap |
| `support_window_s` | 600 | research window for attribution (§7.2) |
| `attribute_projects` | true | turn project attribution off |
| `count_self` | false | count time spent looking at timewent |
| `auto_split_after_s` (pref) | 1800 | auto mode ends a session after this long away (min 300) |

Constraints: passive < away, transient < glance, and the gap threshold longer than one sample.
Invalid configs are rejected with a message naming the setting.

## 7. Attribution

### 7.1 Projects
Projects are the labels of code-editor contexts in the range (editors with no parsed project are
excluded). Names compare case-insensitively, with `-` equal to `_`. A segment matches a project
directly when:
- its URL is a repository URL (`github.com/{owner}/{repo}`, GitLab paths up to `/-/`) whose repo
  is a known project — authoritative; or
- its title contains the project name as a whole token (a terminal's directory, a chat title, a
  pull request title), covering at least 50% of the segment's time; or
- it is `localhost`, attributed to the project of the nearest code segment in the same block.

### 7.2 Research
An `ai` or `docs` segment between two blocks of the same project P counts for P when no away or
gap lies between them and the span is within `support_window_s`. Anchors are code segments and
direct matches; unattributed segments in between do not break it; plain `web` (including
YouTube) is never research.

Attributed segments roll up into one **project row** (key `code:{P}`, category `code`) with a
breakdown by category, e.g. `code 38m · ai 12m · docs 7m`.

### 7.3 Your activities
An activity is a name plus member apps (bundle ids) and sites (domains, subdomains included). A
sample whose app or host matches becomes `act:{name}`; apps match before domains, and the first
activity in list order wins. Your grouping beats inference: members are never attributed to a
project, never anchor one, and are never research. Activity rows have a breakdown by member
(`VS Code 38m · iTerm2 10m`), details from all members, and the category of the largest member.
The editor offers members from what timewent saw in the last 30 days (up to 50 apps and 50
sites, by time), so you never type a bundle id.

## 8. Summary

### 8.1 Rows and shares
Focus and glance time is grouped by row key — a project, an activity, or a context — sorted by
time, then key. Each row has its time, its **share of in-use time**, its breakdown, and its
details (files, pages), largest first. The panel shows the top 5; the rest are one click away.

### 8.2 Focus and switches
- **Longest focus:** the longest stretch of adjacent segments with the same row key; passthrough
  segments are transparent but add no time; away, gaps, screen off and asleep break it.
- **Switches:** boundaries between such stretches not separated by away, a gap, screen off or
  asleep.

### 8.3 Categories
Time per category over in-use time, using each segment's own category: research done for a
project still counts as `ai` here.

### 8.4 Listening (♪)
Audio playing from something that is *not* what is on screen: a background player, or a browser
whose visible tab is not the one playing. Locked time, calls and runs shorter than `glance_max_s`
(notification sounds) are ignored. Listening is a parallel lane: it is never added to any total.

### 8.5 Not shown
Uncredited passthrough time (§6.4) counts toward in use but has no row, so visible shares can sum
to less than 100%. The summary lists it separately as `not_shown`.

### 8.6 Totals
Every summary has `active`, `reading`, `watching`, `away`, `screen_off` and `asleep` time. In use
is active + reading + watching; total is in use + away. Screen off and asleep are counted apart
and belong to neither.

## 9. Explanations

Every segment can explain itself as short, terminal-comment-style lines:

```
# absorbed youtube.com (1.7s) — under transient threshold 3s
# away: no input for 212s (threshold 180s)
# passive 1m40s — idle ≥ 45s, kept as reading
# watching 6m00s — video playing, no input needed
# away: then the screen went off
# screen off 42m00s — recording paused
# asleep 1h02m03s — the Mac was sleeping
# docs.rs counted as research for bank-agent-lab (between two bank-agent-lab blocks, 6m apart)
# github.com/acme/bank-agent-lab matched project bank-agent-lab
# iTerm2 counted as coding — your activity
# timewent 1m35s — passthrough, not credited to any activity
```

Text is English or Turkish; data (names, titles) is never translated. Compact durations are
`42s · 16m · 1h04m` (Turkish `42sn · 16dk · 1sa04dk`); clock times are the same in both. Every
view also has a one-line summary: `1:11 in use · bank-agent-lab 1:05 · away 13m · longest focus 47m`.

## 10. Report format

The export is **`timewent.report.v3`**: a compact narrative meant to be read by a person or any
LLM without a manual. Copy and Download produce the same bytes. Example: `docs/export-example.json`.

| field | content |
|---|---|
| `schema` | `"timewent.report.v3"` |
| `about` | one English sentence explaining the terms used in the file |
| `range` | `kind` (`session` · `today` · `week` · `month` · `between` · `all`), local `date`, `from`/`to` as local `HH:MM:SS` (inclusive dates for multi-day), IANA `timezone` |
| `totals` | `in_use_s, active_s, reading_s, watching_s, away_s, screen_off_s, asleep_s, not_tracked_s, longest_focus_s, switches` |
| `where` | top 10 rows: `{ name, kind: project·activity·app·site, category, seconds, share, breakdown?, top_details? (≤5) }` |
| `other_s` | seconds in rows beyond the top 10 |
| `listening` | `[{ title, source, seconds }]` |
| `sessions` | session/today only: `[{ from, to, in_use_s, blocks, short_visits }]` |
| `days` | week, month, between and all instead of `sessions`: `[{ date, in_use_s, top (≤3) }]` |
| `rules` | `passive_after_s, away_after_s, transient_max_s, glance_max_s` |
| `generated` | local ISO-8601 with offset |

- **Blocks** are chronological segments of 60 s or more (focus, screen off and asleep, and away
  of at least `away_after_s`); adjacent blocks with the same name merge. Each has `from, to,
  name, detail?, kind (focus · away · screen_off · asleep), seconds, why?`. Shorter screen-off
  and asleep time is only in the totals.
- **Short visits** sum everything shorter in a session: `{ count, seconds, top (≤5) }`. Gaps are
  implied by session boundaries.
- **`why`** appears only where it changes meaning: research attribution, project match, your
  activity, watching, and uncredited passthrough of 60 s or more. It is written in
  the app's language.
- Seconds are integers, shares have 2 decimals. No raw samples, no internal keys, no config dump.
  Local dates and times are computed per instant, so DST is handled. A day's report stays small
  (the `today` fixture is tested to stay under 8 KB).

## 11. App behaviour

### 11.1 The pill
One card, 340 px wide, always on top by default. Collapsed it is just the pill:

```
● bank-agent-lab                 38:14  [■]
  risk_engine.py · Session 1:38:27      [▾]
```

Line 1 is what you are on now (the project or activity when there is one) and its time this
session; line 2 the detail and the session clock (wall-clock time since start, away included).
The dot is green when active or watching, amber when reading, red when away
(`Away · since 14:48`). While watching, line 2 says `Watching` or `In a call` instead of the
detail. Not
tracking, line 1 reads `○ timewent` and line 2 `Today 3:12:00 in use`, `space to start`, or
`Ended · in use 1:21:15`. Without Accessibility, line 2 offers `Allow accessibility ↗`, and the panel opens with one red
line on top: `⚠ File names are off: allow access  [Open]`. Clicking
the text toggles the panel; dragging more than 4 px moves the window.

### 11.2 The panel
Expanding grows the same card downward (top edge fixed; the window never gets wider):

```
Where your time went                     In use 1:21:13
bank-agent-lab   ▮▮▮▮▮▮▮▮▮▯  91%  1:14:00
Claude           ▮▯▯▯▯▯▯▯▯▯   9%     7:00
Most: bank-agent-lab · Longest focus 21m
▸ Details                 ▮▮▮▮▮▮▮▮▮▮░░▁▮▮▮▮▮▮
Session · Today · Week                 [Copy] [Download] [⚙]
```

- Rows show an LED meter, the share of in-use time and the time; the live row's meter is green.
  Opening a row shows its breakdown and up to 5 details, then `+n more`.
- The in-use tooltip lists active, reading, watching (when there is any) and away time, and
  every category with its share.
- The tape beside `▸ Details` is the range at a glance (cell height: active, reading, glance;
  watching lit like active with a faint scanline; hatched red: away; screen off a dark hollow
  full-height cell; asleep a hollow low cell; not tracked a dot). Clicking a cell opens details
  and selects that segment.
- `▸ Details` (state remembered) adds the tape's time axis, a one-line legend under it (each kind
  on the tape beside its own small cell: `Active · Reading · Away · Screen off`), away and up to two ♪ lines, and
  recent activity (what, when, how long; latest first; its own scroll box; screen off and asleep
  are named, dimmed). Opening a recent item shows its explanation.
- An empty range says `# nothing tracked in this range yet`; when not tracking and not looking at
  the past it says how to start: `# nothing here yet. press ▶ or space to start`.
- Ranges: Session (current or last), Today, Week (since Monday). Default is Today in auto mode,
  Session otherwise; a choice holds until relaunch.
- **Copy** puts the report JSON of the range on screen on the clipboard; **Download** saves it as
  a file.
- Nothing scrolls sideways; summary lines stay on one line and shorten names first.

### 11.3 Peek, hide and esc
- **Peek key** (default `⌥⇧Space`, changeable): shows the panel on the current Space, also over
  full-screen apps; pressing it again restores exactly the previous state (hidden stays hidden,
  pill stays pill). Left-click on the menu-bar icon does the same.
- **esc** steps down one level: settings → panel → pill → hidden. Hiding hands the keyboard back
  to the app you were in.
- `⌘W` hides; the app keeps running in the menu bar. The window's position never drifts; it is
  saved on quit and restored at launch.

### 11.4 Stop = receipt
Stopping expands the panel on the session that just ended, with a two-line receipt on top
(`Session ended  [Copy]` / `bank-agent-lab 1:14 · Away 13m`), cleared by the next collapse or start.

### 11.5 History
Settings → History starts with a range row: `[This month] [Last month] [All] [Pick dates…]`.
`Pick dates…` opens two native date inputs (from the 1st of this month to today; nothing after
today) and `[Show]`. Each choice opens the panel on that range with a context strip
(`October 2026  [← History]`, `01.10 – 15.10  [← History]`, the year added when it is not this
one), exactly like a past session; Copy and Download then use that range.

Below it, past sessions, newest first, 20 at a time: date, time range, in-use time and top row.
Clicking a row opens that session's report, with a strip on top
(`06.10 · 02:21–04:51  [← History]`); esc returns to the list. `Delete` appears on hover or keyboard focus (so names get the room) and asks inline and removes the
session, its raw samples and its screen events permanently; the open session cannot be deleted.
Nothing is ever deleted any other way.

`# auto-save`: `[x] Save each session as JSON` and `Folder ~/Documents/timewent [Change]`
(native folder picker; picking a folder turns auto-save on). When on, every session that ends —
a manual stop, an auto split, quit, or one left open by a crash and closed at the next launch —
is written as its session report to `{folder}/timewent-YYYY-MM-DD-HHMM-s{id}.json` (local start
time), in the background. `~` is the home folder and the folder is created if missing. Below,
dim: `Last saved {file}  [Show in Finder]`, or the error in dim red; a failure never interrupts
anything. The data path with `[Show in Finder]` and the version sit at the bottom. The backend
decides what Show in Finder opens (the database file, or the last saved file / the folder); the ui
never passes a path.

### 11.6 Settings
Tabs: **General** (`# permissions` first and only when one is missing, then `# look`: language,
keep on top; `# behaviour`: open at login, auto start, count timewent itself; `# update`; quit
last), **Tracking** (passive after, away after, auto split; the rest under `▸ Advanced`),
**Activities**, **History**, **Keys** (`# peek key` with `[Change] [Reset]`, then the `# keys`
list). Labels are human, with units in words; the raw setting name is only in the tooltip.
Each group starts with a row of tiny LED dots, its `# name`, and a dim one-line hint beside it
(`# update  Checks daily, always asks`).

`# update` (General): `timewent 0.1.0  [Check for updates]`. The answer is `Up to date`, or
`0.1.2 is ready  [Install & restart]` with `What's new ↗` (the release page).
`[x] Check for updates automatically` is on by default: a check runs about 15 s after launch and
then whenever a day has passed. A newer version shows a one-line ribbon under the tape on the main
card, `↑ 0.1.2 ready ↗  [Update]  [Later]` (the version links to the release notes; a green LED
cell lights once as it appears), puts a small dot on ⚙, and the ready line in General. `[Later]`
hides the ribbon for that version only. Nothing is installed without a click.

Releases are signed with timewent's own self-signed certificate (`timewent self-signed`), so every
version has the same code identity and macOS keeps the Accessibility grant across updates. It is
not notarized: install.sh clears the download flag; a browser download needs right-click → Open
once.

A check is one HTTPS request for the latest GitHub release of `GDenizKaratas/timewent`; its tag
(`vX.Y.Z`) is compared with the app's version. Install downloads the release's
`timewent-macos-universal.zip` over HTTPS, unpacks it with `ditto`, and checks the bundle id
(`dev.timewent.app`), a newer version in its Info.plist and `codesign --verify --deep --strict`.
Then it ends the session cleanly, replaces the running bundle in place (the old one is put back
if the swap fails), clears quarantine, relaunches and quits. Data and prefs are untouched. Errors
arrive as a code (network, not writable, verify failed, no download, folder, unknown) that the
ui words in its language.

### 11.7 Auto start
In every mode, a session ends once the screen has been off, locked or the Mac asleep for 5 minutes,
at the moment it went off (or fell asleep). A shorter screen-off, lock or sleep keeps the session.
Auto mode is on by default (existing prefs keep their choice). When on, a session starts on the first input after launch or after a
split, and also ends when away reaches `auto_split_after_s` (at the last input). Watching never
splits a session. While waiting, timewent checks idle every 5 s instead
of sampling. A manual stop pauses auto mode until a manual start, toggling it, or relaunch. The
pill shows `Auto` next to the time.

### 11.8 Open at login
On by default for the built app: a LaunchAgent starts timewent with `--login`, which shows the
pill without focus or activation in the top-right corner of the main screen, under the menu bar.
Any other launch puts it back where it was left (that corner if the screen is gone). It is registered once; afterwards only
the toggle changes it, so a choice made in System Settings stands.

### 11.9 Languages
English and Turkish, or follow the system (Turkish if macOS prefers it). Labels start with a
capital; the brand `timewent`, comment lines, units, key-cap names and data stay as they are.

### 11.10 IPC commands

| command | purpose |
|---|---|
| `start_session`, `stop_session`, `get_status` | tracking state and what you are on now |
| `get_view(range)`, `list_sessions(limit)`, `sessions_overview(limit, offset)`, `delete_session(id)` | views and history |
| `export_json(range, path)`, `export_json_string(range)`, `copy_json(range)` | the report as a file, a string, or on the clipboard (native) |
| `get_config`, `set_config`, `get_prefs`, `set_prefs`, `seen_sources`, `get_info` | settings |
| `export_status()`, `pick_folder()` | auto-save: the last saved path or `{ code, detail }` error; native folder picker |
| `reveal(which)` | `'data'` or `'export'`: Show in Finder; the backend picks the path |
| `check_update()`, `install_update()`, `open_url(url)` | updates: `{ current, latest, newer, notes_url, error }`; install rejects with `{ code, detail }` as JSON; open a page of this repository only |
| `set_layout`, `resize_window`, `hide_window`, `end_peek`, `quit_app`, `open_accessibility_settings` | window and app |

`Range` is `{ kind: 'session', id } | { kind: 'today' } | { kind: 'week' } | { kind: 'all' } |
{ kind: 'month', offset } | { kind: 'between', from, to }` (`offset` 0 = this month, -1 = last
month; `from`/`to` inclusive local `YYYY-MM-DD`). Calendar ranges are resolved in the system time
zone by the app, never in core. Presence is `active · passive · watching · away`, and
`current.watching_label` is `watching · call · null`. View totals include `watching_ms`,
`screen_off_ms` and `asleep_ms`; segment kinds are `focus · glance · away · gap · screen_off ·
asleep`. The backend emits a `peek` event `{ open, mode }` and, from the automatic check, an `update`
event with the `check_update` payload.

### 11.11 Keys

| key | action |
|---|---|
| `space` | start / stop |
| `↓` `↑` `↵` | expand / collapse |
| `esc` | step down (collapse, then hide) |
| `⌘W` | hide |
| `1` `2` `3` | Session · Today · Week |
| `⌘E` | download JSON |
| `⌘,` | settings |
| `⌘Q` | quit |
| `?` | show keys |
| `⌥⇧Space` | peek (global) |

## 12. Storage & privacy

Everything lives in `~/Library/Application Support/dev.timewent.app/`: `timewent.db` (SQLite),
`config.json` (analysis settings), `prefs.json` (app preferences), `window.json` (last position),
`update.json` (when the automatic update check last ran).

| table | content |
|---|---|
| `sessions` | `id, started_at_ms, ended_at_ms` (at most one open) |
| `contexts` | deduplicated `(bundle_id, app_name, window_title, url)` |
| `audio` | deduplicated now-playing sources |
| `samples` | `(session_id, ts_ms)` → context, four idle times (ms), `locked`, `media_active`, audio |
| `events` | `(ts_ms, kind)` screen and power transitions (§3.4); not tied to a session |

WAL mode, foreign keys on, migrations in place by `user_version`. An open session left by a crash
is closed at its last sample on launch. Deleting a session removes its samples and the events
within its time, then contexts and audio sources nothing uses any more, in one transaction. No
data is sent anywhere; exports happen only when you Copy or Download, and as auto-save files in
the folder you chose (§11.5).

## 13. Platform notes

timewent runs on macOS (12+). Everything platform-specific is in `timewent-probe` (the `Probe`
trait: one `Sample` per call) plus a few window details in `src-tauri` (transparent always-on-top
window, Spaces / full-screen behaviour, login item, native pasteboard). Core, store and UI are
portable. A Windows or Linux port needs:

- a new `Probe`: foreground window and process, window title, browser URL where possible, idle
  time per input type (or one combined idle time), screen lock, display off, and optionally
  media/audio state;
- the window, tray, global-shortcut and login-item glue for that platform, and sleep detection
  (the tracker compares the wall clock with a monotonic clock that stops while asleep);
- the same rule: metadata only, no input hooks that can read keys.
