import { readFileSync } from "node:fs";
import { expect, test } from "@playwright/test";
import { start, stop } from "./fixture.mjs";
import { routeReads } from "./route-reads.mjs";

function setupWriter(page, api) {
  return async (path, data, status = 201) => {
    const csrf = await page.request.get(api("session/csrf"));
    const response = await page.request.post(api(path), {
      headers: { "x-csrf-token": (await csrf.json()).token }, data,
    });
    expect(response.status()).toBe(status);
  };
}

async function customers(post) {
  for (const [id, company] of [[1, "North"], [2, "South"]]) {
    const email = id + "@example.test";
    await post("customer", { company, contact: "Support", email, phone: "555", tier: "Free", seats: 1 });
    await post("contact", { customer_id: id, name: company + " contact", email, phone: "555" });
  }
}

test("detail links isolate readable children, reject malformed groups and discard late replies", async ({ page }) => {
  const root = process.env.SEMAPRAX_WEBAPP_ROOT;
  test.skip(!root, "set SEMAPRAX_WEBAPP_ROOT to the TeamDesk projection");
  const fixture = await start(root);
  const { baseURL } = fixture;
  const api = path => new URL("api/" + path, baseURL).href;
  const post = setupWriter(page, api);
  try {
    await post("team", { name: "Accounts", description: "Customer support" });
    await customers(post);
    await post("invoice", { customer_id: 1, number: "INV-private", amount: 5, paid: false });
    const path = "customer/1/links", endpoint = api(path);
    const groups = ["contact", "project", "ticket", "invoice"].map(entity => ({
      entity, field: "customer_id", labels: [],
    }));
    const item = { id: 1, label: "North contact" };
    groups[0].labels.push(item);
    const unrestricted = await page.request.get(endpoint);
    expect(await unrestricted.json()).toEqual([...groups.slice(0, 3),
      { ...groups[3], labels: [{ id: 1, label: "INV-private" }] }]);

    const email = "viewer@example.test", password = "browser-viewer-passphrase";
    await post("member", { team_id: 1, name: "Reader", email, password, role: "Viewer", active: true });
    await post("session", { login: email, password }, 200);
    const pin = (await page.request.get(api("session"))).headers()["x-semaprax-session"];
    expect(pin).toMatch(/^[a-f0-9]{64}$/);
    for (const [route, status] of [
      ["customer/1/links?extra", 400], ["customer/01/links", 404], ["customer/9/links", 404],
      ["customer/9223372036854775808/links", 404], ["customer/1/%6cinks", 404],
      ["invoice/1/links", 404], // the viewer cannot read the invoice itself
    ]) expect((await page.request.get(api(route))).status(), route).toBe(status);
    const get = headers => page.request.get(endpoint, { headers });
    expect((await get({ "x-semaprax-session": "stale" })).status()).toBe(401);
    const mismatch = await get({ "x-semaprax-source": "stale" });
    expect(mismatch.status()).toBe(412);
    expect(mismatch.headers()["x-semaprax-source-mismatch"]).toBe("1");
    const csrf = await page.request.get(api("session/csrf"));
    const refused = await page.request.delete(endpoint, {
      headers: { "x-csrf-token": (await csrf.json()).token, "x-semaprax-session": pin },
    });
    expect(refused.status()).toBe(405);
    expect(await (await get({ "x-semaprax-session": pin })).json()).toEqual(groups);
    const preview = path + "?limit=5", limited = api(preview);
    const expected = groups.map(group => ({ ...group, total: group.labels.length }));
    const incoming = page.waitForResponse(limited);
    const north = page.locator('#main a[href="#/contact/1"]');
    const history = page.locator(".hist");
    await routeReads(page, baseURL, "customer/1", ["customer/1", preview, "~labels?entity=member", "customer/1/history"], async () => {
      await expect(history).toBeVisible();
      await expect(north).toHaveText("North contact");
      await expect(page.getByRole("heading", { name: "Invoice (via customer_id) · 0" })).toBeVisible();
      await expect(page.locator("#main")).not.toContainText("South contact");
    });
    const response = await incoming;
    expect(response.request().headers()["x-semaprax-session"]).toBe(pin);
    expect(response.request().headers()["x-semaprax-source"]).toMatch(/^sha256:[0-9a-f]{64}$/);
    expect(await response.json()).toEqual(expected);
    await north.click();
    await expect(page.getByRole("heading", { name: "Contact North contact" })).toBeVisible();
    await expect(page.locator('dd a[href="#/customer/1"]')).toHaveText("North");
    await expect(history).toBeVisible();

    const visit = id => page.goto(new URL("#/customer/" + id, baseURL).href);
    const contacts = changes => [{ ...expected[0], ...changes }, ...expected.slice(1)];
    const six = Array.from({ length: 6 }, (_, i) => ({ ...item, id: i + 1 }));
    const invalid = [
      groups, // The query-free wire shape cannot establish a preview total.
      expected.slice(0, 3), [expected[1], expected[0], ...expected.slice(2)],
      [...expected.slice(0, 3), { ...expected[3], field: "team_id" }],
      contacts({ extra: true }),
      ...["1", -1, 0, 1.5, 2, 6].map(total => contacts({ total })),
      contacts({ total: 6, labels: six }),
      contacts({ total: Number.MAX_SAFE_INTEGER + 1, labels: six.slice(0, 5) }),
      ...[[item, item], [{ ...item, id: "1" }], [{ ...item, id: 0 }], [{ ...item, label: false }]]
        .map(labels => contacts({ total: labels.length, labels })),
    ];
    const retry = page.getByRole("button", { name: "Retry" });
    // Keep interception active across retries and the following history read.
    let reply;
    const inject = route => route.fulfill(reply);
    await page.route(limited, inject);
    for (const json of invalid) {
      reply = { json };
      if (json === invalid[0]) await visit(1);
      else {
        const previous = await retry.elementHandle();
        await retry.click();
        await previous.waitForElementState("hidden");
        await previous.dispose();
      }
      await expect(page.getByRole("alert")).toContainText("Cannot reach the server");
      await expect(retry).toBeVisible();
      await expect(page.locator(".hist, #main dl")).toHaveCount(0);
      await expect(north).toHaveCount(0);
    }
    const hostile = "<img src=x onerror=alert(1)> & Co";
    const body = JSON.stringify(contacts({ total: 2 })).replace(JSON.stringify(item),
      '{"id":9007199254740992,"label":"Other"},{"id":9007199254740993,"label":' + JSON.stringify(hostile) + '}');
    reply = { contentType: "application/json", body };
    await retry.click();
    await expect(page.locator('#main a[href="#/contact/9007199254740993"]')).toHaveText(hostile);
    await expect(page.locator('#main a[href="#/contact/9007199254740992"]')).toHaveText("Other");
    await expect(page.locator("#main img")).toHaveCount(0);
    await expect(history).toBeVisible();
    await page.unroute(limited, inject);
    await page.reload();
    await expect(north).toBeVisible();
    await expect(history).toBeVisible();

    // Hold the real response after its bytes arrive. A later navigation
    // must keep its own links and history when the old read finishes.
    await page.evaluate(() => {
      const original = window.fetch;
      window.fetch = async (url, opts) => {
        const response = await original(url, opts);
        if (url !== "/api/customer/2/links?limit=5") return response;
        const text = await response.text();
        await new Promise(resolve => { window.releaseLinks = resolve; });
        return { status: response.status, headers: response.headers, text: async () => text };
      };
    });
    const old = await north.elementHandle();
    await visit(2);
    await page.waitForFunction(() => !!window.releaseLinks);
    await visit(1);
    await old.waitForElementState("hidden");
    await old.dispose();
    await expect(history).toBeVisible();
    await page.evaluate(() => window.releaseLinks());
    await expect(north).toHaveText("North contact");
    await expect(page.locator('#main a[href="#/contact/2"]')).toHaveCount(0);
    await expect(page.getByRole("alert")).toHaveCount(0);
  } finally { await stop(fixture); }
});

