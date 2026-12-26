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

### Sharper Upscaling

Asked for as a plan on 2026-12-26, not approved yet. **Best** is hard to tell from **Off** in many scenes. The aim is a choice that is easy to see from the sofa.

- **A fourth choice, "Sharp"**, after Best: ArtCNN as now, then AMD RCAS on the finished picture. Off, Fast and Best stay as they are, and Off stays the default. No second setting for the strength.
- **One strength, picked by the owner** from pictures of the same scenes in three strengths beside Best. It is not the strongest one: that lifts noise and is 1.2 dB further from the original ([measured](player.md#upscaling)). The part of RCAS that spares noise is on.
- **Only where Upscaling runs today:** not for HDR, not for a video about as large as the screen, not in Moonlight. The sharpening is loaded only once the size is known, so that it never touches other videos.
- **A card that is too slow** goes from Sharp to Fast without sharpening, then to Off. Without Vulkan it is Fast, too.

Steps, one commit each: the pictures and the yes to a strength, the shader with its license, the level in `upscaling.rs` with tests, the choice in the menu and in the player, README and changelog. To be tried on a real graphics card: that it runs (`vo-passes`), its load, and film grain and strongly compressed video.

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
