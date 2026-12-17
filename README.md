# Desktop Pet

A lightweight pixel-art Windows desktop companion: a tiny pet that roams your
taskbar, costs ~0% CPU to leave running, hides itself during fullscreen
games/video, pops out a scratchpad on click, and arranges your windows
one-click on right-click. Single native `.exe` — no installer, no runtime,
no telemetry.

> **Status: v0.5.3 released (Sprint 5.1 follow-ups + rare cat visits + Electron drop hotfix).**
> Download `desktop-pet.exe` from
> [Releases](https://github.com/jamesdileva/desktop-pet/releases) — one file,
> just run it. Measured idle footprint: ~12–17 MB RAM, ~0% CPU (see worklog).
> See the [sprint roadmap](docs/sprint-roadmap.md).

## Design goals

| | Target |
|---|---|
| Idle RAM | < 20 MB (aim < 10 MB) |
| Idle CPU | ~0% (timer fully stopped when hibernated) |
| Size | One `.exe`, < 5 MB |
| Privacy | Local files only. No network, no accounts, no tracking. |

Full reasoning and trade-offs: [docs/architecture.md](docs/architecture.md) ·
[ADR-001: Rust + Win32](docs/adr/0001-rust-win32-native.md)

## Planned features

- **Sprint 1 (v0.1) — done:** transparent sprite pet walking the taskbar, swappable
  avatar packs (PNG + JSON), auto-hide during fullscreen, tray menu.
- **Sprint 2 (v0.2) — done:** click/`Ctrl+Alt+Space` auto-saving scratchpad +
  5-row checklist, drag-&-drop file capture onto the pet, one-click window
  layouts from the tray Layout menu (50/50, 70% centre, 70/30, minimise
  others), opt-in "Start with Windows" (off by default).
- **Sprint 5 (v0.5) — done:** the pet walks along window title bars while
  perched (no longer sits static), drag-and-drop onto windows with gravity
  falls to the taskbar elsewhere, a little dance flourish in its idle
  cycle, anti-flap load detection, a **Happy Dog** avatar occasionally
  visited by a companion cat (chase → face-to-face snuggle → one runs off
  → cat leaves), cat/dog sprites that face their direction of travel, and
  **Free Roam mode** (tray toggle) keeping the pet on the window you
  dropped it on instead of following the active window.
- **Sprint 3 (v0.3) — done:** reactions to CPU/RAM load (exertion animation;
  sleep animation while Windows reports busy/DND), perching on the active
  window's title bar and following it when dragged (toggleable, on by
  default), multi-monitor roaming with per-monitor taskbar floors. Plus a
  polish/audit pass: exe icon, hardened PNG decoding, full code audit.
- **Sprint 4 (v0.4) — done:** layouts handle maximized windows (restore +
  settle before placing) and skip elevated windows with a log entry;
  perching clamps on-screen at the screen top and always leaves the
  Min/Max/Close buttons uncovered; **drag the pet** with the mouse to move
  it; two extra avatars — **Pixel Cat** and **Tiny Ghost** — joining the
  Retro Robot in the tray Avatar menu.

Details and acceptance criteria: [docs/sprint-roadmap.md](docs/sprint-roadmap.md)

## Start with Windows (optional, off by default)

Tray icon → **Start with Windows** writes one per-user registry value
(`HKCU\...\Run\DesktopPet`). Toggle it off in the same menu to remove it.
If you delete the exe manually, delete that value too. See
[ADR-0002](docs/adr/0002-autostart-registry.md).

## Avatar packs

Characters are folders — `avatar.json` + a PNG sprite sheet — dropped into
`Avatars\` next to the exe (or `%LocalAppData%\DesktopPet\Avatars\`) and
selected from the tray icon's **Avatar** menu. Make your own following
[docs/avatar-pack-spec.md](docs/avatar-pack-spec.md). A broken pack falls
back to the built-in robot (reason logged to `pet.log`).

## Building from source

Requires Rust (stable) on Windows:

```powershell
cargo build --release   # produces target\release\desktop-pet.exe (single file)
```

Checks run on every sprint (and in CI):

```powershell
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

See [docs/performance-and-testing.md](docs/performance-and-testing.md) for
budgets and the manual QA checklist.

## Project docs

- [Architecture](docs/architecture.md)
- [Sprint roadmap](docs/sprint-roadmap.md)
- [Avatar pack spec](docs/avatar-pack-spec.md)
- [Performance & testing](docs/performance-and-testing.md)
- [Worklog](worklog.md) · [Changelog](CHANGELOG.md) · [AGENTS.md](AGENTS.md)

## Licence

MIT — see [LICENSE](LICENSE).
