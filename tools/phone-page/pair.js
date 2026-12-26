// The phone's page against the running app.
const { chromium, devices } = require("playwright");
const S = require("path").join(__dirname, "../../target/phone-page");
require("fs").mkdirSync(S, { recursive: true });
(async () => {
  const code = process.argv[2];
  const browser = await chromium.launch({
    args: ["--host-resolver-rules=MAP vm.local 127.0.0.1", "--no-proxy-server"],
  });
  const ctx = await browser.newContext({ ...devices["iPhone 14"] });
  const page = await ctx.newPage();
  page.on("console", (m) => console.log("console", m.text()));
  page.on("pageerror", (e) => console.log("ERROR", e.message));
  await page.goto("http://localhost:8765/");
  await page.waitForTimeout(600);
  await page.screenshot({ path: S + "/p1.png" });
  await page.goto("about:blank");
  await page.goto(`http://localhost:8765/#pair=${code}`);
  await page.waitForTimeout(2500);
  console.log("at", page.url().replace(/k=.*/, "k=…"));
  await page.screenshot({ path: S + "/p2.png" });
  await page.tap("#open-help");
  await page.waitForTimeout(400);
  await page.screenshot({ path: S + "/p3.png" });
  await page.tap("#help-sheet [data-close]");
  await page.tap("#open-link");
  await page.waitForTimeout(400);
  await page.screenshot({ path: S + "/p4.png" });
  await page.fill("#link", "https://example.com");
  await page.tap("#link-form button.main");
  await page.waitForTimeout(400);
  console.log("link:", await page.textContent("#link-trouble"));
  await page.tap("#link-sheet [data-close]");
  await ctx.storageState({ path: S + "/state.json" });
  require("fs").writeFileSync(S + "/url.txt", page.url());
  await browser.close();
})();
