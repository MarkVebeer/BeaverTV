// How iOS shows the page from the Home Screen: 59 points less than the screen.
const { chromium, devices } = require("playwright");
const { execFileSync } = require("child_process");
const O = require("path").join(__dirname, "../../target/phone-page");
require("fs").mkdirSync(O, { recursive: true });
const base = {
  v: "1.1",
  place: "BeaverTV",
  front: true,
  busy: false,
  typing: null,
  playing: null,
  volume: { level: 6, muted: false },
};
const film = {
  ...base,
  place: "Jellyfin",
  busy: true,
  playing: { title: "The Long River", at: 3725, length: 9811, paused: false },
};
const P = { screen: [393, 852], view: [393, 793], top: 59, low: 34 };
const all = [
  ["page", 8765, P, base],
  ["film", 8765, P, film],
  ["typing", 8765, P, { ...base, typing: "lofi" }],
  ["help", 8765, P, base, "#open-help"],
  ["link", 8765, P, base, "#open-link"],
  ["lost", 8765, P, null],
  ["full", 8765, { ...P, view: [393, 852] }, film],
  ["se", 8765, { screen: [375, 667], view: [375, 667], top: 20, low: 0 }, film],
  ["mini", 8765, { screen: [375, 812], view: [375, 762], top: 50, low: 34 }, film],
  ["land", 8765, { screen: [852, 393], view: [852, 334], top: 0, low: 20, left: 59, strip: "top" }, film],
];
(async () => {
  const browser = await chromium.launch({ args: ["--no-proxy-server"] });
  for (const [name, port, s, state, tap] of all) {
    const ctx = await browser.newContext({
      ...devices["iPhone 14"],
      deviceScaleFactor: 2,
      viewport: { width: s.view[0], height: s.view[1] },
      screen: { width: Math.min(...s.screen), height: Math.max(...s.screen) },
    });
    const page = await ctx.newPage();
    await page.addInitScript(() => Object.defineProperty(navigator, "standalone", { value: true }));
    const cdp = await ctx.newCDPSession(page);
    await cdp.send("Emulation.setSafeAreaInsetsOverride", {
      insets: { top: s.top, bottom: s.low, left: s.left || 0, right: s.left || 0 },
    });
    page.on("pageerror", (e) => console.log(name, "ERROR", e.message));
    let first = true;
    await page.route(/\/(state|keys|hello)$/, async (route) => {
      const url = route.request().url();
      if (!state) return route.abort();
      if (url.endsWith("/hello"))
        return route.fulfill({ json: { tv: true, name: null, port, addresses: [] } });
      if (url.endsWith("/keys")) return route.fulfill({ json: {} });
      if (first) {
        first = false;
        return route.fulfill({ json: state });
      }
      await new Promise((r) => setTimeout(r, 9000));
      return route.abort().catch(() => {});
    });
    await page.goto(`http://localhost:${port}/index.html?k=abc`);
    await page.waitForTimeout(state ? 900 : 5000);
    if (tap) {
      await page.click(tap);
      await page.waitForTimeout(500);
    }
    const info = await page.evaluate(() => {
      const b = (q) => {
        const e = [...document.querySelectorAll(q)].find((x) => x.offsetHeight);
        return e
          ? [Math.round(e.getBoundingClientRect().top), Math.round(e.getBoundingClientRect().bottom)]
          : null;
      };
      return {
        over: document.documentElement.scrollHeight - innerHeight,
        cls: document.documentElement.className,
        head: b(".mark"),
        pad: b(".pad"),
        vol: b("#volume"),
        dialog: b("dialog[open]"),
      };
    });
    console.log(name, JSON.stringify(info));
    await page.screenshot({ path: `${O}/${name}-v.png` });
    const W = s.screen[0] * 2,
      H = s.screen[1] * 2,
      off = s.strip === "top" ? H - s.view[1] * 2 : 0;
    execFileSync("python3", [
      "-I",
      "-c",
      `
from PIL import Image
c=Image.new('RGB',(${W},${H}),(11,14,22)); c.paste(Image.open('${O}/${name}-v.png').convert('RGB'),(0,${off})); c.save('${O}/${name}.png')`,
    ]);
    await ctx.close();
  }
  await browser.close();
})();
