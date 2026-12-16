# Sprint Roadmap

How this project is built: short sprints against this roadmap.
Every sprint follows the same ritual:

1. **Plan + scope** — state the sprint goal and out-of-scope items; confirm in chat.
2. **Implement** — code/docs, small focused commits only.
3. **Test + verify** — `cargo fmt`, `cargo clippy`, `cargo test`, run the manual
   checklist in [performance-and-testing.md](performance-and-testing.md),
   measure RAM/CPU against budget. No "probably works".
4. **Commit + push** — update [worklog](../worklog.md) and
   [CHANGELOG](../CHANGELOG.md), commit, push. Tag a release at sprint ends
   that ship a usable `.exe`.

Definition of done (every sprint): builds warning-free (`clippy -D warnings`) ·
tests pass · perf budget not regressed (measured, not assumed) · worklog +
changelog updated · pushed to `main`.

---

## Sprint 0 — Architecture suite + public repo ✅ (this sprint)

Goal: everything needed to start building is written down and public.

- [x] Architecture suite: [architecture](architecture.md),
      [ADR-001 stack decision](adr/0001-rust-win32-native.md),
      [avatar pack spec](avatar-pack-spec.md), this roadmap,
      [performance & testing](performance-and-testing.md)
- [x] Root docs: `README.md`, `AGENTS.md`, `worklog.md`, `CHANGELOG.md`, MIT `LICENSE`
- [x] `.gitignore` (Rust/`target`, release exe, local pet data), `.editorconfig`
- [x] Public GitHub repo created, Sprint 0 committed and pushed

Out of scope: any application code (starts Sprint 1).

## Sprint 1 — Lightweight core `.exe` (v0.1.0) — done 2026-12-15

Goal: a pet on the taskbar that costs nothing to leave running.

Scope:
- Cargo project scaffold (release profile per architecture §8, `PerMonitorV2` manifest)
- Layered transparent pet window, sprite-sized, click-through off-sprite
- Avatar loader per [spec](avatar-pack-spec.md) + generated placeholder robot
  pack (`assets/avatars/default-robot/`, generator script kept in `tools/`)
- Taskbar walking: floor from `SHAppBarMessage(ABM_GETTASKBARPOS)`, 8–12 FPS
- Fullscreen/DND hibernation: poll `SHQueryUserNotificationState` (2 s), hide + stop timer
- System tray icon + menu (Show/Hide, Pause, Exit); single-instance guard
- `WM_ENDSESSION` clean-exit handling

Acceptance (all met in Sprint 1, measured — see worklog):
- [x] `cargo build --release` → single `.exe` (0.32 MB) < 5 MB, no prerequisites
- [x] Idle: 10.7 MB flat RAM, ~0% CPU over 60 s (0.26% of one core ≈ 0.02% system)
- [x] Fullscreen window → pet hidden, animation timer stopped; returns on exit
- [x] Bad avatar pack → falls back to default robot, reason in `pet.log`
- [x] CI (GitHub Actions, windows-latest): fmt + clippy + test + release build

Out of scope: scratchpad, layouts, telemetry states, perching, multi-monitor.

## Sprint 2 — Functional companion (v0.2.0) — done 2026-12-15

Goal: the pet earns its keep — notes and window layouts.

Scope:
- Click/hotkey (`Ctrl+Alt+Space`) → scratchpad card by the pet (280×364 as
  built): auto-saving markdown note (`%LocalAppData%\DesktopPet\scratchpad.md`, debounced)
  + micro-checklist (fixed 5 editable rows, persisted)
- Drag-and-drop **files** onto pet → appends paths to scratchpad + interact
  animation (highlighted-text drags deferred — Sprint 2 decision)
- Tray Layout submenu → 4 layouts via `SetWindowPos` + DWM extended frame bounds:
  50/50 split · 70% centre focus · 70/30 main+sidebar · minimise others
- Settings: start-with-Windows **opt-in tray toggle, default off** (HKCU `Run`
  key per [ADR-0002](adr/0002-autostart-registry.md))

Acceptance (verified — see worklog; two items pending manual checks):
- [x] Note survives kill -9-equivalent test (terminated after edit → restored on restart)
- [x] Each layout lands correctly on a 1920×1032 work area, DWM bounds exact (no 7px drift)
- [ ] Elevated windows are skipped, never half-moved — implemented (UIPI errors ignored), not yet exercised vs a real admin window
- [x] Perf budget met with scratchpad closed (window destroyed, 17.0 MB flat / ~0% CPU over 60 s)
- [ ] Real Explorer file drag onto pet appends path — handler + append logic tested, synthetic drops can't replicate Explorer; manual check pending

