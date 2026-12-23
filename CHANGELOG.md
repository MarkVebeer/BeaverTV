# Changes

Every release has a section here, with **New**, **Changed** and **Fixed** as needed. The text goes into the release on GitHub, and there is no release without it.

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
