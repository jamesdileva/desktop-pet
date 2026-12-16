# Architecture — Desktop Pet

Status: Accepted (Sprint 0) · Stack decision: [ADR-001](adr/0001-rust-win32-native.md)
Companion docs: [Avatar pack spec](avatar-pack-spec.md) · [Sprint roadmap](sprint-roadmap.md) · [Performance & testing](performance-and-testing.md)

## 1. Summary

A single-file native Windows `.exe`: a tiny transparent pixel-art pet that walks on the
taskbar, idles at ~0% CPU, and hides completely during fullscreen games/video.
On click it opens a scratchpad; on right-click it applies one-click window layouts.
All state is local files. No network, no telemetry, no installer.

| Budget | Target | Source of truth |
|---|---|---|
| Idle RAM (working set) | < 20 MB (Rust target: < 10 MB) | [Performance & testing](performance-and-testing.md) |
| Idle CPU | ~0% averaged over 60 s after startup | same |
| Release `.exe` size | < 5 MB | Cargo release profile (§8) |
| Animation rate | 8–12 FPS, timer fully stopped when hibernated | §3 |
| Shutdown | Save state and exit < 50 ms on session end | §3 |

## 2. System context

```mermaid
flowchart LR
    User -->|click / hotkey / drag text| Pet
    Pet -->|SetWindowPos| OtherWindows["Other app windows"]
    Pet -->|fullscreen? poll 2 s| Shell32["shell32 SHQueryUserNotificationState"]
    Pet -->|CPU/RAM poll 3 s| Kernel32["kernel32 GetSystemTimes / GlobalMemoryStatusEx"]
    Pet -->|read/write| Data["%LocalAppData%\\DesktopPet\\<br/>scratchpad.md, checklist, settings.json"]
    Pet -->|read at startup only| Avatar["Avatar pack PNG + JSON<br/>(embedded default or Avatars folder)"]
    Pet -.->|none| Net["Network — never used"]
```

## 3. Components (one crate, strict module boundaries)

Single binary crate. Modules may only depend downwards; Win32 is isolated so the
animation/state logic stays unit-testable without a desktop.

