# Jellyfin

The code is in `crates/tv-app/src/jellyfin`. What is on the screen and what a button does is decided in `catfyn_core::fin`. The control bar is `assets/catfyn-osd.lua`. How Quality and the upscaler play is in [player.md](player.md).

## Decisions

- **Quick Connect comes first** after a server is picked, and the password is one button away. A server without Quick Connect goes straight to the password.
- **The password is never kept**, only the token, encrypted by Windows. The token goes to mpv through the pipe, never on a command line.
- **The tabs work like those of YouTube:** Up or Back goes to them, Down goes back.
- **Skipping intros** uses the markers of the server, or the names of chapters. *Manual skip* is the usual setting.
- The app remembers the language of sound and subtitles.
- Collections have a page of their own, and there is a tab for them.
- No music and no Plex. The code for Plex was removed on 2026-12-24. When accounts of an old Catfyn are read, those of Plex are left out.

## Learned

- With "group movies into collections" on, a server sends a `BoxSet` in place of the films. A search has to ask with `CollapseBoxSetItems=false` (2026-12-23).
- In Jellyfin 12.1 the old addresses `/Users/{id}/PlayedItems/…` are outdated. The app uses `/UserPlayedItems` and `/UserFavoriteItems` (2026-12-23).
- `PlaybackInfo` has a `DeliveryUrl` for subtitles only when the request has a `DeviceProfile`. Without it, the address of a subtitle file is `/Videos/{id}/{source id}/Subtitles/{index}/0/Stream.{srt|ass|ssa|vtt}` (inferred, 2026-12-24).
- Servers find names without their accents by themselves (2026-12-23).
- Pictures are asked for in the size in which they show, as JPEG. One poster was 4.2 MB before and is 65 KB now (2026-12-25).
