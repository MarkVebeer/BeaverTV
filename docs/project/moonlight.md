# Moonlight

The code is in `crates/tv-app/src/moonlight`.

## Decisions

- **Everything works in the app:** adding a PC, pairing, the games, the running one, closing it. Moonlight's own window never has to open.
- **Moonlight stays a separate program** that the app runs with commands (`list`, `pair --pin`, `stream`, `quit`, tested with 6.2.0). Its code is not part of ours.
- **Home ends the stream**, and the game goes on running on the other PC. Back goes to the game.
- The PCs come from Moonlight's keys in the registry, the running game from the PC's address `/serverinfo`.

## Learned

- A `srvcert` in the registry does not prove that a PC is paired (2026-12-22).
- Moonlight has no command to remove a PC, so the app cannot do it either (2026-12-22).
- During a stream, the Home button of a controller does not reach the app. Start, Select, L1 and R1 together end it, which is Moonlight's own shortcut (2026-12-22).
