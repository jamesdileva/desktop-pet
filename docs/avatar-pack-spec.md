# Avatar Pack Spec

Status: Accepted, Sprint 0 · Loader implementation lands in Sprint 1.

Avatars are swappable folders: drop one in and restart (or pick it from the tray
menu) — no code changes. The default pack ships inside the repo and is also the
fallback for any broken pack.

## Folder layout

```
<pack>/
├── avatar.json        # manifest (required, schema below)
└── <spriteSheet>.png  # 32-bit PNG / RGBA, transparent background (required)
```

Default pack (Sprint 1, generated placeholder — replaced later by real art
without changing the format): `assets/avatars/default-robot/`

## Manifest schema (`avatar.json`)

```json
{
  "name": "Retro Robot",
  "frameWidth": 48,
  "frameHeight": 48,
  "fps": 10,
  "spriteSheet": "robot_sheet.png",
  "states": {
    "idle":     { "row": 0, "frames": 4 },
    "walk":     { "row": 1, "frames": 6 },
    "sleep":    { "row": 2, "frames": 3 },
    "highLoad": { "row": 3, "frames": 4 },
    "interact": { "row": 4, "frames": 5 }
  }
}
```

| Field | Type | Rules |
|---|---|---|
| `name` | string | Display name in tray menu. Non-empty. |
| `frameWidth`, `frameHeight` | int | Cell size in px, 16–256. Sheet must be an exact multiple. Default robot: 48×48. |
| `fps` | int | Animation rate for this pack, 1–24. Default 10. Engine caps at 12 (§ architecture). |
| `spriteSheet` | string | PNG filename inside the pack folder. No paths, no `..`. |
| `states` | object | Keys are state names; required: `idle`, `walk`. Optional in v1: `sleep`, `highLoad`, `interact` (missing → falls back to `idle`). |
| `states.<s>.row` | int | ≥ 0 and `< sheetHeight / frameHeight`. Rows need not be contiguous. |
| `states.<s>.frames` | int | ≥ 1 and `row*frameWidth*frames ≤ sheetWidth` for that row. |

## Image rules

- PNG32 RGBA with transparency; transparent pixels are click-through.
- Sheet width = `frameWidth × max(frames over all rows)`; height =
  `frameHeight × (max(row) + 1)`. Extra pad is allowed only if the loader
  validation above still passes — prefer exact sizes.
- Nearest-neighbour scaling only (pixel art must stay crisp). The engine does
  not smooth-scale sprites.
- Sprites face **right** at rest: side-profile packs must be drawn facing
  right (head leading). The engine mirrors frames horizontally while the
  pet walks left — drawing a side-profile pack facing left makes it walk
  tail-first (caught in Sprint 5 QA).
- Keep the visible sprite inside the cell with a few px of padding so walk
  bobbing never clips into the neighbouring frame.

## Loader validation (Sprint 1 acceptance)

Fail soft, never crash: any violation → log reason to
`%LocalAppData%\DesktopPet\pet.log` → fall back to the embedded default pack.

1. Manifest parses; required fields in range; `spriteSheet` is a plain filename.
2. PNG decodes; dimensions are exact multiples of the frame size.
3. Every state fits inside the sheet (table above).
4. The pack is fully decoded into memory once at startup. No disk I/O per frame.

## Adding a pack (user guide, once Sprint 1 ships)

1. Create `Avatars\<MyPet>\` next to the exe (or in
   `%LocalAppData%\DesktopPet\Avatars\`).
2. Add `avatar.json` + sheet per above; one example is in the repo:
   `assets/avatars/default-robot/`.
3. Restart the pet or select it from the tray menu.

## Asset licensing note

Avatar packs in this repo are MIT (see `LICENSE`) unless a pack folder contains
its own `LICENSE`. Third-party art must never be committed without permission —
when in doubt, generate placeholder art (as the default robot does).
