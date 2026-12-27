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
}
