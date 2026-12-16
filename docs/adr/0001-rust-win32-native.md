# ADR-001: Rust + native Win32 for the pet window (no GUI framework)

Status: Accepted, Sprint 0 (2026-12-15)

## Context

The project's core promise is near-zero footprint (blueprint: < 20 MB RAM, ~0%
idle CPU, single standalone `.exe`). That rules out Electron (120+ MB before a
sprite draws) and game engines (constant game loop). The owner leans Rust for
size; the question is which Rust GUI approach — or C# WPF — best serves all
three sprints (pet, scratchpad UI, layouts).

## Decision

Rust, compiled with the `windows` crate directly against Win32:

- Pet = a small `WS_EX_LAYERED` window updated with `UpdateLayeredWindow`.
- Scratchpad = a normal Win32 window with standard controls (multiline EDIT etc.).
- Frame/event handling = standard message loop + `WM_TIMER` throttled to 8–12 FPS.
- Dependencies kept minimal and auditable; no GUI toolkit, no webview.

## Alternatives considered

| Option | `.exe` size | Idle RAM | Verdict |
|---|---|---|---|
| **Rust + Win32 (chosen)** | ~1–5 MB | ~3–10 MB | Smallest, fastest, single static exe. Cost: more upfront Win32 code, plain-looking scratchpad (acceptable at 280×320). |
| C# + WPF (.NET 10, self-contained) | ~70–120 MB | ~15–22 MB | Fastest feature development, nicest scratchpad UI — but 20–50× the disk size and a runtime-shaped footprint against the project's headline promise. |
| Rust + egui/eframe or Slint | ~5–15 MB+ | higher, framework loop | Immediate-mode/render loop fights the "timer fully stopped when hibernated" requirement; per-pixel transparency + click-through is awkward. |
| Rust + wry/WebView2 | small exe, runtime dependency | WebView2 process(es) on top | Defeats the footprint goal entirely. |
| C++ Win32 | ~0.5–2 MB | lowest | Comparable result to Rust, but no memory safety and slower iteration for the same author. |

## Consequences

- Win32 code is unsafe FFI — contained in the `win32` module (architecture §3),
  wrapped in typed helpers, and the reason `clippy` + tests gate every sprint.
- Scratchpad styling is limited to native controls. Accepted for v2; it fits a
  small utility card and costs zero extra processes.
- Compile times are longer than a library crate (`windows` crate is large);
  mitigated by keeping the dependency tree tiny.
- Exit cost is real but bounded: if Sprint 2's scratchpad proves painful, this
  ADR is revisited *before* porting — the pet engine (state machine,
  animations, pollers) is toolkit-independent by design.

## Revisit triggers

- Scratchpad needs rich text/markdown rendering Win32 EDIT can't do.
- Cross-platform (macOS/Linux) becomes a goal (it is currently a non-goal).
