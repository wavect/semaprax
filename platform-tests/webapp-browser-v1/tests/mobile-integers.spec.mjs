import { resolve } from "node:path";
import { expect, test } from "@playwright/test";
import { start, stop } from "./fixture.mjs";

const root = process.env.SEMAPRAX_TRACKER_ROOT;
test.use({ viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true });

test("mobile tracker preserves exact large integers without JSON reviver context", async ({ page }) => {
  test.skip(!root, "set SEMAPRAX_TRACKER_ROOT to the request tracker projection");
  await page.addInitScript(() => {
    const original = JSON.parse;
    JSON.parse = function (text, reviver) {
      if (typeof reviver !== "function") return original(text, reviver);
      return original(text, function (key, value) { return reviver.call(this, key, value); });
    };
  });
  const fixture = await start(resolve(root));
  const url = path => new URL(path, fixture.baseURL).href;
  const max = "2305843009213693951";
  try {
    await page.goto(url("#/request/new"));
    await page.getByLabel("title", { exact: true }).fill("Search");
    await page.getByRole("button", { name: "Create", exact: true }).click();
    await expect(page).toHaveURL(url("#/request/1"));
    const act = async (name, value) => {
      const form = page.getByRole("form", { name, exact: true });
      await form.getByLabel("Ticket", { exact: true }).fill(value);
      const request = page.waitForRequest(req => req.method() === "POST" && req.url() === url(`api/request/1/actions/${name.toLowerCase()}`));
      await form.getByRole("button", { name, exact: true }).click();
      const sent = await request;
      expect(sent.postData()).toBe(`{"input_ticket":${value}}`);
      expect((await sent.response()).status()).toBe(200);
    };
    const check = async title => {
      const response = await page.request.get(url("api/request/1"));
      expect(response.status()).toBe(200);
      const body = await response.text();
      expect(body).toContain(`"title":"${title}"`);
      expect(body).toContain(`"ticket":${max}`);
      expect(body).toContain('"phase":"Visible"');
      await expect(page.locator("main")).toContainText(max);
      await expect(page.locator("main")).toContainText("Visible");
    };
    await act("Start", max);
    await act("Finish", max);
    await page.reload();
    await check("Search");
    await page.goto(url("#/request/1/edit"));
    await expect(page.getByLabel("state", { exact: true })).toBeDisabled();
    await page.getByLabel("title", { exact: true }).fill("Renamed");
    await page.getByRole("button", { name: "Save", exact: true }).click();
    await expect(page).toHaveURL(url("#/request/1"));
    await check("Renamed");
    await act("Cancel", "1");
    await check("Renamed");
  } finally { await stop(fixture); }
});
