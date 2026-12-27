import { resolve } from "node:path";
import { expect, test } from "@playwright/test";
import { start, stop } from "./fixture.mjs";

const root = process.env.SEMAPRAX_FLAGS_ROOT;
test("summary counts true flags and renders hostile markup as text", async ({ page }) => {
  test.skip(!root, "set SEMAPRAX_FLAGS_ROOT to the flags.spx projection");
  const fixture = await start(resolve(root));
  const url = (hash) => new URL(hash, fixture.baseURL).href;
  try {
    for (const [id, active, count] of [[1, false, 0], [2, true, 1], [3, true, 2]]) {
      await page.goto(url("#/flag/new"));
      await page.getByLabel("active").setChecked(active);
      await page.getByRole("button", { name: "Create" }).click();
      await expect(page).toHaveURL(url("#/flag/" + id));
      await page.goto(url("#/"));
      const card = page.locator(".summary");
      await expect(card.getByRole("heading")).toHaveText("<img src=x onerror=alert(1)> & active flags");
      await expect(card.locator("img")).toHaveCount(0);
      await expect(card.locator(".big")).toHaveText(String(count));
    }
  } finally { await stop(fixture); }
});
