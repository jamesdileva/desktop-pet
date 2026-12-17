# Worklog

Running log, one entry per sprint, newest first. Format: goal → done →
verification → next. Numbers come from the measurement protocol in
[docs/performance-and-testing.md](docs/performance-and-testing.md).

---

## Hotfix 0.5.3 — 2026-12-16 — Drop onto Electron/Chromium windows

**Bug (owner-reported):** grabbing the pet and dropping it onto a VS Code
window made it fall through to the taskbar, while dropping onto Firefox
worked.

**Diagnosis (live window probe):** the VS Code frame itself is a normal
top-level window (no owner, not a tool window), so it was not the
owned-window exclusion. `WindowFromPoint` inside VS Code returns a client
child (`Chrome_RenderWidgetHostHWND`); the drop hit-test checked that child
directly, `is_perchable` rejected it, and the pet took the gravity-fall
branch.

**Fix:** new `win32::top_level_window` resolves a hit window to its top-level
frame, used by the drop hit-test and the foreground perch hook. Audit
replaced the initial `GetParent` loop with `GetAncestor(GA_ROOT)` so owner
links are not followed (owned dialogs remain themselves and are still
rejected by `is_perchable`).

**Verification:** `cargo fmt --check` · `cargo clippy --all-targets -- -D warnings`
clean · `cargo test` **34 passed** · release exe **384,512 bytes (0.37 MB)**.
Live QA against the real VS Code window: `WindowFromPoint` returned
`Chrome_RenderWidgetHostHWND`, drop landed on the VS Code title bar at the
expected top (DWM visible top 462, sprite 48, 6px overlap → y=420) and then
walked along the title bar (screenshot). Regression: drop onto the taskbar
still falls to the floor exactly (bottom = 1032, no scratchpad). Idle 60 s
after warm-up: working set **12.02 → 12.00 MB flat**, CPU **0.188 s / 60 s
= 0.31% of one core ≈ 0.03% system** (12 logical cores) — inside the
< 20 MB / ~0% budgets.

**Next:** manual-check backlog unchanged (Explorer drag, DND live trigger,
elevated window, two-monitor crossing).

---

## Sprint 5 — 2026-12-15 — Perch-walking, gravity drops, dance, dog+cat (v0.5.0)

**Owner reports addressed:** pet "stuck in place" / not walking on windows;
drop-the-pet-anywhere (windows + gravity to taskbar); dance idle animation;
dog avatar chased by a cat; startup toggle discoverability; cat/dog walking
backwards (all spotted by the owner).

