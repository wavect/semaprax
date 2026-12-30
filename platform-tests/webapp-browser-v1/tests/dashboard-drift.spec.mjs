import { resolve } from "node:path";
import { expect, test } from "@playwright/test";
import { start, stop } from "./fixture.mjs";

const root = process.env.SEMAPRAX_FLAGS_ROOT;
const heading = "<img src=x onerror=alert(1)> & active flags";

for (const mode of ["source", "projection", "dashboard", "summary"]) {
  test("server-rendered dashboard handles " + mode + " drift", async ({ page }) => {
    test.skip(!root, "set SEMAPRAX_FLAGS_ROOT to the flags.spx projection");
    const fixture = await start(resolve(root), undefined, { renderDashboard: true });
    const url = path => new URL(path, fixture.baseURL).href;
    const reads = [];
    page.on("request", request => {
      if (request.method() === "GET" && request.url() === url("api/~dashboard")) reads.push(request);
    });
    try {
      await page.route(url("/"), async route => {
        const response = await route.fetch();
        expect(response.status()).toBe(200);
        const original = await response.text();
        let changed;
        if (mode === "source" || mode === "projection") {
          const pattern = new RegExp(`data-${mode}="sha256:([0-9a-f]{64})"`);
          assertSingle(original, pattern);
          changed = original.replace(pattern, (_, hash) =>
            `data-${mode}="sha256:${hash[0] === "0" ? "1" : "0"}${hash.slice(1)}"`);
        } else if (mode === "dashboard") {
          const pattern = /data-dashboard="[^"]*"/;
          assertSingle(original, pattern);
          changed = original.replace(pattern, 'data-dashboard="{}"');
        } else {
          expect(original).toContain("active flags");
          changed = original.replace("active flags", "tampered flags");
        }
        expect(changed).not.toBe(original);
        await route.fulfill({ response, body: changed });
      }, { times: 1 });
      await page.goto(url("/"));
      if (mode === "source" || mode === "projection") {
        await expect(page.getByRole("alert")).toContainText("Application changed");
        expect(reads).toHaveLength(0);
      } else if (mode === "dashboard") {
        await expect(page.getByRole("alert")).toContainText("invalid dashboard");
      } else {
        await expect(page.locator(".summary").getByRole("heading")).toHaveText(heading);
        await expect(page.locator(".summary")).not.toContainText("tampered flags");
      }
    } finally { await stop(fixture); }
  });
}

function assertSingle(text, pattern) {
  expect([...text.matchAll(new RegExp(pattern.source, "g"))]).toHaveLength(1);
}
