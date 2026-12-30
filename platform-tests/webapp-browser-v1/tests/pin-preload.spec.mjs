import { resolve } from "node:path";
import { expect, test } from "@playwright/test";
import { flagsData } from "./dashboard-fixture.mjs";
import { start, stop } from "./fixture.mjs";

const root = process.env.SEMAPRAX_FLAGS_ROOT;
const hints = /<link rel="modulepreload" href="\/assets\/[a-f0-9]{64}\/(?:schema|runtime)\.js">\n/g;

test("pinned imports can finish before the application script is delivered", async ({ browser }) => {
  test.skip(!root, "set SEMAPRAX_FLAGS_ROOT to the Flags projection");
  const fixture = await start(resolve(root), flagsData, {
    pinAssets: true, requireProjection: true, renderDashboard: true,
  });
  try {
    const response = await fetch(fixture.baseURL);
    expect(response.status).toBe(200);
    const original = await response.text();
    expect(original.match(hints)).toHaveLength(2);
    const control = original.replace(hints, "");
    console.log("Pinned HTML bytes without and with hints", Buffer.byteLength(control), Buffer.byteLength(original));
    const headers = Object.fromEntries(response.headers);
    delete headers["content-length"];
    for (const preload of [false, true]) {
      const page = await browser.newPage();
      let release;
      const gate = new Promise(resolve => { release = resolve; });
      const requests = [], complete = [];
      const name = request => new URL(request.url()).pathname.split("/").pop();
      page.on("request", r => requests.push(name(r)));
      page.on("requestfinished", r => complete.push(name(r)));
      try {
        await page.route(fixture.baseURL, route => route.fulfill({
          status: 200, headers,
          body: preload ? original : control,
        }));
        await page.route("**/assets/*/app.js", async route => {
          await gate;
          await route.continue();
        });
        await page.goto(fixture.baseURL, { waitUntil: "commit" });
        await expect.poll(() => requests.includes("app.js") && complete.includes("style.css")).toBe(true);
        await expect(page.locator(".summary .big")).toHaveText("2");
        const imports = list => list.filter(path => path === "schema.js" || path === "runtime.js").sort();
        if (preload) await expect.poll(() => imports(complete)).toEqual(["runtime.js", "schema.js"]);
        expect(imports(requests)).toEqual(preload ? ["runtime.js", "schema.js"] : []);
        expect(complete).not.toContain("app.js");
        expect(requests).not.toContain("~dashboard");
        release();
        await page.waitForLoadState("load");
        await expect(page.getByRole("link", { name: "Dashboard" })).toBeVisible();
        expect(requests.sort()).toEqual(["", "app.js", "runtime.js", "schema.js", "style.css"]);
      } finally {
        release();
        await page.close();
      }
    }
  } finally { await stop(fixture); }
});
