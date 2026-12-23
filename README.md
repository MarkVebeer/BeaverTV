<div align="center">

# TV kliens

**Turn a Windows PC into a TV box.**

YouTube, Jellyfin and Moonlight in one full-screen app, made for a remote or a controller.

[![Build](https://github.com/MarkVebeer/tv-kliens/actions/workflows/build.yml/badge.svg?branch=main)](https://github.com/MarkVebeer/tv-kliens/actions/workflows/build.yml)
![Platform: Windows 10 and 11](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-0078D4)
![Rust 1.95 or newer](https://img.shields.io/badge/rust-1.95%2B-B7410E?logo=rust)
[![License: MIT](https://img.shields.io/badge/license-MIT-22C55E)](LICENSE)
![Status: in development](https://img.shields.io/badge/status-in%20development-F59E0B)

[Features](#features) · [Getting started](#getting-started) · [Controls](#controls) · [Setup](#setting-up-each-section) · [Architecture](#architecture) · [Development](#development)

<img src="docs/home.jpg" alt="The home screen: three large tiles for YouTube, Jellyfin and Moonlight, with YouTube selected" width="860">

</div>

TV kliens is a native Windows app written in Rust. It runs on top of your normal Windows, draws every menu itself, and never needs a mouse.

> [!NOTE]
> The app is in active development, and "TV kliens" is a working title. There is no installer yet, so you build it from source. See [Project status](#project-status).

## Features

**Made for the TV**

- One press is one step, and the selected item always stands out.
- Back returns to the exact tile you came from. Home always leads to the home screen.
- Works with keyboard-style remotes, air mice and game controllers.
- Videos play inside the app window, with a control bar made for a remote.
- The picture is always 16:9, centered on wider screens.

**YouTube**

- No ads, and SponsorBlock can skip sponsors, intros and other segments. You choose the categories.
- Sign in with a code on your phone. The app never sees your password. More than one account can be added.
- Home, Subscriptions, History, Playlists, Channels and Search.
- Like, subscribe and save to Watch later from the video menu.
- Comments, live chat and related videos over the player.
- Quick start: the app fetches a video's links while its tile is selected.
- Link a phone to pick and control videos from the YouTube app.

**Jellyfin**

- Finds servers on your network, and signs in with Quick Connect or a password.
- Continue watching, Next up and your libraries.
- Direct play through mpv, with no transcoding on the server.
- Your position is synced with the server, so you can continue on another device.
- Offers the next episode when the credits start.

**Moonlight**

- Add a PC, pair with it and see its games as tiles. You don't have to open Moonlight's own window.
- Start, resume and close games.
- Set resolution, frame rate, bitrate and HDR.
- Home ends the stream and brings you back, while the game keeps running on the other PC.

## Getting started

### Requirements

| What | Needed for |
|---|---|
| Windows 10 or 11 | Everything |
| [Rust](https://rustup.rs) 1.95 or newer | Building |
| [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with the C++ workload | Building |
| [mpv](https://mpv.io/installation/) 0.39 or newer | YouTube and Jellyfin |
| [Moonlight](https://moonlight-stream.org) 6.2 | Moonlight only |
| [Sunshine](https://github.com/LizardByte/Sunshine) or [Apollo](https://github.com/ClassicOldSong/Apollo) on the gaming PC | Moonlight only |

mpv has to be on your `PATH`, or in a folder named `mpv` next to `tv-kliens.exe`.

### Build and run

```powershell
git clone https://github.com/MarkVebeer/tv-kliens
cd tv-kliens
cargo run --release -p tv-app
```

The finished program is `target\release\tv-kliens.exe`. Press <kbd>Alt</kbd>+<kbd>F4</kbd> to quit.

## Controls

| Action | Remote or keyboard | Controller |
|---|---|---|
| Move | Arrow keys | D-pad, left stick |
| OK | <kbd>Enter</kbd>, <kbd>Space</kbd>, left click | A |
| Back | <kbd>Esc</kbd>, <kbd>Backspace</kbd>, Browser Back, right click | B |
| Home | <kbd>Home</kbd>, Browser Home, <kbd>Alt</kbd>+<kbd>Home</kbd> | View, Xbox button |
| Menu for the selected item | Hold OK, Menu key, <kbd>F2</kbd> | Hold A, Menu |

While a video plays, OK shows the controls and a second OK pauses. Left and Right jump 10 seconds.

## Setting up each section

<details>
<summary><b>YouTube</b></summary>

1. Open the YouTube tile and choose **Sign in** at the top right.
2. The app shows a code. Enter it at `google.com/device` on your phone.
3. The app signs in by itself.

To sign out, go to **Settings › Accounts** and hold OK on your account.

**Link a phone.** Go to **Settings › Link a phone** in the app. On your phone, open the YouTube app, go to **Settings › Watch on TV › Link with TV code** and enter the code. Videos you pick on the phone then play on the TV, as long as the app is running.

**First start.** The app downloads [yt-dlp](https://github.com/yt-dlp/yt-dlp) and [Deno](https://deno.com), which it needs to play videos. It looks for a newer yt-dlp once a day.

</details>

<details>
<summary><b>Jellyfin</b></summary>

1. Open the Jellyfin tile. The app looks for servers on your network. If yours is missing, enter its address, for example `192.168.1.10:8096`.
2. The app shows a six-digit code. In Jellyfin on your phone or computer, where you are already signed in, go to **Settings › Quick Connect** and enter it.
3. To sign in with your password instead, choose **Use a password**. The app asks for it right away if Quick Connect is turned off on the server.

The password is never stored, only the token that the server returns.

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
| `%APPDATA%\tv-kliens` | Moonlight picture settings |

> [!IMPORTANT]
> Sign-in tokens are stored in your user folder without encryption. Don't share these folders.

## Troubleshooting

| Problem | What to do |
|---|---|
| The window stays empty | The app falls back to OpenGL by itself on an error. To force it, set the environment variable `TV_KLIENS_RENDERER` to `glow`. |
| YouTube videos stopped playing | YouTube may have changed something. Choose **Settings › Update the player** to get the newest yt-dlp. |
| Videos don't start at all | Run `mpv --version` in a new terminal. It should print 0.39 or newer. |
| Moonlight is installed but not found | Set `TV_KLIENS_MOONLIGHT` to the full path of `Moonlight.exe`. |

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
| [`crates/tv-platform`](crates/tv-platform) | Windows helpers: folders, processes, the Home button, the video window |
| [`crates/cattube-core`](crates/cattube-core) | YouTube engine, from CatTube |
| [`crates/catfyn-core`](crates/catfyn-core) | Jellyfin engine, from Catfyn |
| [`assets`](assets) | Control bars and key bindings for mpv |
| [`probak/moonlight-home`](probak/moonlight-home) | Standalone experiment with Moonlight and the Home button (in Hungarian) |

- YouTube and Jellyfin each have their own mpv process. It waits between videos, so the next one doesn't have to start a program.
- mpv and Moonlight are separate programs. Their code is not in this repository.
- The engines can be tested without a window or a network.

## Development

```powershell
cargo build --workspace
cargo test --workspace
```

GitHub Actions builds and tests every push to `main` on Windows.

Some tests need more than the source code, so they only run when asked for:

| Command | What it needs |
|---|---|
| `cargo test -p tv-player -- --ignored` | mpv and a desktop |
| `cargo test -p tv-app live -- --ignored` | Internet and mpv. Uses the real YouTube without signing in, and opens a small video window |
| `cargo test -p tv-app stream_test::home -- --ignored` | A desktop. Opens windows and presses the Home button, with a stand-in for Moonlight |

## Project status

| Part | Status |
|---|---|
| Home screen and controls | Working |
| YouTube | Working. Linking a phone has not been tried with a real phone yet |
| Jellyfin | Working |
| Moonlight | Working |
| Installer | Not started |

### Known limitations

- A paired PC can't be removed in the app, because Moonlight has no command for it.
- During a stream, the controller's Home button goes to Moonlight and not to the app.
- Windows may keep the Xbox button for itself. The View button always works as Home outside a stream.
- The on-screen keyboard has no accented letters. A real keyboard can type them.
- Plex support from Catfyn is still in the engine, but it is turned off and has no place in the app.

## Credits

TV kliens stands on the work of others:

| Project | Used for | Version | License |
|---|---|---|---|
| [CatTube](https://github.com/coderastic/CatTube) by coderastic | YouTube engine, parts of the interface, input and player | 1.0.6 (`9828d24`) | MIT |
| [Catfyn](https://github.com/coderastic/Catfyn) by coderastic | Jellyfin engine and parts of the interface | 1.0.5 (`d64354e`) | MIT |
| [CatOS TV](https://github.com/CatosTV/CatOSTV) | Look and animations | 1.0.3.21 | MIT |
| [Inter](https://github.com/rsms/inter) | Font | | SIL OFL 1.1 |

Thanks also to [mpv](https://mpv.io), [yt-dlp](https://github.com/yt-dlp/yt-dlp), [Deno](https://deno.com), [SponsorBlock](https://sponsor.ajay.app), [Moonlight](https://moonlight-stream.org) and [egui](https://github.com/emilk/egui).

## License

TV kliens is under the [MIT license](LICENSE).

The code taken from CatTube, Catfyn and CatOS TV is also under the MIT license, and stays under its authors' copyright. Their license texts are next to the code, in the crate folders and in [`assets`](assets/LICENSE). The Inter font has [its own license](crates/tv-ui/assets/fonts/LICENSE-Inter.txt), the SIL OFL 1.1.

mpv is not included. It is under the GPL, and [the tv-player README](crates/tv-player/README.md#bundling-mpv) lists what applies if it is ever shipped with the app.

This project is not affiliated with YouTube, Google, Jellyfin, Moonlight or Plex.