test("incoming self-links keep exact IDs, stored order and numeric labels", async ({ page }) => {
  const root = process.env.SEMAPRAX_LINKS_ROOT;
  test.skip(!root, "set SEMAPRAX_LINKS_ROOT to the links.spx projection");
  const parent = "9007199254740992", child = "9007199254740993";
  const node = [child, parent].map(id => ({ id, node_id: parent, weight: "10" }));
  const fixture = await start(root, { version: 1, rows: { node }, next: { node: "9007199254740994" } });
  try {
    const path = "node/" + parent;
    const groups = await page.request.get(new URL("api/" + path + "/links", fixture.baseURL).href);
    const pairs = node.map(({ id }) => '{"id":' + id + ',"label":"#' + id + '"}');
    expect(await groups.text()).toBe('[{"entity":"node","field":"node_id","labels":[' + pairs.join(",") + ']}]');
    await page.goto(new URL("#/" + path, fixture.baseURL).href);
    const group = page.getByRole("heading", { name: "Node (via node_id) · 2" }).locator("..");
    await expect(group.locator("a")).toHaveText(["#" + child, "#" + parent]);
    await expect(group).not.toContainText("Showing the first");
    await expect(group.locator("a").first()).toHaveAttribute("href", "#/node/" + child);
    await expect(page.locator("dd a")).toHaveText("#" + parent);
  } finally { await stop(fixture); }
});

