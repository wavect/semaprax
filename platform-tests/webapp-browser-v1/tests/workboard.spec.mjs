import { routeReads } from "./route-reads.mjs";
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
    const totals = page.waitForResponse(url("api/~dashboard"));
    await summary(page, baseURL, 0, "1 task · 9007199254740993 points");
    expect(await (await totals).json()).toEqual({
      member: { count: "1", enums: {} },
      task: { inputs: { count_rows: "1", count_stage_open: "0", sum_points: "9007199254740993" } },
    });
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

async function createTask(page, url, title, points) {
  const post = async (path, data, status) => {
    const csrf = await page.request.get(url("api/session/csrf"));
    const response = await page.request.post(url(path), {
      headers: { "x-csrf-token": (await csrf.json()).token }, data,
    });
    expect(response.status()).toBe(status);
  };
  const email = "owner@example.test", password = "workboard-passphrase";
  await post("api/member", { email, active: true, viewer: false, password }, 201);
  await post("api/session", { login: email, password }, 200);
  await post("api/task", { title, points, stage: "Open", review: "Open" }, 201);
}

test("preserve stored line breaks through preview and unrelated edits", async ({ page }) => {
  test.skip(!root, "set SEMAPRAX_WORKBOARD_ROOT to the workboard.spx projection");
  const fixture = await start(resolve(root));
  const url = (path) => new URL(path, fixture.baseURL).href;
  try {
    const original = "A\r\nB\rC\nD";
    await createTask(page, url, original, 2);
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

test("reject stale saves and deletes across authenticated tabs until reload", async ({ page }) => {
  test.skip(!root, "set SEMAPRAX_WORKBOARD_ROOT to the workboard.spx projection");
  const fixture = await start(resolve(root));
  const url = (path) => new URL(path, fixture.baseURL).href;
  const task = url("api/task/1");
  const conflict = "This row changed. Reload to review the latest values before trying again.";
  const snapshot = async (title, updates) => {
    const row = await page.request.get(task);
    expect(row.status()).toBe(200);
    // Compare full output without rounding i64 tokens through JavaScript Number.
    expect(await row.text()).toBe(`{"id":1,"title":${JSON.stringify(title)},"points":9007199254740993,"stage":"Open","review":"Open"}`);
    const history = await page.request.get(task + "/history");
    expect(history.status()).toBe(200);
    const raw = await history.text();
    expect(JSON.parse(raw).map((entry) => entry.action)).toEqual(["create", ...Array(updates).fill("update")]);
    return raw;
  };
  const submit = async (tab, method, status) => {
    const response = tab.waitForResponse((r) => r.url() === task && r.request().method() === method);
    if (method === "DELETE") tab.once("dialog", (dialog) => dialog.accept());
    await tab.getByRole("button", { name: method === "PUT" ? "Save" : "Delete", exact: true }).click();
    const res = await response;
    expect(res.status()).toBe(status);
    const guard = res.request().headers()["x-semaprax-if-row"];
    expect(guard).toMatch(/^[a-f0-9]{64}$/);
    return guard;
  };
  try {
    // Only the low bit of the i64 changes on the first save.
    const original = "A\r\nB", draft = "My draft";
    await createTask(page, url, original, 9007199254740992);
    const other = await page.context().newPage();
    await page.goto(url("#/task/1/edit"));
    const reads = [];
    other.on("request", (request) => {
      if (request.url() === task && request.method() === "GET") reads.push(request.headers());
    });
    await other.goto(url("#/task/1/edit"));
    const points = other.getByLabel("Story points"), title = other.getByLabel("Task title");
    await expect(points).toHaveValue("9007199254740992");
    expect(reads).toHaveLength(1);
    const pins = {
      "x-semaprax-session": expect.stringMatching(/^[a-f0-9]{64}$/),
      "x-semaprax-source": expect.stringMatching(/^sha256:[a-f0-9]{64}$/),
    };
    expect(reads[0]).toMatchObject(pins);
    await title.fill(draft);
    await page.getByLabel("Story points").fill("9007199254740993");
    const initial = await submit(page, "PUT", 200);
    await expect(page.getByRole("link", { name: "Edit", exact: true })).toBeVisible();
    const first = await snapshot(original, 1);

    // A malformed precondition must never fall back to an unconditional delete.
    const csrf = await page.request.get(url("api/session/csrf"));
    const malformed = await page.request.delete(task, {
      headers: { "x-csrf-token": (await csrf.json()).token, "x-semaprax-if-row": "invalid" },
    });
    expect(malformed.status()).toBe(412);
    expect(await snapshot(original, 1)).toBe(first);

    expect(await submit(other, "PUT", 412)).toBe(initial);
    await expect(other.locator("form")).toContainText(conflict);
    await expect(title).toHaveValue(draft);
    await expect(points).toHaveValue("9007199254740992");
    expect(await snapshot(original, 1)).toBe(first);

    // Comparison is explicit. A valid row for another id must disclose no values.
    const compare = other.getByRole("button", { name: "Compare changes" });
    const changes = other.getByRole("region", { name: "Stored changes" });
    expect(reads).toHaveLength(1);
    await other.route(task, async (route) => {
      const response = await route.fetch();
      const body = (await response.text()).replace('"id":1,', '"id":2,');
      await route.fulfill({ response, body });
    }, { times: 1 });
    await compare.click();
    await expect(other.getByText("Could not compare changes.")).toBeVisible();
    await expect(other.locator("form")).not.toContainText("9007199254740993");
    await expect(changes.filter({ hasText: /900719925474099[23]/ })).toHaveCount(0);
    expect(reads).toHaveLength(2);
    await expect(title).toHaveValue(draft);
    await compare.click();
    await expect(changes).toContainText(/Story points.*9007199254740992.*9007199254740993/s);
    await expect(changes).not.toContainText(/Task title|Delivery stage|Review status|My draft/);
    expect(reads).toHaveLength(3);
    for (const headers of reads.slice(1)) {
      for (const key of Object.keys(pins)) expect(headers[key]).toBe(reads[0][key]);
    }
    await expect(title).toHaveValue(draft);
    await expect(points).toHaveValue("9007199254740992");
    expect(await submit(other, "PUT", 412)).toBe(initial);
    await expect(other.locator("form")).toContainText(conflict);
    await expect(title).toHaveValue(draft);
    expect(await snapshot(original, 1)).toBe(first);
    await other.reload();
    await expect(points).toHaveValue("9007199254740993");
    await expect(title).toHaveValue("A\nB");
    await title.fill(draft);
    const updated = await submit(other, "PUT", 200);
    expect(updated).not.toBe(initial);
    const second = await snapshot(draft, 2);

    expect(await submit(page, "DELETE", 412)).toBe(updated);
    await expect(page.getByRole("alert")).toHaveText(conflict);
    expect(await snapshot(draft, 2)).toBe(second);
    await page.reload();
    await expect(page.locator(".view-title")).toHaveText(draft);
    expect(await submit(page, "DELETE", 204)).not.toBe(updated);
    expect((await page.request.get(task)).status()).toBe(404);
  } finally { await stop(fixture); }
});

test("apply checked action inputs to the latest row across authenticated tabs", async ({ page }) => {
  test.skip(!root, "set SEMAPRAX_WORKBOARD_ROOT to the workboard.spx projection");
  const fixture = await start(resolve(root));
  const url = (path) => new URL(path, fixture.baseURL).href;
  try {
    await createTask(page, url, "Estimate", 3);
    await page.goto(url("#/task/1"));
    const form = page.getByRole("form", { name: "Add points" });
    const amount = form.getByLabel("Amount", { exact: true });
    const add = form.getByRole("button", { name: "Add points" });
    const writes = [];
    page.on("request", (req) => {
      if (req.method() !== "GET") writes.push([req.method(), req.url(), req.postData(), req.headers()["x-semaprax-if-row"]]);
    });
    for (const [value, reason] of [
      ["", /signed 64-bit/], ["1.5", /signed 64-bit/], ["9223372036854775808", /signed 64-bit/],
      ["0", /requirements/], ["-1", /requirements/], ["9223372036854775807", /overflow/],
    ]) {
      await amount.fill(value);
      await expect(amount).toHaveAccessibleDescription(reason);
      await expect(add).toBeDisabled();
      // Even a submit event bypassing the disabled button must recheck the inputs.
      await form.evaluate((node) => node.requestSubmit());
    }
    expect(writes).toEqual([]);
    const task = url("api/task/1");
    const history = async () => (await page.request.get(task + "/history")).text();
    expect(JSON.parse(await history()).map((entry) => entry.action)).toEqual(["create"]);

    await amount.fill("9007199254740993");
    await expect(add).toBeEnabled();
    const other = await page.context().newPage();
    await other.goto(url("#/task/1"));
    await other.getByRole("button", { name: "Add point", exact: true }).click();
    await expect(other.locator(".view-subtitle")).toHaveText("Points 4");
    await expect(page.locator(".view-subtitle")).toHaveText("Points 3");
    await amount.press("Enter");
    await expect(page.locator(".view-subtitle")).toHaveText("Points 9007199254740997");
    expect(writes).toEqual([["POST", task + "/actions/add_points", '{"input_amount":9007199254740993}', undefined]]);
    expect(await (await page.request.get(task)).text()).toBe(
      '{"id":1,"title":"Estimate","points":9007199254740997,"stage":"Open","review":"Open"}');
    const audit = await history();
    expect(JSON.parse(audit).map((entry) => entry.action)).toEqual(["create", "update", "update"]);
    expect(audit).toContain('"points":[4,9007199254740997]');
  } finally { await stop(fixture); }
});

test("require row guards for Workboard actions across redraw and reload", async ({ page }) => {
  test.skip(!root, "set SEMAPRAX_WORKBOARD_ROOT to the workboard.spx projection");
  const fixture = await start(resolve(root), undefined, {
    requireRowGuards: true, requireSessionPin: true, requireProjection: true, requireCreateTicket: true,
  });
  const url = path => new URL(path, fixture.baseURL).href;
  const task = url("api/task/1"), guarded = task + "/actions/add_point/guarded";
  const guard = page.getByRole("checkbox", { name: "Require unchanged row" });
  const reviewed = async response => {
    expect(response.status()).toBe(200);
    const digest = response.headers()["x-semaprax-row"];
    expect(digest).toMatch(/^[a-f0-9]{64}$/);
    await expect(guard).toBeChecked();
    await expect(guard).toBeDisabled();
    return digest;
  };
  try {
    await page.goto(url("#/member/new"));
    await page.getByLabel("email").fill("owner@example.test");
    await page.getByLabel("active").check();
    await page.getByLabel("password").fill("workboard-passphrase");
    const memberCreate = page.waitForRequest(request => request.method() === "POST" && request.url() === url("api/member"));
    await page.getByRole("button", { name: "Create" }).click();
    expect((await memberCreate).headers()["x-semaprax-create-ticket"]).toMatch(/^[a-f0-9]{112}$/);
    await expect(page.getByRole("heading", { name: /Sign in to/ })).toBeVisible();
    await page.getByLabel("email").fill("owner@example.test");
    await page.getByLabel("password").fill("workboard-passphrase");
    await page.getByRole("button", { name: "Sign in" }).click();
    await expect(page.getByRole("button", { name: "Sign out" })).toBeVisible();
    await page.goto(url("#/task/new"));
    await page.getByLabel("Task title").fill("Estimate");
    await page.getByLabel("Story points").fill("3");
    const opened = page.waitForResponse(task);
    const taskCreate = page.waitForRequest(request => request.method() === "POST" && request.url() === url("api/task"));
    await page.getByRole("button", { name: "Create" }).click();
    expect((await taskCreate).headers()["x-semaprax-create-ticket"]).toMatch(/^[a-f0-9]{112}$/);
    const firstRead = await opened;
    expect(firstRead.headers()["x-semaprax-require-create-ticket"]).toBe("1");
    let digest = await reviewed(firstRead);
    const projection = firstRead.request().headers()["x-semaprax-projection"];
    expect(projection).toMatch(/^sha256:[a-f0-9]{64}$/);
    await expect(page.locator(".view-subtitle")).toHaveText("Points 3");
    const session = await page.request.get(url("api/session"), {
      headers: { "x-semaprax-projection": projection },
    });
    expect(session.status()).toBe(200);
    const pin = session.headers()["x-semaprax-session"];
    expect(pin).toMatch(/^[a-f0-9]{64}$/);
    const writes = [];
    page.on("request", req => {
      if (req.method() !== "GET") writes.push(req.url());
    });
    for (const points of [4, 5]) {
      if (points === 5) {
        const read = page.waitForResponse(task);
        await page.reload();
        expect(await reviewed(await read)).toBe(digest);
      }

      const [action, redraw] = await Promise.all([
        page.waitForResponse(guarded),
        page.waitForResponse(task),
        page.getByRole("button", { name: "Add point", exact: true }).click(),
      ]);
      expect(action.status()).toBe(200);
      expect(action.request().method()).toBe("POST");
      expect(action.request().headers()["x-semaprax-if-row"]).toBe(digest);
      for (const response of [action, redraw]) {
        expect(response.request().headers()["x-semaprax-session"]).toBe(pin);
        expect(response.request().headers()["x-semaprax-projection"]).toBe(projection);
      }
      await expect(page.locator(".view-subtitle")).toHaveText("Points " + points);
      const updated = await reviewed(redraw);
      expect(updated).not.toBe(digest);
      digest = updated;
    }
    expect(writes).toEqual([guarded, guarded]);
  } finally { await stop(fixture); }
});

test("guard typed actions against the reviewed row across authenticated tabs", async ({ page }) => {
  test.skip(!root, "set SEMAPRAX_WORKBOARD_ROOT to the workboard.spx projection");
  const fixture = await start(resolve(root));
  const url = (path) => new URL(path, fixture.baseURL).href;
  const task = url("api/task/1"), guarded = task + "/actions/add_points/guarded";
  const requireRow = page.getByRole("checkbox", { name: "Require unchanged row" });
  const amount = page.getByRole("form", { name: "Add points" }).getByLabel("Amount", { exact: true });
  const input = "9007199254740993";
  const writes = [];
  const open = async () => {
    const read = page.waitForResponse(task);
    await page.goto(url("#/task/1"));
    const response = await read;
    expect(response.status()).toBe(200);
    const digest = response.headers()["x-semaprax-row"];
    expect(digest).toMatch(/^[a-f0-9]{64}$/);
    return digest;
  };
  const submit = async (digest, status) => {
    const result = page.waitForResponse(guarded);
    await amount.press("Enter");
    const response = await result;
    expect(response.status()).toBe(status);
    const request = response.request();
    expect(request.method()).toBe("POST");
    expect(request.postData()).toBe(`{"input_amount":${input}}`);
    expect(request.headers()).toMatchObject({
      "x-semaprax-if-row": digest,
      "x-semaprax-session": expect.stringMatching(/^[a-f0-9]{64}$/),
      "x-semaprax-source": expect.stringMatching(/^sha256:[a-f0-9]{64}$/),
      "x-csrf-token": expect.stringMatching(/.+/),
    });
  };
  const history = async () => {
    const response = await page.request.get(task + "/history");
    expect(response.status()).toBe(200);
    return response.text();
  };
  try {
    await createTask(page, url, "Estimate", 3);
    const original = await open();
    await expect(requireRow).not.toBeChecked();
    await requireRow.check();
    await amount.fill(input);
    page.on("request", (req) => {
      if (req.method() !== "GET") writes.push(req.url());
    });

    const other = await page.context().newPage();
    await other.goto(url("#/task/1"));
    await other.getByRole("button", { name: "Add point", exact: true }).click();
    await expect(other.locator(".view-subtitle")).toHaveText("Points 4");
    const before = await history();
    await submit(original, 412);
    const compare = page.getByRole("button", { name: "Compare changes" });
    await expect(amount).toHaveValue(input);
    await compare.click();
    await expect(page.getByRole("region", { name: "Stored changes" })).toContainText(/Story points.*3.*4/s);
    await expect(page.getByRole("button", { name: "Reapply my edits" })).toHaveCount(0);
    await expect(amount).toHaveValue(input);
    await expect(requireRow).toBeChecked();
    await submit(original, 412);
    await expect(compare).toBeVisible();
    await expect(amount).toHaveValue(input);
    expect(writes).toEqual([guarded, guarded]);
    expect(await history()).toBe(before);

    // Reopen the detail in the same document to review a fresh snapshot.
    await page.goto(url("#/task"));
    await expect(page.getByRole("link", { name: "+ New Task" })).toBeVisible();
    const fresh = await open();
    expect(fresh).not.toBe(original);
    await expect(requireRow).toBeChecked();
    await amount.fill(input);
    await submit(fresh, 200);
    await expect(page.locator(".view-subtitle")).toHaveText("Points 9007199254740997");
    expect(writes).toEqual([guarded, guarded, guarded]);
    const audit = await history();
    expect(JSON.parse(audit).map((entry) => entry.action)).toEqual(["create", "update", "update"]);
    expect(audit).toContain('"points":[4,9007199254740997]');
    await expect(requireRow).toBeChecked();
    await page.reload();
    await expect(requireRow).not.toBeChecked();
  } finally { await stop(fixture); }
});

test("read only the signed-in route data and reject invalid detail responses", async ({ page }) => {
  test.skip(!root, "set SEMAPRAX_WORKBOARD_ROOT to the workboard.spx projection");
  const fixture = await start(resolve(root));
  const { baseURL } = fixture;
  const url = (path) => new URL(path, baseURL).href;
  const visit = (path, reads, ready) => routeReads(page, baseURL, path, reads, ready);
  const heading = (name) => expect(page.getByRole("heading", { name, exact: true })).toBeVisible();
  const actor = () => expect(page.locator(".hist > li > .mut").filter({ hasText: "owner@example.test" })).toHaveCount(1);
  try {
    await createTask(page, url, "Focused", 3);
    const session = page.waitForResponse(url("api/session"));
    const dashboard = page.waitForResponse(url("api/~dashboard"));
    await visit("", ["~dashboard"], () => expect(page.locator(".summary")).toContainText("1 task · 3 points"));
    const pin = (await session).headers()["x-semaprax-session"];
    expect(pin).toMatch(/^[a-f0-9]{64}$/);
    expect((await dashboard).request().headers()["x-semaprax-session"]).toBe(pin);
    expect(await (await dashboard).json()).toEqual({
      member: { count: "1", enums: {} },
      task: { inputs: { count_rows: "1", count_stage_open: "1", sum_points: "3" } },
    });
    // A malformed tile must not publish the other tile or previous totals.
    const expected = { count_rows: "1", count_stage_open: "1", sum_points: "3" };
    for (const bad of [
      { count_rows: "01" }, { count_stage_open: "2" }, { sum_points: "9223372036854775808" },
      { sum_points: 3 }, { raw_title: "Focused" },
    ]) {
      const json = { member: { count: "1", enums: {} }, task: { inputs: { ...expected, ...bad } } };
      await page.route(url("api/~dashboard"), route => route.fulfill({ json }), { times: 1 });
      await page.reload();
      await expect(page.getByRole("alert")).toContainText("invalid dashboard");
      await expect(page.locator(".grid")).toHaveCount(0);
    }
    await page.getByRole("button", { name: "Retry" }).click();
    await expect(page.locator(".summary")).toContainText("1 task · 3 points");
    const names = "~labels?entity=member";
    const labels = page.waitForResponse(url("api/" + names));
    await visit("task/1", ["task/1", names, "task/1/history"], async () => {
      await expect(page.locator(".view-title")).toHaveText("Focused");
      await actor();
    });
    expect((await labels).request().headers()["x-semaprax-session"]).toBe(pin);
    expect(await (await labels).json()).toEqual([
      { entity: "member", labels: [{ id: 1, label: "owner@example.test" }] },
    ]);

    // Never present a partially decoded group or publish dependent history.
    const item = { id: 1, label: "Incorrect actor" };
    const group = (...labels) => [{ entity: "member", labels }];
    for (const json of [
      [], [{ entity: "task", labels: [item] }], group(item, item),
      group({ ...item, id: 0 }), group({ ...item, id: "1" }), group({ ...item, label: 1 }),
      group({ ...item, viewer: false }),
    ]) {
      await visit("task", ["task/window?page=1"], () => heading("Task list"));
      await page.route(url("api/" + names), route => route.fulfill({ json }), { times: 1 });
      await visit("task/1", ["task/1", names], async () => {
        await expect(page.getByRole("alert")).toContainText("Cannot reach the server");
        await expect(page.getByRole("button", { name: "Retry" })).toBeVisible();
        await expect(page.locator(".view-title, .hist")).toHaveCount(0);
      });
    }
    await page.getByRole("button", { name: "Retry" }).click();
    await actor();
    await visit("task", ["task/window?page=1"], () => heading("Task list"));
    await visit("task/1/edit", ["task/1"], () => expect(page.getByLabel("Task title")).toHaveValue("Focused"));
    await visit("task/new", [], () => heading("New Task"));
    // The actor lookup already needs the destination. Keep the full
    // account collection here, without requesting an additional label set.
    await visit("member/1", ["member", "member/1/history"], async () => {
      await heading("Member owner@example.test");
      await expect(page.locator(".hist")).toBeVisible();
    });
    await visit("member/1/edit", ["member"], () => expect(page.getByLabel("email")).toHaveValue("owner@example.test"));
    await visit("member/new", ["member"], async () => {
      await heading("New Member");
      await page.getByLabel("email").fill("owner@example.test");
      await page.getByLabel("password").fill("workboard-passphrase");
      await page.getByRole("button", { name: "Create" }).click();
      await expect(page.getByText("email must be unique", { exact: true })).toBeVisible();
    });
    await visit("~audit", [names, "audit"], async () => {
      await heading("Audit log");
      await actor();
    });
    await visit("task/01", [], () => expect(page.locator("#main")).toContainText("Task 01 not found."));
    await visit("unknown", [], () => expect(page.locator("#main")).toContainText("Page not found."));

    const detail = url("api/task/1");
    const real = await (await page.request.get(detail)).json();
    await visit("task/2/edit", ["task/2"], () => expect(page.locator("#main")).toContainText("Task 2 not found."));
    for (const path of ["task/1", "task/1/edit"]) {
      for (const json of [{ id: 1 }, { ...real, id: 2 }]) {
        await page.route(detail, (route) => route.fulfill({ json }), { times: 1 });
        await visit(path, ["task/1"], async () => {
          await expect(page.getByRole("alert")).toContainText("Cannot reach the server");
          await expect(page.getByRole("button", { name: "Retry" })).toBeVisible();
          await expect(page.locator(".view-title, form")).toHaveCount(0);
        });
        await visit("task", ["task/window?page=1"], () => heading("Task list"));
      }
    }
    await page.route(detail, (route) => route.fulfill({ status: 503, json: {} }), { times: 1 });
    await visit("task/1/edit", ["task/1"], () => expect(page.getByRole("button", { name: "Retry" })).toBeVisible());
    await page.getByRole("button", { name: "Retry" }).click();
    await expect(page.getByLabel("Task title")).toHaveValue("Focused");
    await page.route(detail, (route) => route.fulfill({ status: 401, json: {} }), { times: 1 });
    await visit("task/1", ["task/1"], () => expect(page.getByRole("heading", { name: /Sign in to/ })).toBeVisible());
    await expect(page.locator("#who")).toBeEmpty();
    await expect(page.locator("#nav")).toBeEmpty();
  } finally { await stop(fixture); }
});

async function unconfirmedSignOut(page) {
  await expect(page.getByRole("alert")).toContainText("Sign-out not confirmed");
  await expect(page.locator("#who")).toBeEmpty();
  await expect(page.locator("#nav")).toBeEmpty();
  await expect(page.locator(".view-title, .hist, .signin")).toHaveCount(0);
  const check = page.getByRole("button", { name: "Check session", exact: true });
  await expect(check).toBeVisible();
  return check;
}

test("check session after a lost sign-out reply without replaying DELETE", async ({ page }) => {
  test.skip(!root, "set SEMAPRAX_WORKBOARD_ROOT to the workboard.spx projection");
  const fixture = await start(resolve(root));
  const url = path => new URL(path, fixture.baseURL).href;
  const session = url("api/session"), requests = [];
  try {
    await createTask(page, url, "Private task", 3);
    await page.goto(url("#/task/1"));
    await expect(page.locator(".hist > li")).toHaveCount(1);
    page.on("request", req => {
      if (req.url().startsWith(url("api/"))) requests.push([req.method(), req.url()]);
    });
    let revoked = false;
    await page.route(session, async route => {
      expect(route.request().method()).toBe("DELETE");
      const response = await route.fetch();
      expect(response.status()).toBe(204);
      revoked = true;
      await route.abort("failed");
    }, { times: 1 });
    await page.getByRole("button", { name: "Sign out" }).click();
    const check = await unconfirmedSignOut(page);
    expect(revoked).toBe(true);
    expect(requests).toEqual([["GET", session + "/csrf"], ["DELETE", session]]);
    requests.length = 0;
    const [checked] = await Promise.all([page.waitForResponse(session), check.click()]);
    expect(checked.status()).toBe(401);
    await expect(page.getByRole("heading", { name: /Sign in to/ })).toBeVisible();
    expect(requests).toEqual([["GET", session]]);
    expect((await page.request.get(url("api/task/1"))).status()).toBe(401);
  } finally { await stop(fixture); }
});

test("pin reads, actions and sign-out to the session displayed in each tab", async ({ page }) => {
  test.skip(!root, "set SEMAPRAX_WORKBOARD_ROOT to the workboard.spx projection");
  const fixture = await start(resolve(root));
  const url = (path) => new URL(path, fixture.baseURL).href;
  try {
    await createTask(page, url, "Shared", 3);
    const owner = "owner@example.test", second = "second@example.test", password = "workboard-passphrase";
    const csrf = await page.request.get(url("api/session/csrf"));
    const created = await page.request.post(url("api/member"), {
      headers: { "x-csrf-token": (await csrf.json()).token },
      data: { email: second, active: true, viewer: false, password },
    });
    expect(created.status()).toBe(201);

    const other = await page.context().newPage();
    // Simulate a sender without inter-tab messaging. Keep exercising the
    // server's stale-session checks even if no notification ever arrives.
    await other.addInitScript(() => { globalThis.BroadcastChannel = undefined; });
    const pin = "x-semaprax-session", session = url("api/session"), task = url("api/task/1");
    const add = page.getByRole("button", { name: "Add point", exact: true });
    const signOut = (tab) => tab.getByRole("button", { name: "Sign out" });
    const current = async (email) => {
      const response = await page.request.get(session);
      expect(response.status()).toBe(200);
      expect((await response.json()).email).toBe(email);
      return response.headers()[pin];
    };
    const replace = async (email) => {
      await signOut(other).click();
      await other.getByLabel("email").fill(email);
      await other.getByLabel("password").fill(password);
      await other.getByRole("button", { name: "Sign in", exact: true }).click();
      await expect(other.locator("#who")).toContainText(email);
      return current(email);
    };
    const stored = async () => {
      const row = await page.request.get(task);
      const history = await page.request.get(task + "/history");
      expect([row.status(), history.status()]).toEqual([200, 200]);
      return [await row.text(), await history.text()];
    };
    const before = await stored();
    const observe = (method, endpoint) => page.waitForResponse((response) =>
      response.url() === endpoint && response.request().method() === method);
    const refused = async (response, stale, email, live) => {
      expect(response.status()).toBe(401);
      expect(stale).toMatch(/^[a-f0-9]{64}$/);
      expect(response.request().headers()[pin]).toBe(stale);
      expect(live).not.toBe(stale);
      if (response.request().method() === "DELETE") await unconfirmedSignOut(page);
      else await expect(page.getByRole("heading", { name: /Sign in to/ })).toBeVisible();
      await expect(page.locator("#who")).toBeEmpty();
      await expect(page.locator("#nav")).toBeEmpty();
      await expect(page.locator(".view-title")).toHaveCount(0);
      expect(await current(email)).toBe(live);
      expect(await stored()).toEqual(before);
    };

    await other.goto(url("#/task/1"));
    await expect(other.locator("#who")).toContainText(owner);
    await page.goto(url("#/task/1"));
    await expect(add).toBeEnabled();
    await expect(page.locator(".hist > li")).toHaveCount(1);
    const csvTab = await page.context().newPage();
    await csvTab.goto(url("#/task"));
    const csv = csvTab.getByRole("link", { name: "Export CSV" });
    await expect(csv).toHaveAttribute("href", "/api/task?format=csv");
    const downloads = [];
    csvTab.on("download", (download) => downloads.push(download.suggestedFilename()));
    const listTab = await page.context().newPage();
    await listTab.goto(url("#/task"));
    await listTab.getByLabel("search", { exact: true }).fill("private phrase");
    await expect(listTab.locator(".pager")).toContainText("0 rows");
    const first = await current(owner);
    const next = await replace(second);
    // Session discovery on the next visit must precede reuse of the query.
    await listTab.goto(url("#/task/1"));
    await expect(listTab.locator("#who")).toContainText(second);
    await routeReads(listTab, fixture.baseURL, "task", ["task/window?page=1"], async () => {
      await expect(listTab.getByLabel("search", { exact: true })).toHaveValue("");
      await expect(listTab.locator(".view-title")).toHaveText("Shared");
    });
    await listTab.close();
    const staleDashboard = await page.request.get(url("api/~dashboard"), { headers: { [pin]: first } });
    expect(staleDashboard.status()).toBe(401);
    expect(await staleDashboard.text()).not.toContain("count_rows");
    const staleLabels = await page.request.get(url("api/~labels?entity=member"), { headers: { [pin]: first } });
    expect(staleLabels.status()).toBe(401);
    expect(await staleLabels.text()).not.toContain("example.test");
    const action = task + "/actions/add_point";
    const [write] = await Promise.all([observe("POST", action), add.click()]);
    await refused(write, first, second, next);

    const [download] = await Promise.all([
      csvTab.waitForResponse(url("api/task?format=csv")), csv.click(),
    ]);
    expect(download.status()).toBe(401);
    expect(download.request().headers()[pin]).toBe(first);
    await expect(csvTab.getByRole("heading", { name: /Sign in to/ })).toBeVisible();
    expect(downloads).toEqual([]);
    await csvTab.close();

    await page.reload();
    await expect(page.locator("#who")).toContainText(second);
    await expect(page.locator(".hist > li")).toHaveCount(1);
    const again = await replace(owner);
    const requests = [];
    const record = req => {
      if (req.url().startsWith(url("api/"))) requests.push([req.method(), req.url()]);
    };
    page.on("request", record);
    const [logout] = await Promise.all([observe("DELETE", session), signOut(page).click()]);
    await refused(logout, next, owner, again);
    expect(requests).toEqual([["GET", session + "/csrf"], ["DELETE", session]]);
    requests.length = 0;
    const check = page.getByRole("button", { name: "Check session", exact: true });
    const [checked] = await Promise.all([observe("GET", session), check.click()]);
    expect(checked.status()).toBe(200);
    expect(checked.headers()[pin]).toBe(again);
    await expect(page.locator("#who")).toContainText(owner);
    expect(requests[0]).toEqual(["GET", session]);
    expect(requests.every(([method]) => method === "GET")).toBe(true);
    page.off("request", record);
    expect(await current(owner)).toBe(again);
    expect(await stored()).toEqual(before);

    // Hold the real response before the route can request its collection.
    await page.evaluate(() => {
      const original = window.fetch;
      window.fetch = async (...args) => {
        const response = await original(...args);
        if (new URL(response.url).pathname === "/api/session") {
          window.fetch = original;
          await new Promise((resolve) => { window.releaseSession = resolve; });
        }
        return response;
      };
      location.hash = "#/task";
    });
    await page.waitForFunction(() => !!window.releaseSession);
    const last = await replace(second);
    const [read] = await Promise.all([observe("GET", url("api/task/window?page=1")), page.evaluate(() => window.releaseSession())]);
    await refused(read, again, second, last);

    const [history] = await Promise.all([observe("GET", task + "/history"), page.goto(url("#/task/1"))]);
    expect(history.request().headers()[pin]).toBe(last);
    await expect(page.locator("#who")).toContainText(second);
    const [saved] = await Promise.all([observe("POST", action), add.click()]);
    expect(saved.status()).toBe(200);
    expect(saved.request().headers()[pin]).toBe(last);
    await expect(page.locator(".view-subtitle")).toHaveText("Points 4");
    const [row, audit] = await stored();
    expect(JSON.parse(row).points).toBe(4);
    expect(JSON.parse(audit).map(({ action, by }) => [action, by])).toEqual([["create", 1], ["update", 2]]);
  } finally { await stop(fixture); }
});

test("review a committed task action after a mirror failure without replaying it", async ({ page }) => {
  test.skip(!root, "set SEMAPRAX_WORKBOARD_ROOT to the workboard.spx projection");
  const fixture = await start(resolve(root));
  const url = path => new URL(path, fixture.baseURL).href;
  const task = url("api/task/1"), action = task + "/actions/add_point";
  const actions = page.getByRole("group", { name: "Task actions" });
  const increment = actions.getByRole("button", { name: "Add point", exact: true });
  const review = page.getByRole("button", { name: "Review current data", exact: true });
  const alert = page.getByRole("alert");
  const error = "mutation committed; persistence mirror recovery required";
  const requests = [];
  try {
    await createTask(page, url, "Estimate", 3);
    await page.goto(url("#/task/1"));
    const entries = page.locator(".hist > li");
    await expect(entries).toHaveCount(1);
    page.on("request", r => {
      if (r.url().startsWith(url("api/"))) requests.push([r.method(), r.url()]);
    });

    // Commit once on the real server, replacing only the response seen by the browser.
    await page.route(action, async route => {
      const response = await route.fetch();
      expect(response.status()).toBe(200);
      await route.fulfill({ status: 503, json: { error, committed: true } });
    }, { times: 1 });
    await increment.click();
    await expect(alert).toContainText("Change saved");
    await expect(actions).toHaveCount(0);
    await expect(page.getByRole("button", { name: "Delete", exact: true })).toHaveCount(0);
    await expect(page.getByRole("link", { name: "Edit", exact: true })).toHaveCount(0);
    const beforeReview = requests.length;
    await review.click();
    await expect(page).toHaveURL(url("#/task/1"));
    await expect(page.locator(".view-subtitle")).toHaveText("Points 4");
    await expect(entries).toHaveCount(2);
    await expect(entries.first()).toContainText("points: 3 → 4");
    await expect(review).toHaveCount(0);
    const reads = requests.slice(beforeReview);
    expect(reads.every(([method]) => method === "GET")).toBe(true);
    expect(reads).toContainEqual(["GET", task]);
    expect(reads).toContainEqual(["GET", task + "/history"]);
    expect(requests.filter(([method]) => method !== "GET")).toEqual([["POST", action]]);

    // A truthy string is not a commit confirmation. This response has no server write.
    await page.route(action, route => route.fulfill({
      status: 503, json: { error, committed: "true" },
    }), { times: 1 });
    await increment.click();
    await expect(alert).toContainText("Action unavailable");
    await expect(alert).not.toContainText("Change saved");
    await expect(review).toHaveCount(0);
    const history = await page.request.get(task + "/history");
    expect(history.status()).toBe(200);
    expect((await history.json()).map(entry => entry.action)).toEqual(["create", "update"]);
  } finally { await stop(fixture); }
});

test("Workboard explains the story points rule without replacing other validation errors", async ({ page }) => {
  test.skip(!root, "set SEMAPRAX_WORKBOARD_ROOT to the workboard.spx projection");
  const fixture = await start(resolve(root));
  const url = path => new URL(path, fixture.baseURL).href;
  const title = page.getByLabel("Task title", { exact: true });
  const points = page.getByLabel("Story points", { exact: true });
  const explanation = "Enter zero or more story points.";
  const requests = [];
  page.on("request", req => {
    if (req.url().startsWith(url("api/"))) requests.push([req.method(), req.url()]);
  });
  try {
    await createTask(page, url, "Estimate", 3);
    const csrf = await page.request.get(url("api/session/csrf"));
    const rejected = await page.request.post(url("api/task"), {
      headers: { "x-csrf-token": (await csrf.json()).token },
      data: { title: "", points: -1, stage: "Open", review: "Open" },
    });
    expect(rejected.status()).toBe(400);
    const { errors } = await rejected.json();
    expect(errors).toEqual([
      { field: "title", message: expect.stringMatching(/string_len\(title\) > 0/) },
      { field: "points", message: expect.stringMatching(/points >= 0/) },
    ]);

    for (const [path, submit] of [["new", "Create"], ["1/edit", "Save"]]) {
      await page.goto(url("#/task/" + path));
      const button = page.getByRole("button", { name: submit, exact: true });
      await expect(button).toBeVisible();
      requests.length = 0;
      await title.fill("");
      await points.fill("-1");
      await button.click();
      await expect(title).toBeFocused();
      await expect(title).toHaveAccessibleDescription(errors[0].message);
      await expect(points).toHaveAttribute("aria-invalid", "true");
      await expect(points).toHaveAccessibleDescription(explanation);

      await title.fill("Estimate");
      await button.click();
      await expect(points).toBeFocused();
      await expect(points).toHaveAccessibleDescription(explanation);
      await expect(title).not.toHaveAttribute("aria-invalid", "true");
      await points.fill("1.5");
      await button.click();
      await expect(points).toHaveAccessibleDescription("must be an integer within the signed 64-bit range");
      expect(requests).toEqual([]);
    }

    await points.fill("0");
    await page.getByRole("button", { name: "Save", exact: true }).click();
    await expect(page).toHaveURL(url("#/task/1"));
    await expect(page.locator(".view-subtitle")).toHaveText("Points 0");
    expect(requests.filter(([method]) => method !== "GET")).toEqual([["PUT", url("api/task/1")]]);
    const stored = await page.request.get(url("api/task"));
    expect(await stored.json()).toEqual([{ id: 1, title: "Estimate", points: 0, stage: "Open", review: "Open" }]);
  } finally { await stop(fixture); }
});

test("reapply a draft to each reviewed row before explicitly saving", async ({ page }) => {
  test.skip(!root, "set SEMAPRAX_WORKBOARD_ROOT to the workboard.spx projection");
  const fixture = await start(resolve(root));
  const url = (path) => new URL(path, fixture.baseURL).href;
  const task = url("api/task/1");
  const title = page.getByLabel("Task title"), points = page.getByLabel("Story points");
  const draft = "Local estimate";
  const history = async () => {
    const response = await page.request.get(task + "/history");
    expect(response.status()).toBe(200);
    return response.text();
  };
  const save = async (guard, status) => {
    const pending = page.waitForResponse((r) => r.url() === task && r.request().method() === "PUT");
    await page.getByRole("button", { name: "Save", exact: true }).click();
    const response = await pending;
    expect(response.status()).toBe(status);
    expect(response.request().headers()["x-semaprax-if-row"]).toBe(guard);
  };
  try {
    await createTask(page, url, "Estimate", 9007199254740992);
    const other = await page.context().newPage();
    await other.goto(url("#/task/1"));
    const initial = page.waitForResponse(task);
    await page.goto(url("#/task/1/edit"));
    let guard = (await initial).headers()["x-semaprax-row"];
    expect(guard).toMatch(/^[a-f0-9]{64}$/);
    await title.fill(draft);
    let current = "9007199254740992";
    const requests = [];
    page.on("request", (request) => requests.push(request.method()));

    // The second remote edit lands after reapplication but before Save.
    for (const remote of ["9007199254740993", "9007199254740994"]) {
      await other.getByRole("button", { name: "Add point", exact: true }).click();
      await expect(other.locator(".view-subtitle")).toHaveText("Points " + remote);
      const before = await history();
      await save(guard, 412);
      expect(await history()).toBe(before);

      const reviewed = page.waitForResponse((r) => r.url() === task && r.request().method() === "GET");
      await page.getByRole("button", { name: "Compare changes" }).click();
      const next = (await reviewed).headers()["x-semaprax-row"];
      expect(next).toMatch(/^[a-f0-9]{64}$/);
      expect(next).not.toBe(guard);
      const changes = page.getByRole("region", { name: "Stored changes" });
      await expect(changes).toContainText(remote);
      await expect(points).toHaveValue(current);
      await expect(title).toHaveValue(draft);
      const count = requests.length;
      await changes.getByRole("button", { name: "Reapply my edits" }).click();
      await expect(points).toHaveValue(remote);
      await expect(title).toHaveValue(draft);
      await expect(changes).toHaveCount(0);
      expect(requests).toHaveLength(count);
      guard = next;
      current = remote;
    }

    await save(guard, 200);
    await expect(page.locator(".view-subtitle")).toHaveText("Points " + current);
    expect(requests.filter((method) => method !== "GET")).toEqual(["PUT", "PUT", "PUT"]);
    expect(await (await page.request.get(task)).text()).toContain('"title":"Local estimate","points":9007199254740994');
    const audit = await history();
    expect(JSON.parse(audit).map((entry) => entry.action)).toEqual(["create", "update", "update", "update"]);
    expect(audit).toContain('"title":["Estimate","Local estimate"]');
  } finally { await stop(fixture); }
});

test("Workboard locks a saving draft, restores error focus and ignores a late PUT after Cancel", async ({ page }) => {
  test.skip(!root, "set SEMAPRAX_WORKBOARD_ROOT to the workboard.spx projection");
  const fixture = await start(resolve(root));
  const url = path => new URL(path, fixture.baseURL).href;
  const title = page.getByLabel("Task title"), points = page.getByLabel("Story points");
  const form = page.locator("form").filter({ has: title });
  const controls = [title, points, page.getByLabel("Delivery stage"), page.getByLabel("Review status"),
    form.locator('button[type="submit"]')];
  const saving = page.getByText("Saving…", { exact: true });
  const writes = [];
  const submit = async status => {
    await page.getByRole("button", { name: "Save", exact: true }).click();
    await page.waitForFunction(() => !!window.releasePut);
    expect(await page.evaluate(() => window.putStatus)).toBe(status);
    await expect(form).toHaveAttribute("aria-busy", "true");
    await expect(saving).toBeVisible();
    for (const control of controls) await expect(control).toBeDisabled();
    await form.evaluate(node => node.requestSubmit());
  };
  const release = () => page.evaluate(() => {
    window.releasePut();
    delete window.releasePut;
  });
  const enabled = async () => {
    await expect(form).not.toHaveAttribute("aria-busy", "true");
    await expect(saving).toBeHidden();
    for (const control of controls) await expect(control).toBeEnabled();
  };
  try {
    await createTask(page, url, "Estimate", 3);
    await page.goto(url("#/task/1/edit"));
    await title.fill("Submitted");
    await points.fill("5");
    page.on("request", req => {
      if (req.method() === "PUT") writes.push([req.url(), req.postDataJSON()]);
    });
    // Hold each response after the network round trip. The second PUT commits
    // on the server before Cancel takes us back to the detail page.
    await page.evaluate(() => {
      const original = window.fetch;
      window.fetch = async (path, opts) => {
        const response = await original(path, opts);
        if (opts?.method !== "PUT") return response;
        const body = await response.text();
        window.putStatus = response.status;
        await new Promise(resolve => { window.releasePut = resolve; });
        return { status: response.status, headers: response.headers, text: async () => body };
      };
    });
    const message = "Recheck the estimate.";
    await page.route(url("api/task/1"), route => route.fulfill({
      status: 400, json: { errors: [{ field: "points", message }] },
    }), { times: 1 });
    await submit(400);
    await release();
    await expect(points).toBeFocused();
    await expect(points).toHaveAttribute("aria-invalid", "true");
    await expect(points).toHaveAccessibleDescription(message);
    await expect(points).toHaveValue("5");
    await expect(title).toHaveValue("Submitted");
    await enabled();

    await points.fill("6");
    await submit(200);
    await page.getByRole("link", { name: "Cancel", exact: true }).click();
    await expect(page.locator(".view-subtitle")).toHaveText("Points 6");
    await page.getByRole("link", { name: "Edit", exact: true }).click();
    await title.fill("New draft");
    await release();
    await enabled();
    await expect(page).toHaveURL(url("#/task/1/edit"));
    await expect(title).toHaveValue("New draft");
    expect(writes).toEqual([5, 6].map(points => [url("api/task/1"),
      { title: "Submitted", points, stage: "Open", review: "Open" }]));
  } finally { await stop(fixture); }
});

test("clear an own-password draft after an uncertain dispatched save", async ({ page }) => {
  test.skip(!root, "set SEMAPRAX_WORKBOARD_ROOT to the workboard.spx projection");
  const fixture = await start(resolve(root));
  const url = path => new URL(path, fixture.baseURL).href;
  const member = url("api/member/1"), csrf = url("api/session/csrf");
  const writes = [];
  try {
    await createTask(page, url, "Estimate", 3);
    await page.goto(url("#/member/1/edit"));
    const password = page.getByLabel("password", { exact: true });
    const save = page.getByRole("button", { name: "Save", exact: true });
    await expect(password).toBeVisible();
    await password.fill("replacement-passphrase");
    const original = await password.elementHandle();
    page.on("request", request => {
      if (request.method() === "PUT" && request.url() === member) writes.push(request);
    });

    // No mutation is dispatched when CSRF acquisition fails.
    await page.route(csrf, route => route.abort("failed"), { times: 1 });
    await save.click();
    await expect(save).toBeVisible();
    await expect(save).toBeEnabled();
    await expect(password).toHaveValue("replacement-passphrase");
    expect(writes).toHaveLength(0);

    // The real server commits once; the browser never receives its reply.
    await page.route(member, async route => {
      const response = await route.fetch();
      expect(response.status()).toBe(200);
      await route.abort("failed");
    }, { times: 1 });
    await save.click();
    const review = page.getByRole("button", { name: "Review current data", exact: true });
    await expect(review).toBeVisible();
    await expect(save).toHaveCount(0);
    await expect(page.locator("form")).toHaveCount(0);
    await expect(page.getByRole("button", { name: "Compare changes", exact: true })).toHaveCount(0);
    expect(await original.evaluate(node => node.value)).toBe("");
    expect(writes).toHaveLength(1);
    const session = page.waitForResponse(response => response.url() === url("api/session") && response.request().method() === "GET");
    await review.click();
    expect((await session).status()).toBe(401);
    await expect(page.getByRole("heading", { name: /Sign in to/ })).toBeVisible();
    expect(writes).toHaveLength(1);
  } finally { await stop(fixture); }
});
