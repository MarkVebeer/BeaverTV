# Releases

The steps and the workflow are in [development.md](../development.md#releases). This is what goes with them.

## Rules

- **No release without the owner's yes to that version**, after they could try it. With the yes, Claude may start the release as well. The yes is used up by it.
- Every release has a text in [CHANGELOG.md](../../CHANGELOG.md): what is new, what changed, what was fixed. The release on GitHub takes it from there, and without it the workflow stops.
- **A new function raises the second number** (1.3.0), a release with only repairs the third (1.3.1).
- The installer is a plain `.exe`, not a zip.

## The way

1. Version in `crates/tv-app/Cargo.toml`, a build for `Cargo.lock`, the changelog, and the README when something new came.
2. `check.ps1` on the owner's PC, and a green **Build** on GitHub.
3. For a try before the release: run **Release** without the tick. The installer is then under *Artifacts* for a week.
4. After the yes: `gh workflow run release.yml --repo MarkVebeer/BeaverTV --ref main -f publish=true`. It takes 6 to 10 minutes.
5. Check that the release has the installer, the source of mpv and the text.

**To publish exactly the file that was tested** (done for 1.5.0): the publishing run builds again, so its file is another one. Take the installer of step 3 instead, try it, and put it with the source of mpv into `gh release create vX --draft --target COMMIT --notes-file …` (the text comes from `installer/notes.py`). Compare the `digest` of the files, then `gh release edit vX --draft=false --latest`. The new tag starts **Release** once more. That run stops at "is out already", which is right.

**Way back:** set the release before it as *Latest* and the bad one as a pre-release (`gh release edit`). The app then offers the bad one to nobody. Whoever has it opens the older installer over it: settings stay, tried with 1.4.1 over 1.5.0. The app itself never goes back, so a repair needs a higher number.

## Decisions

- Installed for one user, without administrator rights, in `%LOCALAPPDATA%\Programs\BeaverTV`. Uninstalling keeps the sign-ins and removes pictures and tools.
- It is not signed, so Windows warns.
- The app was called *TV kliens* up to 0.2.0. The folders `cattube` and `catfyn`, and the first line of the encrypted files (`tv-kliens encrypted 1`), kept their names on purpose: the sign-ins are there. `dirs.rs` renames the old folders at the first start.
- The code is linked statically. mpv needs the runtime of Visual C++, which `build.ps1` puts beside it.

## Learned

- After a failed release start a **new** run. *Re-run* takes the old commit again (2026-12-23).
- Claude in the cloud can push to `main`, but not make a release, push a tag, delete a branch, or change the settings and description of the repository: GitHub answers 403. From the owner's PC, where `gh` is signed in, it works. There, only do it on request (2026-12-25).
- `installer/test.ps1` is only for a PC without the app. It stops when it finds one (2026-12-23).
- The installer also runs under Wine. That needs the package `wine32:i386` and a new `WINEPREFIX` (2026-12-23).
- `licenses.py` downloads the license texts of mpv from raw.githubusercontent.com. When that answers 503, the release stops before anything is published. A new run was enough (2026-12-26).
