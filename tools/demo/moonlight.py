"""A gaming PC that is not one, for the Moonlight part of the app.

python3 tools/demo/moonlight.py write   its entry for the registry of Wine
                                        and the pictures of its games
python3 tools/demo/moonlight.py         answers which game runs
"""

import sys, os
import jellyfin as demo

D = demo.fake.D
u = "BEAVER-DEMO"
d = f'{D}/wine/drive_c/users/{os.environ.get("USER") or "root"}/AppData/Local/Moonlight Game Streaming Project/Moonlight/cache/boxart/{u}'
N = ["Desktop", "Ember Valley Racing", "Far Shore", "Harbour Tycoon", "Night Orchard", "Star Freight"]
import http.server

r = "Windows Registry Editor Version 5.00\r\n\r\n"
K = r"HKEY_CURRENT_USER\Software\Moonlight Game Streaming Project\Moonlight\hosts"
r += f'[{K}]\r\n"size"=dword:1\r\n\r\n[{K}\\1]\r\n"uuid"="{u}"\r\n"hostname"="GAMING-PC"\r\n"localaddress"="127.0.0.1"\r\n"localport"=dword:{47989:x}\r\n\r\n[{K}\\1\\apps]\r\n"size"=dword:6\r\n'
for i, n in enumerate(N):
    r += f'\r\n[{K}\\1\\apps\\{i+1}]\r\n"id"=dword:{i+1}\r\n"name"="{n}"\r\n"hidden"="false"\r\n'
open(f"{D}/moonlight.reg", "w").write(r)
if sys.argv[1:] == ["write"]:
    for base in (d, d.replace("/cache/", "/")):
        os.makedirs(base, exist_ok=True)
        for i, n in enumerate(N):
            open(f"{base}/{i+1}.png", "wb").write(demo.art(f"g{i+10}", 600, 800, n))


class H(http.server.BaseHTTPRequestHandler):
    def do_GET(s):
        b = f"<root><hostname>GAMING-PC</hostname><uniqueid>{u}</uniqueid><currentgame>3</currentgame></root>".encode()
        s.send_response(200)
        s.send_header("Content-Length", str(len(b)))
        s.end_headers()
        s.wfile.write(b)

    def log_message(s, *a):
        pass


if sys.argv[1:] != ["write"]:
    http.server.ThreadingHTTPServer(("127.0.0.1", 47989), H).serve_forever()
