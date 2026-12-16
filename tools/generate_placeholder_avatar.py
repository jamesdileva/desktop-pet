#!/usr/bin/env python3
"""Generate the placeholder default-robot avatar pack (stdlib only, no Pillow).

Writes assets/avatars/default-robot/robot_sheet.png and avatar.json.
Re-running is idempotent: output bytes are deterministic.

Sheet layout (docs/avatar-pack-spec.md): 48x48 frames, rows are states,
columns are frames. 5 states x up to 6 frames -> 288x240 sheet.
"""
import json
import struct
import zlib
from pathlib import Path

FW = FH = 48
STATES = {  # name -> (row, frame count)
    "idle": (0, 4),
    "walk": (1, 6),
    "sleep": (2, 3),
    "highLoad": (3, 4),
    "interact": (4, 5),
}
MAX_FRAMES = max(n for _, n in STATES.values())
W, H = FW * MAX_FRAMES, FH * len(STATES)

# RGBA palette
CLEAR = (0, 0, 0, 0)
OUTLINE = (24, 28, 36, 255)
BODY = (116, 196, 209, 255)      # teal shell
BODY_DARK = (74, 143, 158, 255)
FACE = (33, 38, 46, 255)         # dark face screen
EYE = (163, 255, 225, 255)       # glowing mint eyes
LIGHT = (255, 107, 107, 255)     # red antenna light
ACCENT = (255, 209, 102, 255)    # chest light / buttons
WATER = (102, 178, 255, 255)     # sweat drops
WHITE = (255, 255, 255, 255)


def blank():
    return [[CLEAR] * FW for _ in range(FH)]


def rect(g, x0, y0, x1, y1, c):
    for y in range(y0, y1 + 1):
        for x in range(x0, x1 + 1):
            if 0 <= x < FW and 0 <= y < FH:
                g[y][x] = c


def px(g, x, y, c):
    if 0 <= x < FW and 0 <= y < FH:
        g[y][x] = c