test("incoming links preview five rows and open the full filtered list", async ({ page }) => {
  const root = process.env.SEMAPRAX_LINKS_ROOT;
  test.skip(!root, "set SEMAPRAX_LINKS_ROOT to the links.spx projection");
  const parent = "9007199254740993";
  const node = Array.from({ length: 26 }, (_, i) =>
    ({ id: i === 25 ? parent : String(i + 1), node_id: parent, weight: "10" }));
  node.push({ id: "27", node_id: "1", weight: "10" });
  const fixture = await start(root, { version: 1, rows: { node }, next: { node: "9007199254740994" } });
  try {
    const incoming = page.waitForResponse(new URL("api/node/" + parent + "/links?limit=5", fixture.baseURL).href);
    await page.goto(new URL("#/node/" + parent, fixture.baseURL).href);
    const group = page.getByRole("heading", { name: "Node (via node_id) · 26" }).locator("..");
    await expect(group.locator("a")).toHaveText(["#1", "#2", "#3", "#4", "#5"]);
    await expect(group).toContainText("Showing the first 5 of 26.");
    expect(await (await incoming).json()).toEqual([{
      entity: "node", field: "node_id", total: 26,
      labels: [1, 2, 3, 4, 5].map(id => ({ id, label: "#" + id })),
    }]);
    await group.getByRole("button", { name: "View all Node rows via node_id" }).click();
    await expect(page.getByLabel("filter node_id")).toHaveValue(parent);
    await expect(page.locator(".pager")).toContainText("Page 1 of 2 · 26 rows");
    await expect(page.locator("tbody tr")).toHaveCount(25);
    await page.getByRole("button", { name: "Next ›" }).click();
    await expect(page.locator(".pager")).toContainText("Page 2 of 2 · 26 rows");
    await expect(page.locator("tbody tr")).toHaveCount(1);
  } finally { await stop(fixture); }
});

test("stored reference filters scope the browser window and CSV without loading targets", async ({ page }) => {
  const root = process.env.SEMAPRAX_WEBAPP_ROOT;
  test.skip(!root, "set SEMAPRAX_WEBAPP_ROOT to the TeamDesk projection");
  const fixture = await start(root);
  const api = path => new URL("api/" + path, fixture.baseURL).href;
  try {
    await customers(setupWriter(page, api));
    await page.goto(new URL("#/customer/1", fixture.baseURL).href);
    await expect(page.locator(".hist")).toBeVisible();
    const reads = [];
    page.on("request", req => {
      const url = new URL(req.url());
      if (url.pathname.startsWith("/api/")) reads.push(url.pathname + url.search);
    });
    await page.getByRole("button", { name: "View all Contact rows via customer_id" }).click();
    const filter = page.getByLabel("filter customer_id");
    const rows = page.locator("tbody tr");
    const csv = page.locator('a[download="contact.csv"]');
    await expect(filter).toHaveValue("1");
    await expect(rows).toHaveCount(1);
    await expect(rows).toContainText("North contact");
    expect(reads).toEqual(["/api/session", "/api/contact/window?page=1&filter.customer_id=1&labels=page"]);

    await filter.fill("2");
    await expect(rows).toHaveCount(1);
    await expect(rows).toContainText("South contact");
    await expect(csv).toHaveAttribute("href", "/api/contact?format=csv&filter.customer_id=2");
    const [download] = await Promise.all([page.waitForEvent("download"), csv.click()]);
    expect(readFileSync(await download.path(), "utf8")).toBe(
      "id,customer_id,name,email,phone\r\n2,2,South contact,2@example.test,555\r\n");

    reads.length = 0;
    for (const invalid of ["0", "01", "-1", "1e2", " 1", "9223372036854775808"]) {
      await filter.fill(invalid);
      await expect(filter).toHaveAttribute("aria-invalid", "true");
      await expect(page.getByRole("alert")).toContainText("customer_id");
      await expect(rows).toHaveCount(0);
      await expect(csv).not.toHaveAttribute("href", /./);
    }
    await page.getByLabel("search", { exact: true }).fill("contact");
    await expect(csv).not.toHaveAttribute("href", /./);
    expect(reads).toEqual([]);
    const exact = "9007199254740993";
    await filter.fill(exact);
    await expect(csv).toHaveAttribute("href", "/api/contact?format=csv&q=contact&filter.customer_id=" + exact);
    await expect(page.getByText("No rows.", { exact: true })).toBeVisible();
    expect(reads).toEqual(["/api/contact/window?page=1&q=contact&filter.customer_id=" + exact + "&labels=page"]);
    await filter.clear();
    await expect(rows).toHaveCount(2);
    await expect(csv).toHaveAttribute("href", "/api/contact?format=csv&q=contact");
  } finally { await stop(fixture); }
});
