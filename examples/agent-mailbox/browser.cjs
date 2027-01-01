const assert = require("node:assert/strict");
const path = require("node:path");
const { chromium } = require(process.env.SEMAPRAX_PLAYWRIGHT || "playwright");

(async () => {
  const browser = await chromium.launch({ headless: true });
  try {
    const context = await browser.newContext({ offline: true, serviceWorkers: "block" });
    const files = new Set(["index.html", "worker.mjs", "app.mjs", "exchange.mjs", "broker.mjs",
      "generated/app.wasm", "generated/semaprax.bindings.js", "generated/semaprax.js"]);
    const failures = [];
    let tabs = 0;
    let workers = 0;
    context.on("page", page => {
      tabs++;
      page.on("worker", () => workers++);
      page.on("pageerror", e => failures.push(e.message));
    });
    await context.route("**/*", route => {
      const url = new URL(route.request().url());
      const name = url.pathname.slice(1);
      if (url.origin !== "https://mailbox.test" || !files.has(name)) {
        failures.push("unexpected request");
        return route.abort();
      }
      const contentType = name.endsWith(".wasm") ? "application/wasm" :
        name.endsWith(".html") ? "text/html" : "text/javascript";
      return route.fulfill({ path: path.join(__dirname, name), contentType });
    });
    const page = await context.newPage();
    page.setDefaultTimeout(18000);
    await page.goto("https://mailbox.test/index.html");
    // A same-origin message with two ports and even the right nonce must
    // fail when the sender is not the window created by the controller.
    await page.evaluate(() => {
      const open = window.open;
      window.open = function (url, target) {
        const ports = [new MessageChannel(), new MessageChannel()];
        window.postMessage(url.split("#")[1], location.origin, ports.map(p => p.port1));
        return open.call(window, url, target);
      };
    });
    await page.click("button");
    await page.waitForFunction(() => {
      const text = document.querySelector("pre").textContent;
      return text.startsWith("{") || text === "Exchange failed" || text === "Timed out";
    });
    assert.deepEqual(failures, []);
    const output = await page.textContent("pre");
    assert.ok(output.startsWith("{"), output);
    const { medianMs, p95Ms, ...stats } = JSON.parse(output);
    assert.deepEqual(stats, { accepted: 132, delivered: 129, discarded: 3, queued: 0,
      peak: 2, endpoints: 0, lost: 0, pairedRounds: 64 });
    assert.ok(medianMs >= 0 && p95Ms >= medianMs);
    assert.equal(tabs, 2);
    assert.equal(workers, 2);
    assert.equal(context.pages().length, 1);
    console.log("Chromium", browser.version(), { tabs, workers, ...stats, medianMs, p95Ms });
  } finally {
    await browser.close();
  }
})().catch(error => { console.error(error); process.exitCode = 1; });
