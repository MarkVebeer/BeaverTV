<div align="center">

# BeaverTV

**Turn a Windows PC into a TV box.**

YouTube, Jellyfin and Moonlight in one full-screen app, made for a remote or a controller.

[![Build](https://github.com/MarkVebeer/beavertv/actions/workflows/build.yml/badge.svg?branch=main)](https://github.com/MarkVebeer/beavertv/actions/workflows/build.yml)
[![Release](https://img.shields.io/github/v/release/MarkVebeer/beavertv?color=22C55E)](https://github.com/MarkVebeer/beavertv/releases/latest)
![Platform: Windows 10 and 11](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-0078D4)
[![License: MIT](https://img.shields.io/badge/license-MIT-22C55E)](LICENSE)

[Install](#install) · [Features](#features) · [Controls](#controls) · [Set up](#set-up) · [Troubleshooting](#troubleshooting) · [Security](#security) · [How it was made](#how-it-was-made) · [Development](docs/development.md)

<img src="docs/home.jpg" alt="The home screen: three large tiles for YouTube, Jellyfin and Moonlight, with YouTube selected" width="860">

</div>

BeaverTV is a native Windows app written in Rust. It runs on top of your normal Windows, draws every menu itself, and never needs a mouse.

## Install

1. Download `BeaverTV-…-setup.exe` from the [newest release](https://github.com/MarkVebeer/beavertv/releases/latest).
2. Open it. It needs 64-bit Windows 10 or 11, and no administrator rights. The file is not signed, so Windows may warn you: choose **More info**, then **Run anyway**.
3. For games, also install [Moonlight](https://moonlight-stream.org) 6.2 on the same PC, and [Sunshine](https://github.com/LizardByte/Sunshine) or [Apollo](https://github.com/ClassicOldSong/Apollo) on the gaming PC. The app finds Moonlight by itself.

The video player [mpv](https://mpv.io) comes with the installer. What YouTube needs is downloaded the first time you open a video, and the screen shows how far it is.

The app tells you when there is a new version. **Check for updates** in the menu gets it. Sign-ins and settings stay, also when you uninstall. Uninstalling removes the pictures and tools that the app has downloaded. The rule for phones in Windows Firewall stays, and it is only for this app.

To quit the app, press the menu button on the home screen and choose **Exit BeaverTV**.

## Features

**Everywhere**

- One press is one step, and the selected item always stands out. Back returns to the exact tile you came from, and Home always leads to the home screen.
- Works with keyboard-style remotes, air mice and game controllers.
- **Your phone is a remote too**, without an app to install: buttons, typing, the volume of the PC, and YouTube links that play on the TV. It works in your local network.
- The picture is always 16:9, centered on wider screens.
- Videos play inside the app, on the graphics card, with a control bar made for a remote: clear icons, and the name of the selected button below it.
- **Upscaling** makes videos that are smaller than the screen sharper, on the graphics card. Off, Fast, Best or Sharp.
- Subtitles in four sizes, and a delay for the ones that come too early or too late.
- When the network or a server goes away, the app says so and offers to try again. A video goes on at the same place once the connection is back.

**YouTube**

- No ads, and SponsorBlock for sponsors, intros and other segments.
- Recommendations, subscriptions, playlists, channels, search, comments and live chat.
- One watch history with your YouTube account: start a video on the phone and finish it on the TV.
- Sign in with a code on your phone. The app never sees your password.
- Link a phone to pick and control videos from the YouTube app.

**Jellyfin**

<img src="docs/jellyfin.jpg" alt="The page of a film in Jellyfin, with its description, cast and similar films" width="620">

- Finds servers on your network, and signs in with Quick Connect or a password.
- Continue watching, Next up, collections, favorites, search, and a tab for each library.
- Plays the original file, or a smaller quality that the server converts.
- Skips intros, recaps and commercials with one press or by itself, and offers the next episode when the credits start.
- Remembers your audio and subtitle language, and keeps your position on the server.
- Dolby and DTS can go to your amplifier as they are.

<img src="docs/player.jpg" alt="The control bar over a film, with Pause selected" width="620">

**Moonlight**

<img src="docs/moonlight.jpg" alt="The games of a PC as tiles, with a running game selected" width="620">

- Add a PC, pair with it and see its games as tiles, without opening Moonlight's own window.
- Start, resume and close games. Set resolution, frame rate, bitrate and HDR.
- Home ends the stream and brings you back, while the game keeps running on the other PC.

The pictures here use made-up films and games.

## Controls

| Action | Remote or keyboard | Controller |
|---|---|---|
| Move | Arrow keys | D-pad, left stick |
| OK | <kbd>Enter</kbd>, <kbd>Space</kbd>, left click | A |
| Back | <kbd>Esc</kbd>, <kbd>Backspace</kbd>, Browser Back, right click | B |
| Home | <kbd>Home</kbd>, Browser Home, <kbd>Alt</kbd>+<kbd>Home</kbd> | View, Xbox button |
| Menu, on the home screen | Menu key, <kbd>F2</kbd>, or Up to **Menu** and OK | Menu |
| Menu for the selected item | Hold OK, Menu key, <kbd>F2</kbd> | Hold A, Menu |

### Your phone as the remote

<img src="docs/phone.jpg" alt="The page Phone remote on the TV with a picture to scan, and the remote on a phone while a film plays" width="860">

1. On the TV, open the menu, choose **Phone remote**, then **Turn on**. Windows asks once whether phones may connect: choose **Yes**.
2. Scan the picture with the camera of the phone and tap the link. Without a camera, open the address below the picture and type the code.

**It works only in your local network.** The phone has to be on the same network as the PC. Mobile data, a guest Wi-Fi or a VPN does not reach it.

- The phone finds the PC by its name, for example `tv-pc.local:8765`, so it still works when the router gives the PC another number. Phones that don't know such names use the number.
- When the TV shows its on-screen keyboard, type on the phone. Paste a link to a YouTube video there or with the link button, and it plays on the TV.
- The volume is that of Windows.
- Up to 16 phones can be connected. **Forget all phones** removes them, **Turn off** closes the door for all.

**On the Home Screen.** The remote then opens like an app, in full screen. The button with the phone at the top right shows how. On an iPhone it is **Share › Add to Home Screen**. Android installs only pages with a certificate, which a PC at home does not have. So Chrome installs [the same page from GitHub](https://markvebeer.github.io/BeaverTV/remote/) and asks once whether it may reach your local network. That needs Chrome 142 or newer. What you press still goes straight from the phone to the PC.

### During a video

While a video plays, OK shows the controls and a second OK pauses. Left and Right jump 10 seconds.

**Subtitles** on the control bar has **Size** and **Delay** above the tracks. Left and Right change them. OK sets the delay back to zero. The size is kept for all videos, the delay is only for this one.

**Speed** changes how fast a video plays. The button shows the speed instead of its icon when it is not the normal one.

**Quality** has **Upscaling** as its first line. Left and Right change it, also for the next videos.

**Quality** in Jellyfin starts with the original file. For a smaller one the server converts the video while it plays, so a change or a long jump takes a moment, and the server has work to do. How long depends on the server. **Bandwidth**, the first line, is a limit in Mbps: Left and Right change it, OK or Back takes it. On *Auto*, 1080p gets up to 15 Mbps, 720p up to 6 and 480p up to 3. A file that is already small enough plays as it is. The Jellyfin user has to be allowed to convert videos.

### The menu

<img src="docs/menu.jpg" alt="The menu on the right side of the home screen, with Start with Windows selected" width="520">

Sleep, Shut down and Exit are at the top. **Start with Windows** and **Open at start** make the PC start straight into a section. A yellow dot beside **Menu** says that there is a new version.

**Dim when idle** turns the home screen dark after 5 or 15 minutes, or never. The next button only wakes it.

**Upscaling** is off at first. It draws a video that is smaller than the screen with more detail than plain enlarging. The menu and the player have the same four choices:

| | What it does | From |
|---|---|---|
| **Off** | mpv's own scaling | |
| **Fast** | [RAVU-lite](https://github.com/bjin/mpv-prescalers), filters that were learned from pictures. For every graphics card | 1.4 times larger |
| **Best** | [ArtCNN](https://github.com/Artoriuz/ArtCNN), a small neural network. Needs Vulkan and a better graphics card | 1.3 times larger |
| **Sharp** | The same as Best, and then [RCAS](https://github.com/GPUOpen-Effects/FidelityFX-FSR), the sharpening of AMD FSR 1. Needs what Best needs | 1.3 times larger |

It helps most with clean 480p and 720p videos, at edges and lettering. It cannot bring back what the small video does not have, so with strongly compressed ones, and in soft scenes, the difference is hard to see. **Sharp** is easier to see from the sofa. It makes edges and fine lines clearer, but film grain and the marks of strong compression as well, so **Best** stays closer to the original. When you pick a mode in the player, a line on the picture says from which size to which the graphics card draws. HDR videos stay as they are. When the graphics card does not keep up, the app takes a smaller choice for this video and says so. The very first video with **Best** or **Sharp** needs two or three seconds until it is sharp.

**Match frame rate** is off at first. Turned on, a film with 24 pictures a second plays on 24 Hz, if the screen has that in the same resolution. The screen can be black for a moment when a video starts and when you leave it. It stays as it is between episodes that need the same rate. When the usual rate already fits, nothing changes.

**Audio passthrough** is off at first. Turned on, Jellyfin sends Dolby Digital, Dolby Digital Plus, TrueHD, DTS and DTS-HD to the amplifier without decoding them. The amplifier has to be the default sound output of Windows, and **Allow applications to take exclusive control of this device** has to be on in that device's properties, under **Advanced**. Set the volume on the amplifier. When Windows or the amplifier refuses the sound, or at another speed than the normal one, the app decodes it as usual.

## Set up

<details>
<summary><b>YouTube</b></summary>

1. Open the YouTube tile, choose **Sign in** at the top right, then **Add an account**.
2. The app shows a code. Enter it at `google.com/device` on your phone.
3. The app signs in by itself.

To sign out, go to **Settings › Accounts** and hold OK on your account. The app asks before it does it.

**Link a phone.** Go to **Settings › Phone › Link a phone** in the app. On your phone, open the YouTube app, go to **Settings › Watch on TV › Link with TV code** and enter the code. Videos you pick on the phone then play on the TV, as long as the app is running.

**Watch history.** Signed in, the History tab shows your account's history, and the app tells YouTube which parts of a video you played. Videos go on where you left them on another device. YouTube has no official way to do this, so it may stop working when YouTube changes. Turn it off under **Settings › Playback › Sync watch history**: the app then sends nothing and shows only what was watched on this PC.

**SponsorBlock.** Under **Settings**, choose the categories and **How to skip**: *Auto skip* jumps over them, *Manual skip* shows a button at the bottom right, and OK skips.

**First start.** The app downloads [yt-dlp](https://github.com/yt-dlp/yt-dlp) and [Deno](https://deno.com), which it needs to play videos. The video you picked starts when they are there. If the download fails, OK tries again. It looks for a newer yt-dlp once a day, and for a newer Deno once a week. A download is only used when it has the checksum that its makers published.

</details>

<details>
<summary><b>Jellyfin</b></summary>

1. Open the Jellyfin tile. The app looks for servers on your network. If yours is missing, choose **Search again** or enter its address, for example `192.168.1.10:8096`. The server needs Jellyfin 10.9 or newer.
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
| `%APPDATA%\BeaverTV` | The settings of the menu, the size of the subtitles, the names of connected phones, and Moonlight picture settings |
| `%LOCALAPPDATA%\cattube\cache`, `%LOCALAPPDATA%\catfyn\cache` | Pictures from YouTube and Jellyfin, at most about 500 MB after a start |
| `%LOCALAPPDATA%\BeaverTV\cache` | What the graphics card needs for upscaling |
| `%LOCALAPPDATA%\BeaverTV\logs` | The log |

Sign-ins are encrypted by Windows ([more about security](#security)). Only your Windows user on this PC can read them, so on another PC you sign in again. Older, unencrypted files are converted at the first start.

## Troubleshooting

The app keeps a log in `%LOCALAPPDATA%\BeaverTV\logs\beavertv.log`. Sign-in tokens are left out of it.

| Problem | What to do |
|---|---|
| The window stays empty, or the app restarts | After a problem with the graphics driver the app starts again by itself, and the second time with OpenGL. A newer driver may help. To force OpenGL, set the environment variable `BEAVERTV_RENDERER` to `glow`. |
| "Your sign-in has expired" | The server or Google ended it, for example after a new password. Press OK to sign in again. Your settings stay. |
| YouTube videos stopped playing | YouTube may have changed something. The app gets a newer yt-dlp by itself. To do it now, choose **Settings › About › Update the player**. |
| Videos don't start at all | With the installer: open it again, it puts mpv back. From source: run `mpv --version` in a new terminal. It should print 0.39 or newer. |
| The amplifier shows PCM or Stereo with **Audio passthrough** on | Check the two Windows settings under [The menu](#the-menu). The log says for every Jellyfin video whether the amplifier got the sound as it is. |
| No sound, or noise, with **Audio passthrough** on | The amplifier does not know this kind of sound, although Windows says it does. Turn it off. |
| A 4K video stutters | The log says for every video whether the graphics card or the processor decodes it. A newer graphics driver may help. In Jellyfin, a smaller **Quality** does too. |
| The phone says "The TV does not answer" | Phone and PC have to be on the same network, and **Phone remote** has to be on. Turn off a VPN on the phone. Some routers keep Wi-Fi devices apart ("client isolation", often in guest networks). |
| The phone page never opens | **Menu › Phone remote** shows **Allow phones** while Windows Firewall may block it: press OK and choose **Yes**. A firewall of another maker needs its own rule for `BeaverTV.exe`. |
| Moonlight is installed but not found | Set `BEAVERTV_MOONLIGHT` to the full path of `Moonlight.exe`. |

## Known limitations

- A paired PC can't be removed in the app, because Moonlight has no command for it.
- YouTube has no official way to do what the app does, so a change there can break a part until the next update.
- During a stream, the controller's Home button goes to Moonlight and not to the app.
- Windows may keep the Xbox button for itself. The View button always works as Home outside a stream.
- The on-screen keyboard has the accents of Hungarian only. A real keyboard can type others.
- The phone remote cannot type passwords, because its connection is not encrypted. It cannot wake the PC from sleep either.
- During a stream of Moonlight the phone has only the volume and Home, which ends the stream.
- **Upscaling** is not for HDR videos and not for games in Moonlight.
- The size of subtitles that are pictures (PGS, from Blu-rays) does not change.
- **Match frame rate** needs a screen that lists other refresh rates in Windows, in the same resolution. It does not work for games in Moonlight.
- In a smaller **Quality**, picture subtitles from DVDs are not offered, and DTS and TrueHD reach an amplifier as Dolby Digital.
- Skipping intros depends on the markers of the Jellyfin server. The app does not look for intros itself.
- The app asks GitHub for a new version at the start and every 10 minutes. The request says nothing about you or your PC. It cannot be turned off.
- On PCs with Modern Standby, **Sleep** turns the screens off, and Windows does the rest.
- The installer is not signed, so Windows warns about an unknown publisher.

## Security

The app holds the sign-ins of your accounts and downloads programs, so these parts got the most care:

- **Passwords are never stored.** YouTube signs in with a code on your phone, and the app does not see the password at all. Jellyfin has Quick Connect. If you type a password instead, it goes to your server once, and only the token that comes back is kept. With an `http://` address that connection is not encrypted, so use `https://` for a server outside your home.
- **Sign-ins are encrypted** by Windows (DPAPI). They are left out of the log, and are never on a command line, where other programs could read them.
- **A sign-in only goes where it belongs.** The Jellyfin token is sent to the address of your own server and nowhere else, also when that server points to another one. Signing out ends the token on the server too.
- **Downloads are checked.** yt-dlp, Deno and updates of the app are only used when their SHA-256 checksum matches the published one. An update is checked again right before it opens.
- **The phone remote is off until you turn it on**, and it only answers phones in your home network that have a key. A phone gets its key for the code on the TV, which works once and only while that page is open. Other web pages on the phone cannot use it. The connection is plain `http`, so somebody inside your network could read along. That is why passwords cannot be typed on the phone, and why the remote can do no more than a remote on the couch.
- **No administrator rights, no ads, no tracking.** Only the rule for phones in Windows Firewall needs a **Yes** from an administrator, once. The app has no server of its own in the internet. It talks to YouTube and Google, your Jellyfin server, SponsorBlock, Return YouTube Dislike, and GitHub for updates.
- **Known holes are looked for.** Every change is checked against the list of known security problems in Rust libraries.

What this does not mean: no outside expert has audited the app, and the installer is not signed. The code is open, so you can check all of it. If you find a security problem, please [open an issue](https://github.com/MarkVebeer/beavertv/issues) without the details that would let others use it, and I will get in touch.

## How it was made

You will see Claude, the AI of Anthropic, as co-author on nearly every commit. That is on purpose: Claude wrote most of the code, and I don't want to hide it.

It is not an app that came out of one prompt. I decide what BeaverTV is and how it behaves, and Claude builds it to that:

- **Plan first.** There was a written plan before the first line of code: what the app does, what it leaves out, and how every button works. New versions start with a plan too, and nothing is built until I have agreed to it.
- **Fixed rules.** One press is one step, Back returns to the exact tile, and Home always leads home. Every screen has to follow them.
- **Built on work that exists.** The YouTube and Jellyfin engines come from open source projects, named under [Credits](#credits). mpv plays the videos.
- **Small steps.** Each commit is one change with a sentence that says why, so the history can be read and checked.
- **Tests.** Hundreds of automated tests run on Windows with every change, together with a strict code check. They also cover what goes wrong: a server that disappears, a player that hangs, a full disk.
- **Reviews.** Before 1.0.0 the whole code was searched for bugs several times, by separate Claude sessions that had not written it. What they found is in the [changelog](CHANGELOG.md).
- **A real TV.** I use the app on my own PC with a remote and a controller, and what bothers me there gets fixed. I also decide when a version comes out.

It can still have bugs. If you find one, [tell me](https://github.com/MarkVebeer/beavertv/issues).

## Credits

BeaverTV stands on the work of others:

| Project | Used for | Version | License |
|---|---|---|---|
| [CatTube](https://github.com/coderastic/CatTube) by coderastic | YouTube engine, parts of the interface, input and player | 1.0.6 (`9828d24`) | MIT |
| [Catfyn](https://github.com/coderastic/Catfyn) by coderastic | Jellyfin engine and parts of the interface | 1.0.5 (`d64354e`) | MIT |
| [CatOS TV](https://github.com/CatosTV/CatOSTV) | Look and animations | 1.0.3.21 | MIT |
| [Inter](https://github.com/rsms/inter) | Font | | SIL OFL 1.1 |
| [ArtCNN](https://github.com/Artoriuz/ArtCNN) by Artoriuz | Upscaling, Best | | MIT |
| [RAVU-lite](https://github.com/bjin/mpv-prescalers) by Bin Jin | Upscaling, Fast | | LGPL 3.0 or later |
| [FidelityFX FSR](https://github.com/GPUOpen-Effects/FidelityFX-FSR) by AMD | Upscaling, the sharpening of Sharp | 1 | MIT |

Thanks also to [mpv](https://mpv.io), [yt-dlp](https://github.com/yt-dlp/yt-dlp), [Deno](https://deno.com), [SponsorBlock](https://sponsor.ajay.app), [Moonlight](https://moonlight-stream.org) and [egui](https://github.com/emilk/egui).

## License

BeaverTV is under the [MIT license](LICENSE).

The code taken from CatTube, Catfyn and CatOS TV is also under the MIT license, and stays under its authors' copyright. Their license texts are next to the code, in the crate folders and in [`assets`](assets/LICENSE). The Inter font has [its own license](crates/tv-ui/assets/fonts/LICENSE-Inter.txt), the SIL OFL 1.1.

The shaders for upscaling lie as files in [`assets/shaders`](assets/shaders), with [the MIT licenses of ArtCNN and AMD](assets/shaders/LICENSE.txt) and [the LGPL of RAVU-lite](assets/shaders/LICENSE-RAVU.txt). Those of ArtCNN and RAVU-lite are unchanged. The one for the sharpening was written for mpv from the code of AMD.

The installer brings the unchanged [mpv](https://mpv.io) as a separate program. It is under the GPL, and its source is next to every release. See [the tv-player README](crates/tv-player/README.md#bundling-mpv). The license texts of everything in the installer are in its `licenses` folder.

The YouTube, Jellyfin and Moonlight [logos](crates/tv-ui/assets/logos/README.md) belong to their owners and only show which service a tile opens.

This project is not affiliated with YouTube, Google, Jellyfin or Moonlight.
