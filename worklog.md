# Worklog

Running log, one entry per sprint, newest first. Format: goal → done →
verification → next. Numbers come from the measurement protocol in
[docs/performance-and-testing.md](docs/performance-and-testing.md).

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
