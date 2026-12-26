// The page with made-up news, on several phones.
const { chromium, devices } = require("playwright");
const S = require("path").join(__dirname, "../../target/phone-page");
require("fs").mkdirSync(S, { recursive: true });
const base = {
  v: "1.1",
  place: "Jellyfin",
  front: true,
  busy: true,
  typing: null,
  playing: null,
  volume: { level: 42, muted: false },
};
const film = { title: "The Long River", at: 3725, length: 9811, paused: false };
const cases = [
  ["l1", "iPhone 14", { ...base, playing: film }],
  [
    "l2",
    "iPhone SE",
    {
      ...base,
      playing: {
        ...film,
        title: "A very long title of an episode that does not fit into one line of a phone",
        paused: true,
      },
      volume: { level: 42, muted: true },
    },
  ],
  [
    "l3",
    "Pixel 7",
    { ...base, place: "YouTube", busy: false, typing: "lofi", volume: { level: 100, muted: false } },
  ],
  ["l4", "Pixel 7", { ...base, place: "Moonlight", front: false }],
  ["l5", "iPhone 14", { ...base, busy: false, typing: false }],
  ["l6", "iPhone 14 landscape", { ...base, playing: film }],
  ["l7", "iPad Mini", { ...base, playing: film }],
  ["l8", "Pixel 7", null],
];
(async () => {
  const browser = await chromium.launch({ args: ["--no-proxy-server"] });
  await Promise.all(
    cases.map(async ([name, device, state]) => {
      const ctx = await browser.newContext({ ...devices[device] });
      const page = await ctx.newPage();
      page.on("pageerror", (e) => console.log(name, "ERROR", e.message));
      let first = true;
      await page.route(/\/(state|keys|hello)$/, async (route) => {
        const url = route.request().url();
        if (!state) return route.abort();
        if (url.endsWith("/hello"))
          return route.fulfill({ json: { tv: true, name: null, port: 8765, addresses: [] } });
        if (url.endsWith("/keys")) return route.fulfill({ json: {} });
        if (first) {
          first = false;
          return route.fulfill({ json: state });
        }
        await new Promise((r) => setTimeout(r, 9000));
        return route.abort().catch(() => {});
      });
      await page.goto("http://localhost:8765/?k=abc");
      await page.waitForTimeout(state ? 1200 : 5000);
      if (name === "l3") {
        await page.focus("#text");
        await page.waitForTimeout(200);
      }
      const over = await page.evaluate(() => [
        document.documentElement.scrollHeight - innerHeight,
        document.documentElement.scrollWidth - innerWidth,
      ]);
      console.log(name, device, "overflow", over.join(" "));
      await page.screenshot({ path: `${S}/${name}.png` });
    }),
  );
  await browser.close();
})();
