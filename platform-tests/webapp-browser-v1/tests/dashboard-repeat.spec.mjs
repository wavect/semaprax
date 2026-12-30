import { resolve } from "node:path";
import { expect, test } from "@playwright/test";
import { flagsData } from "./dashboard-fixture.mjs";
import { start, stop } from "./fixture.mjs";

const root = process.env.SEMAPRAX_FLAGS_ROOT;
const assets = ["/app.js", "/runtime.js", "/style.css"];

for (const rendered of [false, true]) {
  test(`cold and revalidated ${rendered ? "rendered" : "default"} dashboard`, async ({ browser }) => {
    test.skip(!root, "set SEMAPRAX_FLAGS_ROOT to the flags.spx projection");
    const fixture = await start(resolve(root), flagsData, { revalidateAssets: true, renderDashboard: rendered });
    const context = await browser.newContext();
    const page = await context.newPage();
    const cdp = await context.newCDPSession(page);
    const origin = new URL(fixture.baseURL).origin;
    const requests = new Map(), wire = new Map();
    cdp.on("Network.requestWillBeSent", event => {
      const url = new URL(event.request.url);
      if (url.origin === origin) requests.set(event.requestId, { path: url.pathname + url.search, method: event.request.method });
    });
    cdp.on("Network.responseReceivedExtraInfo", event => wire.set(event.requestId, event.statusCode));
    const expected = ["/", "/app.js", "/runtime.js", "/style.css", "/schema.js"];
    if (!rendered) expected.push("/api/~dashboard");
    const collected = () => Array.from(requests, ([id, request]) => ({ ...request, status: wire.get(id) }));
    const ready = async count => {
      await expect(page.locator(".summary .big")).toHaveText(count);
      await expect(page.getByRole("link", { name: "Dashboard" })).toBeVisible();
      await page.waitForLoadState("networkidle");
      await expect.poll(() => collected().filter(item => item.status !== undefined).length).toBe(expected.length);
    };
    try {
      await cdp.send("Network.enable");
      await cdp.send("Network.setCacheDisabled", { cacheDisabled: false });
      await page.goto(fixture.baseURL);
      await ready("2");
      expect(collected().map(item => [item.method, item.path, item.status]).sort()).toEqual(expected.map(path => ["GET", path, 200]).sort());

      // Change live data from an independent browser context. Reloading
      // must revalidate the scripts and still display the new aggregate.
      const writer = await browser.newPage();
      try {
        await writer.goto(fixture.baseURL + "#/flag/new");
        await writer.getByRole("textbox").fill("Fourth");
        await writer.getByRole("checkbox", { name: "Enabled", exact: true }).check();
        await writer.getByRole("button", { name: "Create" }).click();
        await expect(writer).toHaveURL(/#\/flag\/4$/);
      } finally { await writer.close(); }
      requests.clear();
      wire.clear();
      await page.reload();
      await ready("3");
      const observed = collected();
      expect(observed.map(item => [item.method, item.path, item.status]).sort()).toEqual(
        expected.map(path => ["GET", path, assets.includes(path) ? 304 : 200]).sort(),
      );
      await page.locator('nav a[href="#/flag"]').click();
      await expect(page).toHaveURL(/#\/flag$/);
      await expect(page.locator("tbody tr")).toHaveCount(4);
    } finally {
      await cdp.detach();
      await context.close();
      await stop(fixture);
    }
  });
}
