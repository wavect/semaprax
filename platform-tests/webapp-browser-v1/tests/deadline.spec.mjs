import { readFileSync } from "node:fs";
import { expect, test } from "@playwright/test";
import { start, stop } from "./fixture.mjs";

// In this fixture child only, hold one sorted GET before headers and one CSV
// after its first bytes. Chromium must cancel both real HTTP requests.
const preload = new URL("data:text/javascript," + encodeURIComponent(`
  import { Server } from "node:http";
  const emit = Server.prototype.emit;
  let windowPending = true, csvPending = true;
  Server.prototype.emit = function (event, ...args) {
    if (event === "request" && args[0].method === "GET") {
      const [req, res] = args;
      const url = new URL(req.url, "http://localhost");
      if (windowPending && url.pathname === "/api/ticket/window" && url.searchParams.has("sort")) {
        windowPending = false;
        return true;
      }
      if (csvPending && url.pathname === "/api/ticket" && url.searchParams.get("format") === "csv") {
        csvPending = false;
        res.writeHead(200, { "Content-Type": "text/csv", "X-Content-Type-Options": "nosniff", "X-Test-Partial": "1" });
        res.write("id,contact\\r\\n1,partial");
        return true;
      }
    }
    return emit.call(this, event, ...args);
  };
`));

async function expectDeadline(page, path, control) {
  // The list is idle. Shorten only the next native deadline and leave fetch,
  // response consumption and the application's error handling untouched.
  await page.evaluate(() => {
    const timeout = AbortSignal.timeout;
    window.deadline = null;
    AbortSignal.timeout = ms => {
      AbortSignal.timeout = timeout;
      const signal = AbortSignal.timeout(750);
      signal.addEventListener("abort", () => { window.deadline = [ms, signal.reason.name]; });
      return signal;
    };
  });
  const [failed] = await Promise.all([
    page.waitForEvent("requestfailed", {
      predicate: req => req.method() === "GET" && new URL(req.url()).pathname === path,
      timeout: 5000,
    }),
    control.click(),
  ]);
  expect(await page.evaluate(() => window.deadline)).toEqual([30_000, "TimeoutError"]);
  return failed.url();
}

test("Tickets deadline retries a timed-out list and never downloads a stalled CSV prefix", async ({ page }) => {
  const root = process.env.SEMAPRAX_TICKETS_ROOT;
  test.skip(!root, "set SEMAPRAX_TICKETS_ROOT to the tickets.spx projection");
  const ticket = { id: "1", contact: "owner@example.test", message: "Initial message", note_code: "A1", urgent: false };
  const fixture = await start(root, {
    version: 1, rows: { ticket: [ticket] }, next: { ticket: "2" },
  }, { preload });
  const errors = [], downloads = [], partial = [];
  page.on("pageerror", error => errors.push(error.message));
  page.on("download", download => downloads.push(download));
  page.on("response", response => {
    if (response.headers()["x-test-partial"] === "1") partial.push(response.status());
  });
  try {
    await page.goto(new URL("#/ticket", fixture.baseURL).href);
    const rows = page.locator("tbody tr");
    await expect(rows).toHaveCount(1);
    const sort = page.locator("th button.sort").first();
    const stalled = await expectDeadline(page, "/api/ticket/window", sort);
    expect(new URL(stalled).searchParams.has("sort")).toBe(true);
    await expect(page.getByRole("alert")).toContainText("Cannot reach the server");
    await expect(rows).toHaveCount(0);
    await page.getByRole("button", { name: "Retry" }).click();
    await expect(rows).toHaveCount(1);
    await expect(page.getByRole("alert")).toHaveCount(0);

    // Retry clears the failed view's sort. Repeat the same sorted GET.
    const [sorted] = await Promise.all([page.waitForResponse(stalled), sort.click()]);
    expect(sorted.status()).toBe(200);
    await expect(page.locator("th").first()).toHaveAttribute("aria-sort", "ascending");
    await expect(rows).toHaveCount(1);

    const csv = page.getByRole("link", { name: "Export CSV" });
    await expectDeadline(page, "/api/ticket", csv);
    await expect(page.getByText("CSV download failed.", { exact: true })).toBeVisible();
    expect(partial).toEqual([200]);
    expect(downloads).toHaveLength(0);
    const [download] = await Promise.all([page.waitForEvent("download"), csv.click()]);
    expect(download.suggestedFilename()).toBe("ticket.csv");
    const complete = await page.request.get(new URL("/api/ticket?format=csv", fixture.baseURL).href);
    expect(complete.status()).toBe(200);
    expect(readFileSync(await download.path())).toEqual(await complete.body());
    expect(downloads).toHaveLength(1);
    expect(errors).toEqual([]);
  } finally { await stop(fixture); }
});
