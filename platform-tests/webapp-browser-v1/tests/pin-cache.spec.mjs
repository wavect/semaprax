import { readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { expect, test } from "@playwright/test";
import { flagsData } from "./dashboard-fixture.mjs";
import { start, stop } from "./fixture.mjs";

const root = process.env.SEMAPRAX_FLAGS_ROOT;
const fixed = ["/app.js", "/runtime.js", "/style.css"];

for (const rendered of [false, true]) {
  test(`pinned assets use warm browser cache with ${rendered ? "rendered" : "client"} dashboard`, async ({ browser }) => {
    test.skip(!root, "set SEMAPRAX_FLAGS_ROOT to the flags.spx projection");
    const fixture = await start(resolve(root), flagsData, {
      pinAssets: true, cachePinnedAssets: true, renderDashboard: rendered,
    });
    const context = await browser.newContext();
    const page = await context.newPage();
    const cdp = await context.newCDPSession(page);
    const origin = new URL(fixture.baseURL).origin;
    const schema = readFileSync(join(resolve(root), "schema.js"), "utf8");
    const pin = /^export const projectionDigest = "sha256:([a-f0-9]{64})";$/m.exec(schema);
    expect(pin).not.toBeNull();
    const prefix = `/assets/${pin[1]}`;
    const cachedPaths = fixed.map(path => prefix + path);
    const networkPaths = ["/", prefix + "/schema.js", ...(!rendered ? ["/api/~dashboard"] : [])];
    const expected = [...cachedPaths, ...networkPaths];
    const requests = new Map(), responses = new Map(), wire = new Map(), served = new Set();
    cdp.on("Network.requestWillBeSent", event => {
      const target = new URL(event.request.url);
      if (target.origin === origin) requests.set(event.requestId, {
        path: target.pathname + target.search, method: event.request.method,
      });
    });
    cdp.on("Network.responseReceived", event => responses.set(event.requestId, {
      status: event.response.status, disk: event.response.fromDiskCache,
    }));
    cdp.on("Network.responseReceivedExtraInfo", event => wire.set(event.requestId, event.statusCode));
    cdp.on("Network.requestServedFromCache", event => served.add(event.requestId));
    const collected = () => Array.from(requests, ([id, request]) => ({
      ...request, ...responses.get(id), wire: wire.get(id), cached: served.has(id) || responses.get(id)?.disk === true,
    }));
    async function ready(count) {
      await expect(page.locator(".summary .big")).toHaveText(count);
      await page.waitForLoadState("networkidle");
      await expect.poll(() => collected().filter(item => item.status !== undefined).length).toBe(expected.length);
    }
    try {
      await cdp.send("Network.enable");
      await cdp.send("Network.setCacheDisabled", { cacheDisabled: false });
      await page.goto(fixture.baseURL);
      await ready("2");
      let observed = collected();
      expect(observed.map(item => [item.method, item.path, item.status]).sort())
        .toEqual(expected.map(path => ["GET", path, 200]).sort());
      expect(observed.filter(item => item.cached)).toHaveLength(0);
      await expect.poll(() => collected().filter(item => item.wire === 200).length).toBe(expected.length);

      const writerContext = await browser.newContext();
      try {
        const writer = await writerContext.newPage();
        await writer.goto(fixture.baseURL + "#/flag/new");
        await writer.getByRole("textbox").fill("Fourth");
        await writer.getByRole("checkbox", { name: "Enabled", exact: true }).check();
        await writer.getByRole("button", { name: "Create" }).click();
        await expect(writer).toHaveURL(/#\/flag\/4$/);
      } finally { await writerContext.close(); }
      requests.clear(); responses.clear(); wire.clear(); served.clear();
      await page.goto("about:blank");
      await page.goto(fixture.baseURL);
      await ready("3");
      observed = collected();
      expect(observed.map(item => [item.method, item.path, item.status]).sort())
        .toEqual(expected.map(path => ["GET", path, 200]).sort());
      expect(observed.filter(item => item.cached).map(item => item.path).sort()).toEqual(cachedPaths.sort());
      expect(observed.filter(item => !item.cached).map(item => item.path).sort()).toEqual(networkPaths.sort());
      await expect.poll(() => collected().filter(item => item.wire === 200).length).toBe(networkPaths.length);
      expect(collected().filter(item => item.wire !== undefined)).toHaveLength(networkPaths.length);
      await page.locator('nav a[href="#/flag"]').click();
      await expect(page.locator("tbody tr")).toHaveCount(4);
    } finally {
      await cdp.detach();
      await context.close();
      await stop(fixture);
    }
  });
}

test("same-origin rollout requests the new projection even with a warm cache", async ({ page }) => {
  const next = process.env.SEMAPRAX_FLAGS_NEXT_ROOT;
  test.skip(!root || !next, "set both Flags roots with different generated titles");
  let fixture = await start(resolve(root), flagsData, {
    pinAssets: true, cachePinnedAssets: true, requireProjection: true, restartable: true,
  });
  const firstURL = fixture.baseURL;
  const cdp = await page.context().newCDPSession(page);
  const responses = new Map(), wire = new Map();
  cdp.on("Network.responseReceived", ({ requestId, response }) => {
    const path = new URL(response.url).pathname;
    if (path.startsWith("/assets/")) responses.set(requestId, path);
  });
  cdp.on("Network.responseReceivedExtraInfo", e => wire.set(e.requestId, e.statusCode));
  try {
    await cdp.send("Network.enable");
    await cdp.send("Network.setCacheDisabled", { cacheDisabled: false });
    for (const [site, title] of [[root, "Flags"], [next, "Flags next"]]) {
      const schema = readFileSync(join(resolve(site), "schema.js"), "utf8");
      const digest = /^export const projectionDigest = "sha256:([a-f0-9]{64})";$/m.exec(schema)[1];
      if (site === next) {
        await page.goto("about:blank");
        fixture = await fixture.restart(resolve(next));
        expect(fixture.baseURL).toBe(firstURL);
        responses.clear();
        wire.clear();
      }
      await page.goto(firstURL);
      await expect(page).toHaveTitle(title);
      await expect(page.locator(".summary .big")).toHaveText("2");
      await page.waitForLoadState("networkidle");
      const assets = [...fixed, "/schema.js"].map(path => ["/assets/" + digest + path, 200]).sort();
      await expect.poll(() => Array.from(responses, ([id, path]) => [path, wire.get(id)]).sort()).toEqual(assets);
    }
  } finally {
    await cdp.detach();
    await stop(fixture);
  }
});
