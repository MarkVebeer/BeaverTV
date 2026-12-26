# Look and controls

The rules that every screen follows are in [plan.md](plan.md#rules-of-the-controls). The buttons for users are in the [README](../../README.md#controls).

## Decisions

- **It looks and moves like CatOS TV.** Parts for that are in `crates/tv-ui`, taken from CatOS TV, CatTube and Catfyn. A new screen follows these apps instead of a design of its own.
- **The selected item has a white frame and coloured light, and everything else is darker.** Before, one could not see from the sofa what was selected. Use `focus_ring`, `focus_pill`, `focus_lift` and `focus_sheen` from `tv-ui/src/widgets.rs`, never a frame of your own. Only a selected item is filled with full colour. The two control bars of mpv (`assets/*-osd.lua`) follow the same rule.
- **The original logos** of YouTube, Jellyfin and Moonlight, everywhere (`tv-ui/src/logos.rs`, sources in `tv-ui/assets/logos`).
- **The menu is hidden** on the home screen, behind the menu button or the word *Menu* beside the clock, so it is not in the way. It also has Exit.
- **The menu has tiles for what is changed often, and a page of its own has everything** (2026-12-26, chosen from three menus and two pages). On a tile OK takes the next value and the arrows only move. A new setting goes on the page, in a group and with one sentence (`menu/settings.rs`). It gets a tile only when it is changed often. YouTube, Jellyfin and Moonlight keep their own settings.
- **A new version shows as a yellow dot beside *Menu* and on *All settings*.** Nothing pops up. The app looks at the start and every 10 minutes.
- **The player's buttons** are solid white icons on round buttons, chosen from eight designs. The name of the selected one is below it. Both players have the same buttons in the same places, so a change to one goes into the other as well.
- **The selection slides between buttons that belong together** and jumps only over the wide gap in the middle of the bar. The tabs of the app slide the same way.
- At the end of a row the selection stops. It does not go around.
- The keyboard on the screen has Hungarian accents: hold OK on a letter.
- The app runs only once. A second start brings the first window to the front.
- Something new to look at is shown to the owner as a picture first, often as two or three designs to choose from. For something that moves, a GIF with before and after.

## Learned

- An air mouse is a keyboard and a mouse at once. A left click is OK, a right click is Back. Its buttons send Browser Home (`0xAC`), Browser Back (`0xA6`), the menu key (`0x5D`), Enter and arrows. `cargo run -p tv-platform --example keys` shows what another remote sends (2026-12-22).
- For one press of a media button Windows can send `WM_APPCOMMAND` and `WM_KEYDOWN`. `remote_keys.rs` makes one press out of the two (2026-12-22).
- Windows may keep the Xbox button for itself, so View is Home on a controller too (2026-12-22).
- An app that is started from the background does not come to the front. A test that presses buttons needs somebody at the PC, or a start from the desktop (2026-12-22).
