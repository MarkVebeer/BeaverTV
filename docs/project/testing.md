# Testing

The tests and their commands are in [development.md](../development.md#tests). This says where to run them, and what is not the fault of the code.

## Where

1. **The owner's Windows PC**, for everything that it can do: building, `check.ps1`, tests with mpv, a real graphics card or a real screen. The owner allowed its use.
2. **A cloud container**, for building, Clippy, and looking at the app with made-up films ([tools](../../tools/README.md)).
3. **GitHub Actions**, for what the PC cannot do and for releases. It is free for a public repository. Every push to `main` starts it anyway.

## On the owner's PC

- **Ask first** when a test takes or flashes the screen, makes sound, starts a stream, watches keys, or touches the installed app or an account. The owner may be watching or playing.
- The test `with_account` puts a video into the real watch history. It needs a yes every time.
- Tests without an account: set `APPDATA` and `LOCALAPPDATA` to an empty folder, so that the real sign-ins stay untouched.
- `TV_PLAYER_MPV` tells the tests which `mpv.exe` to use. The one of the installed app works.
- A game-streaming server may run there. Leave it alone. End only programs that the test itself started, by their process id and never by name.
- Several sessions at once: each one in its own clone.

## In the cloud

- Once: `rustup target add x86_64-pc-windows-gnu`, and `apt-get install gcc-mingw-w64-x86-64 wine mpv xdotool imagemagick`.
- `cargo clippy --workspace --all-targets --target x86_64-pc-windows-gnu -- -D warnings` checks everything without Windows.
- The app starts under Wine with `BEAVERTV_RENDERER=glow`. [`tools/demo/run.sh`](../../tools/demo/run.sh) does all of it.
- YouTube cannot be reached from there, so its parts are only tested on a PC.

## Learned

### Wine and mpv on Linux

- The Wine 8 of Debian 12 runs the tests that need no mpv, but neither the app nor the mpv of the installer: `bcryptprimitives.dll` and `icu.dll` are missing. With Wine 11 of WineHQ both run. A first start of a new `WINEPREFIX` waits for a window, unless `WINEDLLOVERRIDES="mscoree,mshtml="` is set (2026-12-26).
- That mpv draws with Vulkan there when it gets `--gpu-sw=yes`. The upscaling test then needs `rate=1` in its videos and minutes instead of seconds. **Fast** does not run there with Direct3D 11, also without the app (2026-12-26).
- Programs stop with `free(): invalid pointer` when they get the whole environment of the container. `env -i` with only the needed variables helps (2026-12-26).
- `cargo test | tail` never ends under Wine, because `wineserver` keeps the pipe open. Write to a file and read that (2026-12-24).
- `kill -STOP` on the Linux mpv imitates a player that hangs (2026-12-24).
- Under Xvfb mpv crashes at its second window. `--vo=x11 --ao=null` helps, but it draws the Lua bars in wrong colours. To look at the bars: `--vo=gpu --gpu-context=x11egl` (2026-12-24).
- With a black picture add `--gpu-dumb-mode=yes`. Against `Illegal instruction` set `MESA_SHADER_CACHE_DISABLE=true` (2026-12-25).
- Once the app took no more keys, some time after a film. After a new start it did. It was not seen on Windows (2026-12-26).

### GitHub Actions

- Its PCs have no graphics card, so the app starts itself again with another renderer there. That is not an error (2026-12-24).
- Without a graphics card the picture comes seconds after the keys, and after Exit the app first draws what waits: 4 to 32 s, in 1.4.1 as well as in 1.5.0. A script has to wait for the end of the process (2026-12-26).
- YouTube's videos do not play there: it asks for a sign-in, or the video is not for that country (2026-12-26).
- The tests with mpv all start at once, so the first video may take longer than 2 s. A test with a shorter limit fails there for no good reason (2026-12-23).
