# YouTube

The code is in `crates/tv-app/src/youtube` (the table in `mod.rs` says which file does what). What is on the screen and what a button does is decided in `cattube_core::tube`. The control bar is `assets/cattube-osd.lua`.

## Decisions

- **Signing in shows a code** that is entered at google.com/device. No password ever goes into the app.
- **yt-dlp and Deno are downloaded** the first time, not brought by the installer, because yt-dlp has to stay new. yt-dlp comes as a folder and not as one file. A PC with Node.js gets no Deno.
- **The history goes both ways.** Signed in, the History tab is the one of the account, and the app tells YouTube what was watched. What was watched before that on this PC stays here. Without internet, `unsent.conf` keeps it for later.
- **SponsorBlock** skips by itself at first. *Manual skip* shows a button.
- **Refresh** stands left of the Home tab and brings other videos, like loading the page again in a browser.
- The country is Hungary at first. It can be changed in the settings.
- Left out on purpose: a video that goes on behind the lists, and CatTube's choice of languages.

## How a video starts

1. When the selection rests on a video for 0.25 s, the app fetches its link and keeps it for 2 hours (`links.rs`).
2. mpv asks "yt-dlp" for the link. That is the app itself, which hands out the kept answer.
3. Without one, yt-dlp runs, first only with the client `visionos`: it needs no JavaScript and no waiting.
4. Some of these links answer 403 for good, but only when the whole file is asked for. So the app tries them with `Range: bytes=0-` before it keeps them, asks a second time, and then takes the usual clients.

Measured on 2026-12-23: 2.7 s when nothing was ready (4.7 s at worst), 0.7 s with the link ready, 28 of 28 videos started. Before that it was 6 to 10 s.

## Learned

- With VP9 as HLS (`m3u8`) mpv never finishes a jump. So the format asks for direct streams. `reconnect_on_http_error=403` has to stay as well (2026-12-22).
- `visionos` has sound as 251, Opus in stereo. The usual way sometimes gives 258, which is 5.1 (2026-12-23).
- For the history, the `player` request needs a `signatureTimestamp` made of the first five digits of the one in YouTube's script and `001`. Otherwise every video is `UNPLAYABLE` (2026-12-23).
- YouTube only remembers the place in a video when a report has `final=1`, so every report has it. Reports go to www.youtube.com with `c`, `cver` and `cbrver` (2026-12-23).
- To go on where another device stopped, take `startTimeSeconds` of the tile. `percentDurationWatched` never shows less than 10 (2026-12-23).
- An update of yt-dlp can fail while a virus scanner still has the new file open. The app waits for it (2026-12-25).
