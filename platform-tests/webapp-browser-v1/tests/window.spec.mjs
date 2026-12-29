import { expect, test } from "@playwright/test";
import { start, stop } from "./fixture.mjs";
import { routeReads } from "./route-reads.mjs";

test("Workboard windows sort and filter globally and isolate late or malformed replies", async ({ page }) => {
  const root = process.env.SEMAPRAX_WORKBOARD_ROOT;
  test.skip(!root, "set SEMAPRAX_WORKBOARD_ROOT to the workboard.spx projection");
  const task = Array.from({ length: 53 }, (_, i) => {
    const stage = i % 2 ? "Done" : "Open";
    return { id: String(i + 1), title: "Task " + (i + 1), points: String(53 - i), stage, review: stage };
  });
  const fixture = await start(root, { version: 1, rows: { task }, next: { task: "54" } });
  const { baseURL } = fixture;
  const windows = [], errors = [];
  page.on("pageerror", error => errors.push(error.message));
  page.on("request", request => {
    const url = new URL(request.url());
    if (url.pathname.startsWith("/api/task")) windows.push(url.pathname + url.search);
  });
  const list = "task/window?page=1", first = "/api/" + list;
  const pager = page.locator(".pager [role=status]");
  const button = name => page.getByRole("button", { name, exact: true });
  const search = page.getByLabel("search", { exact: true });
  const titles = page.locator(".view-grid .view-title");
  const next = button("Next ›");
  try {
    await routeReads(page, baseURL, "task", [list], async () => {
      await expect(pager).toHaveText("Page 1 of 3 · 53 rows");
      await expect(titles).toHaveText(task.slice(0, 25).map(row => row.title));
    });
    await next.click();
    await expect(pager).toHaveText("Page 2 of 3 · 53 rows");
    await next.click();
    await expect(pager).toHaveText("Page 3 of 3 · 53 rows");
    await expect(next).toBeDisabled();
    await expect(titles).toHaveText(["Task 51", "Task 52", "Task 53"]);
    await button("Board by stage").click();
    const lane = name => page.getByRole("region", { name, exact: true }).locator(".view-title");
    await expect(lane("Open")).toHaveText(["Task 51", "Task 53"]);
    await expect(lane("Done")).toHaveText(["Task 52"]);
    await button("Cards").click();
    await expect(titles).toHaveCount(3);
    await button("List").click();
    await expect(page.locator("tbody tr")).toHaveCount(3);
    expect(windows).toEqual([first, "/api/task/window?page=2", "/api/task/window?page=3"]);

    await page.getByLabel("filter stage").selectOption("Open");
    await expect(pager).toHaveText("Page 1 of 2 · 27 rows");
    const cells = page.locator("tbody tr td:nth-child(2)");
    await button("points").click();
    await expect(cells).toHaveText(task.filter(row => row.stage === "Open").reverse().slice(0, 25).map(row => row.title));
    await next.click();
    await expect(cells).toHaveText(["Task 3", "Task 1"]);
    const sort = "&filter.stage=Open&sort=points&dir=asc";
    expect(windows.slice(3)).toEqual([first + "&filter.stage=Open", first + sort, "/api/task/window?page=2" + sort]);

    // Hold the real response after its bytes arrive. Release in a later
    // browser task so the newer input or navigation has already rendered.
    const hold = async text => {
      await page.evaluate(() => {
        const original = window.fetch;
        window.fetch = async (url, opts) => {
          const response = await original(url, opts);
          if (!url.startsWith("/api/task/window?")) return response;
          window.fetch = original;
          const body = await response.text();
          await new Promise(resolve => { window.releaseWindow = resolve; });
          return { status: response.status, headers: response.headers, text: async () => body };
        };
      });
      await search.fill(text);
      await page.waitForFunction(() => !!window.releaseWindow);
    };
    const release = () => page.evaluate(() => {
      window.releaseWindow();
      delete window.releaseWindow;
    });
    await hold("Task 51");
    await search.fill("Task 53");
    await expect(cells).toHaveText(["Task 53"]);
    await release();
    await expect(cells).toHaveText(["Task 53"]);
    expect(windows.slice(-2)).toEqual([first + "&q=Task+51" + sort, first + "&q=Task+53" + sort]);
    await hold("Task 49");
    await page.goto(new URL("#/task/1", baseURL).href);
    await expect(page.locator("#main h1")).toHaveText("Task Task 1");
    await release();
    await expect(page.locator("#main h1")).toHaveText("Task Task 1");
    await expect(page.getByRole("alert")).toHaveCount(0);

    const row = { ...task[0], id: 1, points: 53 };
    const initial = new URL(first, baseURL).href;
    for (const json of [
      { page: 2, total: 1, rows: [row] }, { page: 1, total: "1", rows: [row] },
      { page: 1, total: 2, rows: [row] }, { page: 1, total: 2, rows: [row, row] },
      { page: 1, total: 1, rows: [{ ...row, points: "53" }] },
      { page: 1, total: 1, rows: [row], extra: true },
    ]) {
      await page.route(initial, route => route.fulfill({ json }), { times: 1 });
      await page.goto("about:blank");
      await page.goto(new URL("#/task", baseURL).href);
      await expect(page.getByRole("alert")).toContainText("Cannot reach the server");
      await expect(page.locator(".view-grid, .board, tbody, .pager")).toHaveCount(0);
    }
    await button("Retry").click();
    await expect(titles).toHaveCount(25);
    await search.fill("missing");
    await expect(pager).toHaveText("Page 1 of 1 · 0 rows");
    await expect(next).toBeDisabled();
    await expect(page.getByText("No rows.", { exact: true })).toBeVisible();
    expect(errors).toEqual([]);
  } finally { await stop(fixture); }
});

