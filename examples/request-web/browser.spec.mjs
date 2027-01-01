import { readFile } from "node:fs/promises";
import { createServer } from "node:http";
import { resolve, join } from "node:path";
import { expect, test } from "@playwright/test";

const root = process.env.SEMAPRAX_REQUEST_WEB;
const files = new Map([
  ["/", ["index.html", "text/html; charset=utf-8"]],
  ["/index.html", ["index.html", "text/html; charset=utf-8"]],
  ["/consumer.js", ["consumer.js", "text/javascript; charset=utf-8"]],
  ["/generated/app.wasm", ["generated/app.wasm", "application/wasm"]],
  ["/generated/semaprax.js", ["generated/semaprax.js", "text/javascript; charset=utf-8"]],
  ["/generated/semaprax.bindings.js", ["generated/semaprax.bindings.js", "text/javascript; charset=utf-8"]],
]);

test("request tickets reject stale events and retain their high-water mark", async ({ page }) => {
  test.skip(!root, "set SEMAPRAX_REQUEST_WEB to the built example directory");
  const server = createServer(async (req, res) => {
    const entry = files.get(req.url);
    if (!entry || req.method !== "GET") { res.writeHead(404).end(); return; }
    try {
      const body = await readFile(join(resolve(root), entry[0]));
      res.writeHead(200, { "content-type": entry[1], "cache-control": "no-store" }).end(body);
    } catch { res.writeHead(404).end(); }
  });
  await new Promise(resolveListen => server.listen(0, "127.0.0.1", resolveListen));
  try {
    await page.goto(`http://127.0.0.1:${server.address().port}/`);
    const ticket = page.locator("#ticket"), state = page.locator("#state"), error = page.locator("#error");
    const act = async (value, button) => {
      await ticket.fill(value);
      await page.locator(`#${button}`).click();
    };
    await expect(ticket).toHaveValue("1");
    await expect(state).toHaveText("Idle");
    await act("1", "start");
    await expect(state).toHaveText("Waiting(1)");
    await act("1", "cancel");
    await expect(state).toHaveText("Idle");
    await act("1", "finish");
    await expect(state).toHaveText("Idle");
    await act("2", "start");
    await expect(state).toHaveText("Waiting(2)");
    await act("1", "finish");
    await expect(state).toHaveText("Waiting(2)");
    await act("1", "cancel");
    await expect(state).toHaveText("Waiting(2)");
    await act("2", "cancel");
    await expect(state).toHaveText("Idle");
    await act("2", "start");
    await expect(state).toHaveText("Idle");
    await act("1", "start");
    await expect(state).toHaveText("Idle");
    await act("3", "start");
    await expect(state).toHaveText("Waiting(3)");
    await act("2", "finish");
    await expect(state).toHaveText("Waiting(3)");
    await act("3", "finish");
    await expect(state).toHaveText("Visible(3)");
    await act("2", "cancel");
    await expect(state).toHaveText("Visible(3)");
    await act("4", "start");
    await act("5", "start");
    await act("4", "finish");
    await expect(state).toHaveText("Waiting(5)");
    await act("2305843009213693951", "start");
    await expect(state).toHaveText("Waiting(2305843009213693951)");
    for (const invalid of ["0", "-1", "2305843009213693952", "abc", "1.5", ""]) {
      await act(invalid, "start");
      await expect(error).not.toBeEmpty();
      await expect(state).toHaveText("Waiting(2305843009213693951)");
    }
    await act("2305843009213693951", "finish");
    await expect(state).toHaveText("Visible(2305843009213693951)");
    await expect(error).toBeEmpty();
    // Call the generated binding directly to check the contract at the
    // Wasm boundary independently of the form's input checks.
    const rejected = await page.evaluate(async () => {
      const { instantiate } = await import("/generated/semaprax.bindings.js");
      const runtime = await instantiate(new URL("/generated/app.wasm", location.href));
      return [[3n, 0n, 1n], [0n, 3n, 1n], [0n, 0n, 0n], [0n, 0n, 1n << 61n]]
        .map(args => runtime.functions["requests.step"](...args));
    });
    for (const result of rejected) {
      expect(result).toMatchObject({ ok: false, status: { domain_id: "semaprax.contract.v1", code: 1 } });
    }
  } finally {
    await new Promise((resolveClose, reject) => server.close(error => error ? reject(error) : resolveClose()));
  }
});
