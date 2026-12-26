# Plan

What BeaverTV is, what is open, and what was decided against. Last checked on 2026-12-26.

## What it is

- A fast full-screen app on top of normal Windows, not an operating system.
- Three parts: YouTube without ads, Jellyfin, and Moonlight for games from another PC.
- Everything works from the sofa, with a remote or a controller.
- It has to run on any PC with Windows 10 or 11, not only on one certain PC beside a TV.
- The YouTube and Jellyfin engines come from CatTube and Catfyn, the look from CatOS TV, all under MIT.

Not wanted: other systems than Windows, music in Jellyfin, Plex, Netflix, Disney+, Prime Video, Spotify, Android apps.

## Rules of the controls

They hold on every screen, also on new ones.

- One press is one step. Holding a button scrolls evenly.
- The selection never disappears, and one can see from the sofa where it is.
- Back returns to the exact tile where the user was.
- Home leads to the home screen from everywhere.
- The menu button opens the hidden menu on the home screen.
- Nothing needs a mouse, and the pointer never shows over the app.
- Everything works with a controller too.
- The picture is always 16:9, in menus and in videos, with black bars on wider screens.
- mpv's own bar and texts never show, only ours.

## Where it stands

Version 1.3.2 is out (2026-12-25). `main` is 1.4.0, which is not released. The first stable version was 1.0.0. What each version brought is in the [changelog](../../CHANGELOG.md).

## Waiting for the owner's yes

### The release of 1.4.0

**Sharp**, a fourth choice of Upscaling, is in `main` (2026-12-26), with the version, the changelog and the README. The strength was chosen by measuring ([player.md](player.md#upscaling)), because the owner left that to Claude. It has not run on a real graphics card yet. Before the release, on the owner's PC:

- `cargo test -p tv-app upscaling -- --ignored`, which also goes through Sharp.
- Sharp with a 1080p film and with a YouTube video: whether the strength is right on the TV, and whether the card keeps up (the log says so).

## Only the owner can do

- **GitHub Pages** is off (checked 2026-12-26). Until **Settings › Pages** has branch `main` and folder `/docs`, Android cannot install the phone remote as an app. iPhones and the remote in the browser don't need it.
- The repository has no description under **About**. A text that fits: *Turn a Windows PC into a TV box: YouTube, Jellyfin and Moonlight in one full-screen Rust app, made for a remote or a controller.*

## Later, perhaps

**A new home screen**: a large row "Continue watching" with pictures, where films, YouTube videos and running games stand together, and one search for everything. Put off on 2026-12-25, without a version.

## Turned down

Don't suggest these again without a new reason.

- **A web version** (2026-12-25). It would be possible, but nearly a second app. What was found out:
  - The drawing (egui) runs in a browser, and about 16,000 of 43,600 lines of Rust call neither Windows nor files nor the network.
  - The player would be new: mpv does not run in a browser, and both control bars are written for it.
  - YouTube and Moonlight would need a server at home. YouTube's requests and videos have to go [through an own server](https://www.ytjs.dev/guide/browser-usage). For Moonlight there is [moonlight-web-stream](https://github.com/MrCreativ3001/moonlight-web-stream) (Rust, GPL 3.0), and controllers need HTTPS.
  - Jellyfin alone could work without one, but the server would have to convert more: no browser plays DTS, and Firefox and Safari don't play MKV ([list](https://jellyfin.org/docs/general/clients/codec-support/)).
  - Upscaling, Match frame rate, Audio passthrough, Sleep and Shut down would be missing.
  - Not checked: whether egui's canvas can lie see-through over a video of the browser. That would have to be tried first.
- **Using less memory and processor as an aim of its own** (2026-12-26). The findings are in [player.md](player.md#what-runs-in-the-background), because some of them also help the start.
- **Ideas for 1.3.0 that were not taken** (2026-12-25): sorting, filters and jumping to a letter in Jellyfin libraries, a sleep timer, updating with one button, preview pictures while seeking, jumping by chapters, other films of an actor, waking a sleeping gaming PC, a small player in the corner, Twitch.
- **Keeping the pointer on one screen.** With two screens an air mouse can move it to the other one. That is wanted.
