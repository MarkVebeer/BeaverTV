# tv-kliens

Windows TV kliens Rustban: YouTube, Jellyfin és Moonlight egy appban. Fejlesztés alatt.

## Felépítés

| Mappa | Mi ez |
|---|---|
| `crates/cattube-core` | YouTube motor, a CatTube 1.0.6 kódjából |
| `crates/catfyn-core` | Jellyfin motor, a Catfyn 1.0.5 kódjából |
| `crates/tv-platform` | A Windows és a Linux eltérései egy helyen |
| `crates/tv-input` | Közös bemenetkezelés távirányítóhoz és kontrollerhez |
| `crates/tv-app` | A teljes képernyős app: kezdőlap, három rész, egyelőre próbaadatokkal |
| `assets` | A két eredeti app mpv vezérlősávja és gombkiosztása |

## Fordítás és teszt

```
cargo build --workspace
cargo test --workspace
```

Az app indítása: `cargo run -p tv-app`. Ha a wgpu nem indul el, az app OpenGL-re vált. Kézzel: `TV_KLIENS_RENDERER=glow`. Linuxon a kontrollerhez kell a `libudev-dev` csomag.

Linuxról Windowsra: `rustup target add x86_64-pc-windows-gnu`, a `gcc-mingw-w64-x86-64` csomag, majd `cargo build --workspace --target x86_64-pc-windows-gnu`.

## Irányítás

| Művelet | Távirányító, billentyűzet | Kontroller |
|---|---|---|
| Mozgás | nyilak | D-pad, bal kar |
| OK | Enter, Space | A |
| Back | Escape, Backspace, Browser Back | B |
| Home | Home | View, Xbox gomb |

A távirányító típusa még nem ismert, a gombkódok feltételezések. Ha a Home gomb Browser Home kódot küld, az app ablaka még nem látja. Az Xbox gombot a Windows elveheti az apptól.

## Ami Windowson még hiányzik

- Az mpv vezérlése. A `tv-platform` `IpcStream` típusa Windowson minden csatlakozásra hibát ad, amíg el nem készül a named pipe.
- A `cattube-osd.lua` pozíciómentése. Az `os.rename` Windowson nem írja felül a meglévő fájlt.
- A `catostv-ctl` hívások a két Lua fájlban.

## Plex

A Catfyn Plex kódja benne van, de ki van kapcsolva: az "Add a server" képernyőn nem választható. Visszakapcsolás: `--features catfyn-core/plex`.

## Források és licencek

Mindkét motor szerzője coderastic, a licencük MIT. A `tv-input` és a `tv-app` is tartalmaz részeket a CatTube-ból. Az Inter betűtípus licence SIL OFL. A licencszöveg a crate-ek mappájában van, és az `assets` fájljaira is érvényes.

- [CatTube](https://github.com/coderastic/CatTube) 1.0.6, commit `9828d24`
- [Catfyn](https://github.com/coderastic/Catfyn) 1.0.5, commit `d64354e`