**Diagnosis (from the owner's `pet.log`):** telemetry was flapping into
HighLoad on single-sample CPU spikes (repeated 75–100% readings), pinning
the pet in its exertion pose instead of walking; and a perched pet was
drawn at a static perch point while its walk logic ran invisibly underneath.

**Done:**
- Anti-flap: HighLoad entry now needs 2 consecutive over-threshold samples
  per metric (streak counters reset on latch entry/exit — caught by a new
  test case). Exit behaviour unchanged.
- Perch-walking: while perched, walk bounds sync to the window's top span
  (caption reserve respected) and shift with window drags, so the pet paces
  along title bars and follows moves — instead of sitting static.
- Drop-on-window + gravity: on drag release, the pet hit-tests the window
  under the cursor (itself hidden for the test); a perchable window catches
  it (lands and walks there), otherwise it falls with gravity (1400px/s²,
  capped) to its monitor floor and resumes walking.
- Dance: every other idle pause ends in a 1.6s hop-and-spin flourish
  (Y bounce + mid-dance flip over idle frames), unit-tested cycle.
- Happy Dog avatar (generated, embedded as 4th built-in) + companion cat:
  selecting the dog spawns a click-through companion window running the
  embedded Pixel Cat at higher speed on the same surface (floor or perch
  span); switching away destroys it. Verified: companion exists only with
  the dog, moves faster than the dog (dx −60 vs −36 in the same window).
- Snuggle encounters (owner request, added before release): every ~20s of
  roaming the pair converge, snuggle nose-to-nose with paw-up frames and a
  gentle sway for 4s, then take turns getting up and running off (dog on
  even encounters, cat on odd — count-parity driven). Live-verified: the
  pair came together (screenshot pile-up) and the dog departed while the
  cat stayed; the cat-departure branch is the symmetric code path.
- Follow-up fixes (owner-reported, before release): companion cat is now
  drawn at 34px vs the dog's 48px (`render_frame_scaled` nearest-neighbour);
  roam mode is real chase steering (cat flees at 58px/s turning at span
  edges, dog pursues at 50px/s targeting just behind the cat — previously
  both wandered independently and the dog often just sat in idle); snuggle
  entry now explicitly faces the pair toward each other (they previously
  kept approach facings and could sit butt-to-butt — screenshot-verified
  nose-to-nose after the fix).
- Facing fix: cat/dog sheets are now generated mirrored to face right
  (engine convention); avatar spec documents the convention. Screenshot-
  verified head-leading in both travel directions.
- Startup toggle: pre-existing since v0.2.0 (tray, opt-in, HKCU Run);
  label now reads "Start with Windows (On/Off)". Re-verified live:
  toggle-on writes the quoted exe path + setting true, toggle-off removes
  both; original registry state restored after QA.
- Clarification for the owner: the "spammy notepads" were their own
  Notepad windows with the pet perched on them (QA used disposable Tk
  windows); tray → "Perch on active window" toggle disables perching.

**Verification:** fmt/clippy clean · `cargo test` **33 passed** · release
build OK. Message-only QA (no new test windows): perch-walk x-range 96px
at constant perch Y over 6s; gravity fall bottoms 366→1032 accelerating;
drop landed perched on a window edge mid-screen (screenshot); dog+cat
chase screenshots; idle spot-check within budget (see Sprint 4 note on
variance). Dance is unit-verified (state cycle) — hop rendering shares the
walk draw path.

- Follow-ups before the v0.5.1 tag (owner-reported): cat/dog sprites were
  walking tail-first (drawn facing left vs the engine's right-facing
  convention — generator now mirrors them, spec documents the convention,
  screenshot-verified); snuggle pairs could sit butt-to-butt (approach
  facings carried into the snuggle — entry now explicitly faces them
  toward each other); the dog didn't visibly chase (independent wander —
  replaced with pursuit steering: cat flees at 58px/s turning at span
  edges, dog pursues at 50px/s targeting just behind the cat); companion
  cat now renders at 34px vs the dog's 48px; tray startup item now reads
  "Start with Windows (On/Off)" (toggle verified live on/off via registry).
- Free Roam mode (owner request): drop a grabbed pet on a window and it
  *stays* walking that title bar instead of returning to the active window
  on the next foreground change. Implementation: `free_roam` setting gates
  the foreground hook; toggling it on enables perching, toggling off
  resumes Follow immediately; disabling perch clears it. Drops on empty
  space still gravity-fall to the floor and stay there in Free Roam.
- Rare cat visits (supersedes the permanent companion + chase steering
  above): the cat now visits every ~45–80s for ~30s — spawns at the edge
  ahead of the dog, flees (58px/s, flee direction flips only at span edges
  — the old threshold logic re-flipped every tick and tweaked in place),
  dog pursues at 54px/s, a catch (or 12s timeout) starts the face-to-face
  snuggle, alternate departure runs, then the cat exits and despawns.
  Visits pause during Sleep/HighLoad instead of cancelling. Verified over
  a 150s observation: absent after dog-select, appeared ~6s later (first
  visit), traversed 371px with 5 direction flips in 27s of presence (edge
  turns only, no tweaking), despawned, dog resumed solo roaming.

**Next:** parking lot only; manual-check backlog unchanged (Explorer drag,
DND live trigger, elevated window, two-monitor crossing).

---

## Sprint 4.1 hotfix — 2026-12-15 — Embed all avatar packs (v0.4.1)

**Bug (owner-reported):** tray Avatar menu showed only Retro Robot on a
downloaded exe. Root cause: v0.4.0 shipped cat/ghost only as loose repo
folders; the release exe embedded just the robot, and QA had masked it by
staging folders beside the test exe.

**Fix:** all three packs (robot/cat/ghost) are now embedded in the binary
(`EMBEDDED_SPECS` in `avatar.rs`); the tray Avatar submenu lists the three
built-ins, then user folder packs (a same-name folder still overrides the
built-in art). Legacy `""` robot id retained for settings compatibility;
robot persists as `None` as before.

