// Pass two projections of lesson.spx, before and after the page label change.
import assert from "node:assert/strict";
import { resolve } from "node:path";
import { chromium } from "@playwright/test";
import { start, stop } from "./tests/fixture.mjs";

assert.equal(process.argv.length, 4);
const topic = Array.from({ length: 1001 }, (_, i) => ({
  id: String(i + 1), title: i ? "Topic " + (i + 1) : "Hidden title", visible: i !== 0,
}));
const lesson = Array.from({ length: 25 }, (_, i) => ({
  id: String(i + 1), title: "Lesson " + (i + 1), topic_id: i ? "2" : "1", stage: "Open",
}));
const database = { version: 1, rows: { topic, lesson }, next: { topic: "1002", lesson: "26" } };

async function measure(browser, root, scoped) {
  const fixture = await start(resolve(root), database);
  const url = path => new URL(path, fixture.baseURL).href;
  const context = await browser.newContext();
  try {
    const post = async (path, data) => {
      const csrf = await context.request.get(url("api/session/csrf"));
      assert.equal(csrf.status(), 200);
      const response = await context.request.post(url("api/" + path), {
        data, headers: { "x-csrf-token": (await csrf.json()).token },
      });
      assert.equal(response.status(), path === "session" ? 200 : 201);
    };
    const email = "reader@example.test", password = "local-test-password";
    await post("member", { email, active: true, password });
    await post("session", { login: email, password });
    assert.equal((await context.request.get(url("api/topic/1"))).status(), 404);

    const page = await context.newPage(), responses = [];
    page.on("response", r => { if (r.url().startsWith(url("api/"))) responses.push(r); });
    await page.goto(url("#/lesson"));
    await page.getByRole("button", { name: "Board", exact: true }).click();
    await page.locator(".ticket").last().waitFor();
    assert.equal(await page.locator(".ticket").count(), 25);
    assert.equal(await page.locator('.ticket a[href="#/topic/2"]').count(), 24);
    assert.equal(await page.locator('.ticket a[href="#/topic/1"]').count(), 0);
    const tags = await page.locator(".ticket-meta > span:last-child").allTextContents();
    assert.deepEqual(tags, ["#1", ...Array(24).fill("Topic 2")]);

    const reads = {};
    let rows;
    for (const r of responses) {
      assert.equal(r.request().method(), "GET");
      assert.equal(r.status(), 200);
      const path = r.url().slice(url("api/").length);
      assert.ok(!Object.hasOwn(reads, path));
      const body = await r.body();
      assert.ok(!body.includes("Hidden title"));
      reads[path] = body.length;
      if (path.startsWith("lesson/window?")) {
        const data = JSON.parse(body);
        rows = data.rows;
        if (scoped) assert.deepEqual(data.labels, [{ entity: "topic", labels: [{ id: 2, label: "Topic 2" }] }]);
      }
    }
    const paths = scoped ? ["lesson/window?page=1&labels=page"] : ["lesson/window?page=1", "~labels?entity=topic"];
    assert.deepEqual(Object.keys(reads).sort(), ["session", ...paths].sort());
    assert.equal(rows.length, 25);
    console.log(JSON.stringify({ scoped, reads, bytes: Object.values(reads).reduce((a, b) => a + b) }));
    return rows;
  } finally { await context.close(); await stop(fixture); }
}

const browser = await chromium.launch();
try {
  const before = await measure(browser, process.argv[2], false);
  assert.deepEqual(await measure(browser, process.argv[3], true), before);
} finally { await browser.close(); }
