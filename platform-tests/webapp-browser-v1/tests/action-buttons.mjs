import { expect } from "@playwright/test";

// The first two persisted tasks are complete and overflowing respectively.
export async function actionButtons(page, baseURL) {
  const url = (path) => new URL(path, baseURL).href;
  const group = page.getByRole("group", { name: "Task actions" });
  const complete = group.getByRole("button", { name: "Complete", exact: true });
  const increment = group.getByRole("button", { name: "Add point", exact: true });
  await page.goto(url("#/task/1"));
  await expect(complete).toBeDisabled();
  await expect(increment).toBeDisabled();
  await page.goto(url("#/task/2"));
  await expect(increment).toBeDisabled();
  await expect(complete).toBeEnabled();

  await page.goto(url("#/task/new"));
  await page.getByLabel("title").fill("Ship the release");
  await page.getByLabel("points").fill("7");
  await page.getByRole("button", { name: "Create" }).click();
  await expect(page.locator(".view-subtitle")).toHaveText("Points 7");
  const calls = [];
  const track = (request) => {
    if (request.method() === "POST") calls.push([request.url(), request.postData()]);
  };
  page.on("request", track);
  try {
    await increment.focus();
    await page.keyboard.press("Enter");
    await expect(page.locator(".is-highlighted .view-subtitle")).toHaveText("Points 8");
    await complete.evaluate((button) => { button.click(); button.click(); });
    await expect(page.locator(".view-badge")).toHaveText("Complete");
    await expect(complete).toBeDisabled();
    await expect(increment).toBeDisabled();
    expect(calls).toEqual([
      [url("api/task/3/actions/add_point"), "{}"],
      [url("api/task/3/actions/complete"), "{}"],
    ]);
    const result = await page.request.get(url("api/task/3"));
    expect(await result.json()).toEqual({ id: 3, title: "Ship the release", points: 8, stage: "Done", review: "Done" });
    const audit = await page.request.get(url("api/task/3/history"));
    expect((await audit.json()).map((entry) => entry.action)).toEqual(["create", "update", "update"]);
  } finally { page.off("request", track); }

  // Keep the new task outside the viewer's readable range (at most 8 points).
  await page.goto(url("#/task/new"));
  await page.getByLabel("title").fill("Review the budget");
  await page.getByLabel("points").fill("9");
  const opened = page.waitForResponse(url("api/task/4"));
  await page.getByRole("button", { name: "Create" }).click();
  const digest = await (await opened).headerValue("x-semaprax-row");
  expect(digest).toBeTruthy();
  await expect(page.locator(".view-subtitle")).toHaveText("Points 9");
  const guard = group.getByRole("checkbox", { name: "Require unchanged row", exact: true });
  await expect(guard).not.toBeChecked();
  await guard.check();

  const posts = [];
  const record = (request) => {
    if (request.method() === "POST") posts.push(request);
  };
  page.on("request", record);
  try {
    await page.evaluate(() => { Object.defineProperty(crypto, "subtle", { value: undefined, configurable: true }); });
    try {
      await increment.click();
      await expect(page.getByText("Cannot check for newer edits")).toBeVisible();
      await expect(increment).toBeEnabled();
      expect(posts).toHaveLength(0);
    } finally { await page.evaluate(() => { delete crypto.subtle; }); }

    await expect(guard).toBeChecked();
    await increment.click();
    await expect(page.locator(".view-subtitle")).toHaveText("Points 10");
    await expect(guard).toBeChecked();
    expect(posts).toHaveLength(1);
    expect(posts[0].url()).toBe(url("api/task/4/actions/add_point/guarded"));
    expect(posts[0].postData()).toBe("{}");
    expect(await posts[0].headerValue("x-semaprax-if-row")).toBe(digest);
  } finally { page.off("request", record); }
}
