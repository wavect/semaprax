// Run the generated bindings in Chromium with no server or network access.
const { chromium } = require(process.env.SEMAPRAX_PLAYWRIGHT);
const { readFileSync } = require("node:fs");
const { join } = require("node:path");
const [site, expected] = process.argv.slice(2);

(async () => {
  const browser = await chromium.launch({ headless: true });
  try {
    const page = await browser.newPage({ offline: true });
    await page.route("**/*", route => {
      const url = new URL(route.request().url());
      if (url.origin !== "https://assets.test") return route.abort();
      if (url.pathname === "/") {
        return route.fulfill({ contentType: "text/html", body: "<!doctype html>" });
      }
      if (!["/semaprax.js", "/semaprax.bindings.js"].includes(url.pathname)) {
        return route.abort();
      }
      return route.fulfill({ path: join(site, url.pathname), contentType: "text/javascript" });
    });
    await page.goto("https://assets.test/");
    const result = await page.evaluate(async ({ bytes, expected }) => {
      const { instantiateBytes } = await import("./semaprax.bindings.js");
      const wasm = Uint8Array.from(bytes);
      const times = [];
      for (let i = 0; i < 10; i++) {
        const start = performance.now();
        const api = await instantiateBytes(wasm);
        const elapsed = performance.now() - start;
        if (i) times.push(elapsed);
        const output = api.call("consumer.main");
        if (!output.ok || String(output.value) !== expected) {
          throw Error("wrong table result");
        }
      }
      return times.sort((a, b) => a - b)[4];
    }, {
      bytes: [...readFileSync(join(site, "app.wasm"))],
      expected,
    });
    console.log("Chromium", browser.version(), "median warm instantiation (ms)", result);
  } finally {
    await browser.close();
  }
})().catch(error => {
  console.error(error);
  process.exitCode = 1;
});
