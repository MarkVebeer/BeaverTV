// The phone against the running app, for example: press.js home down ok text=hello done shot=search
const { chromium, devices } = require("playwright");
const { execSync } = require("child_process");
const S = require("path").join(__dirname, "../../target/phone-page");
require("fs").mkdirSync(S, { recursive: true });
const shot = (n) => execSync(`import -window root ${S}/${n}.png`);
(async () => {
  const browser = await chromium.launch({
    args: ["--host-resolver-rules=MAP vm.local 127.0.0.1", "--no-proxy-server"],
  });
  const ctx = await browser.newContext({ ...devices["iPhone 14"] });
  const page = await ctx.newPage();
  page.on("pageerror", (e) => console.log("ERROR", e.message));
  await page.goto(require("fs").readFileSync(S + "/url.txt", "utf8"));
  await page.waitForTimeout(1000);
  const place = () =>
    page.evaluate(() =>
      [
        document.getElementById("place").textContent,
        !document.getElementById("typing").hidden,
        !document.getElementById("secret").hidden,
      ].join(" "),
    );
  const tap = async (key) => {
    await page.tap(`[data-key="${key}"]`, {
      position:
        key === "up"
          ? { x: 125, y: 20 }
          : key === "down"
            ? { x: 125, y: 230 }
            : key === "left"
              ? { x: 20, y: 125 }
              : key === "right"
                ? { x: 230, y: 125 }
                : undefined,
    });
    await page.waitForTimeout(500);
  };
  console.log("start:", await place());
  for (const key of process.argv.slice(2)) {
    if (key.startsWith("text=")) {
      await page.fill("#text", key.slice(5), { timeout: 2000 });
      await page.waitForTimeout(600);
    } else if (key === "done") {
      await page.tap("#text-done");
      await page.waitForTimeout(700);
    } else if (key.startsWith("shot=")) {
      shot(key.slice(5));
      await page.screenshot({ path: `${S}/${key.slice(5)}p.png` });
    } else if (key.startsWith("hold=")) {
      const box = await page.locator(`[data-key="${key.slice(5)}"]`).boundingBox();
      await page.mouse.move(box.x + 230, box.y + 125);
      await page.mouse.down();
      await page.waitForTimeout(1600);
      await page.mouse.up();
      await page.waitForTimeout(300);
    } else await tap(key);
    console.log(key, "→", await place());
  }
  await browser.close();
})();
