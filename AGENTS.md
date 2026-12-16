# AGENTS.md — working on Desktop Pet

Read this first. Then `docs/architecture.md`, then the current sprint in
`docs/sprint-roadmap.md`.

## What this is

A Rust + native Win32 Windows desktop pet. One static `.exe`, near-zero
footprint (see budgets in `docs/performance-and-testing.md`). Solo project,
built sprint-by-sprint with an AI agent.

## Sprint ritual (non-negotiable, every sprint)

1. **Plan + scope** — restate the sprint goal from `docs/sprint-roadmap.md`,
   name what's explicitly out of scope, confirm with the owner before coding.
2. **Implement** — small, focused changes. Update docs in the same commit as
   the code they describe.
3. **Test + verify** — `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
   `cargo test`, `cargo build --release`; run the manual QA checklist in
   `docs/performance-and-testing.md`; measure RAM/CPU/exe size and record the
   numbers. Never claim "works" from a successful compile alone.
4. **Commit + push** — append a `worklog.md` entry, update `CHANGELOG.md`
   (Unreleased section), commit with a clear message (`Sprint N: <summary>`),
   push to `main`. Tag `vX.Y.Z` when the sprint ships a usable `.exe`.

## Architecture rules

- Stack is locked by `docs/adr/0001-rust-win32-native.md` (Rust + Win32 via the
  `windows` crate, **no GUI framework, no webview**). Changing it needs a new ADR.
- One binary crate; module boundaries in `docs/architecture.md` §3.
  All FFI lives in the `win32` module behind typed wrappers.
  Animation/state logic must not call Win32 or touch disk.
- Pet window stays sprite-sized and moves via `SetWindowPos`.
  **Never** a fullscreen transparent overlay (dwm compositing cost).
- Polls are sub-ms Win32 calls on the UI thread (`GetSystemTimes`,
  `SHQueryUserNotificationState`…): never WMI / `PerformanceCounter`.
- Animation 8–12 FPS via timer; timer is *stopped*, not slowed, when hibernated.
- Runtime state only in `%LocalAppData%\DesktopPet\`
  (`scratchpad.md`, `checklist.json`, `settings.json`, `pet.log`).
  No network, no telemetry, no registry keys without an ADR/sprint decision.
- Avatar packs follow `docs/avatar-pack-spec.md`; bad pack ⇒ embedded default
  robot + `pet.log` entry, never a crash.

## Repo hygiene

- Commit `Cargo.lock` (this is an application). Never commit `target/`,
  `*.exe`, `*.pdb`, or anything from `%LocalAppData%\DesktopPet\`.
- Releases: GitHub Release per tag with `desktop-pet.exe` + `SHA256SUMS.txt`;
  attach the exe there, not in git. Keep `CHANGELOG.md` [Keep-a-Changelog] style.
- Docs are the product at this stage: if a decision changes, update the doc
  (or add an ADR) in the same commit. Stale docs are a bug.
- Keep commits sprint-sized and honest; don't fold unrelated fixes into a
  sprint commit without noting them in the worklog.

## Known pitfalls (from the blueprint — don't rediscover)

Fullscreen overlay → dwm spike · WMI for CPU → slow/allocating · mixed-DPI
size jumps → `PerMonitorV2` + physical pixels · blocking shutdown →
`WM_ENDSESSION` save-and-exit fast · elevated windows → UIPI, skip silently.
Full list: `docs/architecture.md` §7.