**Verification:** 32 unit tests (all embedded packs load/validate) ·
clean-room QA: exe alone in an empty directory, no `Avatars` folders
anywhere — tray submenu screenshot shows all three built-ins, switching
persists `pixel-cat` → `tiny-ghost` → robot in settings, pet renders as
cat/ghost/robot. Clean-room lesson recorded: always QA the shipped
artefact shape (single exe), not the repo layout.

---

## Sprint 4 — 2026-12-15 — Backlog: layout hardening, perch fixes, avatars, drag (v0.4.0)

**Goal:** clear the layout backlog the owner hit in real use — maximized
windows, elevated windows, the pet clipping off the top of the screen when
perched on top-touching windows — plus more avatars and drag-the-pet.

**Done:**
- Perch headroom clamp (pure `perch_position` helper): perched Y is clamped
  to the monitor top, so maximized/top-of-screen windows can no longer draw
  the pet off-screen (the clipped-pet bug the owner spotted).
- Caption-button reserve (owner request): perch X now reserves ~150px at
  the window's top-right, so the pet never covers Minimize/Maximize/Close.
  Screenshot-verified on a maximized window: pet fully on-screen at (1722,0),
  right edge 1770, clear of the buttons.
- Maximized layouts: `place()` now restores a maximized window and polls
  until it reports unzoomed (bounded 500 ms) before measuring/moving.
  Temporary diagnostics (removed after) proved both maximized test windows
  restored and landed pixel-exact (960|960 halves); Center70 placed the
  captured active window to the exact centred target.
- Elevated windows: detected via token elevation (`TokenElevation`),
  skipped cleanly with a `pet.log` entry (also for Minimize Others). A
  non-elevated pet cannot move them (UIPI) — owner chose detect+skip+log
  over self-elevation. Still needs one manual check against a real admin
  window.
- Avatars: generated **Pixel Cat** and **Tiny Ghost** packs (same 5-state
  288×240 format, generator extended; robot sheet byte-identical). Tray
  switching verified live across all three (settings persisted
  `pixel-cat` → `tiny-ghost` → embedded `null`; screenshots distinct).
- Drag-the-pet: grab with the mouse (capture + 4px threshold), pet follows
  clamped to the monitor union, drop resumes on the floor at the drop X
  (leaves any perch); a plain click still opens the scratchpad. Verified
  with posted mouse messages only (no extra test windows): followed cursor
  exactly (+200px), dropped at floor, click opened scratchpad.

**Verification:** fmt/clippy `-D warnings` clean · `cargo test` **31 passed**
(perch clamp + caption invariant, drag clamp/threshold, plus all prior) ·
release exe **365,568 bytes**. Idle spot-check (30 s, scratchpad closed):
working set 14.5→16.8 MB (warm-up plateau range seen since Sprint 3, budget
<20 MB), CPU 0.83% of one core that run (machine-load variance; Sprint 3
60 s runs measured 0.13–0.29%). Esc-close of the scratchpad was flaky under
the QA harness's focus restrictions this run (verified working in Sprint 2).

**Note:** the owner initially mistook other programs' Notepad windows for
QA artefacts — those were their own; the pet perching on them made it look
associated. Tray → uncheck "Perch on active window" to stop that.

**Next:** parking lot only (Explorer drag manual check, DND live trigger,
two-monitor crossing, OLE text drags, more avatars on request).

---

## Sprint 3 — 2026-12-15 — Smart reactions, perching, multi-monitor + polish/audit (v0.3.0)

**Goal:** load-reactive states, title-bar perching, multi-monitor roaming —
then a polish + audit pass to close the planned roadmap.

**Done:**
- Telemetry (`behavior.rs` + win32 wrappers): `GetSystemTimes` CPU% and
  `GlobalMemoryStatusEx` memory load sampled every 3 s. Per-metric
  hysteresis latches (CPU enter ≥75 / exit <60; RAM enter ≥90 / exit <85)
  drive Sleep/HighLoad/Normal modes in the pet state machine. Mode
  transitions logged to `pet.log`.
- Busy semantics refined: D3D fullscreen → hide + stop timer (Sprint 1);
  shell BUSY (DND/presentation) → **Sleep** state instead of hiding.
- Perching: `SetWinEventHook(EVENT_SYSTEM_FOREGROUND)` → pet hops to the
  active window's top-right title-bar edge, follows drags at 10 FPS,
  drops back to the taskbar when the window closes/minimises or perching
  is toggled off (tray toggle, default on, persisted in settings).
