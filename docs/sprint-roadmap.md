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

## Sprint 2 — Functional companion (v0.2.0)

Goal: the pet earns its keep — notes and window layouts.

Scope:
- Click/hotkey (`Ctrl+Alt+Space`) → 280×320 scratchpad card by the pet:
  auto-saving markdown note (`%LocalAppData%\DesktopPet\scratchpad.md`, debounced)
  + micro-checklist (3–5 items, persisted)
- Drag-and-drop text/file-path onto pet → appends to scratchpad + "nom" animation
- Right-click / radial menu → 4 layouts via `SetWindowPos` + DWM extended frame bounds:
  50/50 split · 70% centre focus · 70/30 main+sidebar · minimise others
- Settings: hotkey, start-with-Windows toggle (HKCU `Run` key — the one deliberate exception to "no registry"? **Decision needed Sprint 2**; default: off, documented)

Acceptance:
- [ ] Note survives kill -9-equivalent test (process terminated after edit → text present on restart within debounce window)
- [ ] Each layout lands correctly on a 1080p single monitor, no 7px DWM border drift
- [ ] Elevated windows are skipped, never half-moved
- [ ] Perf budget still met with scratchpad closed (its window must not exist, not merely hide)

Out of scope: load-reactive animation, perching, multi-monitor.

## Sprint 3 — Smart reactions & multi-monitor (v0.3.0)

Goal: the pet reacts to the machine and follows your setup.

Scope:
- Load sampling every 3 s via `GetSystemTimes` + `GlobalMemoryStatusEx`:
  CPU > 75% or RAM > 85% → `highLoad` state; DND active → sleep/muted state
- Active-window perching (toggle, default on): foreground hook + DWM bounds,
  pet rides the title-bar edge and follows drags
- Multi-monitor roaming: per-monitor floor clamp across differing DPI/resolution

Acceptance:
- [ ] Spinning a CPU core for 10 s flips the pet to `highLoad` within one poll cycle; drops back after
- [ ] Perch tracks a dragged window with no visible lag-jitter at 10 FPS
- [ ] Crossing a 100% → 150% DPI boundary causes no size jump or dead-space walking

Out of scope: anything not above — new features go through a new sprint plan.

## Beyond v0.3 (parking lot, needs its own sprint plan)

More avatar packs · optional startup behaviour per Sprint 2 decision ·
release automation (tag → exe + SHA256 in GitHub Release) · icons/branding.
