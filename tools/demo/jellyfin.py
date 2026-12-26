"""The made-up films, series and pictures of the README, on jellyfin_server.py.

python3 tools/demo/jellyfin.py                  the server, on port 18096
python3 tools/demo/jellyfin.py still film.png   only one wide picture
"""

import sys, os, re, io, math, random, functools
import jellyfin_server as fake
from PIL import Image, ImageDraw, ImageFont, ImageFilter

F = os.path.join(
    os.path.dirname(os.path.abspath(__file__)), "../../crates/tv-ui/assets/fonts/Inter-SemiBold.ttf"
)
P = [
    ((255, 170, 90), (120, 40, 90), (20, 12, 40)),
    ((140, 210, 230), (40, 90, 130), (8, 24, 44)),
    ((250, 200, 140), (200, 80, 60), (40, 12, 24)),
    ((170, 230, 190), (30, 110, 100), (6, 30, 34)),
    ((200, 170, 250), (80, 60, 160), (16, 12, 48)),
    ((250, 220, 170), (90, 120, 110), (18, 30, 34)),
    ((255, 150, 160), (110, 50, 120), (24, 10, 44)),
    ((160, 190, 250), (50, 60, 120), (10, 14, 36)),
]
T = [
    "The Long River",
    "North of Winter",
    "Paper Lanterns",
    "Salt and Stars",
    "The Last Ferry",
    "Quiet Harbour",
    "A Map of Clouds",
    "Ember Valley",
    "The Clockmaker",
    "Low Tide",
    "Second Sunrise",
    "Pine Road",
    "The Glass Hill",
    "Midnight Orchard",
    "Far Shore",
    "Slow Thunder",
]
Y = [2021, 2019, 2023, 2018, 2022, 2020, 2024, 2017, 2021, 2016, 2023, 2019, 2022, 2018, 2020, 2024]
D = [
    "A ferry pilot and her brother follow a river to its source, and find the town their family left behind.",
    "Two rangers spend one last winter at a station that is about to close.",
    "A lantern maker takes in a runaway, and the whole street has an opinion about it.",
]
mix = lambda a, b, t: tuple(int(x + (y - x) * t) for x, y in zip(a, b))


@functools.lru_cache(200)
def art(seed, w, h, title=None):
    r = random.Random(seed)
    n = int(re.search(r"\d+$", seed)[0]) if re.search(r"\d+$", seed) else r.randrange(9)
    hi, mid, lo = P[n % len(P)]
    im = Image.new("RGB", (1, h))
    for y in range(h):
        t = y / h
        im.putpixel((0, y), mix(mid, hi, min(1, t * 1.5)))
    im = im.resize((w, h))
    g = Image.new("RGB", (w, h))
    d = ImageDraw.Draw(g)
    sx, sy, sr = r.uniform(0.3, 0.8) * w, r.uniform(0.22, 0.42) * h, min(w, h) * r.uniform(0.09, 0.15)
    d.ellipse((sx - sr, sy - sr, sx + sr, sy + sr), fill=mix(hi, (255, 255, 255), 0.6))
    soft = g.filter(ImageFilter.GaussianBlur(sr * 0.9))
    from PIL import ImageChops

    im = ImageChops.add(ImageChops.add(im, soft), g.filter(ImageFilter.GaussianBlur(1)))
    for l in range(5):
        c = mix(mix(hi, mid, 0.6), lo, (l + 1) / 5)
        base = h * (0.48 + 0.12 * l)
        a = [(r.uniform(0.6, 1.6) * 2**k, r.uniform(0, 6), h * 0.09 / 1.8**k) for k in range(5)]
        pts = [(x, base - sum(q * math.sin(f * x / w * 4 + p) for f, p, q in a)) for x in range(0, w + 4, 3)]
        ImageDraw.Draw(im).polygon([(0, h)] + pts + [(w, h)], fill=c)
    if title:
        d = ImageDraw.Draw(im)
        f = ImageFont.truetype(F, int(w * 0.115))
        lines = []
        for word in title.split():
            if lines and d.textlength(lines[-1] + " " + word, f) < w * 0.84:
                lines[-1] += " " + word
            else:
                lines.append(word)
        for i, s in enumerate(lines):
            d.text((w * 0.08, h * 0.95 - (len(lines) - i) * w * 0.135), s, (255, 255, 255), f)
    b = io.BytesIO()
    im.save(b, "PNG", compress_level=1)
    return b.getvalue()


