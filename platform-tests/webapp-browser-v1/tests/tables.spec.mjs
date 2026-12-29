import { expect, test } from "@playwright/test";
import { start, stop } from "./fixture.mjs";

test("Repairs keeps table labels separate from sort keys, storage and workflow", async ({ page }) => {
  const root = process.env.SEMAPRAX_REPAIRS_ROOT;
  test.skip(!root, "set SEMAPRAX_REPAIRS_ROOT to the repairs.spx projection");
  const repair = Array.from({ length: 26 }, (_, i) => ({
    id: String(i + 1), item: "Bike " + (i + 1), customer_id: "1", technician_id: "1",
    notes: i === 25 ? "rear axle" : "check brakes", estimated: "30", spent: String(i),
    stage: i === 1 ? "Ready" : "Open",
  }));
  const rows = { repair, technician: [{ id: "1", name: "<b>Lee</b>" }], customer: [{ id: "1", name: "Jordan" }] };
  const fixture = await start(root, { version: 1, rows, next: { repair: "27", technician: "2", customer: "2" } });
  const url = path => new URL(path, fixture.baseURL).href;
  const reads = [], errors = [];
  page.on("pageerror", e => errors.push(e.message));
  page.on("request", r => {
    const u = new URL(r.url());
    if (u.pathname.startsWith("/api/")) reads.push(u.pathname + u.search);
  });
  const button = name => page.getByRole("button", { name, exact: true });
  const first = page.locator("tbody tr").first();
  const status = page.locator(".pager [role=status]");
  try {
    await page.goto(url("#/repair"));
    await expect(status).toHaveText("Page 1 of 2 · 26 rows");
    await button("List").click();
    await expect(page.getByRole("columnheader")).toHaveText(["id", "Item", "Status", "Hours left", "Assigned to", "Actions"]);
    await expect(first.locator("td").nth(3)).toHaveText("30");
    const link = first.getByRole("link", { name: "<b>Lee</b>" });
    await expect(link).toHaveAttribute("href", "#/technician/1");
    await expect(first.locator("b")).toHaveCount(0);
    await expect(first).not.toContainText("check brakes");
    expect(reads).toEqual(["/api/repair/window?page=1&labels=page"]);
    const rename = async name => {
      const csrf = await page.request.get(url("api/session/csrf"));
      const response = await page.request.put(url("api/technician/1"), {
        headers: { "x-csrf-token": (await csrf.json()).token }, data: { name },
      });
      expect(response.status()).toBe(200);
    };

    await button("Hours left").click();
    await expect(first.locator("td").nth(1)).toHaveText("Bike 26");
    await expect(first.locator("td").nth(3)).toHaveText("5");
    await expect(page.locator("th").nth(3)).toHaveAttribute("aria-sort", "ascending");
    await expect(button("Hours left")).toBeFocused();
    expect(reads.at(-1)).toBe("/api/repair/window?page=1&sort=remaining&dir=asc&labels=page");
    await rename("Sam");
    await button("Next ›").click();
    await expect(status).toHaveText("Page 2 of 2 · 26 rows");
    await expect(first.locator("td").nth(1)).toHaveText("Bike 1");
    const assigned = first.locator('a[href="#/technician/1"]');
    await expect(assigned).toHaveText("Sam");
    await button("‹ Prev").click();
    await expect(status).toHaveText("Page 1 of 2 · 26 rows");
    await button("Status").click();
    await expect(page.locator("th").nth(2)).toHaveAttribute("aria-sort", "ascending");
    expect(reads.at(-1)).toBe("/api/repair/window?page=1&sort=stage&dir=asc&labels=page");

    // Keep an old label in flight while a narrower filter reads a rename.
    const search = page.getByLabel("search", { exact: true });
    const stale = url("api/repair/window?page=1&q=Bike&sort=stage&dir=asc&labels=page");
    let release, ready;
    const held = new Promise(resolve => { release = resolve; });
    const fetched = new Promise(resolve => { ready = resolve; });
    await page.route(stale, async route => {
      const response = await route.fetch();
      ready();
      await held;
      await route.fulfill({ response });
    }, { times: 1 });
    await search.fill("Bike");
    await fetched;
    await rename("Alex");
    await search.fill("axle");
    await expect(page.locator("tbody tr")).toHaveCount(1);
    await expect(assigned).toHaveText("Alex");
    const delivered = page.waitForResponse(stale);
    release();
    await (await delivered).finished();
    const count = reads.length;
    await button("Board").click();
    await expect(page.locator(".ticket .view-title")).toHaveText("Bike 26");
    await button("List").click();
    await expect(assigned).toHaveText("Alex");
    expect(reads).toHaveLength(count);
    await first.getByRole("link", { name: "edit", exact: true }).click();
    await expect(page.getByLabel("customer_id").locator("option:checked")).toHaveText("Jordan");
    await expect(page.getByLabel("notes")).toHaveValue("rear axle");
    await page.getByRole("combobox", { name: "stage", exact: true }).selectOption("Ready");
    await page.getByLabel("spent").fill("28");
    await button("Save").click();
    await expect(page.locator("#main h1")).toHaveText("Repair Bike 26");
    await expect(page.locator(".view-badge")).toHaveText("Ready for pickup");
    await expect(page.locator('dd a[href="#/customer/1"]')).toHaveText("Jordan");
    await page.getByRole("link", { name: "Back to list" }).click();
    await expect(first.locator("td").nth(2)).toHaveText("Ready");
    await expect(first.locator("td").nth(3)).toHaveText("2");
    const csv = await page.request.get(url("api/repair?format=csv"));
    expect(csv.status()).toBe(200);
    const lines = (await csv.text()).split("\r\n");
    expect(lines[0]).toBe("id,item,customer_id,technician_id,notes,estimated,spent,stage,remaining");
    expect(lines[26]).toBe("26,Bike 26,1,1,rear axle,30,28,Ready,2");
    expect((await page.request.get(url("api/repair_table"))).status()).toBe(404);
    expect(errors).toEqual([]);
  } finally { await stop(fixture); }
});
