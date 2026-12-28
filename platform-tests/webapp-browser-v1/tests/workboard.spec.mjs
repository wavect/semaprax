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

test("preserve stored line breaks through preview and unrelated edits", async ({ page }) => {
  test.skip(!root, "set SEMAPRAX_WORKBOARD_ROOT to the workboard.spx projection");
  const fixture = await start(resolve(root));
  const url = (path) => new URL(path, fixture.baseURL).href;
  const post = async (path, data, status) => {
    const csrf = await page.request.get(url("api/session/csrf"));
    const response = await page.request.post(url(path), {
      headers: { "x-csrf-token": (await csrf.json()).token }, data,
    });
    expect(response.status()).toBe(status);
  };
  try {
    const email = "owner@example.test", password = "workboard-passphrase";
    await post("api/member", { email, active: true, viewer: false, password }, 201);
    await post("api/session", { login: email, password }, 200);
    const original = "A\r\nB\rC\nD";
    await post("api/task", { title: original, points: 2, stage: "Open", review: "Open" }, 201);
    const read = async () => (await page.request.get(url("api/task/1"))).json();
    expect((await read()).title).toBe(original);

    await page.goto(url("#/task/1/edit"));
    const title = page.getByLabel("Task title");
    const preview = page.locator('form section[aria-label="Draft preview"]');
    const save = page.getByRole("button", { name: "Save" });
    const writes = [];
    page.on("request", (req) => {
      if (req.method() === "PUT" && req.url() === url("api/task/1")) writes.push(req.postDataJSON());
    });
    await expect(title).toHaveJSProperty("tagName", "TEXTAREA");
    await expect(title).toHaveValue("A\nB\nC\nD");
    await page.getByLabel("Story points").fill("5");
    await expect(preview.locator(".view-title")).toHaveJSProperty("textContent", original);
    await expect(preview.locator(".view-subtitle")).toHaveText("Points 5");
    await save.click();
    const edit = page.getByRole("link", { name: "Edit", exact: true });
    await expect(edit).toBeVisible();
    expect(writes).toEqual([{ title: original, points: 5, stage: "Open", review: "Open" }]);
    expect(await read()).toEqual({ id: 1, ...writes[0] });

    await edit.click();
    await title.fill("");
    await expect(preview).toBeHidden();
    await save.click();
    await expect(title).toHaveValue("");
    await expect(title).toHaveAccessibleDescription(/string_len/);
    expect(writes).toHaveLength(1);
    const replacement = "New\ntitle";
    await title.fill(replacement);
    await expect(preview.locator(".view-title")).toHaveJSProperty("textContent", replacement);
    await save.click();
    await expect(edit).toBeVisible();
    expect(writes).toHaveLength(2);
    expect(writes[1].title).toBe(replacement);
    expect((await read()).title).toBe(replacement);
  } finally { await stop(fixture); }
});
