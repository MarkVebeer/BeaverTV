# tv-player

Egy mpv folyamatot indít az app elején, és azt használja minden videóhoz. Az appban a YouTube és a Jellyfin külön `Player` példányt kap, mert az mpv nem tud szkriptet eltávolítani. Két videó között az mpv ablak nélkül vár.

```rust
let mut player = Player::new(Config::default());
player.start()?;                                  // az app indulásakor, háttérszálon
let id = player.play(Media::File(path), &PlayOptions { start: 90.0, ..PlayOptions::default() })?;
while let Some(event) = player.poll_event() { /* Loaded, Ended, Back, Home, ... */ }
player.stop()?;                                   // az mpv tovább fut
```

- A `play` hívás előző `stop` nélkül is lecseréli a videót.
- Az `Ended` esemény megadja az utolsó pozíciót, ebből lehet folytatni.
- Ha az mpv leáll, a következő `play` újraindítja.
- Ha az app összeomlik, a Windows az mpv-t is bezárja (Job Object).
- A `PlayOptions::options` csak arra az egy videóra érvényes mpv beállításokat tartalmazza.
- A `PlayOptions::subtitles` külön feliratfájljai a videó indulása után töltődnek be, egymástól függetlenül. Így egy elérhetetlen cím nem tartja fel a videót. A `select` mondja meg, melyik kapcsoljon be, mert az mpv nyelv szerinti választása (`slang`) ezeket nem látja.
- Az mpv-ben futó szkriptek üzenetei `Event::Message` eseményként érkeznek.
- A `Config::window` egy ablak azonosítója (`HWND`). Ha meg van adva, a videó abban az ablakban jelenik meg. A billentyűzet ilyenkor az ablaké marad, a gombokat a `keypress` paranccsal kell továbbadni.
- A `Config::waker` minden esemény után lefut. Egui alatt ide való a `request_repaint`.

## Gombok videó közben

| Gomb | Mit csinál |
|---|---|
| Left, Right | 10 másodperc vissza, előre. Nyomva tartva ismétel |
| OK (Enter), Space, Play/Pause | Szünet és folytatás. Nyomva tartva is egyszer számít |
| Back (Esc, Backspace, Browser Back), Stop, ablak bezárása | `Event::Back` az appnak |
| Home, Browser Home | `Event::Home` az appnak |

## Kipróbálás

```
cargo run -p tv-player --example play -- elso.mkv masodik.mp4
cargo test -p tv-player -- --ignored
```

A keresés sorrendje: `mpv` mappa a program mellett, majd a PATH. A példa és a tesztek a `TV_PLAYER_MPV` változóból is elfogadnak egy mpv útvonalat.

## Feltételezések

- Az mpv 0.39 vagy újabb. A régebbi nem ismeri a `--media-controls` kapcsolót, és nem indul el.
- Várakozás közben az mpv-nek nincs ablaka (`--force-window=no`), így az app látszik. Beágyazva is csak videó közben van gyerekablaka.
- A felhasználó saját mpv beállításai nem számítanak (`--no-config`).
- A Back és a Home jelentéséről az app dönt, nem az mpv.
- A YouTube yt-dlp beállításait és a két vezérlősávot a `tv-app` adja át, az `extra_args` és a `PlayOptions::options` mezőben.

## Az mpv mellékelése

Az mpv külön program, külön folyamatban fut, és csak a named pipe köti össze az appal. A GPL ezt "aggregate" esetnek nevezi, így az app MIT licence maradhat. Ez a mi értelmezésünk, nem jogi tanács.

- Az mpv alapból GPLv2 vagy újabb licencű ([Copyright](https://github.com/mpv-player/mpv/blob/master/Copyright)).
- Az mpv.io által ajánlott shinchiro build az FFmpeg-et `--enable-gpl --enable-version3` kapcsolókkal fordítja ([ffmpeg.cmake](https://github.com/shinchiro/mpv-winbuild-cmake/blob/master/packages/ffmpeg.cmake)). Az egész csomagra ezért a GPLv3 vonatkozik.

Ha a telepítőbe bekerül, ezek kellenek:

1. Az mpv maradjon külön, változatlan fájl, a saját licencszövegeivel (GPLv3 és az mpv `Copyright` fájlja).
2. Az app licencoldala nevezze meg az mpv-t, a pontos verziót és a licencet.
3. A letöltés mellett legyen elérhető a hozzá tartozó teljes forrás: mpv, FFmpeg, a többi könyvtár és a build szkriptek, pont abban a verzióban. A GPLv3 6d pontja más szerverre mutató linket is enged, de nekünk kell gondoskodnunk róla, hogy a forrás elérhető maradjon. Biztosabb saját másolatot feltölteni.
4. Az app feltételei nem tilthatják az mpv cseréjét vagy módosítását.

Ha az app az első indításkor a készítő oldaláról tölti le az mpv-t, akkor nem mi terjesztjük. Saját használatra egyik pont sem kell.
