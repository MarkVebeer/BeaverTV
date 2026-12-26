# Changes

Every release has a section here, with **New**, **Changed** and **Fixed** as needed. The text goes into the release on GitHub, and there is no release without it.

## 1.5.0

### New

- **A menu with tiles.** Upscaling, Match frame rate, Audio passthrough, Dim when idle and Phone remote are large tiles now. OK takes the next value, and the arrows only move. Sleep, Shut down and Exit are below them.
- **A page for all settings**, behind the tile **All settings**: the settings in four groups, with a sentence that says what each one does. Start with Windows, Open at start and Check for updates are there now.

### Changed

- When there is a new version, the yellow dot is also on **All settings**, and OK there leads straight to the update.

### Fixed

- The light around a selected poster or video no longer ends in a hard line above it. It was cut off at the top of the list, most clearly in the libraries of Jellyfin.

## 1.4.1

### Changed

- **Upscaling has no Sharp any more.** It did not look good with real films. Whoever had it now has **Best**. Off, Fast and Best work as before.

## 1.4.0

### New

- **Upscaling has a fourth choice, Sharp**, in the menu and under **Quality** in the player. It enlarges the video like Best and then sharpens the finished picture with RCAS from AMD FSR 1, so the difference is easier to see from the sofa. Film grain and the marks of strong compression get clearer, too. Best stays closer to the original. Off, Fast and Best work as before.

## 1.3.2

### Changed

- **The player says when Upscaling runs**, and from which size to which, for example "Upscaling Best: 854 × 356 to 2560 × 1067". Before, there was no way to tell, because in many scenes the difference is small.

## 1.3.1

### Fixed

- **Phone remote on the Home Screen of an iPhone**: there was a dark bar at the bottom, and the top row was a little blurred. The arrows had thin lines around them in Safari.

## 1.3.0

### New

- **Your phone is a remote.** Turn on **Phone remote** in the menu, scan the picture on the TV, and the remote opens in the browser of the phone: buttons, typing with the phone's keyboard, the volume of the PC, what plays with its progress, and YouTube links that play on the TV. It can go on the Home Screen like an app. It works only in your local network, finds the PC by its name, and is off until you turn it on.
- **Upscaling** for videos that are smaller than the screen: **Off**, **Fast** or **Best**, in the menu and under **Quality** in the player. Fast uses the filters of RAVU-lite, Best the small neural network ArtCNN. When the graphics card does not keep up, the video goes on with less of it. It is off at first.
- **YouTube and Jellyfin open with their last Home at once**, and the new one replaces it as soon as it is there.

### Changed

- **Pictures from Jellyfin load faster.** The app asks the server for them as large as they show, as JPEG instead of PNG.

### Fixed

- An update of yt-dlp could fail while a virus scanner still looked at the new file. The app now waits for it.

## 1.2.0

### New

- **The selection slides from button to button in the player**, like the one on the tabs of the app. Only over the wide gap in the middle it jumps. It keeps its speed when you press an arrow quickly, and fades while the progress bar is selected.

### Fixed

- When the **Chat** button of a live stream came while the control bar was open, the selection could go over to another button.

## 1.1.0

### New

- **The player has icons.** Previous, back 10 s, play, forward 10 s, next, skip, speed, subtitles, quality, audio, comments, chat and stop are round buttons with a white icon, the same over YouTube and Jellyfin. The name of the selected button is below it.

### Changed

- The control bar is a little higher, so the names fit below the buttons. Subtitles move up with it.
- The speed button shows the speed in place of its icon when it is not the normal one, for example 1.5×.

## 1.0.2

### Fixed

- Version 1.0.1 could still start again a few seconds after you left a video with **Match frame rate** on. The graphics driver sometimes gives no new picture after the screen changes its rate, and the app took that for a lost graphics card. It now sets up the picture again after half a second and goes on.

## 1.0.1

### Changed

- **The app starts faster and takes about half the memory.** It loads only Vulkan now, and DirectX 12 or OpenGL only on a PC without it.

### Fixed

- With **Match frame rate** on, the app could start again a few seconds after you left a video, when the graphics driver gave an error. The app now goes on after such an error instead of starting again.
- The log names the exact error of the graphics driver.
## 1.0.0

The first stable version. BeaverTV turns a Windows PC into a TV box: YouTube, Jellyfin and Moonlight in one full-screen app, for a remote or a controller.

