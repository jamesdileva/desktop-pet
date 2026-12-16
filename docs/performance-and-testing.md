# Performance & Testing

Status: Accepted, Sprint 0. The budgets in [architecture §1](architecture.md)
are requirements, not aspirations — every sprint measures against them.

## Performance budgets (release build, measured on the dev machine)

| Metric | Budget | How measured |
|---|---|---|
| Idle RAM | < 20 MB working set (Rust target < 10 MB) | Task Manager "Memory" for `desktop-pet.exe`, settled 60 s after launch; or `Get-Process desktop-pet \| Select WorkingSet64` |
| Idle CPU | ~0% averaged over 60 s | Task Manager CPU %, or sample process CPU time twice 60 s apart |
| Hibernated (fullscreen) CPU | 0.00% — timer stopped, not throttled | Same sampling while a fullscreen app/video runs |
| `.exe` size | < 5 MB | File size of `target\release\desktop-pet.exe` |
| Release startup → pet visible | < 500 ms | Stopwatch, cold start |

Record the actual numbers in [worklog](../worklog.md) every sprint. A budget
miss blocks the sprint commit until explained or fixed.

## Automated checks (every sprint, CI-enforced)

```powershell
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
```

CI: GitHub Actions on `windows-latest` runs the same four commands on every push.

## Unit tests (`cargo test`)

Test the logic that must not need a desktop:

- Avatar manifest validation (good pack, missing file, oversized frames, path traversal in `spriteSheet`)
- Pet state machine transitions (load thresholds, hibernation enter/exit)
- Layout math (50/50, 70/30, centre — pure rectangle arithmetic, incl. DWM 7px compensation)
- Scratchpad/checklist (de)serialisation and save debouncing rules
- Path handling for `%LocalAppData%\DesktopPet\`

## Manual QA checklist (every sprint — GUI behaviour has no substitute)

Sprint 1 adds the checked boxes as features land; keep this list current.

- [ ] Pet walks on taskbar top edge; does not clip under it (incl. auto-hide taskbar on/off)
- [ ] Sprite pixels clickable; transparent pixels click through to windows beneath
- [ ] Fullscreen app or video → pet disappears within ~2 s; reappears on exit
- [ ] Tray: Show/Hide, Pause, Exit all work; Exit leaves no zombie process
- [ ] Second launch while running → exits immediately (single-instance guard), no duplicate pet
- [ ] Windows shutdown/restart with pet running → no "preventing shutdown" prompt
- [ ] Broken avatar pack → default robot appears, reason in `pet.log`
- [x] (S2) Scratchpad: type, kill process, relaunch → note restored (verified Sprint 2)
- [ ] (S2) Drop file on pet → appended to note + interact animation (handler unit-tested; real Explorer drag = manual check, synthetic HDROPs don't cross processes)
- [x] (S2) All 4 layouts correct at 1080p work area, DWM-bounds exact (verified Sprint 2)
- [ ] (S2) Admin window untouched by layouts (implemented via ignored UIPI failures; needs an elevated-window manual check)
- [x] (S3) Load spike → `highLoad` animation (verified Sprint 3, all-core spin + screenshot)
- [ ] (S3) DND on → muted/sleep state (logic unit-tested; manual Quick Settings check pending)
- [x] (S3) Perch follows dragged window (verified Sprint 3, exact delta)
- [ ] (S3) Multi-monitor crossing at mixed DPI smooth (floor math unit-tested; needs a second monitor)

## Test data & safety

- Never test layouts against unsaved-work windows you care about — minimise-others
  and resizing are real `SetWindowPos` calls. Use throwaway Notepad windows.
- `%LocalAppData%\DesktopPet\` is runtime state: deleting it must always be safe
  (app recreates defaults). Nothing in the repo is ever load-bearing user data.
