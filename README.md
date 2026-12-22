# tv-kliens

Windows TV kliens Rustban: YouTube, Jellyfin és Moonlight egy appban. Fejlesztés alatt.

## Felépítés

| Mappa | Mi ez |
|---|---|
| `crates/cattube-core` | YouTube motor, a CatTube 1.0.6 kódjából |
| `crates/catfyn-core` | Jellyfin motor, a Catfyn 1.0.5 kódjából |
| `crates/tv-platform` | A Windows és a Linux eltérései egy helyen |
| `crates/tv-player` | Egy folyamatosan futó mpv vezérlése, Windowson named pipe-on. [Leírás](crates/tv-player/README.md) |
| `assets` | A két eredeti app mpv vezérlősávja és gombkiosztása |

## Fordítás és teszt

```
cargo build --workspace
cargo test --workspace
```

Linuxról Windowsra: `rustup target add x86_64-pc-windows-gnu`, a `gcc-mingw-w64-x86-64` csomag, majd `cargo build --workspace --target x86_64-pc-windows-gnu`.

## Ami Windowson még hiányzik

- A két motor átállítása a `tv-player` lejátszóra. A `tv-platform` `IpcStream` típusa Windowson addig minden csatlakozásra hibát ad.
- A `cattube-osd.lua` pozíciómentése. Az `os.rename` Windowson nem írja felül a meglévő fájlt.
- A `catostv-ctl` hívások a két Lua fájlban.

## Plex

A Catfyn Plex kódja benne van, de ki van kapcsolva: az "Add a server" képernyőn nem választható. Visszakapcsolás: `--features catfyn-core/plex`.

## Források és licencek

Mindkét motor szerzője coderastic, a licencük MIT. A licencszöveg a crate-ek mappájában van, és az `assets` fájljaira is érvényes.

- [CatTube](https://github.com/coderastic/CatTube) 1.0.6, commit `9828d24`
- [Catfyn](https://github.com/coderastic/Catfyn) 1.0.5, commit `d64354e`

A `tv-player` JSON kódja a CatTube-ból való. Az mpv külön program, a mellékelés feltételei a [tv-player leírásában](crates/tv-player/README.md) vannak.
