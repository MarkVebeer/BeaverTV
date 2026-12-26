"""The icons of the control bars, as outlines on a grid of 24 x 24.

Prints the table ICONS of assets/player-buttons.lua, in hundredths of the grid:
    python3 tools/icons/lua_icons.py > target/icons.lua
Needs shapely and svgpathtools. The sizes of the icons go to stderr.
"""

import math, sys
from shapely.geometry import LineString, Polygon, Point, box
from shapely.ops import unary_union as U
from shapely.affinity import scale, translate
from svgpathtools import parse_path


def subs(d):
    out = []
    for s in parse_path(d).continuous_subpaths():
        pts = []
        for seg in s:
            n = 1 if type(seg).__name__ == "Line" else 24
            for i in range(n):
                z = seg.point(i / n)
                pts.append((z.real, z.imag))
        z = s[-1].end
        pts.append((z.real, z.imag))
        out.append((pts, s.isclosed()))
    return out


B = dict(cap_style=1, join_style=1, quad_segs=12)


def line(d, w):
    return U([LineString(p).buffer(w / 2, **B) for p, _ in subs(d)])


def fill(d, w=0):
    g = U([Polygon(p).buffer(0) for p, _ in subs(d)])
    return g.buffer(w / 2, **B) if w else g


def rr(x, y, w, h, r):
    return box(x + r, y + r, x + w - r, y + h - r).buffer(r, **B)


def c(x, y, r):
    return Point(x, y).buffer(r, quad_segs=16)


def mir(g):
    return scale(g, -1, 1, origin=(12, 12))


def gear(ro, ri, n=8):
    p = []
    for i in range(n):
        a = i * 2 * math.pi / n - math.pi / 2
        s = math.pi / n
        for r, d in ((ri, -0.62), (ro, -0.36), (ro, 0.36), (ri, 0.62)):
            p.append((12 + r * math.cos(a + d * s), 12 + r * math.sin(a + d * s)))
    return Polygon(p)


HD = "M7.4 7.8v5.4M7.4 10.5h3.1M10.5 7.8v5.4M13.5 7.8v5.4h.9a2.2 2.2 0 0 0 2.2-2.2v-1a2.2 2.2 0 0 0-2.2-2.2z"
TEN = translate(
    line(
        "M8.7 10.9l1.5-1v6M14.2 9.9a1.7 1.7 0 0 1 1.7 1.7v2.6a1.7 1.7 0 0 1-3.4 0v-2.6a1.7 1.7 0 0 1 1.7-1.7z",
        2,
    ),
    0,
    0.3,
)
arc = U([line("M12.6 4.9a8.2 8.2 0 1 1-8.2 6", 2.7), fill("M12.8 1.6L7.6 4.9l5.2 3.3z", 1.6)])
nxt = U([fill("M4.6 5.4v13.2L15 12z", 2), line("M18.6 5.6v12.8", 3)])
bub = "M6 4.5h12a3 3 0 0 1 3 3v6.5a3 3 0 0 1-3 3h-5.6L8 20.6V17H6a3 3 0 0 1-3-3V7.5a3 3 0 0 1 3-3z"
front = "M5.6 3.2h7.4a2.8 2.8 0 0 1 2.8 2.8v3.6a2.8 2.8 0 0 1-2.8 2.8H8.8l-3.2 2.8v-2.8a2.8 2.8 0 0 1-2.8-2.8V6a2.8 2.8 0 0 1 2.8-2.8z"
back = "M18.4 9.2a2.8 2.8 0 0 1 2.8 2.8v3a2.8 2.8 0 0 1-2.6 2.8v2.6L15.2 17.8h-2.4a2.8 2.8 0 0 1-2.8-2.8v-3a2.8 2.8 0 0 1 2.8-2.8z"
I = {
    "previous": mir(nxt),
    "next": nxt,
    "back10": U([arc, TEN]),
    "forward10": U([mir(arc), TEN]),
    "play": fill("M7 4.8v14.4L19.4 12z", 2.4),
    "pause": U([rr(5, 4, 5.4, 16, 1.8), rr(13.6, 4, 5.4, 16, 1.8)]),
    "stop": rr(4.6, 4.6, 14.8, 14.8, 3.2),
    "skip": fill("M3.4 6v12l8.2-6zM12.4 6v12l8.2-6z", 2),
    "speed": fill("M5 19.6a10 10 0 1 1 14 0 1.6 1.6 0 0 1-1.1.4H6.1A1.6 1.6 0 0 1 5 19.6z")
    - U(
        [
            line("M12 14.4l4.4-5.2", 2.2),
            c(12, 14.4, 2.1),
            c(5.6, 12.6, 0.95),
            c(7.8, 8.2, 0.95),
            c(12, 6.2, 0.95),
        ]
    ),
    "subtitles": rr(2, 4.2, 20, 15.6, 3.6) - line("M6 11.2h5.2M14.8 11.2h3.2M6 15.2h2.8M12.4 15.2h5.6", 2.1),
    "quality": U([rr(2, 3.2, 20, 14.6, 3.2) - line(HD, 2), line("M8 20.8h8", 2.2)]),
    "audio": U(
        [
            fill("M4 9.6v4.8h3.2l4.6 3.9V5.7L7.2 9.6z", 2),
            line("M15.6 9a4.2 4.2 0 0 1 0 6M18.2 6.4a7.9 7.9 0 0 1 0 11.2", 2.4),
        ]
    ),
    "comments": fill(bub, 2) - line("M7.2 9h9.6M7.2 12.7h6", 2),
    "chat": U([fill(back, 1) - fill(front, 4), fill(front, 1)]),
}


def ring(r):
    p = list(r.coords)[:-1]
    return " ".join(f"{round(x*100)} {round(y*100)}" for x, y in p)


from shapely.geometry.polygon import orient

print("local ICONS = {")
for n, g in I.items():
    g = g.simplify(0.012)
    ps = [orient(q, 1) for q in (g.geoms if hasattr(g, "geoms") else [g]) if q.area > 0.02]
    rs = []
    for q in ps:
        rs += [ring(q.exterior)] + [ring(h) for h in q.interiors]
    print(f"    {n} = {{")
    [print(f'        "{r}",') for r in rs]
    print("    },")
    print(n, len(rs), sum(len(r.split()) // 2 for r in rs), [round(v, 1) for v in g.bounds], file=sys.stderr)
print("}")
