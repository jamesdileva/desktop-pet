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
# Cat palette
FUR = (242, 166, 90, 255)
FUR_DARK = (214, 132, 60, 255)
CREAM = (255, 240, 214, 255)
PINK = (255, 150, 168, 255)
DARK = (40, 34, 30, 255)
# Ghost palette
GHOST_BODY = (238, 243, 255, 255)
GHOST_SHADE = (196, 209, 240, 255)
GHOST_BLUSH = (255, 170, 190, 255)
# Dog palette
DOG_BROWN = (196, 140, 84, 255)
DOG_DARK = (148, 98, 54, 255)
DOG_CREAM = (246, 226, 190, 255)
DOG_EAR = (110, 72, 40, 255)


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


def _sweat(g, idx, bob=0):
    drops = [(10, 12), (38, 16), (11, 24), (37, 28)]
    dx, dy = drops[(idx - 1) % len(drops)]
    for ox, oy in [(0, 0), (0, 1), (0, 2), (-1, 2), (1, 2)]:
        px(g, dx + ox, dy + oy + bob // 2, WATER)


def cat(g, bob=0, leg_phase=0, asleep=False, eye_open=True, paw_up=False,
        sweat=0, mouth_open=False):
    """Pixel cat: orange tabby side-on body with head at the left."""
    # tail (right side), tip height alternates while walking
    tip = 26 + (3 if leg_phase else 0) + bob
    rect(g, 36, 32 + bob, 38, 40 + bob, FUR_DARK)
    rect(g, 38, tip, 41, tip + 2, FUR_DARK)
    px(g, 41, tip - 2, CREAM)
    # legs/paws (stride alternates)
    s = 2 if leg_phase else 0
    rect(g, 20 - s, 38 + bob, 23 - s, 43 + bob, FUR)
    rect(g, 19 - s, 43 + bob, 24 - s, 44 + bob, CREAM)
    rect(g, 30 + (2 - s), 38 + bob, 33 + (2 - s), 43 + bob, FUR)
    rect(g, 29 + (2 - s), 43 + bob, 34 + (2 - s), 44 + bob, CREAM)
    # raised paw (interact)
    if paw_up:
        rect(g, 31, 20 + bob, 34, 25 + bob, FUR)
        rect(g, 30, 16 + bob, 35, 20 + bob, CREAM)
        rect(g, 31, 17 + bob, 32, 18 + bob, PINK)
        rect(g, 33, 17 + bob, 34, 18 + bob, PINK)
    else:
        rect(g, 17 - s, 34 + bob, 20 - s, 39 + bob, FUR)
    # body
    rect(g, 15, 27 + bob, 35, 38 + bob, FUR)
    rect(g, 19, 32 + bob, 31, 37 + bob, CREAM)
    rect(g, 24, 27 + bob, 26, 31 + bob, FUR_DARK)  # tabby stripe
    rect(g, 30, 27 + bob, 31, 30 + bob, FUR_DARK)
    # head
    rect(g, 9, 10 + bob, 24, 25 + bob, FUR)
    rect(g, 11, 20 + bob, 22, 25 + bob, CREAM)  # muzzle
    # ears (triangles with pink inners)
    for ex in (9, 20):
        px(g, ex + 1, 5 + bob, FUR)
        rect(g, ex + 1, 6 + bob, ex + 2, 8 + bob, FUR)
        rect(g, ex + 1, 6 + bob, ex + 1, 7 + bob, PINK)
        px(g, ex + 4, 8 + bob, FUR)
    rect(g, 15, 10 + bob, 16, 13 + bob, FUR_DARK)  # forehead stripe
    # eyes
    if asleep or not eye_open:
        rect(g, 12, 16 + bob, 15, 16 + bob, DARK)
        rect(g, 19, 16 + bob, 22, 16 + bob, DARK)
    else:
        rect(g, 12, 14 + bob, 15, 17 + bob, DARK)
        rect(g, 19, 14 + bob, 22, 17 + bob, DARK)
        px(g, 13, 15 + bob, WHITE)
        px(g, 20, 15 + bob, WHITE)
    # nose + mouth
    rect(g, 16, 20 + bob, 18, 21 + bob, PINK)
    if mouth_open:
        rect(g, 16, 23 + bob, 18, 24 + bob, DARK)
    else:
        rect(g, 15, 23 + bob, 19, 23 + bob, DARK)
    # whiskers
    for wx, wy in [(4, 19), (5, 21), (4, 23), (26, 19), (25, 21), (26, 23)]:
        px(g, wx, wy + bob, CREAM)
    if sweat:
        _sweat(g, sweat, bob)


def ghost(g, bob=0, wave=0, asleep=False, eye_open=True, arm_wave=0,
          sweat=0, mouth_open=False):
    """Tiny ghost: domed body, wavy hem, floats (walk = bobbing drift)."""
    # body with scalloped hem (hem wave phase shifts per frame)
    for x in range(16, 32):
        bottom = 38 + ((x // 4 + wave) % 2) * 3 + bob
        for y in range(12, bottom + 1):
            px(g, x, y, GHOST_BODY)
    rect(g, 20, 8 + bob, 27, 11 + bob, GHOST_BODY)   # dome top
    rect(g, 18, 9 + bob, 19, 12 + bob, GHOST_BODY)
    rect(g, 28, 9 + bob, 29, 12 + bob, GHOST_BODY)
    rect(g, 29, 14 + bob, 31, 36 + bob, GHOST_SHADE)  # right shading
    # arms
    rect(g, 11, 26 + bob, 15, 29 + bob, GHOST_BODY)
    if arm_wave:
        w = arm_wave % 2
        rect(g, 33 - w, 16 + bob, 36 - w, 19 + bob, GHOST_BODY)
        rect(g, 32 - w, 20 + bob, 35 - w, 24 + bob, GHOST_BODY)
    else:
        rect(g, 32, 26 + bob, 36, 29 + bob, GHOST_BODY)
    # face
    if asleep:
        rect(g, 20, 20 + bob, 23, 20 + bob, DARK)
        rect(g, 26, 20 + bob, 29, 20 + bob, DARK)
        rect(g, 23, 26 + bob, 25, 26 + bob, DARK)
    elif eye_open:
        rect(g, 20, 17 + bob, 23, 21 + bob, DARK)
        rect(g, 26, 17 + bob, 29, 21 + bob, DARK)
        px(g, 21, 18 + bob, WHITE)
        px(g, 27, 18 + bob, WHITE)
        if mouth_open:
            rect(g, 23, 24 + bob, 25, 26 + bob, DARK)
        else:
            rect(g, 22, 25 + bob, 26, 25 + bob, DARK)
    else:  # strained (highLoad): squeezed eyes + gritted teeth
        rect(g, 20, 19 + bob, 23, 19 + bob, DARK)
        rect(g, 26, 19 + bob, 29, 19 + bob, DARK)
        rect(g, 26, 15 + bob, 29, 15 + bob, DARK)
        rect(g, 20, 15 + bob, 23, 15 + bob, DARK)
        rect(g, 22, 24 + bob, 26, 26 + bob, WHITE)
        rect(g, 22, 24 + bob, 22, 26 + bob, DARK)
        rect(g, 26, 24 + bob, 26, 26 + bob, DARK)
    if arm_wave and eye_open:
        rect(g, 18, 23 + bob, 19, 24 + bob, GHOST_BLUSH)
        rect(g, 28, 23 + bob, 29, 24 + bob, GHOST_BLUSH)
    if sweat:
        _sweat(g, sweat, bob)


def dog(g, bob=0, leg_phase=0, asleep=False, eye_open=True, paw_up=False,
        sweat=0, mouth_open=False):
    """Happy dog in side profile facing left (mirrored by the engine
    when walking right). Trot legs alternate; tail wags."""
    # tail (right side), wagging tip
    wag = 2 if leg_phase else 0
    rect(g, 34, 24 + bob, 38, 28 + bob, DOG_BROWN)
    rect(g, 38, 19 + bob, 41, 23 + bob, DOG_BROWN)
    px(g, 42, 17 + bob + wag, DOG_CREAM)
    px(g, 42, 18 + bob + wag, DOG_CREAM)
    # legs (trot: diagonal pairs alternate)
    s = 2 if leg_phase else 0
    rect(g, 18 - s, 36 + bob, 21 - s, 43 + bob, DOG_BROWN)
    rect(g, 17 - s, 43 + bob, 22 - s, 44 + bob, DOG_CREAM)
    rect(g, 29 + (2 - s), 36 + bob, 32 + (2 - s), 43 + bob, DOG_BROWN)
    rect(g, 28 + (2 - s), 43 + bob, 33 + (2 - s), 44 + bob, DOG_CREAM)
    # raised begging paw (interact)
    if paw_up:
        rect(g, 13, 22 + bob, 16, 27 + bob, DOG_BROWN)
        rect(g, 12, 18 + bob, 17, 22 + bob, DOG_CREAM)
    # body
    rect(g, 14, 24 + bob, 35, 37 + bob, DOG_BROWN)
    rect(g, 18, 31 + bob, 31, 36 + bob, DOG_CREAM)
    rect(g, 26, 24 + bob, 29, 28 + bob, DOG_DARK)  # back spot
    # head (left)
    rect(g, 8, 12 + bob, 20, 25 + bob, DOG_BROWN)
    rect(g, 3, 19 + bob, 10, 25 + bob, DOG_CREAM)  # muzzle
    px(g, 3, 20 + bob, DARK)  # nose (second px below)
    px(g, 3, 21 + bob, DARK)
    # floppy ear
    rect(g, 15, 10 + bob, 19, 19 + bob, DOG_EAR)
    rect(g, 16, 19 + bob, 19, 22 + bob, DOG_EAR)
    # eye
    if asleep or not eye_open:
        rect(g, 10, 17 + bob, 13, 17 + bob, DARK)
    else:
        rect(g, 10, 15 + bob, 13, 18 + bob, DARK)
        px(g, 11, 16 + bob, WHITE)
    # mouth / tongue
    if mouth_open:
        rect(g, 4, 25 + bob, 8, 28 + bob, PINK)  # tongue out
        rect(g, 8, 24 + bob, 10, 25 + bob, DOG_CREAM)
    else:
        rect(g, 4, 24 + bob, 9, 24 + bob, DARK)
    if sweat:
        _sweat(g, sweat, bob)


def draw_z(g, n, x, y):
    """Tiny pixel 'Z' for the sleep state; n grows with the frame index."""
    pat = [(0, 0), (1, 0), (2, 0), (1, 1), (0, 2), (1, 2), (2, 2)]
    for dx, dy in pat:
        px(g, x + dx * (n + 1) - n, y + dy * (n + 1) - n * 2, WHITE)


def mirror_grid(g):
    """Flip a frame horizontally. Cat/dog are drawn facing left; the
    engine treats un-flipped sprites as facing right (it mirrors them
    when walking left), so side-profile packs are mirrored onto the
    sheet to face their direction of travel."""
    return [row[::-1] for row in g]


def frame_for(state, idx, artist="robot"):
    g = blank()
    if artist == "cat":
        if state == "idle":
            cat(g, bob=idx % 2, eye_open=(idx % 4 != 3))
        elif state == "walk":
            cat(g, bob=idx % 2, leg_phase=idx % 2)
        elif state == "sleep":
            cat(g, bob=0, asleep=True)
            draw_z(g, idx + 1, x=34, y=10)
        elif state == "highLoad":
            cat(g, bob=idx % 2, eye_open=False, sweat=idx + 1, leg_phase=idx % 2)
        elif state == "interact":
            cat(g, bob=0, paw_up=True, mouth_open=True)
        return mirror_grid(g)
    if artist == "dog":
        if state == "idle":
            dog(g, bob=idx % 2, eye_open=(idx % 4 != 3))
        elif state == "walk":
            dog(g, bob=idx % 2, leg_phase=idx % 2)
        elif state == "sleep":
            dog(g, bob=2, asleep=True)
            draw_z(g, idx + 1, x=34, y=10)
        elif state == "highLoad":
            dog(g, bob=idx % 2, eye_open=False, sweat=idx + 1,
                leg_phase=idx % 2, mouth_open=True)
        elif state == "interact":
            dog(g, bob=0, paw_up=True, mouth_open=True)
        return mirror_grid(g)
    if artist == "ghost":
        if state == "idle":
            ghost(g, bob=idx % 2, wave=idx, eye_open=(idx % 4 != 3))
        elif state == "walk":
            ghost(g, bob=idx % 2, wave=idx)
        elif state == "sleep":
            ghost(g, bob=0, wave=idx, asleep=True)
            draw_z(g, idx + 1, x=34, y=10)
        elif state == "highLoad":
            ghost(g, bob=idx % 2, wave=idx, eye_open=False, sweat=idx + 1)
        elif state == "interact":
            ghost(g, bob=0, wave=idx, arm_wave=idx + 1, mouth_open=True)
        return g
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


def build_sheet(artist="robot"):
    """Return rows of RGBA tuples for the whole sheet."""
    sheet = [[CLEAR] * W for _ in range(H)]
    for state, (row, count) in STATES.items():
        for i in range(count):
            f = frame_for(state, i, artist)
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


PACKS = [
    # (folder, display name, sheet filename, artist)
    ("default-robot", "Retro Robot", "robot_sheet.png", "robot"),
    ("pixel-cat", "Pixel Cat", "cat_sheet.png", "cat"),
    ("tiny-ghost", "Tiny Ghost", "ghost_sheet.png", "ghost"),
    ("dog", "Happy Dog", "dog_sheet.png", "dog"),
]


def main():
    base = Path(__file__).resolve().parent.parent / "assets" / "avatars"
    for folder, display_name, sheet_name, artist in PACKS:
        out_dir = base / folder
        out_dir.mkdir(parents=True, exist_ok=True)
        (out_dir / sheet_name).write_bytes(png_bytes(build_sheet(artist)))
        manifest = {
            "name": display_name,
            "frameWidth": FW,
            "frameHeight": FH,
            "fps": 10,
            "spriteSheet": sheet_name,
            "states": {name: {"row": row, "frames": n} for name, (row, n) in STATES.items()},
        }
        (out_dir / "avatar.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
        print(f"wrote {out_dir / sheet_name} ({W}x{H})")
        print(f"wrote {out_dir / 'avatar.json'}")
    # Exe icon: idle frame 0 as a 48x48 PNG-embedded .ico at the repo root.
    idle0 = frame_for("idle", 0)
    ico_path = Path(__file__).resolve().parent.parent / "desktop-pet.ico"
    ico_path.write_bytes(ico_bytes(png_bytes(idle0, FW, FH), FW))
    print(f"wrote {ico_path} ({FW}x{FH})")


if __name__ == "__main__":
    main()
