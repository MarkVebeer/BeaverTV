# Development

How BeaverTV is built, tested and released. What the app does is in the [README](../README.md).

## Build from source

You need [Rust](https://rustup.rs) 1.95 or newer, the [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with the C++ workload, and [mpv](https://mpv.io/installation/) 0.39 or newer on your `PATH` or in a folder named `mpv` next to `BeaverTV.exe`.

```powershell
git clone https://github.com/MarkVebeer/beavertv
cd beavertv
cargo run --release -p tv-app
```

## Architecture

The app is a Cargo workspace. Each section is a module of `tv-app` behind one small `Section` trait, on top of shared crates for drawing, input and playback.

```mermaid
flowchart TD
    app["tv-app<br/>window, home screen, sections"]
    app --> ui["tv-ui<br/>drawing, animations"]
    app --> input["tv-input<br/>buttons to actions"]
    app --> yt["cattube-core<br/>YouTube engine"]
    app --> jf["catfyn-core<br/>Jellyfin engine"]
    app --> player["tv-player<br/>mpv control"]
    app -. "command line" .-> ml(["Moonlight"])
    player -. "named pipe" .-> mpv(["mpv"])
```

| Path | What is in it |
|---|---|
| [`crates/tv-app`](../crates/tv-app) | The app: window, home screen, navigation and the three sections |
| [`crates/tv-ui`](../crates/tv-ui) | The shared look: canvas, widgets, icons, animations |
| [`crates/tv-input`](../crates/tv-input) | Turns keys and buttons into actions, and the on-screen keyboard |
| [`crates/tv-player`](../crates/tv-player) | Controls an mpv process that keeps running between videos |
| [`crates/tv-platform`](../crates/tv-platform) | Windows helpers: folders, processes, the Home button, the video window, the refresh rate, sleep and shutdown. `cargo run -p tv-platform --example keys` shows which code a remote's button sends |
| [`crates/cattube-core`](../crates/cattube-core) | YouTube engine, from CatTube |
| [`crates/catfyn-core`](../crates/catfyn-core) | Jellyfin engine, from Catfyn |
| [`crates/tv-core`](../crates/tv-core) | What the two engines share |
| [`assets`](../assets) | Control bars and shaders for mpv |
| [`docs/remote`](remote) | The page of the phone remote. The app has it inside and gives it to phones; GitHub Pages serves the same files for Android |
| [`installer`](../installer) | The installer and what goes into it |
| [`tools`](../tools) | Scripts for pictures and icons, and for running the app with made-up films |
| [`docs/project`](project) | The memory of the project: plan, decisions and what was learned, by subject |

- YouTube and Jellyfin each have their own mpv process. It waits between videos, so the next one doesn't have to start a program.
- mpv and Moonlight are separate programs. Their code is not in this repository.
- The engines can be tested without a window or a network.
- The phone remote is a small web server inside the app, `crates/tv-app/src/remote`. The table at the top of `server.rs` lists what a phone can ask for.

### GitHub Pages

Android installs the phone remote from `https://markvebeer.github.io/BeaverTV/remote/`. For that, **Settings › Pages** of the repository has to be on: branch `main`, folder `/docs`. While it is off, the page on the phone offers only a shortcut.

## Tests

```powershell
cargo build --workspace
cargo test --workspace
```

GitHub Actions builds and tests every push to `main` on Windows, and runs the player tests with the mpv of the installer. `check.ps1` does the same on your own PC.

Some tests need more than the source code, so they only run when asked for:

| Command | What it needs |
|---|---|
| `cargo test -p tv-player -- --ignored` | mpv and a desktop |
| `cargo test -p tv-app stress -- --ignored` | mpv. Quality changes, broken streams and a crash with a stand-in for YouTube, and a Jellyfin server that points elsewhere |
| `cargo test -p tv-app upscaling -- --ignored` | mpv, and a graphics card with Vulkan. Nothing shows on the screen |
| `cargo test -p tv-app live -- --ignored` | Internet and mpv. Uses the real YouTube without signing in, and opens a small video window |
| `cargo test -p tv-app jellyfin_demo -- --ignored` | Internet and mpv. Changes the quality on Jellyfin's public demo server |
| `cargo test -p tv-app with_account -- --ignored --nocapture` | A YouTube account signed in to the app. Puts one video into its watch history |
| `cargo test -p tv-platform rate -- --ignored` | A screen with more than one refresh rate. It is black for a moment |
| `cargo test -p tv-app stream_test::home -- --ignored` | A desktop. Opens windows and presses the Home button, with a stand-in for Moonlight |

## Releases

Set the new version in `crates/tv-app/Cargo.toml`, run a build so `Cargo.lock` follows, write what changed and what was fixed into [`CHANGELOG.md`](../CHANGELOG.md), and push. Without that text there is no release. Then open **Actions › Release › Run workflow** on GitHub and tick **Publish it as a release**, or push a tag with the same version (`v1.0.0`). GitHub builds the installer, tries it and publishes it. `installer\build.ps1` builds it on your own PC. It also needs Python and [NSIS](https://nsis.sourceforge.io).
