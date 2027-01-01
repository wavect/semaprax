import { routeReads } from "./route-reads.mjs";
import { mutationIsolation } from "./mutation-isolation.mjs";
import { expect } from "@playwright/test";

// Continue the signed-in TeamDesk smoke test. Delay only the chosen collection
// read. The session, other collections and both authentication writes stay real.
export async function routeIsolation(page, baseURL) {
  const errors = [];
  const onError = (error) => errors.push(error.message);
  page.on("pageerror", onError);
  const go = (path) => page.goto(new URL("#/" + path, baseURL).href);
  const task = page.getByRole("row").filter({ hasText: "Browser smoke task" });
  const filter = page.getByLabel("filter status");
  const search = page.getByLabel("search", { exact: true });
  const heading = page.getByRole("heading", { name: "Task list", exact: true });
  await page.evaluate(() => {
    const original = window.fetch;
    const probe = window.routeProbe = { original, reads: [], writes: [], pending: 0 };
    window.fetch = async (url, opts) => {
      if (url === "/api/session" && opts.method !== "GET") probe.writes.push(opts.method);
      if (opts?.method === "GET") probe.reads.push(url);
      if (url === "/api/team/window?page=1" && probe.next) {
        const mode = probe.next;
        probe.next = null;
        if (mode === "malformed") return Response.json({ page: 1, total: 1, rows: [{ id: 1 }] });
        if (mode === "failed") return Response.json({ page: 1, total: 0, rows: [] }, { status: 503 });
        await new Promise((resolve) => { probe.release = resolve; });
        if (mode === "reject") throw new Error("late read failure");
        // Use the same task boundary as the rejected read. No network or
        // response stream remains between release and the stale continuation.
        return { status: 200, text: async () => JSON.stringify({ page: 1, total: 0, rows: [] }) };
      }
      if (!probe.next && !probe.release) return original(url, opts);
      // Wait until even the slower sibling collection bodies have arrived
      // before releasing the held read, so it really completes the old load.
      probe.pending++;
      const response = await original(url, opts);
      const text = await response.text();
      probe.pending--;
      return { status: response.status, headers: response.headers, text: async () => text };
    };
  });
  const arm = (mode) => page.evaluate((mode) => {
    window.routeProbe.reads = [];
    window.routeProbe.next = mode;
  }, mode);
  const teamOnly = async () => {
    expect(await page.evaluate(() => window.routeProbe.reads)).toEqual(["/api/session", "/api/team/window?page=1"]);
  };
  try {
    for (const mode of ["success", "reject"]) {
      const old = await heading.elementHandle();
      await arm(mode);
      await go("team");
      await page.waitForFunction(() => window.routeProbe.release && !window.routeProbe.pending);
      await teamOnly();
      // The old list is still displayed during loading. Wait for its actual
      // replacement before releasing the stale response.
      await go("task");
      await old.waitForElementState("hidden");
      await old.dispose();
      await expect(heading).toBeVisible();
      await page.evaluate(() => {
        window.routeProbe.release();
        window.routeProbe.release = null;
      });
      // Wait for a fresh filtered window before checking the live view.
      const q = mode === "success" ? "smoke" : "Browser";
      const refreshed = page.waitForResponse(new URL("api/task/window?page=1&q=" + q + "&filter.status=Doing&labels=page", baseURL).href);
      const previous = await task.elementHandle();
      await search.fill(q);
      expect((await refreshed).status()).toBe(200);
      await previous.waitForElementState("hidden");
      await previous.dispose();
      await expect(task).toBeVisible();
      await expect(filter).toHaveValue("Doing");
    }

    for (const mode of ["failed", "malformed"]) {
      await arm(mode);
      await page.goBack();
      const retry = page.getByRole("button", { name: "Retry" });
      await expect(retry).toBeVisible();
      await teamOnly();
      await expect(page.getByText("No rows.", { exact: true })).toHaveCount(0);
      await retry.click();
      await expect(page.getByRole("heading", { name: "Team list", exact: true })).toBeVisible();
      await page.goForward();
      await expect(task).toBeVisible();
    }

    await routeReads(page, baseURL, "team/1", ["team/1", "team/1/links?limit=5", "~labels?entity=member", "team/1/history"], async () => {
      await expect(page.locator(".hist")).toBeVisible();
      await expect(page.locator('#main a[href="#/member/1"]')).toHaveText("Browser Smoke Admin");
      await expect(page.locator('#main a[href="#/project/1"]')).toHaveText("Browser Smoke Project");
      await expect(page.getByRole("heading", { name: "Asset (via team_id) · 0" })).toBeVisible();
    });
    const labels = (...paths) => "~labels?entity=" + paths.join("&entity=");
    const auditLabels = labels("team", "member", "customer", "project", "milestone", "sprint", "task", "ticket", "invoice", "vendor");
    await routeReads(page, baseURL, "~audit", ["audit", auditLabels], async () => {
      await expect(page.getByRole("heading", { name: "Audit log" })).toBeVisible();
      await expect(page.locator(".hist > li > .mut").filter({ hasText: "Browser Smoke Admin" }).first()).toBeVisible();
      await expect(page.locator('.hist a[href="#/project/1"]').filter({ hasText: "Browser Smoke Project" }).first()).toBeVisible();
    });
    const references = labels("member", "project", "milestone", "sprint");
    const endpoint = new URL("api/" + references, baseURL).href;
    const batch = page.waitForResponse(endpoint);
    await routeReads(page, baseURL, "task/new", [references], async () => {
      await expect(page.getByRole("heading", { name: "New Task" })).toBeVisible();
      await expect(page.getByLabel("project_id").locator('option[value="1"]')).toHaveText("Browser Smoke Project");
    });
    const groups = await (await batch).json();
    expect(groups).toEqual([
      { entity: "member", labels: [{ id: 1, label: "Browser Smoke Admin" }] },
      { entity: "project", labels: [{ id: 1, label: "Browser Smoke Project" }] },
      { entity: "milestone", labels: [{ id: 1, label: "Browser milestone" }] },
      { entity: "sprint", labels: [{ id: 1, label: "Browser sprint" }] },
    ]);
    await routeReads(page, baseURL, "task/1/edit", ["task/1", references], async () => {
      await expect(page.getByLabel("title")).toHaveValue("Browser smoke task");
      await expect(page.getByLabel("member_id")).toHaveValue("1");
    });
    await routeReads(page, baseURL, "project/1/edit", ["project", labels("team", "customer")], async () => {
      await expect(page.getByLabel("code")).toHaveValue("SMOKE604");
    });
    // A readable task can refer to an unavailable target. Neither a stale
    // label nor a link may survive from the previous view.
    const hostile = "<img src=x onerror=alert(1)> & Plan";
    const body = '[{"entity":"member","labels":[]},{"entity":"project","labels":[' +
      '{"id":9007199254740992,"label":"Other"},{"id":9007199254740993,"label":' + JSON.stringify(hostile) +
      '}]},{"entity":"milestone","labels":[]},{"entity":"sprint","labels":[]}]';
    const mock = (route) => route.fulfill({ contentType: "application/json", body });
    await page.route(endpoint, mock, { times: 1 });
    const first = "task/window?page=1&labels=page";
    const listURL = new URL("api/" + first, baseURL).href;
    await page.route(listURL, async route => {
      const response = await route.fetch();
      const json = await response.json();
      json.labels = json.labels.map(({ entity }) => ({ entity, labels: [] }));
      await route.fulfill({ response, json });
    }, { times: 1 });
    await routeReads(page, baseURL, "task", [first], async () => {
      await expect(task).toBeVisible();
      await expect(task.locator('a[href="#/project/1"], a[href="#/member/1"]')).toHaveCount(0);
      await expect(task.getByText("#1", { exact: true })).toHaveCount(4);
    });
    await routeReads(page, baseURL, "task/new", [references], async () => {
      const field = page.getByLabel("project_id");
      await expect(field.locator("option")).toHaveText(["— select —", "Other", hostile]);
      await field.selectOption("9007199254740993");
      await expect(field).toHaveValue("9007199254740993");
      await expect(page.locator("form img")).toHaveCount(0);
    });
    const loaded = page.waitForResponse(listURL);
    await routeReads(page, baseURL, "task", [first], async () => {
      await expect(task).toBeVisible();
      await expect(task.getByRole("link", { name: "Browser Smoke Project" })).toBeVisible();
      await expect(task.getByRole("link", { name: "Browser Smoke Admin" })).toBeVisible();
    });

    const listing = await (await loaded).json();
    expect(listing.labels).toEqual(groups);
    await checkPageLabels(page, baseURL, listing, task, search, hostile);

    await search.fill("Browser smoke");
    await filter.selectOption("Doing");
    await page.getByRole("button", { name: "Sign out" }).evaluate((button) => {
      button.click();
      button.click();
    });
    await expect(page.getByRole("heading", { name: /Sign in to/ })).toBeVisible();
    await expect(page.locator("#who")).toBeEmpty();
    await expect(page.locator("#nav")).toBeEmpty();
    await expect(task).toHaveCount(0);
    expect((await page.request.get(new URL("api/session", baseURL).href)).status()).toBe(401);
    await page.getByLabel("email").fill("smoke-admin@example.test");
    await page.getByLabel("password").fill("browser-smoke-passphrase");
    await page.getByRole("button", { name: "Sign in" }).evaluate((button) => {
      button.form.requestSubmit();
      button.form.requestSubmit();
    });
    await expect(page.getByRole("button", { name: "Sign out" })).toBeVisible();
    await go("task");
    await expect(task).toBeVisible();
    await expect(search).toHaveValue("");
    await expect(filter).toHaveValue("");
    await expect(page.getByRole("link", { name: "Export CSV" })).toHaveAttribute("href", "/api/task?format=csv");
    expect(await page.evaluate(() => window.routeProbe.writes)).toEqual(["DELETE", "POST"]);
    await page.evaluate(() => { window.fetch = window.routeProbe.original; });
    await mutationIsolation(page, baseURL);
    expect(errors).toEqual([]);
  } finally {
    await page.evaluate(() => {
      window.fetch = window.routeProbe.original;
      delete window.routeProbe;
    });
    page.off("pageerror", onError);
  }
}

