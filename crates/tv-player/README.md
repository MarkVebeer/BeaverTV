# tv-player

Starts one mpv process when the app starts, and uses it for every video. In the app, YouTube and Jellyfin each get their own `Player`, because mpv can't unload a script. Between two videos, mpv waits without a window.

```rust
let mut player = Player::new(Config::default());
player.start()?;                                  // when the app starts, on a background thread
let id = player.play(Media::File(path), &PlayOptions { start: 90.0, ..PlayOptions::default() })?;
while let Some(event) = player.poll_event() { /* Loaded, Ended, Back, Home, ... */ }
player.stop()?;                                   // mpv keeps running
```

- `play` replaces the current video, also without a `stop` first.
- The `Ended` event has the last position, so the video can be resumed from there.
- If mpv quits, the next `play` starts it again.
- If the app crashes, Windows closes mpv too (Job Object).
- `PlayOptions::options` holds mpv options that apply to that one video only.
- The subtitle files in `PlayOptions::subtitles` load after the video has started, independently of each other. An address that doesn't answer can't hold up the video. `select` says which one to turn on, because mpv's choice by language (`slang`) doesn't see these.
- Messages from scripts inside mpv arrive as `Event::Message`.
- `Config::window` is the handle of a window (`HWND`). If it is set, the video appears in that window. The window then keeps the keyboard, and buttons have to be passed on with the `keypress` command.
- `Config::waker` runs after every event. With egui, this is the place for `request_repaint`.

## Buttons during a video

| Button | What it does |
|---|---|
| Left, Right | 10 seconds back or forward. Repeats while held |
| OK (Enter), Space, Play/Pause | Pause and resume. Counts once, also when held |
| Back (Esc, Backspace, Browser Back), Stop, closing the window | `Event::Back` for the app |
| Home, Browser Home | `Event::Home` for the app |

## Trying it out

```
cargo run -p tv-player --example play -- first.mkv second.mp4
cargo test -p tv-player -- --ignored
```

mpv is looked for in the `mpv` folder next to the program, then on the PATH. The example and the tests also accept a path to mpv in the `TV_PLAYER_MPV` variable.

## Assumptions

- mpv 0.39 or newer. Older versions don't know the `--media-controls` option and don't start.
- While waiting, mpv has no window (`--force-window=no`), so the app is visible. When embedded, it also has a child window only during a video.
- The user's own mpv settings don't count (`--no-config`).
- The app decides what Back and Home mean, not mpv.
- `tv-app` passes in the yt-dlp settings for YouTube and the two control bars, through `extra_args` and `PlayOptions::options`.

## Bundling mpv

mpv is a separate program in its own process, and only a named pipe connects it to the app. The GPL calls this an "aggregate", so the app's own code doesn't have to be under the GPL. This is our reading, not legal advice.

- mpv is under GPLv2 or later by default ([Copyright](https://github.com/mpv-player/mpv/blob/master/Copyright)).
- The shinchiro build that mpv.io recommends compiles FFmpeg with `--enable-gpl --enable-version3` ([ffmpeg.cmake](https://github.com/shinchiro/mpv-winbuild-cmake/blob/master/packages/ffmpeg.cmake)). GPLv3 therefore applies to the whole package.

If mpv goes into the installer, this is needed:

1. mpv stays a separate, unchanged file with its own license texts (GPLv3 and mpv's `Copyright` file).
2. The app's license page names mpv, its exact version and its license.
3. The complete matching source is available next to the download: mpv, FFmpeg, the other libraries and the build scripts, in exactly that version. Section 6d of the GPLv3 also allows a link to another server, but it is up to us to make sure the source stays available. Uploading our own copy is safer.
4. The app's terms must not forbid replacing or modifying mpv.

If the app downloads mpv from its maker's site on the first start, we are not the ones distributing it. None of these points apply to personal use.
