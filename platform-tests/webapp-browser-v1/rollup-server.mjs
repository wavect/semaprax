// Generated TeamDesk JSON and CSV must agree with the single-parent path.
import assert from "node:assert/strict";
import { resolve } from "node:path";
import { start, stop } from "./tests/fixture.mjs";

assert.equal(process.argv.length, 3);
const fixture = await start(resolve(process.argv[2]));
const url = (path) => new URL("api/" + path, fixture.baseURL);
let sid = "";
async function request(path, method = "GET", data, expected = 200) {
  const headers = { cookie: sid };
  if (method !== "GET") {
    const csrf = await fetch(url("session/csrf"), { headers, redirect: "error" });
    assert.equal(csrf.status, 200);
    headers.cookie = [sid, csrf.headers.get("set-cookie").split(";")[0]].filter(Boolean).join("; ");
    headers["x-csrf-token"] = (await csrf.json()).token;
    headers["content-type"] = "application/json";
  }
  const res = await fetch(url(path), { method, headers, body: JSON.stringify(data), redirect: "error" });
  const body = await res.text();
  assert.equal(res.status, expected, method + " " + path + " " + body);
  if (path === "session" && method === "POST") sid = res.headers.get("set-cookie").split(";")[0];
  return body;
}
const create = (path, data) => request(path, "POST", data, 201);
async function check(amount) {
  const first = await request("project/1"), second = await request("project/2");
  assert.equal(await request("project"), "[" + first + "," + second + "]");
  assert.equal(await request("project?q=alpha"), "[" + first + "]");
  assert.equal(await request("project?status=Done"), "[]");
  assert.deepEqual(JSON.parse(await request("project/page?limit=1")), { rows: [JSON.parse(first)], next_after: 1 });
  assert.deepEqual(JSON.parse(await request("project/page?after=1&limit=1")), { rows: [JSON.parse(second)], next_after: null });
  assert.deepEqual(JSON.parse(await request("project/page?q=Alpha&filter.status=Planned&limit=1")),
    { rows: [JSON.parse(first)], next_after: null });
  for (const [sort, rows] of [
    ["expenses", [second, first]], ["expenses&dir=desc", [first, second]],
    ["over_budget", amount > 10 ? [second, first] : [first, second]],
  ]) {
    assert.deepEqual(JSON.parse(await request("project/window?page=1&sort=" + sort)),
      { page: 1, total: 2, rows: rows.map(row => JSON.parse(row)) });
  }
  assert.equal(JSON.parse(first).expenses, amount);
  assert.equal(JSON.parse(first).over_budget, amount > 10);
  assert.equal(JSON.parse(second).expenses, 0);
  const csv = await request("project?format=csv");
  const [header, alpha, beta, end] = csv.split("\r\n");
  assert.equal(end, "");
  assert.ok(header.endsWith(",tasks,open_tasks,spent,expenses,over_budget"));
  assert.ok(alpha.endsWith(",0,0,0," + amount + "," + (amount > 10)), alpha);
  assert.ok(beta.endsWith(",0,0,0,0,false"), beta);
  assert.equal(await request("project?q=alpha&format=csv"), header + "\r\n" + alpha + "\r\n");
}
try {
  await create("team", { name: "Rollups", description: "" });
  const password = "rollup-test-password";
  const member = (name, role) => ({ name, email: name + "@example.test", role, active: true, team_id: 1, password });
  const admin = member("Admin", "Admin"), viewer = member("Reader", "Viewer");
  await create("member", admin);
  await request("session", "POST", { login: admin.email, password });
  await create("member", viewer);
  await create("customer", { company: "Example", contact: "Owner", email: "customer@example.test", phone: "555", tier: "Free", seats: 2 });
  for (const name of ["Alpha", "Beta"]) {
    await create("project", { team_id: 1, customer_id: 1, name, code: name, status: "Planned", budget: 10, start_day: 1, due_day: 5 });
  }
  await create("vendor", { name: "Supplier", email: "vendor@example.test" });
  const expense = { project_id: 1, vendor_id: 1, member_id: 1, description: "Delivery", amount: 4.5, day: 2, state: "Draft" };
  await create("expense", expense);
  await check(4.5);
  await request("expense/1", "PUT", { ...expense, amount: 12.5 });
  await check(12.5);
  await request("session", "POST", { login: viewer.email, password });
  assert.equal(await request("expense"), "[]");
  await request("expense/1", "GET", undefined, 404);
  assert.deepEqual(JSON.parse(await request("expense/page?limit=1")), { rows: [], next_after: null });
  assert.deepEqual(JSON.parse(await request("expense/window?page=1&sort=amount")), { page: 1, total: 0, rows: [] });
  // A viewer cannot read the expense. Its references must not leak
  // through page labels, even though the targets themselves are readable.
  const groups = ["member", "project", "vendor"];
  assert.deepEqual(JSON.parse(await request("expense/window?page=1&labels=page")), {
    page: 1, total: 0, rows: [], labels: groups.map(entity => ({ entity, labels: [] })),
  });
  for (const value of ["", "all", "page&labels=page"]) {
    await request("expense/window?page=1&labels=" + value, "GET", undefined, 400);
  }
  // v2 explicitly aggregates all children of readable parents.
  await check(12.5);
  // Finite expenses can produce a non-finite sum. Sort errors as one
  // group, keeping the complete row and its normal wire diagnostic.
  await request("session", "POST", { login: admin.email, password });
  for (let i = 0; i < 2; i++) await create("expense", { ...expense, amount: 1e308 });
  const failed = JSON.parse(await request("project/1")), valid = JSON.parse(await request("project/2"));
  assert.deepEqual(failed.expenses, { error: "non_finite" });
  for (const [dir, rows] of [["asc", [valid, failed]], ["desc", [failed, valid]]]) {
    assert.deepEqual(JSON.parse(await request("project/window?page=1&sort=expenses&dir=" + dir)),
      { page: 1, total: 2, rows });
  }
  // The last matching row displaces an earlier candidate on page one.
  // Ties on the smallest key straddle the page boundary in both lists.
  const agent = member("Owner", "Agent");
  const owner = JSON.parse(await create("member", agent));
  const projects = [], expenses = [];
  for (let i = 0; i < 26; i++) {
    const budget = 1 + i % 3;
    const project = JSON.parse(await create("project", {
      team_id: 1, customer_id: 1, name: "Window " + i, code: "W" + i,
      status: "Planned", budget, start_day: 1, due_day: 5,
    }));
    const item = { ...expense, project_id: project.id, description: "Window" };
    // Hidden children on opposite pages still contribute to parent totals.
    if (i >= 24) await create("expense", { ...item, amount: 10 });
    expenses.push(JSON.parse(await create("expense", { ...item, member_id: owner.id, amount: budget })));
    projects.push(project.id);
  }
  await create("expense", { ...expense, member_id: owner.id, amount: 20, description: "Unrelated" });
  await request("session", "POST", { login: agent.email, password });
  const parents = [];
  for (const id of projects) parents.push(JSON.parse(await request("project/" + id)));
  assert.equal(parents[24].expenses, 11);
  assert.equal(parents[25].expenses, 12);
  for (const [entity, sort, filter, rows] of [
    ["project", "budget", "status=Planned", parents],
    ["expense", "amount", "state=Draft", expenses],
  ]) {
    const sorted = rows.slice().sort((a, b) => b[sort] - a[sort]);
    const path = entity + "/window?q=window&filter." + filter + "&sort=" + sort + "&dir=desc&page=";
    for (const [number, page] of [[1, 1], [99, 2]]) {
      const window = { page, total: 26, rows: sorted.slice((page - 1) * 25, page * 25) };
      assert.equal(await request(path + number), JSON.stringify(window));
      if (entity === "expense") {
        // Every row shares one member and vendor. Project labels follow
        // the sorted page, excluding both off-page and filtered projects.
        const labels = [
          { entity: "member", labels: [{ id: owner.id, label: agent.name }] },
          { entity: "project", labels: window.rows.map(({ project_id: id }) => ({
            id, label: "Window " + projects.indexOf(id),
          })) },
          { entity: "vendor", labels: [{ id: 1, label: "Supplier" }] },
        ];
        assert.equal(await request(path + number + "&labels=page"), JSON.stringify({ ...window, labels }));
      }
    }
  }
  console.log("TeamDesk project rollups passed for JSON, CSV, filters, edits and hidden expenses");
} finally {
  await stop(fixture);
}