def robot(g, bob=0, eye_open=True, arm_wave=0, sweat=0, leg_phase=0,
          mouth_open=False, asleep=False):
    """Draw the robot into one 48x48 frame grid (arms/legs vary per state)."""
    # legs / feet (phase swaps stride while walking)
    stride = 2 if leg_phase else 0
    rect(g, 19 - stride, 39 + bob, 22 - stride, 42 + bob, BODY_DARK)
    rect(g, 26 + (2 - stride), 39 + bob, 29 + (2 - stride), 42 + bob, BODY_DARK)
    rect(g, 18 - stride, 42 + bob, 23 - stride, 43 + bob, OUTLINE)
    rect(g, 25 + (2 - stride), 42 + bob, 30 + (2 - stride), 43 + bob, OUTLINE)
    # arms
    if arm_wave:  # interact: right arm raised, waving by frame
        wave = arm_wave % 2
        rect(g, 31, 24 + bob, 34, 27 + bob, BODY)
        rect(g, 33 - wave, 18 + bob, 36 - wave, 23 + bob, BODY)
        rect(g, 32 - wave, 16 + bob, 37 - wave, 19 + bob, EYE)
    else:
        swing = 1 if leg_phase == 1 else 0
        rect(g, 12 + swing, 28 + bob, 15 + swing, 34 + bob, BODY)       # left arm
        rect(g, 32 - swing, 28 + bob, 35 - swing, 34 + bob, BODY)       # right arm
    # body
    rect(g, 16, 7 + bob, 31, 26 + bob, OUTLINE)        # shell outline block
    rect(g, 17, 8 + bob, 30, 25 + bob, BODY)           # shell
    rect(g, 19, 11 + bob, 28, 21 + bob, FACE)          # face screen
    # eyes
    if asleep:
        rect(g, 21, 15 + bob, 24, 15 + bob, EYE)
        rect(g, 26, 15 + bob, 28, 15 + bob, EYE)
    elif eye_open:
        rect(g, 21, 14 + bob, 23, 16 + bob, EYE)
        rect(g, 26, 14 + bob, 28, 16 + bob, EYE)
    else:  # blink / strain: horizontal lines
        rect(g, 21, 15 + bob, 23, 15 + bob, EYE)
        rect(g, 26, 15 + bob, 28, 15 + bob, EYE)
    # mouth
    if mouth_open:
        rect(g, 23, 18 + bob, 26, 20 + bob, EYE)
    else:
        rect(g, 22, 19 + bob, 27, 19 + bob, EYE)
    # ears
    rect(g, 14, 14 + bob, 16, 18 + bob, BODY_DARK)
    rect(g, 32, 14 + bob, 34, 18 + bob, BODY_DARK)
    # antenna + light
    rect(g, 23, 3 + bob, 24, 7 + bob, OUTLINE)
    rect(g, 22, 1 + bob, 25, 3 + bob, LIGHT)
    # belly panel + chest light
    rect(g, 18, 27 + bob, 29, 38 + bob, BODY)
    rect(g, 22, 29 + bob, 25, 32 + bob, ACCENT if not asleep else BODY_DARK)
    rect(g, 20, 34 + bob, 21, 35 + bob, LIGHT)
    rect(g, 26, 34 + bob, 27, 35 + bob, EYE)
    # sweat drops for highLoad (position cycles with sweat index)
    if sweat:
        drops = [(12, 10), (36, 14), (13, 20), (35, 24)]
        dx, dy = drops[(sweat - 1) % len(drops)]
        px(g, dx, dy + bob // 2, WATER)
        px(g, dx, dy + 1 + bob // 2, WATER)
        px(g, dx, dy + 2 + bob // 2, WATER)
        px(g, dx - 1, dy + 2 + bob // 2, WATER)
        px(g, dx + 1, dy + 2 + bob // 2, WATER)


def draw_z(g, n, x, y):
    """Tiny pixel 'Z' for the sleep state; n grows with the frame index."""
    pat = [(0, 0), (1, 0), (2, 0), (1, 1), (0, 2), (1, 2), (2, 2)]
    for dx, dy in pat:
        px(g, x + dx * (n + 1) - n, y + dy * (n + 1) - n * 2, WHITE)


def frame_for(state, idx):
    g = blank()
    if state == "idle":
        robot(g, bob=idx % 2, eye_open=(idx % 4 != 3))
    elif state == "walk":
        robot(g, bob=(idx % 2), leg_phase=idx % 2)
    elif state == "sleep":
        robot(g, bob=0, asleep=True)
        draw_z(g, idx + 1, x=34, y=10)
    elif state == "highLoad":
        robot(g, bob=idx % 2, eye_open=False, sweat=idx + 1, leg_phase=idx % 2)
    elif state == "interact":
        robot(g, bob=0, arm_wave=idx + 1, mouth_open=True)
    return g


def build_sheet():
    """Return rows of RGBA tuples for the whole sheet."""
    sheet = [[CLEAR] * W for _ in range(H)]
    for state, (row, count) in STATES.items():
        for i in range(count):
            f = frame_for(state, i)
            for y in range(FH):
                for x in range(FW):
                    sheet[row * FH + y][i * FW + x] = f[y][x]
    return sheet


def png_bytes(rows, width=None, height=None):
    def chunk(tag, data):
        c = struct.pack(">I", len(data)) + tag + data
        return c + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

    raw = bytearray()
    for row in rows:
        raw.append(0)  # filter: none
        for r, g, b, a in row:
            raw += bytes((r, g, b, a))
    ihdr = struct.pack(">IIBBBBB", width or W, height or H, 8, 6, 0, 0, 0)  # RGBA8
    return (b"\x89PNG\r\n\x1a\n"
            + chunk(b"IHDR", ihdr)
            + chunk(b"IDAT", zlib.compress(bytes(raw), 9))
            + chunk(b"IEND", b""))


def ico_bytes(png_data, size=48):
    """Vista-style .ico embedding one PNG-compressed 32bpp image."""
    header = struct.pack("<HHH", 0, 1, 1)  # reserved, type=icon, count
    entry = struct.pack(
        "<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(png_data), 6 + 16
    )
    return header + entry + png_data


def main():
    out_dir = Path(__file__).resolve().parent.parent / "assets" / "avatars" / "default-robot"
    out_dir.mkdir(parents=True, exist_ok=True)
    (out_dir / "robot_sheet.png").write_bytes(png_bytes(build_sheet()))
    manifest = {
        "name": "Retro Robot",
        "frameWidth": FW,
        "frameHeight": FH,
        "fps": 10,
        "spriteSheet": "robot_sheet.png",
        "states": {name: {"row": row, "frames": n} for name, (row, n) in STATES.items()},
    }
    (out_dir / "avatar.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    print(f"wrote {out_dir / 'robot_sheet.png'} ({W}x{H})")
    print(f"wrote {out_dir / 'avatar.json'}")
    # Exe icon: idle frame 0 as a 48x48 PNG-embedded .ico at the repo root.
    idle0 = frame_for("idle", 0)
    ico_path = Path(__file__).resolve().parent.parent / "desktop-pet.ico"
    ico_path.write_bytes(ico_bytes(png_bytes(idle0, FW, FH), FW))
    print(f"wrote {ico_path} ({FW}x{FH})")


if __name__ == "__main__":
    main()
