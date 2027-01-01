// Compare generated TeamDesk builds using identical rows and real browser GETs.
// Run with node measure-route-reads.mjs /absolute/path/to/generated/teamdesk [--forms | --dashboard | --links | --list].
import assert from "node:assert/strict";
import { resolve } from "node:path";
import { chromium } from "@playwright/test";
import { start, stop } from "./tests/fixture.mjs";

const forms = process.argv[3] === "--forms";
const dashboard = process.argv[3] === "--dashboard";
const links = process.argv[3] === "--links";
const list = process.argv[3] === "--list";
assert.equal(process.argv.length, forms || dashboard || links || list ? 4 : 3);

// Independent expectations from the TeamDesk schema and the seed below.
// Require the same rendered counts for both routes, including zero cases.
function tiles() {
  const tile = (count = 0, enums = {}) => ({ count: String(count), enums });
  const cases = (names, active, count = 1) => Object.fromEntries(
    names.split(" ").map((name) => [name, name === active ? String(count) : "0"]),
  );
  return {
    team: tile(1), member: tile(1, { role: cases("Admin Manager Agent Viewer", "Admin") }),
    customer: tile(1, { tier: cases("Free Pro Enterprise", "Free") }), contact: tile(),
    project: tile(1, { status: cases("Planned Active OnHold Done", "Planned") }),
    milestone: tile(1), sprint: tile(1),
    task: tile(26, { priority: cases("Low Medium High Urgent", "Medium", 26),
      status: cases("Todo Doing Review Done", "Todo", 26) }),
    comment: tile(), time_entry: tile(),
    ticket: tile(0, { severity: cases("Minor Major Critical"), state: cases("Open Pending Resolved Closed") }),
    ticket_reply: tile(), invoice: tile(), payment: tile(), vendor: tile(),
    expense: tile(0, { state: cases("Draft Submitted Approved Rejected Paid") }),
    asset: tile(0, { kind: cases("Laptop Phone Monitor Other") }),
    leave: tile(0, { kind: cases("Vacation Sick Other"), state: cases("Requested Approved Rejected") }),
    document: tile(), release: tile(0, { state: cases("Planned Released") }),
  };
}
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
  if (links) await post("milestone", { project_id: 1, title: "Other milestone", due_day: 6, done: false });
  await post("sprint", { project_id: 1, name: "Route sprint", start_day: 1, end_day: 10 });
  const email = "owner@example.test", password = "local-test-password";
  await post("member", { team_id: 1, name: "Route owner", email, role: "Admin", active: true, password });
  await post("session", { login: email, password });
  // The list case spans five pages. Keep the older fixtures unchanged.
  for (let i = 1; i <= (list ? 101 : 26); i++) {
    await post("task", {
      project_id: 1, milestone_id: links && i > 1 ? 2 : 1, sprint_id: 1, member_id: 1, title: "Route task " + String(i).padStart(2, "0"),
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
    if (dashboard) {
      const expected = tiles();
      const session = url("api/session"), totals = url("api/~dashboard");
      assert.equal(responses[0].url(), session);
      const data = responses.slice(1);
      if (data.length === 1) {
        assert.equal(data[0].url(), totals);
        assert.deepEqual(await data[0].json(), expected);
      } else {
        assert.deepEqual(data.map((r) => r.url()).sort(), Object.keys(expected).map((key) => url("api/" + key)).sort());
      }
    }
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
  if (dashboard) {
    await measure("", async (page) => {
      await page.locator('.grid a[href="#/task"]').waitFor();
      const cards = await page.locator(".grid > div").evaluateAll((nodes) =>
        nodes.map((node) => [node.querySelector("a").hash.slice(2),
          ...Array.from(node.querySelectorAll("p"), (p) => p.textContent)]));
      assert.deepEqual(cards, Object.entries(tiles()).map(([path, { count, enums }]) => [
        path, count, ...Object.entries(enums).flatMap(([field, counts]) =>
          [field, ...Object.entries(counts).map(([name, n]) => name + ": " + n)]),
      ]));
    });
  } else if (list) {
    await measure("task", async (page) => {
      await page.getByText("Page 1 of 5 · 101 rows", { exact: true }).waitFor();
      const rows = page.locator("tbody tr");
      assert.deepEqual(await rows.locator("td:nth-child(6)").allTextContents(),
        Array.from({ length: 25 }, (_, i) => "Route task " + String(i + 1).padStart(2, "0")));
      assert.deepEqual(await rows.locator('a[href^="#/task/"]').filter({ hasText: /^view$/ })
        .evaluateAll(nodes => nodes.map(node => node.hash)),
        Array.from({ length: 25 }, (_, i) => "#/task/" + (i + 1)));
      assert.equal(await rows.getByText("Route project", { exact: true }).count(), 25);
    });
  } else if (links) {
    await measure("milestone/1", async (page) => {
      await page.getByRole("heading", { name: "Milestone Route milestone", exact: true }).waitFor();
      await page.getByRole("heading", { name: "Task (via milestone_id) · 1", exact: true }).waitFor();
      await page.locator(".hist").waitFor();
      const incoming = page.locator('#main a[href^="#/task/"]');
      assert.deepEqual(await incoming.allTextContents(), ["Route task 01"]);
      assert.equal(await incoming.getAttribute("href"), "#/task/1");
      assert.equal(await page.locator('dd a[href="#/project/1"]').textContent(), "Route project");
    });
  } else if (forms) {
    for (const [path, title] of [["task/new", ""], ["task/1/edit", "Route task 01"]]) {
      await measure(path, async (page) => {
        assert.equal(await page.getByLabel("title").inputValue(), title);
        for (const [label, expected] of Object.entries({
          project_id: "Route project", milestone_id: "Route milestone",
          sprint_id: "Route sprint", member_id: "Route owner",
        })) {
          const field = page.getByLabel(label);
          assert.equal(await field.locator("option").count(), 2);
          assert.equal(await field.locator('option[value="1"]').textContent(), expected);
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
