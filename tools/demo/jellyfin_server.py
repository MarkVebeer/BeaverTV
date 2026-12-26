"""A Jellyfin server that is not one: just enough of its answers to use the app.

    python3 tools/demo/jellyfin_server.py [port]

It plays film.mkv from target/demo. What stands in the file target/demo/mode
makes it fail, while it runs: slow, hang, reset, junk, 401, 403, 404, 500, 302,
stop (videos end early), noquick, expired, wrong. "only=" and a pattern limits
that to some addresses. "approve" lets a Quick Connect code in. Every request
goes to jellyfin.log.
"""

import http.server, json, os, sys, time, re, threading, struct, zlib, hashlib

D = os.environ.get("DEMO") or os.path.join(os.path.dirname(os.path.abspath(__file__)), "../../target/demo")
os.makedirs(D, exist_ok=True)
D = os.path.abspath(D)
os.chdir(D)
LOG = open(D + "/jellyfin.log", "a", buffering=1)
quick = {"t": 0, "ok": False}
pos = {}
watched = set()
tokens = {"tok123"}


def mode():
    try:
        return open(D + "/mode").read().split()
    except:
        return []


def png(seed, w, h):
    c = hashlib.md5(seed.encode()).digest()
    row = b"".join(
        bytes([(c[0] * x // w + 40) % 256, (c[1]) % 200, (c[2] * (w - x) // w) % 256]) for x in range(w)
    )
    raw = b"".join(b"\0" + row for _ in range(h))
    ch = lambda t, d: struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
    return (
        b"\x89PNG\r\n\x1a\n"
        + ch(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
        + ch(b"IDAT", zlib.compress(raw))
        + ch(b"IEND", b"")
    )


def item(i, name, ty, **k):
    d = dict(
        Id=i,
        Name=name,
        Type=ty,
        ImageTags={"Primary": "x"},
        BackdropImageTags=["b"],
        ProductionYear=2019,
        Overview="A quiet story about a beaver and the river. " * 4,
        RunTimeTicks=6000000000,
        CommunityRating=7.4,
        OfficialRating="PG-13",
        UserData=dict(PlaybackPositionTicks=pos.get(i, 0), Played=i in watched, IsFavorite=False),
    )
    d.update(k)
    return d


films = [item(f"m{n}", f"Árvíztűrő film {n}", "Movie") for n in range(40)]


def film(n):
    return item(f"m{n}", f"Árvíztűrő film {n}", "Movie")


def ep(s, e):
    return item(
        f"s1x{s}x{e}",
        f"Episode {e}"
        + (
            " and the very long story of how the beaver came back to the river after many long winters away from home"
            if e == 5
            else ""
        ),
        "Episode",
        SeriesName="The Long River",
        SeriesId="s1",
        ParentIndexNumber=s,
        IndexNumber=e,
    )


NS = 22
NL = int(os.environ.get("LIBS", "3"))


class H(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(s, *a):
        pass

    def out(s, code, body=b"", ty="application/json", extra={}):
        if not isinstance(body, bytes):
            body = json.dumps(body).encode()
        s.send_response(code)
        s.send_header("Content-Type", ty)
        s.send_header("Content-Length", str(len(body)))
        for k, v in extra.items():
            s.send_header(k, v)
        s.end_headers()
        if s.command != "HEAD":
            s.wfile.write(body)

    def do(s):
        n = int(s.headers.get("Content-Length") or 0)
        body = s.rfile.read(n).decode()
        p, _, q = s.path.partition("?")
        a = s.headers.get("Authorization", "")
        m = mode()
        if "/Images/" not in p:
            LOG.write(
                f"{time.strftime('%H:%M:%S')} {s.command} {s.path[:200]} tok={'Token=' in a} mode={m} {body[:160] if 'Playing' in p else ''}\n"
            )
        only = next((x[5:] for x in m if x.startswith("only=")), None)
        hit = only is None or re.search(only, p)
        if hit:
            if "hang" in m:
                time.sleep(120)
                return
            if "slow" in m:
                time.sleep(6)
            for c in ("401", "500", "403", "302", "404"):
                if c in m and not (c == "401" and re.search("QuickConnect|Authenticate|Images", p)):
                    return s.out(
                        int(c), b"nope", extra={"Location": "https://evil.example/x"} if c == "302" else {}
                    )
            if "junk" in m:
                return s.out(200, b"<html>login</html>", "text/html")
            if "reset" in m:
                s.close_connection = True
                s.connection.close()
                return
        if "/Images/" in p:
            return s.out(
                200,
                png(p.split("/")[2], 300, 200 if "Backdrop" in p or "x" in p.split("/")[2] else 450),
                "image/png",
            )
        if p == "/QuickConnect/Enabled":
            return s.out(200, b"false" if "noquick" in m else b"true")
        if p == "/QuickConnect/Initiate":
            quick.update(t=time.time())
            return s.out(200, dict(Authenticated=False, Secret="AB12", Code="493817"))
        if p == "/QuickConnect/Connect":
            if "expired" in m:
                return s.out(404, b"")
            return s.out(200, dict(Authenticated="approve" in m, Secret="AB12", Code="493817"))
        if p in ("/Users/AuthenticateWithQuickConnect", "/Users/AuthenticateByName"):
            if "wrong" in m:
                return s.out(401, b"")
            return s.out(200, dict(User=dict(Name="Alex", Id="u1"), AccessToken="tok123"))
        if p == "/System/Info/Public":
            return s.out(200, dict(ServerName="Den", Id="srv"))
        if p.startswith("/Videos/") and "ActiveEncodings" in p:
            return s.out(204)
        if p.startswith("/Videos/") or p.startswith("/hls/"):
            return s.media(p, m)
        if "tok123" not in a:
            return s.out(401)
        if p.endswith("/PlaybackInfo"):
            i = p.split("/")[2]
            src = dict(
                Id=i,
                Bitrate=8000000,
                DefaultAudioStreamIndex=1,
                MediaStreams=[
                    dict(Type="Video", Width=1920, Height=1080),
                    dict(Type="Audio", Index=1, Language="eng", DisplayTitle="English"),
                    dict(Type="Audio", Index=2, Language="hun", DisplayTitle="Magyar"),
                ],
            )
            if "DeviceProfile" in body:
                src["TranscodingUrl"] = (
                    f"/hls/{i}/master.m3u8?ApiKey=tok123&PlaySessionId=ps{int(time.time())}"
                )
            return s.out(200, dict(PlaySessionId=f"ps{int(time.time())}", MediaSources=[src]))
        if p.endswith("/Views"):
            return s.out(
                200,
                dict(
                    Items=[
                        item("lf", "Films", "CollectionFolder", CollectionType="movies"),
                        item("lt", "Shows", "CollectionFolder", CollectionType="tvshows"),
                    ]
                    + [
                        item(f"l{n}", f"Library number {n}", "CollectionFolder", CollectionType="movies")
                        for n in range(NL - 2)
                    ]
                ),
            )
        if p.endswith("/Resume"):
            its = [film(int(k[1:])) for k, v in pos.items() if v and k[0] == "m"] + [
                ep(*map(int, k.split("x")[1:])) for k, v in pos.items() if v and k[0] == "s"
            ]
            return s.out(200, dict(Items=its))
        if p == "/Shows/NextUp":
            return s.out(200, dict(Items=[ep(1, 2)]))
        if p.endswith("/Latest"):
            return s.out(200, [film(n) for n in range(16)])
        if p.endswith("/Seasons"):
            return s.out(
                200,
                dict(
                    Items=[
                        item(f"se{n}", f"Season {n}", "Season", SeriesId="s1", UserData=dict(Played=n < 3))
                        for n in range(1, NS + 1)
                    ]
                ),
            )
        if p.endswith("/Episodes"):
            k = re.search("SeasonId=se([0-9]+)", q)
            ss = [int(k[1])] if k else range(1, 23)
            return s.out(200, dict(Items=[ep(x, e) for x in ss for e in range(1, 9)]))
        if p.endswith("/Similar"):
            return s.out(200, dict(Items=[film(n) for n in range(5, 17)]))
        if p.startswith("/MediaSegments"):
            return s.out(200, dict(Items=[]))
        if p.startswith("/Sessions/Playing"):
            j = json.loads(body)
            pos[j["ItemId"]] = j["PositionTicks"]
            return s.out(204)
        k = re.match(r"/Users/u1/Items/(\w+)$", p)
        if k:
            i = k[1]
            it = (
                film(int(i[1:]))
                if i[0] == "m"
                else item("s1", "The Long River", "Series") if i == "s1" else ep(*map(int, i.split("x")[1:]))
            )
            it.update(
                Genres=["Drama", "Nature"],
                People=[dict(Id=f"p{n}", Name=f"Actor {n}", Role="Beaver", Type="Actor") for n in range(5)],
            )
            return s.out(200, it)
        if p.endswith("/Items"):
            if "Series" in q and "Movie" not in q:
                return s.out(200, dict(Items=[item("s1", "The Long River", "Series")]))
            if "ParentId=lt" in q:
                return s.out(200, dict(Items=[item("s1", "The Long River", "Series")]))
            if "BoxSet" in q or "Types=Episode" in q:
                return s.out(200, dict(Items=[]))
            return s.out(200, dict(Items=[film(n) for n in range(40)]))
        if p == "/Users/u1":
            return s.out(200, dict(Configuration={}))
        if p.startswith("/UserPlayedItems"):
            return s.out(200, {})
        s.out(404)

    def media(s, p, m):
        if p.endswith("master.m3u8"):
            return s.out(
                200,
                b"#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=2000000\nmain.m3u8?ApiKey=tok123\n",
                "application/x-mpegURL",
            )
        if p.endswith("main.m3u8"):
            return s.out(
                200,
                (
                    "#EXTM3U\n#EXT-X-PLAYLIST-TYPE:VOD\n#EXT-X-TARGETDURATION:3\n#EXT-X-MEDIA-SEQUENCE:0\n"
                    + "".join(f"#EXTINF:3.0,\n{n}.ts?ApiKey=tok123\n" for n in range(200))
                    + "#EXT-X-ENDLIST\n"
                ).encode(),
                "application/x-mpegURL",
            )
        f = "film.mkv"
        if p.endswith(".ts"):
            f = "hls/" + p.split("/")[-1]
        size = os.path.getsize(f)
        r = re.match(r"bytes=([0-9]+)-(\d*)", s.headers.get("Range", ""))
        a = int(r[1]) if r else 0
        b = int(r[2]) if r and r[2] else size - 1
        s.send_response(206 if r else 200)
        s.send_header("Accept-Ranges", "bytes")
        s.send_header("Content-Length", str(b - a + 1))
        if r:
            s.send_header("Content-Range", f"bytes {a}-{b}/{size}")
        s.end_headers()
        rate = 3e6
        with open(f, "rb") as h:
            h.seek(a)
            left = b - a + 1
            t = time.time()
            sent = 0
            while left > 0:
                d = h.read(min(65536, left))
                s.wfile.write(d)
                left -= len(d)
                sent += len(d)
                if "stop" in mode():
                    s.close_connection = True
                    s.connection.close()
                    return
                if f == "film.mkv" and sent > 2e6:
                    time.sleep(65536 / (1.5e6))

    do_GET = do_POST = do_DELETE = do_HEAD = do


class S(http.server.ThreadingHTTPServer):
    daemon_threads = True
    allow_reuse_address = True


if __name__ == "__main__":
    S(("127.0.0.1", int(sys.argv[1]) if len(sys.argv) > 1 else 18096), H).serve_forever()