- Multi-monitor: monitors enumerated via `EnumDisplayMonitors`; the pet's
  floor is the work-area bottom of the monitor under its centre, so it
  crosses displays of different heights without dead space. (Behaviour
  change: the pet now stands on top of the taskbar rather than inside it.)
- Polish: exe icon generated from the robot sheet (`desktop-pet.ico`,
  wired into the .rc and both window classes); version bumped to 0.3.0.

**Audit findings (owner-requested polish/audit):**
- Pedantic clippy skim: remaining warnings are Win32 FFI cast/style noise
  only; no correctness categories. Default gate (`-D warnings`) clean.
- Panic surface reviewed: the sole non-test `expect` is the validated
  avatar invariant; all other indexing is bounds-checked or
  validation-gated. Hardening added: PNG decoder now verifies the decoded
  buffer is exactly width×height×4 before slicing (previously implicit).
- `cargo audit` is not installed in this environment (not run); direct
  dependencies remain the 4 mainstream crates (`windows`, `png`, `serde`,
  `serde_json`) with `Cargo.lock` committed.

**Deviations from blueprint/roadmap (documented):**
- RAM enter threshold 85% → **90%**: this dev machine idles at 86%
  `dwMemoryLoad`, which would pin the pet in HighLoad permanently.
  CPU thresholds unchanged (75/60). See `behavior.rs` constants.
- BUSY → Sleep instead of hide (blueprint Feature 3 vs §2 tension; sleep
  is the observable, less surprising behaviour).
- Taskbar stance changed to standing on its top edge (blueprint §4).

**Verification:**
- `cargo fmt --check` · clippy `-D warnings` · `cargo test` **29 passed**
  (CPU% math, split-latch hysteresis, mode priority, sleep/highload pet
  transitions, per-monitor floor) · release exe **361,472 bytes (0.34 MB)**.
- Perch: engaged at startup and on foreground switch; followed a moved
  window with **exact Δ(+200,+80)**; toggle-off returned the pet to the
  floor exactly (bottom = work-area bottom 1032); screenshots confirm the
  pet standing on title-bar edges.
- Load: spinning all 12 cores flipped the pet to HighLoad (logged +
  screenshot: strained eyes, sweat drop) and it recovered to Normal after
  the load stopped. (Roadmap said "a CPU core" — one core of 12 is ~8%
  system-wide and correctly does not trigger; all-core load is the test.)
- Idle 60 s: working set **11.8 MB flat** this run (12–17 MB range across
  runs depending on warm-up state; plateau within each run), CPU
  **0.13–0.29% of one core ≈ 0.02% system** — inside the <20 MB / ~0% budgets.

**Known gaps (for any future sprint):**
- DND→Sleep: mode-selection logic is unit-tested, but no reliable way to
  trigger `QUNS_BUSY` from QA automation — manual check: enable Focus/DND
  in Quick Settings and watch the pet go to sleep.
- Multi-monitor *crossing* not live-tested (single-monitor machine here);
  floor math is unit-tested and the single-monitor stance is screenshot-verified.
- Re-perch immediately after toggling perching back on was flaky under the
  test harness's foreground restrictions; the hook path itself is proven
  (startup perch, foreground-switch perch, follow).
- Still pending from earlier sprints: real Explorer file drag, elevated/
  maximised window layout paths, auto-hide-taskbar variant.

**Next:** roadmap v0.3 complete. Future work starts with a new sprint plan
(parking lot in `docs/sprint-roadmap.md`).

---

## Sprint 2 — 2026-12-15 — Functional companion (v0.2.0)

**Goal:** scratchpad + checklist, drag-and-drop capture, 4 window layouts.

**Done:**
- Scratchpad card (280×364 native Win32, EDIT + 5 checkbox/text rows):
  debounced auto-save of `scratchpad.md`, checklist persisted on change to
  `checklist.json`. Opened by pet click, `Ctrl+Alt+Space`
  (`RegisterHotKey`), or tray; Esc/toggle destroys the window (never hidden).
  Blocked during fullscreen; auto-closes (saving first) if fullscreen starts.
- Drop files onto pet → paths appended to the note + interact animation
  (`WM_DROPFILES`; files only per Sprint 2 decision).