There are no new functions since 0.9.0. The whole app was gone through, and this version makes it hold up when something goes wrong: no network, a slow server, a player that hangs, a PC that wakes from sleep. It also evens out how the three parts look and work.

**What the app does**

- **YouTube** without ads: recommendations, subscriptions, playlists, search, comments and live chat. SponsorBlock, one watch history with your account, and videos from your phone.
- **Jellyfin:** your films and series with Continue watching, collections, favorites and search. Skipping intros, the next episode by itself, a choice of quality, and Dolby and DTS for an amplifier.
- **Moonlight:** the games of your other PCs as tiles. Add and pair a PC, start, resume and close games, all from the couch.
- One way to control it everywhere: Back returns to the tile you came from, and Home always leads home.

### Changed

**Everywhere**

- **Messages say what is wrong and what to do**, in the same words in every part. When something did not load, OK tries again.
- **Updates show their progress**, and can be tried again when the download fails.
- The players show the names of languages, not their codes.
- Uninstalling also removes the downloaded pictures and tools. Sign-ins and settings stay.
- The app is smaller inside: the code of Plex and everything else that no screen used is gone.
- The window has its own icon.

**YouTube**

- **The first video waits for its tools in plain sight.** YouTube needs two programs, and the app downloads them the first time. The screen now shows how far they are, and the video you picked starts when they are there. When the download fails, the app says why and OK tries again.
- **An account is only signed out after a question.** Holding OK on it did that at once.
- A sign-in code that nobody entered in time is replaced by a new one by itself.
- Holding OK on a channel or playlist opens it, since it has no menu of its own.
- Long groups in Settings show where you are, such as *3 of 11*.

**Jellyfin**

- **The player looks like the one of YouTube.** Back 10 s, pause and forward 10 s are on the left, in the same places, and the bar is as high.
- The player shows the series above the name of the episode.
- The buttons stop at the ends of the control bar and its menus, as in YouTube.
- **An account is only signed out after a question.**
- *Search again* looks for servers once more.
- Your name is filled in when you have to sign in again.
- Home keeps its picture and title while you are in the bar at the top.
- The app says whether a server is off, slow, has moved, or is not a Jellyfin server.

**Moonlight**

- The app says why a game did not start or ended: Moonlight stopped working, or the picture went away at once.
- The list of PCs scrolls only when it does not fit on the screen.

### Fixed

**Everywhere**

- **A lost connection no longer ends a video.** It waits, and goes on at the same place when the network or the server is back. If that takes too long, your place is kept.
- **Network trouble never signs you out.** When YouTube or Jellyfin really ended a sign-in, OK signs in again.
- **Back and Home always get you out of a video**, also when the player hangs or still starts. The next video gets a new player.
- **After sleep** the home screen is lit, no button is stuck, and the linked phone and the lists come back by themselves.
- After a problem with the graphics driver the app starts again by itself, instead of leaving a black window. If it happens twice, it draws in a simpler way.
- Settings and sign-ins survive a power cut or a full disk.
- Accounts are not lost when another program, such as a virus scanner, has their file open while the app starts.
- Controllers keep the screen from going dark, and work again after a problem with reading them.
- Subtitles and messages move out of the way of the control bar, also after a jump.
- The on-screen keyboard no longer cuts passwords and addresses at 63 characters.
- One damaged picture no longer keeps the others from loading.
- The log and the stored pictures stay small, also when the app runs for months.
- An update waits until the video player has ended before it replaces it.

**YouTube**

- **The menu of a video does what it says**, also when the video was started on another device.
- Back from a video leads to the same row, not to the first one with that video.
- The selection stays in sight in the suggestions of the search, and results also arrive while a menu is open.
- A live stream goes on after a short network problem. It counted as over.
- A video from the phone starts right away, also when another one is still starting. The phone finds the app again right after sleep.
- Two accounts with the same name and picture can be used side by side. Removing one keeps the other in use.
- Lists no longer ask for a new sign-in when several of them load just as the old one runs out.
- A failed update of yt-dlp no longer breaks the one that works.
- Comments and related videos can be loaded again with OK.

**Jellyfin**

