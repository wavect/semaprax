import { summary, viewerDashboard } from "./dashboard.mjs";
import { actionButtons } from "./action-buttons.mjs";
import { readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { expect, test } from "@playwright/test";
import { start, stop } from "./fixture.mjs";
import { workflowPair } from "./workflow-pair.mjs";

const root = process.env.SEMAPRAX_WORKBOARD_ROOT;
test("render typed views, write both workflow fields, and keep presentation out of storage", async ({ page }) => {
  test.skip(!root, "set SEMAPRAX_WORKBOARD_ROOT to the workboard.spx projection");
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  const fixture = await start(resolve(root));
  const { baseURL, dataDir } = fixture;
  const url = (path) => new URL(path, baseURL).href;
  try {
    await page.goto(url("#/member/new"));
    await page.getByLabel("email").fill("owner@example.test");
    await page.getByLabel("active").check();
    await page.getByLabel("password").fill("workboard-passphrase");
    await page.getByRole("button", { name: "Create" }).click();
    await expect(page.getByRole("heading", { name: /Sign in to/ })).toBeVisible();
    await page.getByLabel("email").fill("owner@example.test");
    await page.getByLabel("password").fill("workboard-passphrase");
    await page.getByRole("button", { name: "Sign in" }).click();
    await expect(page.getByRole("button", { name: "Sign out" })).toBeVisible();
    await summary(page, baseURL, 0, "0 tasks · 0 points");
    await page.goto(url("#/task"));
    await workflowPair(page, baseURL);
    await summary(page, baseURL, 0, "1 task · 9007199254740993 points");
    const db = JSON.parse(JSON.parse(readFileSync(join(dataDir, "state.json"), "utf8")).db);
    expect(Object.keys(db.rows)).toEqual(["member", "task"]);
    expect(db.rows.task).toEqual([{ id: "1", title: expect.any(String), points: "9007199254740993", stage: "Done", review: "Done" }]);
    const csv = await page.request.get(url("api/task?format=csv"));
    expect(csv.ok()).toBe(true);
    expect((await csv.text()).split(/\r?\n/)[0]).toBe("id,title,points,stage,review");
    await page.goto(url("#/task"));
    await page.getByRole("button", { name: "Cards" }).click();
    await expect(page.locator(".view-grid .view-badge")).toHaveText("Complete");

    // Double the points to estimate hours. MAX cannot be doubled. Keep
    // the saved row accessible and the other card independent of this trap.
    await page.getByRole("link", { name: "+ New Task" }).click();
    await page.getByLabel("title").fill("Checked overflow");
    await page.getByLabel("points").fill("9223372036854775807");
    await page.getByRole("button", { name: "Create" }).click();
    await expect(page.locator(".view-failed")).toContainText("View unavailable");
    await page.getByRole("link", { name: "Back to list" }).click();
    await expect(page.locator(".view-grid .view-badge")).toHaveText("Complete");
    await expect(page.locator(".view-failed a")).toHaveAttribute("href", "#/task/2");
    await actionButtons(page, baseURL);
    await viewerDashboard(page, baseURL);
    expect(errors).toEqual([]);
  } finally { await stop(fixture); }
});
