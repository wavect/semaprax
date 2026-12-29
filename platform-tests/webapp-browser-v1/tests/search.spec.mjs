import { expect, test } from "@playwright/test";
import { start, stop } from "./fixture.mjs";

test("Workboard search waits for 200 ms of quiet and cancels superseded reads", async ({ page }) => {
  const root = process.env.SEMAPRAX_WORKBOARD_ROOT;
  test.skip(!root, "set SEMAPRAX_WORKBOARD_ROOT to the workboard.spx projection");
  const task = Array.from({ length: 26 }, (_, i) => ({
    id: String(i + 1), title: "Task " + (i + 1), points: "1", stage: "Open", review: "Open",
  }));
  const fixture = await start(root, { version: 1, rows: { task }, next: { task: "27" } });
  const url = path => new URL(path, fixture.baseURL).href;
  const search = page.getByLabel("search", { exact: true });
  const pager = page.locator(".pager [role=status]");
  const titles = page.locator(".view-grid .view-title");
  const csv = page.getByRole("link", { name: "Export CSV" });
  const reads = [];
  page.on("request", request => {
    const target = new URL(request.url());
    if (target.pathname === "/api/task/window") reads.push(request.method() + " " + target.search);
  });
  const first = "GET ?page=1";
  try {
    await page.clock.install({ time: new Date("2026-01-01T00:00:00Z") });
    await page.clock.pauseAt(new Date("2026-01-01T00:01:00Z"));
    await page.goto(url("#/task"));
    await expect(pager).toHaveText("Page 1 of 2 · 26 rows");
    await expect(titles).toHaveCount(25);
    await expect(csv).toBeVisible();
    expect(reads.splice(0)).toEqual([first]);

    // Space the six real keystrokes apart so a timer from the first input
    // would fire well before the final quiet period expires.
    await search.pressSequentially("T");
    await expect(titles).toHaveCount(0);
    await expect(pager).toHaveCount(0);
    await expect(csv).toHaveCount(0);
    await expect(page.locator("a[download]")).toHaveJSProperty("onclick", null);
    for (const char of "ask 1") {
      await page.clock.runFor(30);
      await search.pressSequentially(char);
    }
    await expect(search).toHaveValue("Task 1");
    await page.clock.runFor(199);
    expect(reads).toEqual([]);
    await page.clock.runFor(1);
    await expect(pager).toHaveText("Page 1 of 1 · 11 rows");
    await expect(csv).toHaveAttribute("href", "/api/task?format=csv&q=Task+1");
    expect(reads.splice(0)).toEqual([first + "&q=Task+1"]);

    // Each explicit operation must render without advancing the clock,
    // and crossing the old deadline must not issue another request.
    const settled = async (rows, suffix) => {
      await expect(pager).toHaveText(rows);
      await page.clock.runFor(250);
      expect(reads.splice(0)).toEqual([first + suffix]);
    };
    await search.fill("Task 26");
    await search.press("Enter");
    await settled("Page 1 of 1 · 1 rows", "&q=Task+26");
    await expect(titles).toHaveText(["Task 26"]);

    await search.fill("Task 25");
    await search.clear();
    await settled("Page 1 of 2 · 26 rows", "");

    await search.fill("Task 1");
    await page.getByLabel("filter stage").selectOption("Done");
    await settled("Page 1 of 1 · 0 rows", "&q=Task+1&filter.stage=Done");

    // A previous fetch can finish after the next key but before its timer.
    // Deliver an old 401 in that interval. It must not replace the search.
    await page.evaluate(() => {
      const fetch = window.fetch;
      window.fetch = (url, options) => {
        if (!url.startsWith("/api/task/window?")) return fetch(url, options);
        window.fetch = fetch;
        return new Promise(resolve => {
          window.releaseExpiredWindow = () => resolve(new Response("", { status: 401 }));
        });
      };
    });
    await search.fill("old");
    await search.press("Enter");
    await search.fill("new");
    await page.evaluate(() => window.releaseExpiredWindow());
    await expect(search).toHaveValue("new");
    await expect(pager).toHaveCount(0);
    await expect(csv).toHaveCount(0);
    await page.clock.runFor(200);
    await settled("Page 1 of 1 · 0 rows", "&q=new&filter.stage=Done");

    await search.fill("Task 24");
    await page.goto(url("#/task/1"));
    await expect(page.locator("#main h1")).toHaveText("Task Task 1");
    await page.clock.runFor(250);
    await expect(page.locator("#main h1")).toHaveText("Task Task 1");
    expect(reads).toEqual([]);
  } finally { await stop(fixture); }
});