def item(i, name, ty, **k):
    return base(i, name, ty, **k)


base = fake.item


def film(n):
    n %= 16
    return base(
        f"m{n}",
        T[n],
        "Movie",
        ProductionYear=Y[n],
        Overview=D[n % 3],
        CommunityRating=round(6.9 + (n * 7 % 20) / 10, 1),
        RunTimeTicks=(92 + n * 3) * 600000000,
        UserData=dict(
            PlaybackPositionTicks={1: 31, 2: 64}.get(n, 0) * 600000000, Played=n in (4, 9), IsFavorite=n == 6
        ),
    )


def ep(s, e):
    return base(
        f"s1x{s}x{e}",
        [
            "",
            "Low Water",
            "The Bridge",
            "Rain on Tin",
            "Upstream",
            "The Mill",
            "Lights Out",
            "Homeward",
            "The Source",
        ][e],
        "Episode",
        UserData=dict(PlaybackPositionTicks=0, Played=e < 2, IsFavorite=False),
        Overview="The water is rising, and the old bridge is the only way across.",
        SeriesName="River Country",
        SeriesId="s1",
        ParentIndexNumber=s,
        IndexNumber=e,
        RunTimeTicks=47 * 600000000,
    )


fake.film = film
fake.ep = ep
fake.films = [film(n) for n in range(16)]
fake.NS = 3
fake.NL = 2
fake.pos.update(m1=1, m2=1)
H = fake.H
old = H.do
WHO = ["Ada Marsh", "Tom Heron", "Lena Brook", "Ivo Reed", "Nora Finch", "Sam Alder"]


def do(s):
    p = s.path.partition("?")[0]
    if "/Images/" in p:
        i, t = p.split("/")[2], p.split("/")[4]
        if i[0] == "m" and t == "Primary":
            b = art(i, 400, 600, T[int(i[1:])])
        elif i == "s1" and t == "Primary":
            b = art("s14", 400, 600, "River Country")
        elif i[0] == "p":
            b = art(i, 300, 300)
        elif i in ("lf", "lt"):
            b = art({"lf": "x6", "lt": "x3"}[i], 640, 360)
        elif t == "Logo":
            return s.out(404)
        else:
            b = art(
                i.replace("s1", "s14") if i == "s1" else i,
                1280 if t == "Backdrop" else 640,
                720 if t == "Backdrop" else 360,
            )
        return s.out(200, b, "image/png")
    out = s.out

    def fix(code, body=b"", *a, **k):
        if isinstance(body, dict) and "People" in body:
            body["People"] = [
                dict(Id=f"p{n}", Name=w, Role="", Type="Actor", PrimaryImageTag="x")
                for n, w in enumerate(WHO)
            ]
        if isinstance(body, dict):
            for it in [body] + [x for x in body.get("Items", []) if isinstance(x, dict)]:
                if it.get("Id") == "s1":
                    it["Name"] = "River Country"
                    it["Overview"] = (
                        "A small town, a wide river, and three generations who never agree about either."
                    )
        return out(code, body, *a, **k)

    s.out = fix
    old(s)


H.do_GET = H.do_POST = H.do_DELETE = H.do_HEAD = do
if __name__ == "__main__":
    if sys.argv[1:2] == ["still"]:
        open(sys.argv[2], "wb").write(art("m2", 1920, 1080))
    else:
        fake.S(("127.0.0.1", 18096), H).serve_forever()