| Module | Responsibility | Must never |
|---|---|---|
| `main` | Entry point, message loop (`WM_TIMER`, tray, hotkeys), session-end handling | Contain feature logic |
| `win32` | All FFI: `windows` crate calls — layered window (`UpdateLayeredWindow`), tray (`Shell_NotifyIcon`), taskbar (`SHAppBarMessage`), foreground hook, DWM bounds, `SetWindowPos`, DPI | Be called from animation logic directly — wrap behind typed helpers |
| `pet` | State machine: `Walk / Idle / Sleep / Interact / HighLoad / Hidden`; position, facing, frame index | Touch Win32 or disk |
| `animation` | Sprite-sheet slicing from the pre-loaded image; frame timing at 8–12 FPS | Do disk I/O at runtime |
| `avatar` | Load/validate PNG + JSON manifest into memory at startup ([spec](avatar-pack-spec.md)) | Reload per frame |
| `behavior` | Pollers: fullscreen state (2 s), system load (3 s); maps samples → pet state | Use WMI / `PerformanceCounter` (slow, allocating) |
| `scratchpad` | Pop-out window, auto-save scratchpad + checklist, drag-and-drop text/file capture | Block the message loop on I/O |
| `layouts` | 50/50, 70% centre, 70/30, minimise-others via `SetWindowPos` + DWM extended frame bounds | Move elevated/admin windows it doesn't own (UIPI — silently skip) |
| `storage` | `%LocalAppData%\DesktopPet\` paths, atomic-ish writes (write temp + rename) | Write anywhere else; write to the install/repo folder |

Threading: one UI thread with `WM_TIMER` ticks. No worker threads in v1 — polls are
sub-millisecond Win32 calls. If a poll ever needs to block, it gets its own thread
and posts a message back; the pet/UI thread never blocks.

Key behaviours:

- **Hibernation:** poll `SHQueryUserNotificationState` every 2 s; on
  `QUNS_RUNNING_D3D_FULL_SCREEN` or `QUNS_BUSY`, hide the window and kill the
  animation timer (CPU must be provably 0%, not merely low).
- **Click-through:** layered window is click-through except on non-transparent
  sprite pixels; interaction is sprite click / tray / hotkey only.
- **Tiny window trick:** the pet window is only sprite-sized (~64×64) and is moved
  with `SetWindowPos`. Never a fullscreen transparent overlay — that forces
  `dwm.exe` to composite millions of empty pixels.
- **Movement:** taskbar top edge from `SHAppBarMessage(ABM_GETTASKBARPOS)`;
  multi-monitor `Y` clamped per monitor (Sprint 3). `PerMonitorV2` DPI awareness
  via embedded manifest; convert with `GetDpiForWindow`, never assume scale.
- **Shutdown:** handle `WM_ENDSESSION` by saving and exiting immediately.

## 4. Data & persistence

```
%LocalAppData%\DesktopPet\
├── scratchpad.md      # user notes, auto-saved on change (debounced) + on exit
├── checklist.json     # v2 micro-checklist {text, done}[]
└── settings.json      # avatar id, pet enabled, perch toggle, position
```

No network, no telemetry (see §9). The single registry exception is the
opt-in autostart Run value ([ADR-0002](adr/0002-autostart-registry.md)).
Avatar packs are read-only
input (§5 of avatar spec); per-user packs may also live in
`%LocalAppData%\DesktopPet\Avatars\`.

## 5. Avatar packs

Defined fully in [avatar-pack-spec.md](avatar-pack-spec.md). Summary: a folder with
`avatar.json` + one PNG sprite sheet; rows are states
(`idle, walk, sleep, highLoad, interact`), columns are frames. Loaded once at
startup into memory; a bad pack falls back to the embedded default robot.

## 6. Features by sprint

Sprint 1: pet window, sprite loader, taskbar walk, fullscreen hibernation, tray.
Sprint 2: scratchpad, drag-and-drop capture, 4 window layouts.
Sprint 3: load-reactive states, window perching, multi-monitor roaming.
Sprint 4: perch clamping + caption-button reserve, maximized/elevated layout
handling, extra avatar packs, drag-the-pet.
Sprint 5: perch-walking, drop-on-window + gravity falls, dance flourish,
dog avatar with companion cat, anti-flap telemetry.
Detail and acceptance criteria: [sprint-roadmap.md](sprint-roadmap.md).

## 7. Pitfalls carried from the blueprint (do not rediscover these)

1. Fullscreen transparent overlay → `dwm.exe` GPU/compositing spike. Tiny layered window only.
2. WMI / `PerformanceCounter` for CPU → 300–500 ms + allocations. Use `GetSystemTimes`.
3. Mixed-DPI monitors → size jumps. `PerMonitorV2` + physical-pixel math.
4. Blocking shutdown/sleep → handle session end, save fast, exit.
5. Moving admin/elevated windows from a non-elevated pet → UIPI blocks it; skip silently.

## 8. Packaging (the `.exe`)

- `cargo build --release` with profile in `Cargo.toml`:
  `lto = true, codegen-units = 1, panic = "abort", strip = true, opt-level = "z"` (tune vs speed in Sprint 1).
- One static `.exe`. No installer, no runtime prerequisite, no WebView.
- Releases: tag `vX.Y.Z`, attach `desktop-pet.exe` + `SHA256SUMS.txt` to a GitHub
  Release, record in [CHANGELOG](../CHANGELOG.md). The `.exe` is never committed to git.
- `Cargo.lock` **is** committed (this is an application, not a library).

## 9. Security & privacy posture

- No network calls, no analytics, no crash reporting to a server. Local files only.
- Dropped files/text are treated as *text to append*, never executed or opened.
- Runs unelevated; window-layout moves of elevated windows are skipped, not forced.
- One registry exception: the opt-in HKCU `Run` autostart value, written only
  when the user enables "Start with Windows" in the tray (ADR-0002, default off).
- Public repo + MIT licence: binaries must be buildable from source; releases carry checksums.

## 10. Non-goals (v1–v3)

Non-Windows platforms · cloud sync/accounts · plugins beyond avatar packs ·
60 FPS / physics engine · installer/auto-updater · elevated window management.