- **Subtitles in a file beside the video show up**, also when the video plays in its original quality.
- **Large libraries are shown in full.** They ended after 600 titles.
- Places and watched marks from while the server was away are sent later, also after the app was closed. What you watched on another device since then counts more.
- When a sign-in has ended, the server does not have to be added again.
- One slow row no longer keeps the whole Home away. Missing episodes and photos no longer show up as something to play.
- A page that was opened while the server was away fills in when it is back.
- The countdown to the next episode waits while the video is paused.
- Many libraries, seasons or accounts no longer run off the screen.
- A converted video can go back to its first seconds again.
- One slow device on the network no longer holds up the search for servers.
- The server's list of devices shows the version of BeaverTV.

**Moonlight**

- A list of games that hangs is stopped, and no program is left running behind the app.
- A slow PC is only asked again after it has answered.

### Security

- Jellyfin: signing out also ends the sign-in on the server.
- Jellyfin's sign-in is only sent to the address of your own server, also when that server points somewhere else.
- While Jellyfin converts a video, no other program on the PC can get at your sign-in through the app.
- The installer of an update is checked again right before it opens.

### Good to know

- Jellyfin has to be version 10.9 or newer.
- What the app cannot do is under [Known limitations](https://github.com/MarkVebeer/beavertv#known-limitations).
- Something is wrong? [Tell us](https://github.com/MarkVebeer/beavertv/issues), with what you did and what you saw.

## 0.9.0

### New

- **Jellyfin: quality.** *Quality* on the control bar offers the original, 1080p, 720p and 480p. *Bandwidth* above them sets a limit in Mbps: Left and Right change it, OK or Back takes it. This helps when the connection to the server is slow. The video goes on from the same place after a short wait while the server starts to convert it, and the choice is kept for the next videos. It starts with the original. The server only has to work when the file is larger than what you picked.

### Changed

- **Jellyfin: the audio and subtitle language is kept more reliably**, from episode to episode and film to film. The app now knows all the codes that files use for a language, such as *ger* and *deu*. When a video does not have your language, it plays as your server account says. Before, its subtitles could stay off.
- **Moonlight always decodes on the graphics card**, whatever is set in Moonlight itself. The processor only does it when the card cannot.
- The log says for every video whether the graphics card or the processor decodes it, and which graphics card draws the app.

## 0.8.0

### New

- **Audio passthrough: surround sound from your amplifier.** Turn it on in the menu, and Jellyfin sends Dolby and DTS sound to the amplifier as it is, so the amplifier decodes it. It is off at first. If Windows or the amplifier refuses the sound, the video plays with normal sound. While it is in use, set the volume on the amplifier, and other programs make no sound.

### Changed

- **Jellyfin opens faster.** Pages, pictures and search wait less, because the app keeps its connection to the server open and no longer starts another program for every request.

## 0.7.0

### New

- **Jellyfin: speed.** *Speed* on the control bar, from 0.25× to 3×, as in YouTube. It is kept for the next episode, and goes back to normal when you leave the video.
- **The home screen goes dark** after 5 minutes without a button, with a small clock that moves every minute. The next button only wakes it. *Dim when idle* in the menu changes it to 15 minutes or off. It never happens during a video or a game.
- **Match frame rate** in the menu, off at first. The screen changes its refresh rate to fit the video, for example 24 Hz for a film, and goes back after it. The screen can be black for a moment when it changes. For YouTube and Jellyfin.

### Changed

- Videos move more evenly, because the pictures now follow the screen.

### Fixed

- Subtitles only moved above the control bar from the next line on. Now the line on the screen moves too.

## 0.6.0

### New

- **Subtitles: size and delay.** Open *Subtitles* on the control bar, in YouTube or Jellyfin. *Size* and *Delay* are above the tracks, and Left and Right change them. The size is kept, the delay is only for the video that plays.
- **Hungarian accents** on the on-screen keyboard. Hold OK on a letter with a dot, for example *o* for ó, ö and ő.

### Changed

- The app runs only once. Starting it again brings the running one to the front.
- The menu opens on *Start with Windows*, and *Exit BeaverTV* moved below *Shut down*, so pressing OK by accident no longer closes the app.
- yt-dlp and Deno are only used when the download has the checksum that its makers published. The app now also looks for a newer Deno, once a week.
- Pictures from YouTube and Jellyfin no longer fill the disk. At the start, the ones not shown for the longest time are deleted above 500 MB.

### Fixed

- Jellyfin: the control bar covered the subtitles. Now they move above it.

## 0.5.0

### New

- **Jellyfin: collections.** A collection has its own page with everything in it, the oldest first. *Play* starts the first film you have not watched yet. *Mark as watched* and *Favorite* work for the whole collection.
- **Jellyfin: Collections** is a tab of its own when the server has that library.
- **Jellyfin: Search.** Find films, series, collections and episodes by name. It looks while you type, and accents are not needed.

### Fixed

- Jellyfin: when the server groups films into collections, they showed up among the films, but could only be marked as watched. Now they open.

## 0.4.0

### New

- **Updates:** the app looks for a new version at the start and every 10 minutes. When there is one, a yellow dot shows beside **Menu** on the home screen, and the menu has the update ready to install. Nothing is downloaded until you press OK, and nothing pops up over a video or a game. *Check for updates* still works by hand.

### Changed

- When the download of an update fails, the update stays in the menu, so it can be tried again.

## 0.3.0

TV kliens is now called **BeaverTV**. To update, open the new installer. It replaces TV kliens and keeps the desktop icon and *Start with Windows* as they were. Sign-ins and settings stay.

### New

- **Menu** on the home screen: press the menu button of the remote (Menu on a controller, F2 on a keyboard), or go up to the word *Menu* beside the clock.
- **Exit BeaverTV** closes the app. **Sleep** and **Shut down** are for the whole PC. Shutting down asks first.
- **Start with Windows** can be turned on and off in the app.
- **Open at start:** begin on the home screen, or right in YouTube, Jellyfin or Moonlight.
- **Check for updates** finds a new version, downloads it, checks the file and opens the installer.

### Changed

- The new name is everywhere: in the app, the installer, the folders, on a linked phone and in the device list of the Jellyfin server.
- The settings and the log moved to `%APPDATA%\BeaverTV` and `%LOCALAPPDATA%\BeaverTV`. The app moves them at the first start.
- The environment variables are now `BEAVERTV_RENDERER` and `BEAVERTV_MOONLIGHT`.

## 0.2.0

### New

- **Jellyfin:** the page of a film, episode or series shows genres, director, cast and *More like this*.
- **Jellyfin:** mark films, episodes and whole series as watched or unwatched, and add them to your favorites.
- **Logos:** YouTube, Jellyfin and Moonlight show their real logos everywhere in the app.

### Changed

- **Jellyfin:** Home and the libraries are tabs now, like in YouTube. Up from the first row, or Back, goes to the tab bar. Down goes back to the same card. Opened tabs keep their place.
- The tiles on the home screen are darker, so the logos stand out.

### Fixed

- The mouse pointer no longer shows in the app's window: not at the start, not on the screens and not over a video. Clicks still work.
- YouTube and Jellyfin: the picture behind the screen fades out smoothly when nothing is selected. It used to vanish at once. It also no longer jumps when the selection changes quickly.
- Jellyfin: OK on a film in *Latest in* on Home opens its page. It could start the film before.
- Jellyfin: a series that cannot be loaded says so, and can be tried again.

## 0.1.0

The first release with an installer.

### New

- **Installer:** one file with everything in it, including the video player mpv.
- **YouTube:** *Continue watching* on the home page.
- **YouTube:** the watch history is synced with your account in both directions. It can be turned off in Settings.
- **YouTube:** *Refresh* next to Home brings other recommendations.
- **SponsorBlock:** choose between *Auto skip* and *Manual skip*, which shows a button and skips when you press OK.
- **Jellyfin:** skip intros, recaps and commercials, with a button or by itself. The server needs markers for them, for example from the Intro Skipper plugin.
- **Jellyfin:** the subtitle and audio language you pick is remembered.
- **Log:** `%LOCALAPPDATA%\tv-kliens\logs\tv-kliens.log` helps to find out what went wrong. Sign-in tokens are left out.

### Changed

- Sign-ins are encrypted by Windows. Older ones are converted at the first start.
- The quality and subtitles you pick in the YouTube player are kept for the next video.
- Messages say what is wrong when there is no internet, or the Jellyfin server or gaming PC does not answer.
- yt-dlp also updates itself while the app is running, and when a video does not open.

### Fixed

- Changing the quality of a YouTube video keeps your place. The old quality plays on until the new one is ready, and stays if the new one does not work.
- A YouTube video that gets stuck is loaded again from the same place, in a lower quality if needed.
- When the player crashes, the video goes on in a new one.
