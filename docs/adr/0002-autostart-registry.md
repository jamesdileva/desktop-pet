# ADR-0002: Opt-in "Start with Windows" via HKCU Run key

Status: Accepted, Sprint 2 (2026-12-15). Supersedes the blanket
"no registry keys" line in `docs/architecture.md` §9 for this one purpose.

## Context

`docs/architecture.md` §9/Agents rule: no registry keys without an
ADR/sprint decision. A desktop companion is commonly expected to be able to
start at logon, but silently writing a Run key on first run is exactly the
kind of installer behaviour this project's "no footprint, no surprises"
posture rejects.

## Decision

- **Opt-in only, default OFF.** A tray menu item, "Start with Windows",
  toggles the feature. Nothing is written until the user enables it.
- Enabling writes one value:
  `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\DesktopPet`
  = `"<exe path>"` (quoted). Disabling deletes that value.
- The choice mirrors into `settings.json` (`start_with_windows`), so the
  tray check state survives restarts even if the value is removed externally.
- On launch, if the setting is on, the Run value is (re)written with the
  current exe path (best-effort repair if the exe was moved), failure logged
  to `pet.log` only.

## Alternatives considered

| Option | Verdict |
|---|---|
| Default-on at first run | Rejected: violates the project's consent posture. |
| Scheduled Task instead of Run key | More machinery, credentials/prompts edge cases; Run key is the standard lightweight mechanism for a per-user exe. |
| No autostart at all | Deferred option was offered in Sprint 2 planning; owner chose opt-in toggle. |

## Consequences

- One registry value exists in the world, only ever created by explicit
  user action, and removable from the same menu (or manually).
- Uninstalling manually (deleting the exe) leaves a dangling Run value
  pointing at a missing file — harmless, and the documented manual cleanup
  is deleting that one value. README notes this.