// Refresh in place. A new page must replace even a previously readable label.
async function checkPageLabels(page, baseURL, listing, task, search, hostile) {
  const url = new URL("api/task/window?page=1&q=smoke&labels=page", baseURL).href;
  const refresh = async (json) => {
    await page.route(url, route => route.fulfill({ json }), { times: 1 });
    await search.fill("smoke");
  };
  const [member, project, milestone, sprint] = listing.labels;
  const withProjects = labels => [member, { ...project, labels }, milestone, sprint];
  await refresh({ ...listing, labels: withProjects([]) });
  await expect(task.locator('a[href="#/project/1"]')).toHaveCount(0);
  await expect(task.getByText("#1", { exact: true })).toBeVisible();
  await expect(task.locator('a[href="#/member/1"]')).toHaveText("Browser Smoke Admin");
  await search.clear();
  await expect(task.locator('a[href="#/project/1"]')).toHaveText("Browser Smoke Project");

  const [row] = listing.rows;
  const rows = [row, { ...row, id: 2, project_id: 2 }];
  const one = { id: 1, label: hostile }, two = { id: 2, label: "Second" };
  await refresh({ ...listing, total: 2, rows, labels: withProjects([one, two]) });
  await expect(task.locator('a[href="#/project/1"]')).toHaveText(hostile);
  await expect(task.locator('a[href="#/project/2"]')).toHaveText("Second");
  await expect(task.locator("img")).toHaveCount(0);
  await search.clear();
  await expect(task.locator('a[href="#/project/1"]')).toHaveText("Browser Smoke Project");

  for (const labels of [
    [project, member, milestone, sprint],
    withProjects([one, { id: 3, label: "Unrelated" }]),
    withProjects([one, one]),
    withProjects([two, one]),
  ]) {
    await refresh({ ...listing, total: 2, rows, labels });
    await expect(page.getByRole("alert")).toContainText("Cannot reach the server");
    await expect(page.locator("tbody, .board, .pager")).toHaveCount(0);
    await page.getByRole("button", { name: "Retry" }).click();
    await expect(task.locator('a[href="#/project/1"]')).toHaveText("Browser Smoke Project");
  }
}
