# Worklog

Running log, one entry per sprint, newest first. Format: goal → done →
verification → next. Numbers come from the measurement protocol in
[docs/performance-and-testing.md](docs/performance-and-testing.md).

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
