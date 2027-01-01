import { resolve } from "node:path";
import { expect, test } from "@playwright/test";
import { start, stop } from "./fixture.mjs";

const root = process.env.SEMAPRAX_WORDS_ROOT;

test("word operations keep signed boundaries and checked shift failures", async ({ page }) => {
  test.skip(!root, "set SEMAPRAX_WORDS_ROOT to the words projection");
  const word = [
    { id: "1", value: "-9223372036854775808", count: "63" },
    { id: "2", value: "9223372036854775807", count: "1" },
    { id: "3", value: "-1", count: "-1" },
    { id: "4", value: "-1", count: "64" },
  ];
  const fixture = await start(resolve(root), { version: 1, rows: { word }, next: { word: "5" } });
  try {
    const url = path => new URL(path, fixture.baseURL).href;
    const read = async id => {
      const response = await page.request.get(url(`api/word/${id}`));
      expect(response.status()).toBe(200);
      return response.text();
    };
    const min = await read(1);
    expect(JSON.parse(min).magnitude).toEqual({ error: "overflow" });
    expect(JSON.parse(min).clip).toBe(-7);
    expect(min).toMatch(/"and":0(?:,|})/);
    expect(min).toMatch(/"or":-9223372036854775807(?:,|})/);
    expect(min).toMatch(/"xor":9223372036854775807(?:,|})/);
    expect(min).toMatch(/"not":9223372036854775807(?:,|})/);
    expect(min).toMatch(/"shl":0(?:,|})/);
    expect(min).toMatch(/"shr":-1(?:,|})/);
    expect(min).toMatch(/"ushr":1(?:,|})/);
    const max = await read(2);
    expect(max).toMatch(/"magnitude":9223372036854775807(?:,|})/);
    expect(JSON.parse(max).clip).toBe(12);
    expect(max).toMatch(/"shl":-2(?:,|})/);
    expect(max).toMatch(/"ushr":4611686018427387903(?:,|})/);
    for (const id of [3, 4]) {
      const invalid = JSON.parse(await read(id));
      for (const field of ["shl", "shr", "ushr"]) expect(invalid[field]).toEqual({ error: "conversion" });
      expect(invalid.lazy).toBe(true);
      expect(invalid.first).toEqual({ error: "division_by_zero" });
    }
    await page.goto(url("#/word"));
    const rows = page.locator("tbody tr");
    await expect(rows).toHaveCount(4);
    await expect(rows.nth(0)).toContainText("-9223372036854775808");
    await expect(rows.nth(0)).toContainText("9223372036854775807");
    await expect(rows.nth(1)).toContainText("4611686018427387903");
    await expect(rows.nth(2)).toContainText("conversion");
    await expect(rows.nth(3)).toContainText("conversion");
  } finally { await stop(fixture); }
});
