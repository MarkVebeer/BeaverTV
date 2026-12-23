<div align="center">

# BeaverTV

**Turn a Windows PC into a TV box.**

YouTube, Jellyfin and Moonlight in one full-screen app, made for a remote or a controller.

[![Build](https://github.com/MarkVebeer/beavertv/actions/workflows/build.yml/badge.svg?branch=main)](https://github.com/MarkVebeer/beavertv/actions/workflows/build.yml)
![Platform: Windows 10 and 11](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-0078D4)
![Rust 1.95 or newer](https://img.shields.io/badge/rust-1.95%2B-B7410E?logo=rust)
[![License: MIT](https://img.shields.io/badge/license-MIT-22C55E)](LICENSE)
![Status: in development](https://img.shields.io/badge/status-in%20development-F59E0B)

[Features](#features) · [Getting started](#getting-started) · [Controls](#controls) · [Setup](#setting-up-each-section) · [Architecture](#architecture) · [Development](#development)

<img src="docs/home.jpg" alt="The home screen: three large tiles for YouTube, Jellyfin and Moonlight, with YouTube selected" width="860">

</div>

BeaverTV is a native Windows app written in Rust. It runs on top of your normal Windows, draws every menu itself, and never needs a mouse.

> [!NOTE]
> The app is in active development. It was called "TV kliens" up to version 0.2.0. See [Project status](#project-status).

## Features

**Made for the TV**

- One press is one step, and the selected item always stands out.
- Back returns to the exact tile you came from. Home always leads to the home screen.
- Works with keyboard-style remotes, air mice and game controllers.
- Videos play inside the app window, with a control bar made for a remote.
- The graphics card decodes the videos and draws the app. The processor takes over when the card cannot.
- The picture is always 16:9, centered on wider screens.
- Subtitles in four sizes, and a delay for the ones that come too early or too late.
- Films can move evenly: the screen changes its refresh rate to fit the video, when you turn it on.
- The home screen goes dark when nobody uses it, with a small clock that moves.
- Hungarian accents on the on-screen keyboard: hold OK on a letter with a dot.

**Menu**

- The remote's menu button opens it on the home screen. It is also behind the word **Menu** beside the clock.
- Exit the app, or put the PC to sleep or shut it down.
- Start with Windows, and choose what opens first.
- Choose when the home screen goes dark, and turn on **Match frame rate** or **Audio passthrough**.
- The app looks for a new version by itself. A yellow dot beside **Menu** says that there is one. Nothing is downloaded until you choose it.

<img src="docs/menu.jpg" alt="The menu on the right side of the home screen, with Start with Windows selected" width="620">

**YouTube**

- No ads, and SponsorBlock for sponsors, intros and other segments. You choose the categories, and whether they are skipped by themselves or a **Skip** button asks first.
- Continue watching on the home page, from the same second.
- **Refresh**, the round arrow next to Home, brings other recommendations.
- Your watch history is the one of your YouTube account, both ways: videos from your phone show up here, and videos you watch here show up there.
- Changing the quality keeps your place, and the old quality plays on until the new one is ready.
- A video that gets stuck is loaded again from the same place, in a lower quality if needed.
- Sign in with a code on your phone. The app never sees your password. More than one account can be added.
- Home, Subscriptions, History, Playlists, Channels and Search.
- Like, subscribe and save to Watch later from the video menu.
- Comments, live chat and related videos over the player.
- Quick start: the app fetches a video's links while its tile is selected.
- Link a phone to pick and control videos from the YouTube app.

**Jellyfin**

- Finds servers on your network, and signs in with Quick Connect or a password.
- Continue watching, Next up, and a tab for each of your libraries.
- A page for every film, episode and series, with cast and similar titles.
- Collections: open one to see its films in order, and Play goes on with the next one you have not watched.
- Search for films, series, collections and episodes, also without accents.
- Mark things as watched or unwatched, and add them to your favorites.
- Direct play through mpv, with no transcoding on the server, unless you pick a smaller quality.
- Quality: the original, 1080p, 720p or 480p, and a limit for the bandwidth. The choice is kept.
- Your position is synced with the server, so you can continue on another device.
- Skips intros, recaps and commercials with one press, or by itself.
- Offers the next episode when the credits start.
- Speed from 0.25× to 3×, also kept for the next episode.
- Remembers the subtitle and audio language you picked, or that you turned the subtitles off, for every film and episode.
- Surround sound: Dolby and DTS can go to your amplifier as they are, when you turn it on.

**Moonlight**

- Add a PC, pair with it and see its games as tiles. You don't have to open Moonlight's own window.
- Start, resume and close games.
- Set resolution, frame rate, bitrate and HDR.
- Home ends the stream and brings you back, while the game keeps running on the other PC.

## Getting started

### Install

1. Download `BeaverTV-…-setup.exe` from the [newest release](https://github.com/MarkVebeer/beavertv/releases/latest).
2. Open it. It needs 64-bit Windows 10 or 11, and no administrator rights. The file is not signed, so Windows may warn you: choose **More info**, then **Run anyway**.
3. For games, also install [Moonlight](https://moonlight-stream.org) 6.2 on the same PC, and [Sunshine](https://github.com/LizardByte/Sunshine) or [Apollo](https://github.com/ClassicOldSong/Apollo) on the gaming PC. The app finds Moonlight by itself.

The video player [mpv](https://mpv.io) comes with the installer. **Start with Windows** is an option in it, and in the app's menu. To update, choose **Check for updates** in the menu, or open a newer installer. An installed TV kliens is replaced. Sign-ins and settings stay, also when you uninstall.

To quit the app, press the menu button on the home screen and choose **Exit BeaverTV**. <kbd>Alt</kbd>+<kbd>F4</kbd> works too.

### Build from source

You need [Rust](https://rustup.rs) 1.95 or newer, the [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with the C++ workload, and [mpv](https://mpv.io/installation/) 0.39 or newer on your `PATH` or in a folder named `mpv` next to `BeaverTV.exe`.

```powershell
git clone https://github.com/MarkVebeer/beavertv
cd beavertv
cargo run --release -p tv-app
```

## Controls

| Action | Remote or keyboard | Controller |
|---|---|---|
| Move | Arrow keys | D-pad, left stick |
| OK | <kbd>Enter</kbd>, <kbd>Space</kbd>, left click | A |
| Back | <kbd>Esc</kbd>, <kbd>Backspace</kbd>, Browser Back, right click | B |
| Home | <kbd>Home</kbd>, Browser Home, <kbd>Alt</kbd>+<kbd>Home</kbd> | View, Xbox button |
| Menu, on the home screen | Menu key, <kbd>F2</kbd>, or Up to **Menu** and OK | Menu |
| Menu for the selected item | Hold OK, Menu key, <kbd>F2</kbd> | Hold A, Menu |

While a video plays, OK shows the controls and a second OK pauses. Left and Right jump 10 seconds.

**Subtitles** on the control bar has **Size** and **Delay** above the tracks. Left and Right change them. OK sets the delay back to zero. The size is kept for all videos, the delay is only for this one.

**Speed** changes how fast a video plays. The button shows the speed when it is not the normal one.

**Quality** in Jellyfin starts with the original file. For a smaller one the server converts the video while it plays, so a change or a long jump takes a moment, and the server has work to do. How long depends on the server. **Bandwidth**, the first line, is a limit in Mbps: Left and Right change it, OK or Back takes it. On *Auto*, 1080p gets up to 15 Mbps, 720p up to 6 and 480p up to 3. A file that is already small enough plays as it is. The Jellyfin user has to be allowed to convert videos.

**Dim when idle** in the menu turns the home screen dark after 5 or 15 minutes, or never. The next button only wakes it.

**Match frame rate** in the menu is off at first. Turned on, a film with 24 pictures a second plays on 24 Hz, if the screen has that in the same resolution. The screen can be black for a moment when a video starts and when you leave it. It stays as it is between episodes that need the same rate. When the usual rate already fits, nothing changes.

**Audio passthrough** in the menu is off at first. Turned on, Jellyfin sends Dolby Digital, Dolby Digital Plus, TrueHD, DTS and DTS-HD to the amplifier without decoding them. The amplifier has to be the default sound output of Windows, and **Allow applications to take exclusive control of this device** has to be on in that device's properties, under **Advanced**. Set the volume on the amplifier. When Windows or the amplifier refuses the sound, or at another speed than the normal one, the app decodes it as usual.

The app runs only once. Starting it again brings the running one to the front.

## Setting up each section

<details>
<summary><b>YouTube</b></summary>

1. Open the YouTube tile and choose **Sign in** at the top right.
2. The app shows a code. Enter it at `google.com/device` on your phone.
3. The app signs in by itself.

To sign out, go to **Settings › Accounts** and hold OK on your account.

**Link a phone.** Go to **Settings › Link a phone** in the app. On your phone, open the YouTube app, go to **Settings › Watch on TV › Link with TV code** and enter the code. Videos you pick on the phone then play on the TV, as long as the app is running.

**Watch history.** Signed in, the History tab shows your account's history, and the app tells YouTube which parts of a video you played. Videos go on where you left them on another device. YouTube has no official way to do this, so it may stop working when YouTube changes. Turn it off under **Settings › Playback › Sync watch history**: the app then sends nothing and shows only what was watched on this PC.

**SponsorBlock.** Under **Settings**, choose the categories and **How to skip**: *Auto skip* jumps over them, *Manual skip* shows a button at the bottom right, and OK skips.

**First start.** The app downloads [yt-dlp](https://github.com/yt-dlp/yt-dlp) and [Deno](https://deno.com), which it needs to play videos. It looks for a newer yt-dlp once a day, and for a newer Deno once a week. A download is only used when it has the checksum that its makers published.

</details>

<details>
<summary><b>Jellyfin</b></summary>

1. Open the Jellyfin tile. The app looks for servers on your network. If yours is missing, enter its address, for example `192.168.1.10:8096`.
2. The app shows a six-digit code. In Jellyfin on your phone or computer, where you are already signed in, go to **Settings › Quick Connect** and enter it.
3. To sign in with your password instead, choose **Use a password**. The app asks for it right away if Quick Connect is turned off on the server.

The password is never stored, only the token that the server returns.

**Skip intros.** The app uses the markers of the server. Jellyfin 10.10 or newer has them when a plugin such as [Intro Skipper](https://github.com/intro-skipper/intro-skipper) finds the intros. Without markers, chapters with names like "Intro" work too. Under **Settings**, choose *Manual skip* (a button, OK skips), *Auto skip* or off.

</details>

<details>
<summary><b>Moonlight</b></summary>

1. Open the Moonlight tile, choose **Add a PC** and enter the address of your gaming PC.
2. The app shows a four-digit code and tells you which page to enter it on. After pairing, the PC's games appear.
3. Press OK on a game to start it. A running game is marked **Running**, and OK lets you resume or close it.

Resolution, frame rate, bitrate and HDR are under **Picture settings**.

With a controller, press Start, Select, L1 and R1 together to leave a stream. This is Moonlight's own shortcut.

</details>

### Where your data is stored

| Folder | Contents |
|---|---|
| `%APPDATA%\cattube` | YouTube accounts and settings |
| `%LOCALAPPDATA%\cattube\data` | yt-dlp, Deno, and which videos you watched and where you stopped |
| `%APPDATA%\catfyn` | Jellyfin accounts and settings |
| `%APPDATA%\BeaverTV` | The settings of the menu, the size of the subtitles, and Moonlight picture settings |
| `%LOCALAPPDATA%\cattube\cache`, `%LOCALAPPDATA%\catfyn\cache` | Pictures from YouTube and Jellyfin, at most about 500 MB after a start |
| `%LOCALAPPDATA%\BeaverTV\logs` | The log |

Sign-ins are encrypted by Windows (DPAPI). Only your Windows user on this PC can read them, so on another PC you sign in again. Older, unencrypted files are converted at the first start.

## Troubleshooting

The app keeps a log in `%LOCALAPPDATA%\BeaverTV\logs\beavertv.log`. Sign-in tokens are left out of it.

| Problem | What to do |
|---|---|
| The window stays empty | The app falls back to OpenGL by itself on an error. To force it, set the environment variable `BEAVERTV_RENDERER` to `glow`. |
| YouTube videos stopped playing | YouTube may have changed something. The app gets a newer yt-dlp by itself. To do it now, choose **Settings › Update the player**. |
| Videos don't start at all | With the installer: open it again, it puts mpv back. From source: run `mpv --version` in a new terminal. It should print 0.39 or newer. |
| The amplifier shows PCM or Stereo with **Audio passthrough** on | Check the two Windows settings under [Controls](#controls). The log says for every Jellyfin video whether the amplifier got the sound as it is. |
| No sound, or noise, with **Audio passthrough** on | The amplifier does not know this kind of sound, although Windows says it does. Turn it off. |
| A 4K video stutters | The log says for every video whether the graphics card or the processor decodes it. A newer graphics driver may help. In Jellyfin, a smaller **Quality** does too. |
| Moonlight is installed but not found | Set `BEAVERTV_MOONLIGHT` to the full path of `Moonlight.exe`. |

## Architecture

The app is a Cargo workspace. Each section is a module of `tv-app` behind one small `Section` trait, on top of shared crates for drawing, input and playback.

```mermaid
flowchart TD
    app["tv-app<br/>window, home screen, sections"]
    app --> ui["tv-ui<br/>drawing, animations"]
    app --> input["tv-input<br/>buttons to actions"]
    app --> yt["cattube-core<br/>YouTube engine"]
    app --> jf["catfyn-core<br/>Jellyfin engine"]
    app --> player["tv-player<br/>mpv control"]
    app -. "command line" .-> ml(["Moonlight"])
    player -. "named pipe" .-> mpv(["mpv"])
```

| Path | What is in it |
|---|---|
| [`crates/tv-app`](crates/tv-app) | The app: window, home screen, navigation and the three sections |
| [`crates/tv-ui`](crates/tv-ui) | The shared look: canvas, widgets, icons, animations |
| [`crates/tv-input`](crates/tv-input) | Turns keys and buttons into actions, and the on-screen keyboard |
| [`crates/tv-player`](crates/tv-player) | Controls an mpv process that keeps running between videos |
| [`crates/tv-platform`](crates/tv-platform) | Windows helpers: folders, processes, the Home button, the video window, the refresh rate, sleep and shutdown. `cargo run -p tv-platform --example keys` shows which code a remote's button sends |
| [`crates/cattube-core`](crates/cattube-core) | YouTube engine, from CatTube |
| [`crates/catfyn-core`](crates/catfyn-core) | Jellyfin engine, from Catfyn |
| [`crates/tv-core`](crates/tv-core) | What the two engines share |
| [`assets`](assets) | Control bars for mpv |
| [`installer`](installer) | The installer and what goes into it |

- YouTube and Jellyfin each have their own mpv process. It waits between videos, so the next one doesn't have to start a program.
- mpv and Moonlight are separate programs. Their code is not in this repository.
- The engines can be tested without a window or a network.

## Development

```powershell
cargo build --workspace
cargo test --workspace
```

GitHub Actions builds and tests every push to `main` on Windows, and runs the player tests with the mpv of the installer. `check.ps1` does the same on your own PC.

**Releases.** Set the new version in `crates/tv-app/Cargo.toml`, run a build so `Cargo.lock` follows, write what changed and what was fixed into [`CHANGELOG.md`](CHANGELOG.md), and push. Without that text there is no release. Then open **Actions › Release › Run workflow** on GitHub and tick **Publish it as a release**, or push a tag with the same version (`v0.2.0`). GitHub builds the installer, tries it and publishes it. `installer\build.ps1` builds it on your own PC. It needs Python and [NSIS](https://nsis.sourceforge.io).

Some tests need more than the source code, so they only run when asked for:

| Command | What it needs |
|---|---|
| `cargo test -p tv-player -- --ignored` | mpv and a desktop |
| `cargo test -p tv-app stress -- --ignored` | mpv. Quality changes, broken streams and a crash, with a stand-in for YouTube |
| `cargo test -p tv-app live -- --ignored` | Internet and mpv. Uses the real YouTube without signing in, and opens a small video window |
| `cargo test -p tv-app jellyfin_demo -- --ignored` | Internet and mpv. Changes the quality on Jellyfin's public demo server |
| `cargo test -p tv-app with_account -- --ignored --nocapture` | A YouTube account signed in to the app. Puts one video into its watch history |
| `cargo test -p tv-platform rate -- --ignored` | A screen with more than one refresh rate. It is black for a moment |
| `cargo test -p tv-app stream_test::home -- --ignored` | A desktop. Opens windows and presses the Home button, with a stand-in for Moonlight |

## Project status

| Part | Status |
|---|---|
| Home screen, menu and controls | Working |
| YouTube | Working. Linking a phone has not been tried with a real phone yet |
| Jellyfin | Working |
| Moonlight | Working |
| Installer | Working, built by GitHub for every release |

### Known limitations

- A paired PC can't be removed in the app, because Moonlight has no command for it.
- During a stream, the controller's Home button goes to Moonlight and not to the app.
- Windows may keep the Xbox button for itself. The View button always works as Home outside a stream.
- The on-screen keyboard has the accents of Hungarian only. A real keyboard can type others.
- The size of subtitles that are pictures (PGS, from Blu-rays) does not change.
- **Match frame rate** needs a screen that lists other refresh rates in Windows, in the same resolution. It does not work for games in Moonlight.
- In a smaller **Quality**, picture subtitles from DVDs are not offered, and DTS and TrueHD reach an amplifier as Dolby Digital.
- Skipping intros depends on the markers of the Jellyfin server. The app does not look for intros itself.
- The app asks GitHub for a new version at the start and every 10 minutes. The request says nothing about you or your PC. It cannot be turned off.
- On PCs with Modern Standby, **Sleep** turns the screens off, and Windows does the rest.
- The installer is not signed, so Windows warns about an unknown publisher.
- Plex support from Catfyn is still in the engine, but it is turned off and has no place in the app.

## Credits

BeaverTV stands on the work of others:

| Project | Used for | Version | License |
|---|---|---|---|
| [CatTube](https://github.com/coderastic/CatTube) by coderastic | YouTube engine, parts of the interface, input and player | 1.0.6 (`9828d24`) | MIT |
| [Catfyn](https://github.com/coderastic/Catfyn) by coderastic | Jellyfin engine and parts of the interface | 1.0.5 (`d64354e`) | MIT |
| [CatOS TV](https://github.com/CatosTV/CatOSTV) | Look and animations | 1.0.3.21 | MIT |
| [Inter](https://github.com/rsms/inter) | Font | | SIL OFL 1.1 |

Thanks also to [mpv](https://mpv.io), [yt-dlp](https://github.com/yt-dlp/yt-dlp), [Deno](https://deno.com), [SponsorBlock](https://sponsor.ajay.app), [Moonlight](https://moonlight-stream.org) and [egui](https://github.com/emilk/egui).

## License

BeaverTV is under the [MIT license](LICENSE).

The code taken from CatTube, Catfyn and CatOS TV is also under the MIT license, and stays under its authors' copyright. Their license texts are next to the code, in the crate folders and in [`assets`](assets/LICENSE). The Inter font has [its own license](crates/tv-ui/assets/fonts/LICENSE-Inter.txt), the SIL OFL 1.1.

The installer brings the unchanged [mpv](https://mpv.io) as a separate program. It is under the GPL, and its source is next to every release. See [the tv-player README](crates/tv-player/README.md#bundling-mpv). The license texts of everything in the installer are in its `licenses` folder.

The YouTube, Jellyfin and Moonlight [logos](crates/tv-ui/assets/logos/README.md) belong to their owners and only show which service a tile opens.

This project is not affiliated with YouTube, Google, Jellyfin, Moonlight or Plex.
