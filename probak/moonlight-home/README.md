# Moonlight és Home gomb próba

Ez a kis program két dolgot próbál ki a valódi gépen:

1. Elindul-e a Moonlight külön programként, parancsból.
2. Futó stream közben visszahoz-e a Home gomb a kezdőlapra.

Önálló próba. Nem a végleges app része.

## Mi kell hozzá

- A markpc gép, rajta a Moonlight. A parancsokat a 6.2.0 verzió forráskódjában ellenőriztem.
- Egy másik gép, amin fut a Sunshine, ugyanazon a hálózaton.
- A két gép legyen már párosítva. Ha nincs, nyisd meg a Moonlightot, és párosítsd ott.
- Távirányító Home gombbal. Ha nincs, a billentyűzet Home gombja is jó.

## Lépések

Tedd a `moonlight-home-proba.exe` fájlt egy üres mappába. Nyiss ott egy PowerShell ablakot.

A program nincs aláírva, ezért a Windows figyelmeztethet. Ez a parancs feloldja:

```powershell
Unblock-File .\moonlight-home-proba.exe
```

### 1. A játékok listája

Írd be a Sunshine gép nevét vagy IP címét a `GEPNEV` helyére.

```powershell
$ml = "C:\Program Files\Moonlight Game Streaming\Moonlight.exe"
& $ml list GEPNEV
```

Jó, ha látod a játékok nevét. A Sunshine alapból ad egy `Desktop` nevűt.

### 2. A Home gomb kódja

```powershell
.\moonlight-home-proba.exe billentyuk
```

Nyomd meg a Home gombot. Az Esc kilép.

- `0xAC (browser_home)`: ez az alap, nincs teendő.
- `0x24 (home)`: a következő parancsok végére írd oda: `--home home`
- Más kód: írd oda a kódot, például `--home 0xB4`
- Semmi: a gomb nem billentyűként jön. Írd meg nekem.

### 3. Indítás és visszatérés

```powershell
.\moonlight-home-proba.exe indit GEPNEV "Desktop"
```

1. Megjelenik egy sötét képernyő egy Moonlight csempével.
2. Nyomj Entert vagy OK-t. Várd meg, amíg látod a másik gép képét.
3. Nyomj meg pár betűt, hogy lásd, a gombok átmennek.
4. Nyomd meg a Home gombot. A sötét képernyőnek kell visszajönnie.
5. Ismételd meg ötször. Egyszer nyomj Home gombot már a kapcsolódás alatt is.
6. A sötét képernyőn az Esc kilép.

Ha a Home gomb nem működik, a Ctrl+Alt+Shift+Q leállítja a streamet.

### 4. Két további beállítás

```powershell
.\moonlight-home-proba.exe indit GEPNEV "Desktop" --display-mode fullscreen
.\moonlight-home-proba.exe indit GEPNEV "Desktop" --capture always
```

Az első valódi teljes képernyőt használ. A másodiknál a Moonlight a rendszergombokat is elkéri.

A `naplo.txt` minden indításkor újraíródik. Nevezd át, mielőtt a következőt futtatod.

## Mit küldj vissza

- A három `naplo.txt` fájlt. A gép és a játék neve nincs benne.
- A 2. lépésben kapott kódot.
- Láttad-e a képet, és villant-e be az asztal visszatéréskor.
- Kinyílt-e a böngésző bármelyik gépen a Home gombra. Nem szabad kinyílnia.

A `moonlight-naplo.txt` a Moonlight saját naplója, és benne lehet a gép neve vagy címe. Ezt csak hiba esetén nézd meg.

## Hogyan működik

- A program alacsony szintű billentyűfigyelőt használ (`WH_KEYBOARD_LL`). Csak a Home gombot nyeli el.
- Home gombra előbb előtérbe hozza a saját ablakát, aztán `WM_CLOSE` üzenettel leállítja a Moonlightot.
- Ha a Moonlight 10 másodperc alatt nem áll le, kényszerítve állítja le.
- A játék a másik gépen tovább fut, így folytatható. A `--quit-after` ezt is bezárja.

## Mi lett tesztelve

Felhős Linux gépen, Wine 9 alatt, a Moonlight helyett egy utánzó programmal:

- Indítás a várt parancssorral, szóközös játéknévvel is.
- Home gomb futó program alatt, kétszer egymás után. A gomb nem jutott el az utánzó programhoz.
- Más billentyű átmegy.
- Home gomb már az ablak megjelenése előtt.
- Le nem álló program kényszerített leállítása.
- Magától kilépő program.

## Mi nincs tesztelve

- Valódi Windows.
- Valódi Moonlight és Sunshine, valódi stream.
- Valódi távirányító.
- Az előtérbe hozás Windowson. Ott szigorúbbak a szabályok, mint Wine alatt.
- Valódi teljes képernyős mód és a `--capture always`.
- Kontroller Home gombja. Az nem billentyű, ezt a program nem figyeli.

## Fordítás

Windowson: `cargo build --release`

Linuxon: `cargo build --release --target x86_64-pc-windows-gnu`, ehhez a `gcc-mingw-w64-x86-64` csomag kell.
