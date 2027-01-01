import { routeReads } from "./route-reads.mjs";
import { expect } from "@playwright/test";

export async function summary(page, baseURL, open, detail) {
  await page.goto(new URL("#/", baseURL).href);
  const card = page.locator(".summary");
  await expect(card.getByRole("heading")).toHaveText("Open tasks");
  await expect(card.locator(".big")).toHaveText(String(open));
  await expect(card).toContainText(detail);
  expect(await card.evaluate((node) => node.classList.contains("is-highlighted"))).toBe(open > 0);
}

export async function viewerDashboard(page, baseURL) {
  const url = (path) => new URL(path, baseURL).href;
  const overflow = page.waitForResponse(url("api/~dashboard"));
  await page.goto(url("#/"));
  expect(await (await overflow).json()).toEqual({
    member: { count: "1", enums: {} }, task: { error: "overflow" },
  });
  await expect(page.locator(".summary")).toContainText("Summary unavailable");
  await expect(page.locator(".grid .big")).toHaveText("1");
  await page.goto(url("#/member/new"));
  await page.getByLabel("email").fill("viewer@example.test");
  await page.getByLabel("active").check();
  await page.getByLabel("viewer", { exact: true }).check();
  await page.getByLabel("password").fill("workboard-viewer");
  await page.getByRole("button", { name: "Create" }).click();
  await expect(page).toHaveURL(url("#/member/2"));
  await page.getByRole("button", { name: "Sign out" }).click();
  await expect(page.getByRole("heading", { name: /Sign in to/ })).toBeVisible();
  await page.getByLabel("email").fill("viewer@example.test");
  await page.getByLabel("password").fill("workboard-viewer");
  const readable = page.waitForResponse(url("api/~dashboard"));
  await page.getByRole("button", { name: "Sign in" }).click();
  await expect(page.getByRole("button", { name: "Sign out" })).toBeVisible();
  await summary(page, baseURL, 0, "1 task · 8 points");
  expect(await (await readable).json()).toEqual({
    member: { count: "2", enums: {} },
    task: { inputs: { count_rows: "1", count_stage_open: "0", sum_points: "8" } },
  });
  await expect(page.locator("#nav")).not.toContainText("null");
  const visible = await page.request.get(url("api/task"));
  expect((await visible.json()).map((r) => r.id)).toEqual([3]);
  await routeReads(page, baseURL, "task/1", ["task/1"], async () => {
    await expect(page.locator("#main")).toContainText("Task 1 not found.");
    await expect(page.locator(".hist")).toHaveCount(0);
  });
  await routeReads(page, baseURL, "task/2/edit", ["task/2"], async () => {
    await expect(page.locator("#main")).toContainText("Task 2 not found.");
    await expect(page.locator("form")).toHaveCount(0);
  });
  await page.goto(url("#/task/3"));
  await expect(page.locator(".view-title")).toHaveText("Ship the release");
  await expect(page.getByRole("group", { name: "Task actions" })).toHaveCount(0);
  const token = await page.request.get(url("api/session/csrf"));
  const tokenValue = (await token.json()).token;
  const attempt = (id) => page.request.post(url("api/task/" + id + "/actions/complete"), {
    headers: { "x-csrf-token": tokenValue }, data: {},
  });
  expect((await attempt(1)).status()).toBe(404);
  expect((await attempt(3)).status()).toBe(403);
}
