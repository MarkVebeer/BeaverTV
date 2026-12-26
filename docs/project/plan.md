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

Version 1.3.2 is out (2026-12-25), and `main` has nothing that is not in it. The first stable version was 1.0.0. What each version brought is in the [changelog](../../CHANGELOG.md).

## Waiting for the owner's yes

### Speed

The aim is an app that feels faster, not one that uses less memory or processor. Nothing may be cut or made simpler for it. The list comes from reading the code on 2026-12-26. The gains are guesses, only the two YouTube times are measured. The first four are the ones to begin with, and none is started.

1. **YouTube videos start faster.** Now 2.7 s, or 0.7 s when the selection rested on the video before. yt-dlp is the slow part. The app could ask YouTube for the links itself and keep yt-dlp for when that fails: about 1 to 1.5 s. It could also fetch the links of the videos next to the selection. Risk: when YouTube changes something, it falls back to today's speed.
2. **Jellyfin videos start faster.** Two requests run one after the other, and the player's window opens only after the video has loaded. Both could happen earlier: about 0.2 to 0.5 s.
3. **Pictures ahead.** Only pictures on the screen are loaded. With the next rows loaded too, scrolling would show no empty cards.
4. **Jellyfin pages ahead.** Films, seasons and libraries load when they open. Loaded before, most would be there at once.
5. Smoother scrolling: unpacking small pictures and cutting long titles hold up the drawing now.
6. The app itself: the home screen first, everything else after it. Some tenths of a second.
7. Start with Windows: Windows may delay programs that start this way. A scheduled task may be earlier. This has to be tried.

Buttons already react at once, so there is nothing to gain there.

### Sharper Upscaling

**Best** is hard to tell from **Off** in many scenes. Sharpening after it would be easy to see, but it also lifts noise and moves the picture away from the original ([measured](player.md#upscaling)). The owner was asked and has not chosen. Build it only on request.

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