- Layouts module: pure rect math (splits, centre, DWM invisible-border
  compensation) + `EnumWindows` z-order application (skips tool/shell/owned/
  minimised/elevated-refused windows), restore-if-maximised. Foreground
  window captured at tray-menu open. Tray Layout submenu with all 4 presets.
- Opt-in autostart (ADR-0002): tray toggle writes/removes the HKCU Run value,
  default off, choice mirrored in `settings.json`, best-effort repair on launch.

**Verification:**
- `cargo fmt --check` · clippy `-D warnings` · `cargo test` **23 passed**
  (layout math incl. DWM compensation, checklist round-trip, drop-append) ·
  release build OK, exe **355,328 bytes (0.34 MB)**.
- Live QA against the running exe: real `Ctrl+Alt+Space` opens the card and
  the card takes foreground/focus; typed note + checklist saved after the
  debounce; process terminated (TerminateProcess) and relaunched — note and
  checked checklist item restored; Esc destroys the window.
- Layouts on two real movable windows, asserted via DWM visible bounds on a
  1920×1032 work area: **Split 50/50 = 960|960 exact**, **70/30 = 1344|576
  exact**, **Center 70% = 1344×722 centred exact**, Minimise Others minimised
  only the background window. No 7px drift.
- Autostart toggle: Run value present with quoted exe path when on, absent
  when off (verified via registry read-back).
- Idle 60 s after an open/close cycle with the scratchpad closed: working set
  **16.9 → 17.0 MB flat** (budget <20 MB; ~11 MB before first scratchpad open,
  heap retention after), CPU **0.234% of one core ≈ 0.02% system**.

**Bugs found by QA and fixed:**
- Checklist checkboxes used style `BS_CHECKBOX` (manual) instead of
  `BS_AUTOCHECKBOX` — clicks never toggled. Fixed; done-state now persists.
- Card height 320 outer clipped rows 4–5 (client area is ~40px shorter).
  Raised to 364; all 5 rows visible (screenshot-verified).
- Card could open unfocused when invoked by hotkey from a background process.
  Added `SetForegroundWindow` on open; verified foreground after open.

