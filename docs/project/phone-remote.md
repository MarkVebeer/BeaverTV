# Phone remote

The code is in `crates/tv-app/src/remote`, the page for the phone in `docs/remote`. The app has the page inside and gives it to phones. GitHub Pages serves the same files for Android.

## Decisions

- **Only in the local network**, off at first, and the app says that both have to be in the same network.
- **The phone finds the PC by its name** (`name.local`), because a router may give it another number. The number is the way for phones that don't know such names.
- **The volume is that of Windows**, not of the player.
- **It can be installed like an app** on the Home Screen.
- No password goes through it, because the connection is not encrypted.

## Learned

- Windows answers to its name with `.local` by itself, so the app needs no name service of its own (2026-12-25).
- Chrome installs only pages with HTTPS, and a PC at home has no certificate. So Android installs the copy on GitHub Pages, which has to be turned on first ([plan.md](plan.md#only-the-owner-can-do)). From there Chrome may ask `http://name.local` only after the user allowed the local network (2026-12-25).
- On an iPhone, a page on the Home Screen does not see what Safari has stored. That is why the key is in the address (`?k=`) (2026-12-25).
- On an iPhone with 393 × 852 points, the installed page is only 793 points high. The rest below shows nothing but the background colour of the page, so the lower end of the page has to have exactly that colour. This is [WebKit bug 313800](https://bugs.webkit.org/show_bug.cgi?id=313800), and not repaired. Around iOS 27.2 the system also blurs the part below the clock (WebKit 301994). `tools/phone-page/iphone.js` shows the page like this (2026-12-25).
- Windows sometimes resets a connection that a small server closes right after the last byte, and the phone loses the answer. `farewell.rs` waits for the other side. This never shows under Wine (2026-12-25).
