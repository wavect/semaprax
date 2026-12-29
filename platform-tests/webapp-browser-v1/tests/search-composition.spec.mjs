import { expect, test } from "@playwright/test";
import { start, stop } from "./fixture.mjs";

test("Workboard search waits for IME composition and sends the committed filter once", async ({ page }) => {
  const root = process.env.SEMAPRAX_WORKBOARD_ROOT;
  test.skip(!root, "set SEMAPRAX_WORKBOARD_ROOT to the workboard.spx projection");
  const task = ["東京 A", "東京 B", "大阪 C"].map((title, i) => {
    const stage = i === 1 ? "Done" : "Open";
    return { id: String(i + 1), title, points: "3", stage, review: stage };
  });
  const fixture = await start(root, { version: 1, rows: { task }, next: { task: "4" } });
  const windows = [];
  page.on("request", request => {
    const url = new URL(request.url());
    if (url.pathname === "/api/task/window") windows.push(url.search);
  });
  const search = page.getByLabel("search", { exact: true });
  const titles = page.locator(".view-grid .view-title");
  const first = "?page=1";
  try {
    await page.clock.install({ time: new Date("2025-01-01T00:00:00Z") });
    await page.clock.pauseAt(new Date("2025-01-01T00:01:00Z"));
    await page.goto(new URL("#/task", fixture.baseURL).href);
    await expect(titles).toHaveText(task.map(row => row.title));

    await search.focus();
    await search.evaluate(input => {
      input.dispatchEvent(new CompositionEvent("compositionstart", { bubbles: true }));
      input.value = "とう";
      input.dispatchEvent(new InputEvent("input", {
        bubbles: true, isComposing: true, inputType: "insertCompositionText", data: input.value,
      }));
      input.dispatchEvent(new KeyboardEvent("keydown", { bubbles: true, isComposing: true, key: "Enter" }));
    });
    await page.clock.runFor(300);
    await page.getByLabel("filter stage").selectOption("Open");
    await page.clock.runFor(300);
    expect(windows).toEqual([first]);

    // Some input methods also send a final non-composing input after compositionend.
    await search.evaluate(input => {
      input.value = "東京";
      input.dispatchEvent(new CompositionEvent("compositionend", { bubbles: true, data: input.value }));
      input.dispatchEvent(new InputEvent("input", {
        bubbles: true, isComposing: false, inputType: "insertText", data: input.value,
      }));
    });
    await page.clock.runFor(199);
    expect(windows).toEqual([first]);
    await page.clock.runFor(1);
    await expect(titles).toHaveText(["東京 A"]);
    await page.clock.runFor(300);
    expect(windows).toEqual([first, first + "&q=" + encodeURIComponent("東京") + "&filter.stage=Open"]);
  } finally { await stop(fixture); }
});