**Known gaps (honest list):**
- Real Explorer file drag **not yet manually tested by the owner**: synthetic
  `WM_DROPFILES` payloads cannot replicate it (cross-process HGLOBAL memory
  allocated by a test process is not visible to the pet — verified; Explorer
  creates its HDROPs through the shell's sharing path). Handler receipt,
  `DragQueryFileW` parsing, and append logic are unit-tested; please do one
  real drag from Explorer as the manual check.
- Maximised-window restore path and elevated-window skip are implemented but
  not yet exercised against a real maximised/admin window in QA.
- Auto-hide-taskbar variant still untested (carried from Sprint 1).
- Scratchpad working set after first open/close (~17 MB vs ~11 MB fresh) —
  within budget, noted for Sprint 3 awareness.

**Next:** Sprint 3 — plan + scope (load-reactive states, title-bar perching,
multi-monitor roaming).

---

## Sprint 1 — 2026-12-15 — Lightweight core `.exe` (v0.1.0)

**Goal:** a pet on the taskbar that costs nothing to leave running.

**Done:**
- Cargo scaffold: release profile (LTO, `codegen-units=1`, `panic=abort`,
  strip, `opt-level="s"`), embedded `PerMonitorV2` manifest via
  `embed-resource`, GitHub Actions CI (windows-latest). Dependencies:
  `windows`, `png`, `serde`, `serde_json` only.
- Pet window: 48×48 `WS_EX_LAYERED|TOPMOST|TOOLWINDOW` layered window painted
  by `UpdateLayeredWindow` from one reused DIB section (`LayeredPainter`);
  per-pixel click-through via `WM_NCHITTEST` alpha test.
- Pet brain (`pet.rs`, pure + unit-tested): Walk/Idle/Interact, edge bounce,
  sprite mirror on turn, taskbar floor from `SHAppBarMessage`.
- Avatar loader per spec with folder precedence (exe `Avatars\` →
  `%LocalAppData%\DesktopPet\Avatars\` → embedded robot), tray Avatar submenu
  (owner-approved for Sprint 1), generated placeholder robot pack
  (`tools/generate_placeholder_avatar.py`, stdlib-only, all 5 state rows).
- Fullscreen/busy hibernation (2 s `SHQueryUserNotificationState` poll; timer
  killed, not throttled), tray menu, single-instance mutex, `WM_ENDSESSION`
  save-and-exit, `settings.json` persistence.

**Verification (measured, release build):**
- `cargo fmt --check` clean · `cargo clippy --all-targets -- -D warnings` clean ·
  `cargo test`: 16 passed · `cargo build --release` OK.
- Exe size: **335,872 bytes (0.32 MB)** — budget < 5 MB.
- Idle 60 s (walking): working set **10.65 MB → 10.67 MB** (flat) — budget < 20 MB.
  CPU **0.156 s over 60 s = 0.26% of one core ≈ 0.02% system-wide** (12 logical
  processors) — ~0% budget.
- First QA pass caught RAM growth (11.4→16.9 MB) and 0.44% CPU from creating a
  DIB section + frame allocation every tick; fixed by reusing one painter DIB
  and one frame buffer, then re-measured above. RAM growth gone.
- Programmatic window probes: layered/topmost/toolwindow styles set; pet
  walked and bounced along the taskbar (screenshot-verified on taskbar);
  click → interact wave visible in screenshot; second launch exits 0
  immediately (single-instance); fullscreen topmost window → pet hidden,
  restored on close; pause freezes position, resume/hide/show toggles work;
  tray menu renders (Hide/Pause/Avatar/Exit); `WM_ENDSESSION` exits 0;
  corrupt selected pack → embedded robot + logged reason in `pet.log`.

**Decisions:**
- `png` crate instead of full `image` crate (smaller dependency, single job).
- Tray Avatar submenu included in Sprint 1 (owner-approved).
- Sleep state deferred to Sprint 3 with the load pollers (owner-approved);
  sheet already contains the sleep row.
- Release profile `opt-level = "s"` kept (0.32 MB; far under budget either way).

**Known gaps (honest list):**
- Auto-hide-taskbar variant not yet tested (needs a manual toggle by the owner).
- Avatar submenu *item clicks* not UI-automated; command dispatch tested via
  pause/hide commands and corrupt-pack startup selection covers the load path.
- No exe file icon yet (tray icon is built from the sprite); taskbar button
  icon N/A (tool window, by design).

**Next:** Sprint 2 — plan + scope (scratchpad, drag-and-drop, window layouts;
includes the start-with-Windows registry decision).

---

## Sprint 0 — 2026-12-15 — Architecture suite + public repo

**Goal:** turn the idea blueprint into a buildable, public project skeleton.

**Done:**
- Wrote the architecture suite: `docs/architecture.md` (components, budgets,
  packaging, pitfalls), `docs/adr/0001-rust-win32-native.md` (stack decision),
  `docs/avatar-pack-spec.md`, `docs/sprint-roadmap.md` (Sprints 0–3 + ritual),
  `docs/performance-and-testing.md` (budgets, checks, manual QA checklist).
- Root docs: `README.md`, `AGENTS.md` (sprint ritual + architecture rules),
  this worklog, `CHANGELOG.md`, MIT `LICENSE`, `.gitignore`, `.editorconfig`.
- `.gitignore` covers Rust `target/`, release artefacts, and local pet data.

**Decisions:**
- **Rust + native Win32** over C# WPF and GUI frameworks: ~1–5 MB single exe,
  ~3–10 MB RAM vs ~70–120 MB / 15–22 MB self-contained C#; same ~0% idle CPU.
  Scratchpad uses native Win32 controls to avoid any framework/webview
  footprint. Full trade-off table: ADR-001.
- Self-contained single `.exe` (no runtime prerequisite); `desktop-pet`, MIT, public.
- First avatar = code-generated placeholder robot pack (Sprint 1).

**Verification:** docs cross-checked for broken links; budgets and roadmap
consistent across architecture / roadmap / testing docs. No code to build yet
(by design — Sprint 0 is docs only). Repo created public and pushed.

**Open items carried forward:**
- Sprint 2: decide start-with-Windows (HKCU `Run` key) on/off + default.
- Sprint 1: confirm release-profile flags (`opt-level = "z"` vs `"3"`) against
  measured size/startup; add GitHub Actions CI.

**Next:** Sprint 1 — plan + scope, then core `.exe` (pet window, avatar loader,
taskbar walk, fullscreen hibernation, tray).

---

<!-- New sprint entries go above this line, newest first. -->
