import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { isAbsolute, join } from "node:path";
import { expect, test } from "@playwright/test";
import { start, stop } from "./fixture.mjs";

test("split long label queries without showing a partly loaded form", async ({ page }) => {
  const cli = process.env.SEMAPRAX_BIN;
  test.skip(!cli, "set SEMAPRAX_BIN to a built compiler");
  expect(isAbsolute(cli)).toBe(true);
  const dir = mkdtempSync(join(tmpdir(), "semaprax-labels-"));
  let fixture;
  try {
    const paths = Array.from({ length: 80 }, (_, i) =>
      "department_reference_for_the_regional_directory" + i);
    const records = paths.map(path => "record " + path.replace(/(^|_)([a-z])/g,
      (_, prefix, ch) => ch.toUpperCase()) + " { name: string, }");
    const fields = paths.map(path => path + "_id: i64,");
    const source = join(dir, "catalog.spx"), app = join(dir, "app");
    const computed = "fn " + paths[0] + "_size(name: string) -> i64 { string_len(name) }";
    writeFileSync(source, ["module catalog;", ...records, "record Entry {", ...fields, "}", computed].join("\n"));
    execFileSync(cli, ["webapp", source, "-o", app]);
    const rows = Object.fromEntries(paths.map(path => [path, [{ id: "1", name: path }]]));
    const next = Object.fromEntries(paths.map(path => [path, "2"]));
    fixture = await start(app, { version: 1, rows, next });
    const batches = [];
    let rejectLast = true;
    await page.route("**/api/~labels?**", route => {
      const url = new URL(route.request().url());
      const names = url.searchParams.getAll("entity");
      batches.push([url.search.length - 1, names]);
      if (rejectLast && names.includes(paths.at(-1))) {
        rejectLast = false;
        return route.fulfill({ json: [] });
      }
      return route.continue();
    });
    await page.goto(new URL("#/entry/new", fixture.baseURL).href);
    await expect(page.getByRole("alert")).toContainText("invalid labels");
    await expect(page.locator("form select")).toHaveCount(0);
    batches.length = 0;
    await page.getByRole("button", { name: "Retry" }).click();
    await expect(page.locator("form select")).toHaveCount(paths.length);
    expect(batches).toHaveLength(2);
    expect(batches.every(([size]) => size <= 4096)).toBe(true);
    expect(batches.flatMap(([, names]) => names).sort()).toEqual([...paths].sort());
    await expect(page.locator('form select option[value="1"]')).toHaveText(paths);
  } finally {
    try { await stop(fixture); } finally { rmSync(dir, { recursive: true, force: true }); }
  }
});
