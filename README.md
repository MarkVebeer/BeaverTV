# tv-kliens

Teljes képernyős Windows app, amitől a PC TV boxként működik. Három része van: YouTube, Jellyfin és Moonlight. Távirányítóval vagy kontrollerrel kezeled, egér nem kell hozzá. Rustban készül.

**Állapot: fejlesztés alatt.** A kezdőlap és az irányítás megy, de a három rész még próbaadatokat mutat. Videót az appból még nem tudsz indítani.

| Rész | Hol tart |
|---|---|
| Kezdőlap és irányítás | Kész, próbaadatokkal |
| mpv lejátszó | Kész, még nincs bekötve az appba |
| YouTube és Jellyfin motor | Lefordul Windowsra, még nincs bekötve az appba |
| Moonlight | Külön próbaprogram, valódi streammel még nincs kipróbálva |
| Telepítő | Még nincs |

## Indítás

Windows 10 vagy 11 kell hozzá, a [Rust](https://rustup.rs) és a Visual Studio C++ Build Tools.

```powershell
git clone https://github.com/MarkVebeer/tv-kliens
cd tv-kliens
cargo run --release -p tv-app
```

Az exe helye: `target\release\tv-kliens.exe`.

Ha a kép nem jelenik meg, kapcsolj OpenGL-re a `TV_KLIENS_RENDERER=glow` környezeti változóval. Az app hiba esetén magától is megpróbálja.

## Irányítás

| Művelet | Távirányító, billentyűzet | Kontroller |
|---|---|---|
| Mozgás | Nyilak | D-pad, bal kar |
| OK | Enter, Space | A |
| Back | Escape, Backspace, Browser Back | B |
| Home | Home | View, Xbox gomb |
| Menü a kijelölt elemhez | OK nyomva tartva, F2 | A nyomva tartva, Menu |

Egy gombnyomás egy lépés. A Back arra a csempére visz vissza, ahol voltál. A Home bárhonnan a kezdőlapra visz.

## Hogyan épül fel

```
tv-kliens/
├── crates/
│   ├── tv-app/         az app: ablak, kezdőlap, navigáció
│   ├── tv-ui/         közös kinézet: rajzfelület, elemek, ikonok, animációk
│   ├── tv-input/       gombokból műveletek, távirányítóhoz és kontrollerhez
│   ├── tv-player/      egy folyamatosan futó mpv vezérlése
│   ├── tv-platform/    Windows segédek: mappák, privát fájlok, programok
│   ├── cattube-core/   YouTube motor (CatTube)
│   └── catfyn-core/    Jellyfin motor (Catfyn)
├── assets/             az eredeti appok mpv vezérlősávja és gombkiosztása
└── probak/
    └── moonlight-home/ önálló próba: Moonlight indítása és a Home gomb
```

- Az app most a `tv-input` crate-et használja. A `tv-player` és a két motor bekötése a következő lépés.
- A két motor a `tv-platform` crate-en keresztül éri el a Windowst.
- Az mpv-t csak a `tv-player` vezérli. A motorok az mpv indítási kapcsolóit állítják össze.
- A motorok ablak és hálózat nélkül tesztelhetők.

További leírás: [tv-player](crates/tv-player/README.md), [Moonlight próba](probak/moonlight-home/README.md).

## Fejlesztés

```
cargo build --workspace
cargo test --workspace
```

A GitHub minden `main` ágra küldött változást lefordít és tesztel Windowson.

Ha telepítve van az mpv, a lejátszó valódi videóval is tesztelhető:

```
cargo test -p tv-player -- --ignored
```

### Ismert hiányok

- A `cattube-osd.lua` nem tudja felülírni a mentett pozíciót.
- A két Lua fájl a `catostv-ctl` programot hívja, ami csak a CatosTV rendszeren van.
- A bejelentkezési tokenek titkosítás nélkül, a felhasználói mappában vannak.
- A Browser Home gombot az app ablaka még nem látja. Az Xbox gombot a Windows elveheti az apptól.
- A Plex kódja benne van a Jellyfin motorban, de ki van kapcsolva. Bekapcsolás: `--features catfyn-core/plex`.

## Források és licencek

A két motor szerzője [coderastic](https://github.com/coderastic), a licencük MIT. A `tv-ui` a CatOS TV, a CatTube és a Catfyn felületéből készült. A `tv-input` és a `tv-player` is használ részeket a CatTube-ból. A Linuxos kódjukat kivettem, mert az app csak Windowsra készül. A licencszövegek a crate-ek mappájában és az `assets` mappában vannak.

| Forrás | Verzió | Licenc |
|---|---|---|
| [CatTube](https://github.com/coderastic/CatTube) | 1.0.6, `9828d24` | MIT |
| [Catfyn](https://github.com/coderastic/Catfyn) | 1.0.5, `d64354e` | MIT |
| [CatOS TV](https://github.com/CatosTV/CatOSTV) | 1.0.3.21 | MIT |
| [Inter](https://github.com/rsms/inter) betűtípus | | SIL OFL 1.1 |

Az mpv és a Moonlight külön program, a kódjuk nincs a repóban.
