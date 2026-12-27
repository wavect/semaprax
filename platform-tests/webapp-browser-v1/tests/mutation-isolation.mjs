import { expect } from "@playwright/test";

// Continue from the authenticated Task list. Hold results only after consuming
// the real response body, so the assertions do not race the server's commit.
export async function mutationIsolation(page, baseURL) {
  const go = (path) => page.goto(new URL("#/" + path, baseURL).href);
  const task = page.getByRole("row").filter({ hasText: "Browser smoke task" });
  const edit = () => task.getByRole("link", { name: "edit", exact: true }).click();
  const save = () => page.getByRole("button", { name: "Save" }).evaluate((button) => {
    button.form.requestSubmit();
    button.form.requestSubmit();
  });
  await page.evaluate(() => {
    const original = window.fetch;
    const probe = window.writeProbe = { original, writes: [], mode: "csrf" };
    window.fetch = async (url, opts) => {
      if (url === "/api/session/csrf" && probe.mode === "csrf") {
        const token = await (await original(url, opts)).json();
        return { status: 200, json: () => new Promise((resolve) => { probe.release = () => resolve(token); }) };
      }
      if (!["PUT", "DELETE"].includes(opts?.method)) return original(url, opts);
      probe.writes.push(opts.method);
      if (probe.mode === "offline") throw new Error("offline");
      const response = await original(url, opts);
      probe.status = response.status;
      const text = await response.text();
      return { status: response.status, text: () => new Promise((resolve) => { probe.release = () => resolve(text); }) };
    };
  });
  const releaseOn = async (path, status) => {
    const view = page.getByRole("heading", { name: path === "team" ? "Team list" : "Task list", exact: true });
    await page.waitForFunction(() => !!window.writeProbe.release);
    expect(await page.evaluate(() => window.writeProbe.status)).toBe(status);
    await go(path);
    await expect(view).toBeVisible();
    await page.evaluate(() => {
      window.writeProbe.release();
      window.writeProbe.release = null;
    });
    await expect(page).toHaveURL(new URL("#/" + path, baseURL).href);
    await expect(view).toBeVisible();
    await expect(page.getByRole("alert")).toHaveCount(0);
  };
  try {
    await edit();
    await save();
    await releaseOn("team", undefined);
    expect(await page.evaluate(() => window.writeProbe.writes)).toEqual([]);

    await go("task");
    await edit();
    await page.getByLabel("spent").fill("2");
    await page.evaluate(() => { window.writeProbe.mode = "offline"; });
    await save();
    await expect(page.getByRole("alert")).toContainText("Request failed");
    expect(await page.evaluate(() => window.writeProbe.writes)).toEqual(["PUT"]);
    await page.evaluate(() => { window.writeProbe.mode = "hold"; });
    await save();
    await releaseOn("team", 200);

    // Team is still referenced. Its late refusal must not flash on Task.
    page.once("dialog", (dialog) => dialog.accept());
    await page.getByRole("button", { name: "delete", exact: true }).click();
    await releaseOn("task", 409);
    page.once("dialog", (dialog) => dialog.accept());
    await task.getByRole("button", { name: "delete" }).evaluate((button) => {
      button.click();
      button.click();
    });
    await releaseOn("team", 204);
    expect(await page.evaluate(() => window.writeProbe.writes)).toEqual(["PUT", "PUT", "DELETE", "DELETE"]);
    const audit = await page.request.get(new URL("api/audit", baseURL).href);
    const entries = (await audit.json()).filter((e) => e.entity === "task");
    expect(entries.map((e) => e.action)).toEqual(["create", "update", "update", "delete"]);
    expect(entries[2].changes.spent).toEqual([1, 2]);
  } finally {
    await page.evaluate(() => {
      window.fetch = window.writeProbe.original;
      delete window.writeProbe;
    });
  }
}
