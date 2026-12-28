// Compare generated TeamDesk builds using identical rows and real browser GETs.
// Run with node measure-route-reads.mjs /absolute/path/to/generated/teamdesk.
import assert from "node:assert/strict";
import { resolve } from "node:path";
import { chromium } from "@playwright/test";
import { start, stop } from "./tests/fixture.mjs";

const forms = process.argv[3] === "--forms";
assert.equal(process.argv.length, forms ? 4 : 3);
const fixture = await start(resolve(process.argv[2]));
const url = (path) => new URL(path, fixture.baseURL).href;
let browser;
try {
  browser = await chromium.launch();
  const context = await browser.newContext();
  const post = async (path, data) => {
    const csrf = await context.request.get(url("api/session/csrf"));
    assert.equal(csrf.status(), 200);
    const res = await context.request.post(url("api/" + path), {
      headers: { "x-csrf-token": (await csrf.json()).token }, data,
    });
    assert.equal(res.status(), path === "session" ? 200 : 201, path);
  };
  await post("team", { name: "Route team", description: "Local comparison" });
  await post("customer", { company: "Route customer", contact: "Owner", email: "customer@example.test", phone: "555-0100", tier: "Free", seats: 3 });
  await post("project", { team_id: 1, customer_id: 1, name: "Route project", code: "ROUTE", status: "Planned", budget: 1000, start_day: 1, due_day: 10 });
  await post("milestone", { project_id: 1, title: "Route milestone", due_day: 5, done: false });
  await post("sprint", { project_id: 1, name: "Route sprint", start_day: 1, end_day: 10 });
  const email = "owner@example.test", password = "local-test-password";
  await post("member", { team_id: 1, name: "Route owner", email, role: "Admin", active: true, password });
  await post("session", { login: email, password });
  // One more task than a list page. Keep exact decimal digit lengths.
  for (let i = 1; i <= 26; i++) {
    await post("task", {
      project_id: 1, milestone_id: 1, sprint_id: 1, member_id: 1, title: "Route task " + String(i).padStart(2, "0"),
      details: "Review estimate and dependencies.", priority: "Medium", status: "Todo", estimate: 8, spent: 1,
    });
  }

  async function measure(path, ready) {
    const page = await context.newPage();
    const responses = [];
    page.on("response", (response) => {
      if (response.url().startsWith(url("api/"))) responses.push(response);
    });
    await page.goto(url("#/" + path));
    await ready(page);
    const reads = [];
    for (const response of responses) {
      assert.equal(response.request().method(), "GET");
      assert.equal(response.status(), 200);
      reads.push({ path: new URL(response.url()).pathname, bytes: (await response.body()).length });
    }
    await page.close();
    reads.sort((a, b) => a.path < b.path ? -1 : a.path > b.path ? 1 : 0);
    assert.ok(reads.some((read) => read.path === "/api/session"));
    console.log(JSON.stringify({ path, requests: reads.length, bodyBytes: reads.reduce((n, r) => n + r.bytes, 0), reads }));
  }
  if (forms) {
    for (const [path, title] of [["task/new", ""], ["task/1/edit", "Route task 01"]]) {
      await measure(path, async (page) => {
        assert.equal(await page.getByLabel("title").inputValue(), title);
        for (const label of ["project_id", "milestone_id", "sprint_id", "member_id"]) {
          const field = page.getByLabel(label);
          assert.equal(await field.locator("option").count(), 2);
          if (title) assert.equal(await field.inputValue(), "1");
        }
      });
    }
  } else {
    await measure("team", (page) => page.getByText("Route team", { exact: true }).waitFor());
    await measure("task", (page) => page.getByText("Page 1 of 2 · 26 rows", { exact: true }).waitFor());
    await measure("task/1", async (page) => {
      await page.getByRole("heading", { name: "Task Route task 01", exact: true }).waitFor();
      await page.locator(".hist").filter({ hasText: "Route owner" }).waitFor();
      assert.equal(await page.getByRole("link", { name: "Route project", exact: true }).first().isVisible(), true);
    });
  }
} finally {
  try { await browser?.close(); } finally { await stop(fixture); }
}
