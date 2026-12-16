# Desktop Pet

A lightweight pixel-art Windows desktop companion: a tiny pet that roams your
taskbar, costs ~0% CPU to leave running, hides itself during fullscreen
games/video, pops out a scratchpad on click, and arranges your windows
one-click on right-click. Single native `.exe` — no installer, no runtime,
no telemetry.

> **Status: Sprint 0 — architecture & repo setup.** No usable `.exe` yet;
> the first release (v0.1.0, pet on the taskbar) is Sprint 1.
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

- **Sprint 1 (v0.1):** transparent sprite pet walking the taskbar, swappable
  avatar packs (PNG + JSON), auto-hide during fullscreen, tray menu.
- **Sprint 2 (v0.2):** click-to-open auto-saving scratchpad + checklist,
  drag-&-drop text capture, one-click window layouts (50/50, 70% centre,
  70/30, minimise others).
- **Sprint 3 (v0.3):** reactions to CPU/RAM load, perching on the active
  window's title bar, multi-monitor roaming.

Details and acceptance criteria: [docs/sprint-roadmap.md](docs/sprint-roadmap.md)

## Avatar packs

Characters are folders — `avatar.json` + a PNG sprite sheet — dropped into
`Avatars\`. After Sprint 1 you'll be able to make your own following
[docs/avatar-pack-spec.md](docs/avatar-pack-spec.md).

## Building from source

Requires Rust (stable) on Windows. Sprint 1 onwards:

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
