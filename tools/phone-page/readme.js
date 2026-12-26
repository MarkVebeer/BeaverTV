const { chromium, devices } = require("playwright");
const { execSync } = require("child_process");
const fs = require("fs");
const D = require("path").join(__dirname, "../../target/phone-page/");
(async () => {
  const browser = await chromium.launch({ args: ["--no-proxy-server"] });
  const ctx = await browser.newContext({ ...devices["iPhone 14"], viewport: { width: 390, height: 800 } });
  const page = await ctx.newPage();
  const key = new URL(fs.readFileSync(D + "url.txt", "utf8")).searchParams.get("k");
  await page.goto("http://localhost:8765/?k=" + key);
  await page.waitForTimeout(1500);
  execSync(`import -window root ${D}tv.png`);
  const state = {
    v: "1.1",
    place: "Jellyfin",
    front: true,
    busy: true,
    typing: null,
    playing: { title: process.argv[2], at: 2712, length: 6480, paused: false },
    volume: { level: 42, muted: false },
  };
  const two = await browser.newContext({ ...devices["iPhone 14"], viewport: { width: 390, height: 800 } });
  const other = await two.newPage();
  let first = true;
  await other.route(/\/(state|keys|hello)$/, async (route) => {
    const url = route.request().url();
    if (url.endsWith("/state") && !first)
      return new Promise((r) => setTimeout(r, 9000)).then(() => route.abort().catch(() => {}));
    if (url.endsWith("/state")) first = false;
    return route.fulfill({
      json: url.endsWith("/state")
        ? state
        : url.endsWith("/hello")
          ? { tv: true, name: null, port: 8765, addresses: [] }
          : {},
    });
  });
  await other.goto("http://localhost:8765/?k=abc");
  await other.waitForTimeout(900);
  await other.screenshot({ path: D + "phone.png" });
  const all = await browser.newContext({ viewport: { width: 1920, height: 980 }, deviceScaleFactor: 1 });
  const last = await all.newPage();
  const img = (n) => "data:image/png;base64," + fs.readFileSync(D + n).toString("base64");
  await last.setContent(`<style>*{margin:0}body{width:1920px;height:980px;background:radial-gradient(900px 700px at 15% 10%,#2a1a33,transparent),radial-gradient(900px 700px at 95% 95%,#241a55,transparent),#090b12;position:relative}
  img{position:absolute;display:block}.tv{left:56px;top:93px;width:1410px;border-radius:26px;outline:10px solid #05060a;box-shadow:0 40px 90px #000a}
  .ph{right:60px;top:54px;width:426px;border-radius:62px;border:11px solid #05060a;outline:1.5px solid #fff4;box-sizing:border-box;box-shadow:0 40px 90px #000c}</style><img class="tv" src="${img("tv.png")}"><img class="ph" src="${img("phone.png")}">`);
  await last.waitForTimeout(300);
  await last.screenshot({ path: D + "readme.png" });
  await browser.close();
})();
