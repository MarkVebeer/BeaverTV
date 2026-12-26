"""Runs a real mpv of Linux for every mpv.exe (mpv_bridge.c) that connects."""

import socket, subprocess, os, threading, time

D = os.environ["DEMO"]
n = 0


def path(p):
    if len(p) > 1 and p[1] == ":":
        p = p[2:].replace("\\", "/")
        q = os.environ["WINEPREFIX"] + "/drive_c"
        for part in p.strip("/").split("/"):
            m = [e for e in os.listdir(q) if e.lower() == part.lower()] if os.path.isdir(q) else []
            q += "/" + (m[0] if m else part)
        return q
    return p


def serve(c, n):
    f = c.makefile("rb")
    args = []
    while l := f.readline().decode().rstrip("\n"):
        args.append(l)
    keep = []
    sock = f"{D}/mpv{n}.sock"
    for a in args:
        k, _, v = a.partition("=")
        if k in ("--input-ipc-server", "--wid", "--hwdec", "--media-controls", "--video-sync"):
            continue
        if k in ("--script", "--osd-fonts-dir"):
            a = f"{k}={path(v)}"
        if k == "--osd-fonts-dir":
            continue
        keep.append(a)
    m = subprocess.Popen(
        [
            "mpv",
            *keep,
            "--fs",
            "--ao=null",
            "--demuxer-max-bytes=1500K",
            "--demuxer-max-back-bytes=0",
            "--vo=x11",
            "--focus-on-open=no",
            "--geometry=1920x1080+0+0",
            f"--input-ipc-server={sock}",
            f"--log-file={D}/mpv{n}.log",
        ],
        env={**os.environ},
        stdin=subprocess.DEVNULL,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    u = socket.socket(socket.AF_UNIX)
    for _ in range(100):
        try:
            u.connect(sock)
            break
        except OSError:
            time.sleep(0.05)
    c.sendall(b"!")

    def down():
        while b := u.recv(65536):
            c.sendall(b)
        c.close()

    threading.Thread(target=down, daemon=True).start()
    try:
        while b := f.read1(65536):
            u.sendall(b)
    except OSError:
        pass
    m.kill()


s = socket.socket()
s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
s.bind(("127.0.0.1", 18097))
s.listen()
while True:
    c, _ = s.accept()
    n += 1
    threading.Thread(target=serve, args=(c, n), daemon=True).start()
