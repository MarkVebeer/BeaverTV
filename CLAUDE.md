# BeaverTV

A native Windows app in Rust that turns a PC into a TV box: YouTube, Jellyfin and Moonlight in one full-screen app, for a remote or a controller. This file and the ones it points to are the memory of the project. There is no other one, so a new session starts here.

## Read what the task needs

Not all of it at once: that costs tokens.

| For | Read |
|---|---|
| What the app is, the rules of its controls, what is open, what was turned down | [docs/project/plan.md](docs/project/plan.md) |
| What users see: features, settings, limits | [README.md](README.md) |
| Building, the map of the code, the list of tests | [docs/development.md](docs/development.md) |
| Testing on the owner's PC, in the cloud and on GitHub, and what fails for no good reason | [docs/project/testing.md](docs/project/testing.md) |
| A new version, the installer | [docs/project/release.md](docs/project/release.md) |
| Look, selection, animations, buttons of remotes | [docs/project/interface.md](docs/project/interface.md) |
| mpv, the control bars, upscaling, frame rate, graphics errors | [docs/project/player.md](docs/project/player.md) |
| YouTube | [docs/project/youtube.md](docs/project/youtube.md) |
| Jellyfin | [docs/project/jellyfin.md](docs/project/jellyfin.md) |
| Moonlight | [docs/project/moonlight.md](docs/project/moonlight.md) |
| The phone remote and its web page | [docs/project/phone-remote.md](docs/project/phone-remote.md) |
| Scripts for pictures, icons and trying the phone page | [tools/README.md](tools/README.md) |
| What changed in which version | [CHANGELOG.md](CHANGELOG.md) |

Every module also starts with a comment that says what it does and why.

## Working with the owner

- Think and work in English. Write the answer to the owner in Hungarian, with short and simple sentences. Names of menus and settings stay in English, as the app shows them.
- Save tokens: read only what the task needs, and give the result, not the way to it.
- **A new version goes: plan, approval, build, release.** Show the plan first, and build after a yes. For something that is seen, make a picture of it first.
- No new function outside the plan unless the owner asks for it. Say so when a decision in these files changes.
- After every step, say what was tested and what was not. Never claim more than that.
- Don't keep lists of things that nobody has tried yet. The owner uses the app every day and reports what is wrong, and then there is a patch.
- Large work may run in several agents at once when that is faster.

## Code

- Windows only. After every step it has to build on Windows, without a Clippy warning.
- Clear structure, and comments that say why. Remove what nothing uses.
- Reuse the shared crates and `tv-ui`, and follow how the code around it is written.
- A new function also changes the README: Features, and Known limitations where it has some.

## Git

- Everything goes straight to `main`, without pull requests. `git pull` before a push.
- Small commits, one logical step each, with a sentence that says what and why. Never one commit with everything at the end.
- The owner's GitHub account is author and committer. The message ends with a `Co-Authored-By: Claude … <noreply@anthropic.com>` line. No `Claude-Session` line, no "Generated with" line, and no signature: `git config commit.gpgsign false` in a fresh clone.
- The history was rewritten on 2026-12-23. Old clones may still have `claude/project-thread-*` branches with the old one: never push them.
- **Never publish a release without the owner's yes to that release**, after they had the chance to try it. A yes counts once. See [release.md](docs/project/release.md).

## This repository is public

Everything here can be read by anyone. Never commit names of people or PCs, addresses, paths of the owner's PC, email, tokens, logs with titles, or words from a chat. Write what the project needs to know, in your own words.

## Keep this memory up to date

Part of every task, in the same push as the work:

- A decision, a new rule, or a wish of the owner that lasts: into the file above that fits. Replace the old line, so that two lines never disagree.
- Something that cost time and will come back (a trap in a tool, a test that fails by itself, a measurement): into "Learned" of that file, with the date. State what happens and why.
- Something finished, started, put off or turned down: into [plan.md](docs/project/plan.md).
- Leave out what the code, the changelog or the git history already says. Keep every file short, and this one the shortest.
