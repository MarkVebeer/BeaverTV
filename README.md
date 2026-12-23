# tv-kliens

Teljes képernyős Windows app, amitől a PC TV boxként működik. Három része van: YouTube, Jellyfin és Moonlight. Távirányítóval vagy kontrollerrel kezeled, egér nem kell hozzá. Rustban készül.

**Állapot: fejlesztés alatt.** Mindhárom rész be van kötve. A Moonlight valódi streammel még nincs kipróbálva.

| Rész | Hol tart |
|---|---|
| Kezdőlap és irányítás | Kész |
| mpv lejátszó | Kész |
| YouTube | Bekötve: belépés, listák, keresés, lejátszás, SponsorBlock |
| Jellyfin | Bekötve: belépés, könyvtárak, lejátszás, folytatás, következő rész |
| Moonlight | Bekötve: gép hozzáadása, párosítás, játékok, indítás, bezárás, képbeállítások. Valódi streammel még nincs kipróbálva |
| Telepítő | Még nincs |

## Indítás

Windows 10 vagy 11 kell hozzá, a [Rust](https://rustup.rs), a Visual Studio C++ Build Tools és az [mpv](https://mpv.io) 0.39 vagy újabb a PATH-on.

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
| OK | Enter, Space, bal kattintás | A |
| Back | Escape, Backspace, Browser Back, jobb kattintás | B |
| Home | Home, Browser Home, Alt+Home | View, Xbox gomb |
| Menü a kijelölt elemhez | OK nyomva tartva, menü billentyű, F2 | A nyomva tartva, Menu |

Egy gombnyomás egy lépés. A Back arra a csempére visz vissza, ahol voltál. A Home bárhonnan a kezdőlapra visz.

## YouTube

1. Nyisd meg a YouTube csempét, és válaszd a jobb felső Sign in gombot.
2. Az app egy kódot mutat. Írd be a telefonodon a `google.com/device` oldalon.
3. Az app magától belép. A jelszavadat nem látja és nem kéri.

Kijelentkezés: Settings, Accounts, majd tartsd nyomva az OK gombot a fiókodon.

Az első indítás letölti a yt-dlp és a Deno programot ide: `%LOCALAPPDATA%\cattube\data`. A videókhoz mindkettő kell. Az app naponta megnézi, van-e újabb yt-dlp.

Telefonról is választhatsz videót: Settings, Link a phone. Írd be a kódot a telefonod YouTube appjában, a Settings, Watch on TV, Link with TV code alatt. Utána a telefonon választott videó a TV-n indul. Az app addig fogad videót, amíg fut.

## Jellyfin

1. Nyisd meg a Jellyfin csempét. Az app megkeresi a szervert a hálózaton. Ha nem találja, válaszd az Add a server gombot, és írd be a címét, például `192.168.1.10:8096`.
2. Az app egy hatjegyű kódot mutat. Nyisd meg a Jellyfint a telefonodon vagy a böngészőben, ahol már be vagy lépve. Menj a Settings, Quick Connect részre, és írd be a kódot. Az app magától belép.
3. Jelszóval is beléphetsz a Use a password gombbal. Ha a szerveren ki van kapcsolva a Quick Connect, az app rögtön a jelszót kéri.
4. Az app legközelebb magától belép. A jelszót nem tárolja, csak a szervertől kapott tokent.

Az app elküldi a szervernek, hol tartasz, így más eszközön is folytathatod a videót. A stáblistánál felajánlja a következő részt. Ezt a Settings alatt állíthatod.

A fiókok helye: `%APPDATA%\catfyn`.

## Moonlight

Kell hozzá a [Moonlight](https://moonlight-stream.org) 6.2 ezen a gépen, és Sunshine vagy Apollo a játékos gépen. A Moonlight saját ablakát nem kell megnyitnod.

1. Nyisd meg a Moonlight csempét, válaszd az Add a PC gombot, és írd be a gép címét.
2. Az app egy négyjegyű kódot mutat, és kiírja, melyik oldalon kell beírni. A párosítás után a gép játékai megjelennek.
3. OK a játékon: elindul. A Home gomb leállítja a streamet, és a kezdőlapra visz. A játék a másik gépen tovább fut.
4. A futó játékon Running felirat van. Az OK gombbal folytathatod vagy bezárhatod.

Az app 5 másodpercenként megkérdezi, mi fut a gépeken, és percenként a játékok listáját. A Picture settings alatt a felbontást, a képkockaszámot, a bitrátát és a HDR-t állíthatod. Ezek helye: `%APPDATA%\tv-kliens\moonlight.conf`.

## Hogyan épül fel

```
tv-kliens/
├── crates/
│   ├── tv-app/         az app: ablak, kezdőlap, navigáció
│   ├── tv-ui/          közös kinézet: rajzfelület, elemek, ikonok, animációk
│   ├── tv-input/       gombokból műveletek, távirányítóhoz és kontrollerhez
│   ├── tv-player/      egy folyamatosan futó mpv vezérlése
│   ├── tv-platform/    Windows segédek: mappák, privát fájlok, programok, ablakok, Home gomb, 16:9 videóablak
│   ├── cattube-core/   YouTube motor (CatTube)
│   └── catfyn-core/    Jellyfin motor (Catfyn)
├── assets/             az eredeti appok mpv vezérlősávja és gombkiosztása
└── probak/
    └── moonlight-home/ önálló próba: Moonlight indítása és a Home gomb
```

- Minden rész a `tv-app` egy modulja, és a `section.rs` `Section` felületén kapcsolódik a kezdőlaphoz. A YouTube kódja a `tv-app/src/youtube`, a Jellyfiné a `tv-app/src/jellyfin`, a Moonlighté a `tv-app/src/moonlight` mappában van.
- A YouTube-nak és a Jellyfinnek saját mpv folyamata van, és a videó az app ablakában megy. Ezt a `tv-app/src/playback.rs` intézi.
- A két motor a `tv-platform` crate-en keresztül éri el a Windowst.
- Az mpv-t csak a `tv-player` vezérli. A motorok az mpv indítási kapcsolóit állítják össze.
- A Moonlight külön programként fut. Az app parancsokkal vezérli (`list`, `pair`, `stream`, `quit`), a párosított gépeket a Moonlight beállításaiból olvassa.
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

A YouTube az igazi oldallal is tesztelhető. Belépés nem kell hozzá, és egy kis videóablak megnyílik:

```
cargo test -p tv-app live -- --ignored
```

A Moonlight indítása és a Home gomb egy utánzó programmal tesztelhető. Ablakokat nyit, és megnyomja a Home gombot:

```
cargo test -p tv-app stream_test::home -- --ignored
```

Másik Moonlight programot a `TV_KLIENS_MOONLIGHT` környezeti változóval adhatsz meg.

### Ismert hiányok

- Párosított gépet az app nem tud törölni, mert a Moonlightnak nincs rá parancsa.
- Stream alatt a kontroller Home gombja nem az appnak szól. Ott a Moonlight saját kombinációja lép ki: Start, Select, L1 és R1 együtt.
- A képernyő-billentyűzeten nincsenek magyar ékezetes betűk. Igazi billentyűzettel beírhatók.
- A `catfyn-osd.lua` hangerőpanelje a CatosTV rendszeré, az appban nem jelenik meg.
- A bejelentkezési tokenek titkosítás nélkül, a felhasználói mappában vannak.
- Az app képe mindig 16:9. Szélesebb kijelzőn (például 21:9) középen van, kétoldalt fekete sávval, videó közben is.
- Az Xbox gombot a Windows elveheti az apptól.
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
