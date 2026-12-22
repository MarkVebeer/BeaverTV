# tv-kliens

Windows TV kliens Rustban: YouTube, Jellyfin és Moonlight egy appban. Fejlesztés alatt.

## Felépítés

| Mappa | Mi ez |
|---|---|
| `crates/cattube-core` | YouTube motor, a CatTube 1.0.6 kódjából |
| `crates/catfyn-core` | Jellyfin motor, a Catfyn 1.0.5 kódjából |
| `crates/tv-platform` | A Windows és a Linux eltérései egy helyen |
| `assets` | A két eredeti app mpv vezérlősávja és gombkiosztása |

## Fordítás és teszt

```
cargo build --workspace
cargo test --workspace
```

Linuxról Windowsra: `rustup target add x86_64-pc-windows-gnu`, a `gcc-mingw-w64-x86-64` csomag, majd `cargo build --workspace --target x86_64-pc-windows-gnu`.

## Ami Windowson még hiányzik

- Az mpv vezérlése. A `tv-platform` `IpcStream` típusa Windowson minden csatlakozásra hibát ad, amíg el nem készül a named pipe.
- A `cattube-osd.lua` pozíciómentése. Az `os.rename` Windowson nem írja felül a meglévő fájlt.
- A `catostv-ctl` hívások a két Lua fájlban.

## Plex

A Catfyn Plex kódja benne van, de ki van kapcsolva: az "Add a server" képernyőn nem választható. Visszakapcsolás: `--features catfyn-core/plex`.

## Források és licencek

Mindkét motor szerzője coderastic, a licencük MIT. A licencszöveg a crate-ek mappájában van, és az `assets` fájljaira is érvényes.

- [CatTube](https://github.com/coderastic/CatTube) 1.0.6, commit `9828d24`
- [Catfyn](https://github.com/coderastic/Catfyn) 1.0.5, commit `d64354e`
