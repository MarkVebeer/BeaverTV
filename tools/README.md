# Tools

Helpers for working on BeaverTV. The app needs none of them. They run on Linux, also in a cloud container, and write only into `target`.

## demo: the app with made-up films and games

Runs the real app under Wine, with a small Jellyfin server and a stand-in for Moonlight. Good for the pictures of the README and for looking at a change without a Windows PC. All films and names in it are made up.

Needs `gcc-mingw-w64-x86-64 wine mpv ffmpeg xvfb x11-utils xdotool imagemagick`, Python with Pillow, and `rustup target add x86_64-pc-windows-gnu`.

```bash
source tools/demo/run.sh
prepare             # once, a few minutes
servers; app
k Down Return       # press keys
shot home           # target/demo/home.png
stop                # at the end
```

To sign in: `echo approve > target/demo/mode`, then in Jellyfin choose **Enter address** and type `127.0.0.1:18096`. YouTube stays empty, because it needs the real one.

| File | What it does |
|---|---|
| `jellyfin.py`, `jellyfin_server.py` | The films with their pictures, and the server that gives them out |
| `moonlight.c`, `moonlight.py` | The stand-in for Moonlight, and its gaming PC with games |
| `mpv_bridge.c`, `mpv_host.py` | An `mpv.exe` that passes everything on to the mpv of Linux |

## phone-page: the page of the phone remote

Needs Node with Playwright. The pictures go to `target/phone-page`.

| Script | What it does | What has to run |
|---|---|---|
| `looks.js` | The page on several phones, and whether something sticks out | `python3 -m http.server 8765 -d docs/remote` |
| `iphone.js` | The installed page on iPhones, with the gap at the bottom | the same |
| `pair.js CODE` | Links a phone and keeps the address for the next ones | the demo, with **Phone remote** on. `CODE` is on the TV |
| `press.js KEY …` | Presses these buttons and says where the app is after each. Also `text=…`, `done`, `hold=…` and `shot=NAME` | `pair.js` before it |
| `android.js` | The installed page of Android, with and without the permission for the home network | `pair.js` before it |
| `readme.js TITLE` | The phone for the picture in the README, while the film `TITLE` plays | `pair.js` before it |

## icons: the buttons of the control bars

`lua_icons.py` holds the icons of the player as paths and prints them as the table `ICONS` of [`assets/player-buttons.lua`](../assets/player-buttons.lua). Change an icon here, not in the table. Needs `shapely` and `svgpathtools`.

```bash
python3 tools/icons/lua_icons.py > target/icons.lua
```

## player-gif: the control bar, before and after

Films the buttons of both control bars in a real mpv, 50 pictures a second, and puts two versions above each other. For showing an animation before it is built in. Needs `mpv ffmpeg xvfb` and Python with Pillow. The film comes from `prepare` above.

```bash
export MESA_SHADER_CACHE_DISABLE=true VIDEO=target/demo/film.mkv
python3 tools/player-gif/record.py OLD/assets target/gif/old 61 catfyn
python3 tools/player-gif/record.py assets target/gif/new 81 catfyn
python3 tools/player-gif/compose.py target/gif/old target/gif/new target/gif/both.gif
```
