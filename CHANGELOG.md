# Changelog

All notable changes to Desktop Pet. Format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions are
[semantic](https://semver.org/) and tagged at release.

## [Unreleased]

## [0.5.3] - 2026-12-16

### Fixed
- Dropping the pet onto Electron/Chromium app windows (e.g. VS Code) now
  lands it on the title bar like Firefox instead of falling through to the
  taskbar. The drop hit-test (and foreground perch hook) resolves client
  child windows up to their top-level frame with `GetAncestor(GA_ROOT)`;
  owned dialogs still stay themselves and are skipped as before.

## [0.5.2] - 2026-12-15

### Changed
- The companion cat no longer lives with the dog: it **visits
  occasionally** (every ~45–80s for ~30s) — appears at the edge ahead of
  the dog, gets chased around, they snuggle, one runs off, and the cat
  leaves and disappears. Visits pause (not cancel) while the system is
  under load. This also fixes the cat/dog left-right "tweaking" jitter at
  span edges (flee direction now flips only at the edge, with hysteresis).

## [0.5.1] - 2026-12-15

### Added
- **Free Roam mode** (tray toggle, off by default): pick the pet up and drop
  it on a window and it *stays* there walking that title bar, instead of
  hopping back to whichever window is active. Dropped on empty
  space/taskbar it stays on the floor. Turning Free Roam off resumes
  following the active window.

### Fixed
- Cat and dog no longer walk backwards (sprites generated facing their
  travel direction); snuggle encounters now face each other nose-to-nose
  instead of butt-to-butt; companion cat is drawn smaller than the dog
  (34px vs 48px).
- The cat no longer lives with the dog permanently: it **visits
  occasionally** (every ~45–80s for ~30s) — appears, gets chased around
  (dog pursues, cat flees and turns at edges without the left/right
  flickering bug), they snuggle, one runs off, and the cat leaves. Visits
  pause (not cancel) while the system is under load.
- Tray "Start with Windows" now shows its state explicitly: `(On)` / `(Off)`
  (toggle itself unchanged since v0.2.0).

## [0.5.0] - 2026-12-15

### Added
- **Happy Dog** avatar — with a companion **cat that runs ahead of it**:
  pick the dog and a cat companion appears on its own little window,
  ranging ahead at a faster pace (the dog gives chase).
- **Drag the pet onto windows**: drop it on a window and it lands and
  perches there; drop it on empty space/taskbar and it falls with gravity
  to the floor. (Building on Sprint 4's grab-to-move.)
- **Dance**: every other idle pause ends in a little hop-and-spin flourish.
- **Snuggle encounters**: with the dog active, the cat periodically comes
  over, they snuggle together face-to-face (paws up, swaying), then take
  turns getting up and running off — the dog one time, the cat the next.
  Between encounters the dog actively chases the cat (the cat flees, turns
  at the edge, and the dog pursues) — and the companion cat is drawn
  smaller than the dog (34px vs 48px).

### Fixed
- **"Stuck" pet**: while perched, the pet now *walks along* the window's
  top edge instead of sitting static; and HighLoad animation now requires
  two consecutive over-threshold samples, so single CPU spikes on busy
  machines no longer pin the pet in its exertion pose.
- **Cat/dog walking backwards**: side-profile sprites are now generated
  facing right (the engine's convention), so the cat and dog lead with
  their heads in both directions.
- Tray menu now spells out **Start with Windows (On/Off)** instead of a
  bare bullet (the toggle itself has existed since v0.2.0).

## [0.4.1] - 2026-12-15

### Fixed
- Pixel Cat and Tiny Ghost now ship **inside the exe** (embedded like the
  Retro Robot). In v0.4.0 they only existed as loose repo folders, so a
  downloaded `.exe` on its own showed only the robot in the Avatar menu.
  A user folder pack with the same name still overrides the built-in art.

## [0.4.0] - 2026-12-15

Backlog sprint: layout hardening, perch fixes, more avatars, drag-the-pet.

### Added
- Two more avatar packs: **Pixel Cat** and **Tiny Ghost** (same generator,
  5-state sheets) alongside the built-in Retro Robot — pick from the tray
  Avatar menu; selection persists in settings.
- Drag the pet with the mouse: grab and move it anywhere (clamped to the
  monitors), drop it and it resumes on the taskbar floor. A plain click
  still opens the scratchpad.

### Fixed
- Perching at the top of the screen: the pet is clamped fully on-screen
  instead of being drawn off the top edge when its window is maximized or
  pushed against the screen top.
- Perching now reserves the caption-button area: the pet stands left of
  Minimize/Maximize/Close and never covers them.
- Layouts on maximized windows: windows are restored and allowed to settle
  before being measured/placed, so maximized targets land pixel-exact
  instead of being left full-screen.
- Layouts now detect elevated (admin) windows, skip them cleanly, and log
  the skip to `pet.log` (UIPI makes moving them impossible unelevated).

## [0.3.0] - 2026-12-15

Final planned release: Sprint 3 features plus a polish/audit pass.

### Added
- Load-reactive states: CPU/RAM sampled every 3 s (`GetSystemTimes` +
  `GlobalMemoryStatusEx`, no WMI). CPU ≥75% (or RAM ≥90%) switches the pet
  to its exertion animation with hysteresis; recovery is automatic.
- Sleep state while Windows reports busy/DND (`QUNS_BUSY`).
- Title-bar perching (default on, tray-toggleable): the pet hops onto the
  active window's top-right edge and follows it while dragged, returning to
  the taskbar when perching is off or the window closes/minimises.
- Multi-monitor roaming: per-monitor floors from each monitor's work area,
  so the pet crosses displays of different heights/DPI without dead space.
- Exe icon (robot, generated by `tools/generate_placeholder_avatar.py`).

### Changed
- The pet now stands **on top of** the taskbar (feet at its top edge, work
  area bottom) instead of inside the taskbar strip.
- Hibernation now triggers only on D3D fullscreen; the broader busy/DND
  state puts the pet to sleep instead of hiding it.

### Audit / hardening
- PNG decoder now verifies the decoded buffer length before frame slicing.
- Full panic-surface and unsafe-code review; pedantic-clippy skim (remaining
  findings are Win32 FFI cast/style noise only; the default clippy gate with
  `-D warnings` is clean).

## [0.2.0] - 2026-12-15

### Added
- Scratchpad card (click pet, `Ctrl+Alt+Space`, or tray menu): auto-saving
  note (`%LocalAppData%\DesktopPet\scratchpad.md`, debounced) and a 5-row
  checklist (`checklist.json`). The window is destroyed on close, not hidden;
  it refuses to open during fullscreen and closes itself if fullscreen starts.
- Drag-and-drop: dropping files onto the pet appends their paths to the
  scratchpad and plays the interact animation. (Highlighted-text drags are
  not included — files only in this release.)
- Tray **Layout** submenu: Split 50/50, Center 70%, Main + Sidebar 70/30,
  Minimize Others — placed with DWM frame-bounds compensation; elevated
  windows are skipped silently.
- Opt-in "Start with Windows" tray toggle (default off): writes/removes the
  per-user HKCU Run value (see ADR-0002).

## [0.1.0] - 2026-12-15

First usable `.exe`: a single 0.32 MB native binary (no prerequisites).

### Added
- Transparent sprite pet (48×48 layered Win32 window) walking the taskbar at
  10 FPS, per-pixel click-through, click-to-interact animation.
- Avatar packs (PNG sprite sheet + `avatar.json`) loaded from `Avatars\`
  beside the exe or `%LocalAppData%\DesktopPet\Avatars\`, selectable from the
  tray Avatar menu; invalid packs fall back to the embedded default robot
  with a `pet.log` entry. Placeholder robot generated by
  `tools/generate_placeholder_avatar.py`.
- Fullscreen/busy hibernation: pet hides and its animation timer stops while
  `SHQueryUserNotificationState` reports a fullscreen or busy state.
- Tray icon and menu (Hide/Show, Pause/Resume, Avatar submenu, Exit),
  single-instance guard, clean `WM_ENDSESSION` shutdown, settings persisted
  to `%LocalAppData%\DesktopPet\settings.json`.
- GitHub Actions CI (fmt, clippy `-D warnings`, tests, release build).

### Sprint 0 (pre-release)
- Architecture suite (`docs/architecture.md`, ADR-001 stack decision, avatar
  pack spec, sprint roadmap, performance & testing), `README.md`,
  `AGENTS.md`, `worklog.md`, MIT licence.

## Roadmap

- **v0.1.0 (Sprint 1)** — core pet `.exe`: taskbar walking sprite,
  avatar packs, fullscreen hibernation, tray menu.
- **v0.2.0 (Sprint 2)** — scratchpad + checklist, drag-and-drop capture,
  one-click window layouts.
- **v0.3.0 (Sprint 3)** — CPU/RAM-reactive states, window perching,
  multi-monitor roaming.