test("list links resolve a parent outside the window without fetching the collection", async ({ page }) => {
  const root = process.env.SEMAPRAX_LINKS_ROOT;
  test.skip(!root, "set SEMAPRAX_LINKS_ROOT to the links.spx projection");
  const parent = "9007199254740993";
  const node = Array.from({ length: 26 }, (_, i) =>
    ({ id: i === 25 ? parent : String(i + 1), node_id: parent, weight: "10" }));
  const fixture = await start(root, { version: 1, rows: { node }, next: { node: "9007199254740994" } });
  try {
    const reads = [];
    page.on("request", request => {
      const url = new URL(request.url());
      if (url.pathname.startsWith("/api/")) reads.push(url.pathname + url.search);
    });
    await page.goto(new URL("#/node", fixture.baseURL).href);
    const links = page.locator("tbody tr td:nth-child(2) a");
    await expect(links).toHaveCount(25);
    await expect(links.first()).toHaveAttribute("href", "#/node/" + parent);
    await expect(links.first()).toHaveText("#" + parent);
    const path = "/api/node/window?page=1&labels=page";
    expect(reads).toEqual([path]);

    // The first reference is to 2, not 1. Sorting labels by ID is invalid.
    const rows = [{ id: 1, node_id: 2, weight: 10, positive: true }, { id: 2, node_id: 1, weight: 10, positive: true }];
    const one = { id: 1, label: "#1" }, two = { id: 2, label: "#2" };
    const group = (...labels) => ({ entity: "node", labels });
    const load = async labels => {
      const json = { page: 1, total: 2, rows, labels };
      await page.route(new URL(path, fixture.baseURL).href, route => route.fulfill({ json }), { times: 1 });
      await page.reload();
    };
    for (const labels of [
      [], [{ entity: "other", labels: [two, one] }], [group(one, two)],
      [group(two, two)], [group(two, { id: 3, label: "#3" })],
    ]) {
      await load(labels);
      await expect(page.getByRole("alert")).toContainText(/invalid (window|labels)/);
      await expect(page.locator("tbody, .pager")).toHaveCount(0);
    }
    await load([group(one)]);
    await expect(links).toHaveText(["#1"]);
    const hidden = page.locator("tbody tr").first().locator("td").nth(1);
    await expect(hidden).toContainText("#2");
    await expect(hidden.locator("a")).toHaveCount(0);
  } finally { await stop(fixture); }
});
