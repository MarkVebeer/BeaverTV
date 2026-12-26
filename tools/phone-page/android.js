// The installed copy with a certificate, which asks the TV over http.
const { chromium, devices } = require("playwright");
const fs = require("fs");
const S = require("path").join(__dirname, "../../target/phone-page");
require("fs").mkdirSync(S, { recursive: true });
const D = require("path").join(__dirname, "../../docs/remote/");
const kinds = {
  html: "text/html",
  js: "text/javascript",
  css: "text/css",
  png: "image/png",
  woff2: "font/woff2",
  webmanifest: "application/manifest+json",
};
(async () => {
  const browser = await chromium.launch({
    args: ["--host-resolver-rules=MAP vm.local 127.0.0.1", "--no-proxy-server"],
  });
  console.log(browser.version());
  for (const allowed of [true, false]) {
    const ctx = await browser.newContext({ ...devices["Pixel 7"], serviceWorkers: "block" });
    if (allowed)
      for (const p of ["local-network-access", "local-network"]) {
        try {
          await ctx.grantPermissions([p], { origin: "https://markvebeer.github.io" });
          console.log("granted", p);
        } catch (e) {
          console.log(e.message.split("\n")[0]);
        }
      }
    const page = await ctx.newPage();
    page.on("pageerror", (e) => console.log("ERROR", e.message));
    await page.route("https://markvebeer.github.io/**", (route) => {
      const name = new URL(route.request().url()).pathname.replace("/BeaverTV/remote/", "") || "index.html";
      return route.fulfill({ body: fs.readFileSync(D + name), contentType: kinds[name.split(".").pop()] });
    });
    const key = new URL(fs.readFileSync(S + "/url.txt", "utf8")).searchParams.get("k");
    await page.goto(
      `https://markvebeer.github.io/BeaverTV/remote/#k=${key}&a=${encodeURIComponent("http://vm.local:8765,http://127.0.0.1:8765")}`,
    );
    await page.waitForTimeout(allowed ? 2500 : 6000);
    console.log(
      "allowed",
      allowed,
      page.url().replace(/k=.*/, "k=…"),
      await page.evaluate(() =>
        ["start", "remote", "pair", "lost"].filter((n) => !document.getElementById(n).hidden).join(),
      ),
      "hash gone:",
      !page.url().includes("#"),
    );
    await page.screenshot({ path: `${S}/copy-${allowed}.png` });
    await ctx.close();
  }
  await browser.close();
})();
