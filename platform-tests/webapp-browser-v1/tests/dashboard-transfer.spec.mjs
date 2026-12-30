import { flagsData } from "./dashboard-fixture.mjs";
import { resolve } from "node:path";
import { expect, test } from "@playwright/test";
import { start, stop } from "./fixture.mjs";

const root = process.env.SEMAPRAX_FLAGS_ROOT;

for (const rendered of [false, true]) {
  test(`cold ${rendered ? "rendered" : "default"} dashboard uses the expected transfers`, async ({ browser }) => {
    test.skip(!root, "set SEMAPRAX_FLAGS_ROOT to the flags.spx projection");
    const fixture = await start(resolve(root), flagsData, { renderDashboard: rendered });
    const context = await browser.newContext();
    const page = await context.newPage();
    const base = new URL(fixture.baseURL);
    const requests = [], responses = new Map();
    page.on("request", request => {
      const url = new URL(request.url());
      if (url.origin === base.origin) requests.push([request.method(), url.pathname + url.search]);
    });
    page.on("response", response => {
      const url = new URL(response.url());
      if (url.origin === base.origin) responses.set(url.pathname + url.search, response);
    });
    try {
      await page.goto(fixture.baseURL);
      await expect(page.locator(".summary").getByRole("heading")).toHaveText("<img src=x onerror=alert(1)> & active flags");
      await expect(page.locator(".summary .big")).toHaveText("2");
      await expect(page.getByRole("link", { name: "Dashboard" })).toBeVisible();
      await page.waitForLoadState("networkidle");
      const expected = ["/", "/schema.js", "/app.js", "/style.css", "/runtime.js"];
      if (!rendered) expected.push("/api/~dashboard");
      expect(requests.map(([method, path]) => `${method} ${path}`).sort()).toEqual(expected.map(path => `GET ${path}`).sort());
      for (const path of expected) {
        const response = responses.get(path);
        expect(response?.status(), path).toBe(200);
        expect(response.headers()["content-encoding"], path).toBe(
          ["/app.js", "/runtime.js", "/style.css"].includes(path) ? "br" : undefined,
        );
      }
      await page.locator('nav a[href="#/flag"]').click();
      await expect(page).toHaveURL(/#\/flag$/);
      await expect(page.locator("tbody tr")).toHaveCount(3);
    } finally {
      await context.close();
      await stop(fixture);
    }
  });
}