Out of scope: load-reactive animation, perching, multi-monitor.

## Sprint 3 — Smart reactions & multi-monitor (v0.3.0) — done 2026-12-15 (+ polish/audit)

Goal: the pet reacts to the machine and follows your setup. Owner added a
polish + audit pass as the closing activity of this final planned sprint.

Scope:
- Load sampling every 3 s via `GetSystemTimes` + `GlobalMemoryStatusEx`:
  CPU ≥75% or RAM ≥90% → `highLoad` state (RAM threshold raised from the
  blueprint's 85% — see worklog deviation); shell busy/DND → sleep state
- Active-window perching (toggle, default on): foreground hook + DWM bounds,
  pet rides the title-bar edge and follows drags
- Multi-monitor roaming: per-monitor floor clamp across differing DPI/resolution
- Polish/audit: exe icon, version 0.3.0, panic-surface + pedantic-clippy
  review, PNG decode hardening

Acceptance:
- [x] All-core CPU load flips the pet to `highLoad` within one poll cycle; recovers after (one core of 12 is ~8% system-wide and correctly does not trigger)
- [x] Perch tracks a moved window exactly (Δ verified programmatically; 10 FPS ticks)
- [ ] Crossing a 100% → 150% DPI boundary causes no size jump or dead-space walking — floor math unit-tested; live crossing needs a second monitor (single-monitor machine)
- [x] DND → sleep state logic unit-tested (manual Quick Settings check pending — no automation trigger for `QUNS_BUSY`)

Out of scope: anything not above — new features go through a new sprint plan.

## Sprint 4 — Backlog sprint: layout hardening, perch fixes, avatars, drag (v0.4.0) — done 2026-12-15

Goal: clear the manual-check backlog items that affect daily use.

Scope:
- Perch headroom clamp + caption-button reserve (pet never off-screen at
  the top edge, never covers Min/Max/Close)
- Maximized-window layouts: restore + settle before placing
- Elevated windows: detect, skip cleanly, log (UIPI boundary — no move)
- Two more generated avatar packs (Pixel Cat, Tiny Ghost) + live switching
- Drag-the-pet with the mouse (click still opens scratchpad)

Acceptance:
- [x] Pet fully on-screen when perched on a maximized window; caption buttons uncovered (rect-verified + screenshot)
- [x] Layouts land pixel-exact from maximized windows (restore-settle; diagnostic-verified)
- [ ] Elevated window skipped + logged — implemented; manual admin-window check pending
- [x] Three avatars switchable from the tray, selection persists
- [x] Drag moves the pet (cursor-follow + drop verified); click behaviour unchanged

## Sprint 5 — Perch-walking, gravity drops, dance, dog+cat (v0.5.0) — done 2026-12-15

Goal: fix the "stuck pet" reports and add the owner's requested touches.

Scope:
- Diagnose from `pet.log`: anti-flap telemetry entry (2 consecutive samples)
- Perch-walking along title-bar spans; drop-on-window landing; gravity
  fall to the floor when dropped on empty space
- Dance flourish in the idle cycle (every other idle)
- Happy Dog avatar + companion cat (cat runs ahead while dog is active)
- Cat/dog facing fix (sprites generated facing right, per spec convention)
- Startup toggle label made explicit (toggle itself since v0.2.0)

Acceptance:
- [x] Pet visibly walks while perched (x-range measured at constant perch Y)
- [x] Dropped over a window → perches there; dropped over desktop/taskbar → gravity fall to floor (sampled)
- [x] Dance cycle unit-tested
- [x] Dog select → companion cat exists/moves; removed on switch away
- [x] Snuggle encounters: pair converges, snuggles face-to-face, then alternately dog/cat gets up and runs off (dog departure live-verified)
- [x] Roam chase steering (dog pursues, cat flees/turns at edges); companion cat drawn smaller (34px vs dog 48px)
- [x] Cat/dog lead with their heads in both directions (screenshots)
- [x] Start with Windows toggle verified on/off (registry + setting)

## Beyond v0.5 (parking lot, needs its own sprint plan)

More avatar packs on request · release automation (tag → exe + SHA256 in
GitHub Release, currently manual) · OLE highlighted-text drags ·
manual-check backlog: Explorer file drag, one elevated-window layout check,
auto-hide taskbar, DND sleep trigger, two-monitor DPI crossing.
