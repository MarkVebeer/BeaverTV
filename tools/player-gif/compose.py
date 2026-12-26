"""Puts two recordings of record.py above each other, as a GIF:

    python3 tools/player-gif/compose.py BEFORE AFTER OUT.gif

With OUT.png and frame numbers ("5,14,20") it makes one picture to look at.
"""

import os, subprocess, sys
from PIL import Image, ImageChops, ImageDraw, ImageFont

before, after, out = sys.argv[1:4]
preview = len(sys.argv) > 4
FRAMES, FPS = 300, 50
KEYS = {
    30: "RIGHT",
    60: "RIGHT",
    92: "RIGHT",
    122: "RIGHT",
    150: "LEFT",
    156: "LEFT",
    162: "LEFT",
    168: "LEFT",
    174: "LEFT",
    206: "UP",
    238: "DOWN",
    268: "RIGHT",
}
if os.environ.get("KEYS"):  # as for record.py
    KEYS = {int(k.split(":")[0]): k.split(":")[1] for k in os.environ["KEYS"].split()}
    FRAMES = int(os.environ["FRAMES"])
CROP = (60, 728, 1860, 1060)  # the control bar on the 1920 x 1080 picture
PW, PH = 1440, 266  # how large it shows here
M, LABEL, GAP = 36, 56, 22
W, H = PW + 2 * M, 2 * (LABEL + PH) + GAP + M + 8
FONT = os.path.join(
    os.path.dirname(os.path.abspath(__file__)), "../../crates/tv-ui/assets/fonts/Inter-%s.ttf"
)
bold, plain = ImageFont.truetype(FONT % "SemiBold", 28), ImageFont.truetype(FONT % "Medium", 22)
tops = [8 + LABEL, 8 + 2 * LABEL + PH + GAP]


def rounded(size, r, k=4):
    m = Image.new("L", (size[0] * k, size[1] * k), 0)
    ImageDraw.Draw(m).rounded_rectangle((0, 0, size[0] * k - 1, size[1] * k - 1), r * k, fill=255)
    return m.resize(size, Image.LANCZOS)


mask = rounded((PW, PH), 20)
base = Image.new("RGB", (W, H), (12, 11, 17))
d = ImageDraw.Draw(base)
for top, name, note in zip(tops, ("Before", "After"), ("", "")):
    d.text((M + 4, top - 29), name, font=bold, fill=(245, 245, 250), anchor="lm")
    d.text(
        (M + 4 + d.textlength(name, font=bold) + 14, top - 28),
        note,
        font=plain,
        fill=(140, 138, 155),
        anchor="lm",
    )

CAP = 34


def cap(key, lit):
    """One arrow key of the remote."""
    k = 4
    im = Image.new("RGB", (CAP * k, CAP * k), (12, 11, 17))
    q = ImageDraw.Draw(im)
    q.rounded_rectangle(
        (k, k, (CAP - 1) * k, (CAP - 1) * k), 9 * k, fill=(245, 245, 250) if lit else (34, 32, 44)
    )
    c, a, b = CAP * k / 2, 6.5 * k, 5 * k
    dx, dy = {"LEFT": (-1, 0), "RIGHT": (1, 0), "UP": (0, -1), "DOWN": (0, 1)}[key]
    q.polygon(
        [
            (c + dx * b, c + dy * b),
            (c - dx * b + dy * a, c - dy * b + dx * a),
            (c - dx * b - dy * a, c - dy * b - dx * a),
        ],
        fill=(12, 11, 17) if lit else (120, 118, 135),
    )
    return im.resize((CAP, CAP), Image.LANCZOS)


caps = {(k, lit): cap(k, lit) for k in ("LEFT", "UP", "DOWN", "RIGHT") for lit in (False, True)}
panels = {}


def panel(folder, n):
    while not os.path.exists(f"{folder}/{n:03}.png"):
        n -= 1
    if panels.get(folder, (None,))[0] != n:
        im = Image.open(f"{folder}/{n:03}.png").convert("RGB").crop(CROP).resize((PW, PH), Image.LANCZOS)
        panels[folder] = (n, im)
    return panels[folder][1]


def frame(n):
    im = base.copy()
    lit = None
    for at, key in KEYS.items():
        # Lit for 0.18 s, and off for a moment between quick presses.
        nexts = [x for x in KEYS if x > at]
        if at <= n < min([at + 9] + [x - 2 for x in nexts]):
            lit = key
    for top, folder in zip(tops, (before, after)):
        im.paste(panel(folder, n), (M, top), mask)
        for i, key in enumerate(("LEFT", "UP", "DOWN", "RIGHT")):
            im.paste(caps[key, key == lit], (W - M - (4 - i) * (CAP + 8) + 8, top - 29 - CAP // 2))
    return im


if preview:
    pick = [int(x) for x in sys.argv[4].split(",")]
    sheet = Image.new("RGB", (2 * W // 2, (len(pick) + 1) // 2 * (H // 2)))
    for i, n in enumerate(pick):
        sheet.paste(frame(n).resize((W // 2, H // 2), Image.LANCZOS), (i % 2 * (W // 2), i // 2 * (H // 2)))
    sheet.save(out)
    print(W, H, sheet.size)
    sys.exit()

raw = ["-f", "rawvideo", "-pix_fmt", "rgb24", "-s", f"{W}x{H}", "-r", str(FPS), "-i", "-"]
pal = out + ".png"
p = subprocess.Popen(
    ["ffmpeg", "-v", "error", "-y", *raw, "-vf", "palettegen=stats_mode=full", pal], stdin=subprocess.PIPE
)
for n in range(0, FRAMES, 5):
    p.stdin.write(frame(n).tobytes())
p.stdin.close()
assert p.wait() == 0
p = subprocess.Popen(
    [
        "ffmpeg",
        "-v",
        "error",
        "-y",
        *raw,
        "-i",
        pal,
        "-lavfi",
        "paletteuse=dither=bayer:bayer_scale=5:diff_mode=rectangle",
        "-loop",
        "0",
        out,
    ],
    stdin=subprocess.PIPE,
)
for n in range(FRAMES):
    p.stdin.write(frame(n).tobytes())
p.stdin.close()
assert p.wait() == 0
os.remove(pal)
print(W, H, os.path.getsize(out) // 1024, "KB")
