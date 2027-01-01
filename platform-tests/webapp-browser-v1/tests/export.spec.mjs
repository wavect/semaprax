import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { expect, test } from "@playwright/test";
import { start, stop } from "./fixture.mjs";

test("export enum fields named q and format without overwriting CSV controls", async ({ page }) => {
  const root = process.env.SEMAPRAX_EDGE_ROOT;
  test.skip(!root, "set SEMAPRAX_EDGE_ROOT to the Rust client's edge.spx projection");
  const probe = [
    ["Open", "Closed"], ["Closed", "Closed"], ["Open", "Open"],
  ].map(([q, format], i) => ({ id: String(i + 1), search: "Open", spx_736561726368: "Closed", q, format }));
  const db = { version: 1, rows: { probe }, next: { probe: "4" } };
  const fixture = await start(resolve(root), db);
  const url = path => new URL(path, fixture.baseURL).href;
  const get = query => page.request.get(url("api/probe?" + query));
  const header = "id,search,spx_736561726368,q,format\r\n";
  const first = "1,Open,Closed,Open,Closed\r\n";
  try {
    const labels = await page.request.get(url("api/~labels?entity=probe"));
    expect(labels.status()).toBe(200);
    expect(await labels.json()).toEqual([{
      entity: "probe", labels: [1, 2, 3].map(id => ({ id, label: "#" + id })),
    }]);
    const all = await get("format=csv");
    expect(all.status()).toBe(200);
    expect(await all.text()).toBe(header + first + "2,Open,Closed,Closed,Closed\r\n3,Open,Closed,Open,Open\r\n");
    const filters = "filter.q=Open&filter.format=Closed";
    expect((await (await get(filters)).json()).map(row => row.id)).toEqual([1]);
    expect(await (await get("format=csv&" + filters)).text()).toBe(header + first);
    expect(await (await get("search=Closed")).json()).toEqual([]);
    expect((await (await get("format=Closed")).json()).map(row => row.id)).toEqual([1, 2]);
    for (const bad of [
      "filter.unknown=Open", "filter.q=open", "filter.q=", "filter.format=%FF", "filter.q=%",
      "filter.q=Open&filter.%71=Closed", "search=Open&filter.search=Closed",
      "filter.search=Open&search=Open", "format=csv&format=Closed", "q=a&q=b",
    ]) {
      const refused = await get(bad);
      expect(refused.status(), bad).toBe(400);
      expect(refused.headers()["content-disposition"]).toBeUndefined();
    }
    await page.goto(url("#/probe"));
    const csv = page.getByRole("link", { name: "Export CSV" });
    await page.getByLabel("filter q", { exact: true }).selectOption("Open");
    await page.getByLabel("filter format", { exact: true }).selectOption("Closed");
    await expect(page.locator("tbody tr")).toHaveCount(1);
    await expect(csv).toHaveAttribute("href", "/api/probe?format=csv&" + filters);
    const [download] = await Promise.all([page.waitForEvent("download"), csv.click()]);
    expect(download.suggestedFilename()).toBe("probe.csv");
    expect(readFileSync(await download.path(), "utf8")).toBe(header + first);
  } finally { await stop(fixture); }
});
