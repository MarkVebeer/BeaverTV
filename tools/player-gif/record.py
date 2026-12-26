"""Films the player's buttons in a real mpv on Linux, 50 frames a second on a
clock of its own. Then compose.py puts two of these above each other as a GIF.

    MESA_SHADER_CACHE_DISABLE=true VIDEO=target/demo/film.mkv \\
        python3 tools/player-gif/record.py ASSETS OUT DISPLAY [catfyn|cattube]

ASSETS is the assets folder of the version to film, OUT a folder for the frames,
DISPLAY a free number for Xvfb. `prepare` of tools/demo/run.sh makes the film.
KEYS="30:LEFT 60:RIGHT" and FRAMES=90 press other buttons, at these frames; the
same two have to be set for compose.py.
"""

import json, os, shutil, socket, subprocess, sys, time
from PIL import Image

root, out, num = sys.argv[1:4]
which = sys.argv[4] if len(sys.argv) > 4 else "catfyn"
VIDEO = os.environ.get("VIDEO", "film.mkv")
FRAMES = 300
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
if os.environ.get("KEYS"):
    KEYS = {int(k.split(":")[0]): k.split(":")[1] for k in os.environ["KEYS"].split()}
    FRAMES = int(os.environ["FRAMES"])
PRELUDE = """
do
    local mp = require "mp"
    local T, cb = 100, {}
    local per, to, get = mp.add_periodic_timer, mp.add_timeout, mp.get_property_native
    os.time = function() return 1798232880 end -- 21:08
    mp.get_time = function() return T end
    mp.get_property_native = function(n, ...) if n == "pause" then return false end return get(n, ...) end
    mp.add_timeout = function(s, ...) if s == 4 then s = 6000 end return to(s, ...) end
    mp.add_periodic_timer = function(s, f)
        if s > 0.02 then return per(s, f) end
        local t = {}
        t.kill = function() cb[t] = nil end
        cb[t] = f
        return t
    end
    mp.register_script_message("step", function()
        T = T + 0.02
        local l = {}
        for _, f in pairs(cb) do l[#l + 1] = f end
        for _, f in ipairs(l) do f() end
    end)
end
"""
os.makedirs(out, exist_ok=True)
script = open(f"{root}/{which}-osd.lua").read()
for f in ("player-extras.lua", "player-buttons.lua"):
    script = script.replace("--@include " + f, open(f"{root}/{f}").read())
open(f"{out}/{which}-osd.lua", "w").write(PRELUDE + script)
accent = {"catfyn": "7c5cff", "cattube": "e5323b"}[which]


def start(n):
    sock = f"{out}/s{n}"
    if os.path.exists(sock):
        os.remove(sock)
    log = open(f"{out}/log", "w")
    p = subprocess.Popen(
        [
            "xvfb-run",
            "-n",
            str(n),
            "-s",
            "-screen 0 1920x1080x24",
            "mpv",
            "--no-config",
            "--vo=gpu",
            "--gpu-context=x11egl",
            "--gpu-dumb-mode=yes",
            "--fs",
            "--osc=no",
            "--osd-level=0",
            "--ao=null",
            "--start=3840",
            "--pause",
            "--keep-open=yes",
            "--screenshot-png-compression=1",
            "--ytdl=no",
            "--force-media-title=Paper Lanterns",
            f"--script={out}/{which}-osd.lua",
            f"--script-opts={which}_osd-accent={accent}",
            f"--input-ipc-server={sock}",
            VIDEO,
        ],
        stdout=log,
        stderr=log,
    )
    u = socket.socket(socket.AF_UNIX)
    u.settimeout(20)
    for _ in range(100):
        try:
            u.connect(sock)
            break
        except OSError:
            time.sleep(0.1)
    f = u.makefile("rb")

    def cmd(*a):
        u.sendall((json.dumps({"command": list(a), "request_id": 7}) + "\n").encode())
        while True:
            r = json.loads(f.readline())
            if r.get("request_id") == 7:
                return r

    return p, cmd


def shot(cmd, name):
    r = cmd("screenshot-to-file", name, "window")["error"]
    assert r == "success", r


# The software renderer sometimes leaves the picture black: start again then.
for n in range(int(num), int(num) + 6):
    p, cmd = start(n)
    time.sleep(2.5)
    shot(cmd, f"{out}/first.png")
    if sum(Image.open(f"{out}/first.png").convert("RGB").getpixel((960, 300))) > 200:
        break
    cmd("quit")
    p.wait()
    print("black, again")
else:
    sys.exit("no picture")
cmd("script-message", which + "-episodes", "yes", "yes")
# A pause shows the controls. The clock goes back to where it was.
cmd("set", "pause", "no")
time.sleep(0.3)
cmd("set", "pause", "yes")
time.sleep(0.3)
cmd("seek", 3840, "absolute+exact")
time.sleep(1.5)
for x in os.listdir(out):
    if x[:3].isdigit():
        os.remove(f"{out}/{x}")
last = -99
only = {int(x) for x in os.environ.get("ONLY", "").split(",") if x}
for i in range(FRAMES):
    if i in KEYS:
        cmd("keypress", KEYS[i])
        last = i
        time.sleep(0.03)
    cmd("script-message", "step")
    if (i - last < 24 or i == 0) and (not only or i in only):
        time.sleep(0.05)
        shot(cmd, f"{out}/{i:03}.png")
print("ok", len([x for x in os.listdir(out) if x[:3].isdigit()]))
cmd("quit")
