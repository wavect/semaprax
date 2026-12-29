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
async function checkPaidFilters() {
  // Put paid invoices on opposite sides of the 25-row window boundary.
  for (let i = 1; i <= 28; i++) {
    await create("invoice", { customer_id: 1, number: "INV-" + i, amount: i, paid: i === 1 || i === 27 });
  }
  const all = await request("invoice");
  const rows = JSON.parse(all);
  assert.equal(rows.length, 28);
  assert.equal(await request("invoice?paid=false"), all);
  const csv = await request("invoice?format=csv");
  assert.equal(await request("invoice?format=csv&paid=true"), csv);
  const [header, ...lines] = csv.split("\r\n");
  assert.equal(lines.pop(), "");
  assert.equal(lines.length, rows.length);
  for (const paid of [true, false]) {
    const filter = "filter.paid=" + paid;
    const matches = rows.filter(row => row.paid === paid);
    assert.equal(matches.length, paid ? 2 : 26);
    const body = await request("invoice?" + filter);
    assert.deepEqual(JSON.parse(body), matches);
    console.log(`TeamDesk ${filter} returns ${matches.length}/${rows.length} invoices, ${Buffer.byteLength(body)}/${Buffer.byteLength(all)} JSON bytes`);
    const selected = lines.filter((_, i) => rows[i].paid === paid);
    assert.equal(await request("invoice?format=csv&" + filter), [header, ...selected, ""].join("\r\n"));
    const cursor = "invoice/page?limit=1&" + filter;
    assert.deepEqual(JSON.parse(await request(cursor)), { rows: [matches[0]], next_after: matches[0].id });
    assert.deepEqual(JSON.parse(await request(cursor + "&after=" + matches[0].id)), {
      rows: [matches[1]], next_after: paid ? null : matches[1].id,
    });
    const path = "invoice/window?page=2&sort=amount&dir=desc&" + filter;
    const page = paid ? 1 : 2;
    const expected = { page, total: matches.length, rows: matches.reverse().slice((page - 1) * 25) };
    assert.deepEqual(JSON.parse(await request(path)), expected);
    assert.deepEqual(JSON.parse(await request(path + "&labels=page")), {
      ...expected, labels: [{ entity: "customer", labels: [{ id: 1, label: "Example" }] }],
    });
  }
  for (const path of ["invoice?", "invoice?format=csv&", "invoice/page?limit=1&",
    "invoice/window?page=1&", "invoice/window?page=1&labels=page&"]) {
    for (const bad of ["", "False", "TRUE", "0", "1", "false+", "false&filter.%70aid=true"]) {
      await request(path + "filter.paid=" + bad, "GET", undefined, 400);
    }
  }
  await request("project?filter.over_budget=false", "GET", undefined, 400);
  return header + "\r\n";
}
async function checkProjectLinks(id, readable) {
  const path = "project/" + id + "/links";
  const groups = ["milestone", "sprint", "task", "expense", "document", "release"].map(entity => ({
    entity, field: "project_id",
    labels: entity === "expense" ? readable.map(row => ({ id: row.id, label: row.description })) : [],
  }));
  assert.equal(await request(path), JSON.stringify(groups));
  for (const limit of [0, 1, 25]) {
    const expected = groups.map(({ entity, field, labels }) => ({
      entity, field, total: labels.length, labels: labels.slice(0, limit),
    }));
    assert.equal(await request(path + "?limit=" + limit), JSON.stringify(expected));
  }
}
async function checkProjectFilter(item, owner) {
  const filter = "filter.project_id=" + item.project_id;
  const all = await request("expense");
  const rows = JSON.parse(all);
  assert.equal(rows.length, 27);
  assert.deepEqual(rows.filter(row => row.project_id === item.project_id), [item]);
  assert.equal(await request("expense?project_id=" + item.project_id), all);
  const body = await request("expense?" + filter);
  assert.equal(await request("expense?" + filter + "&filter.member_id=" + owner.id), body);
  assert.equal(await request("expense?" + filter + "&filter.member_id=1"), "[]");
  const matches = JSON.parse(body);
  assert.deepEqual(matches, [item]);
  console.log(`TeamDesk ${filter} returns ${matches.length}/${rows.length} readable expenses, ${Buffer.byteLength(body)}/${Buffer.byteLength(all)} JSON bytes`);
  const csv = (await request("expense?format=csv")).split("\r\n");
  const line = csv[1 + rows.findIndex(row => row.id === item.id)];
  assert.equal(await request("expense?format=csv&" + filter), [csv[0], line, ""].join("\r\n"));
  assert.deepEqual(JSON.parse(await request("expense/page?limit=1&" + filter)), {
    rows: [item], next_after: null,
  });
  const window = "expense/window?page=2&sort=amount&dir=desc&labels=page&";
  assert.deepEqual(JSON.parse(await request(window + filter)), {
    page: 1, total: 1, rows: [item], labels: [
      { entity: "member", labels: [{ id: owner.id, label: owner.name }] },
      { entity: "project", labels: [{ id: item.project_id, label: "Window 24" }] },
      { entity: "vendor", labels: [{ id: 1, label: "Supplier" }] },
    ],
  });
  assert.equal(await request("expense?filter.project_id=9223372036854775807"), "[]");
  for (const path of ["expense?", "expense?format=csv&", "expense/page?limit=1&", window]) {
    for (const bad of ["", "0", "01", "-1", "%2B1", "1+", "1.0", "9223372036854775808", "1&filter.%70roject_id=2"]) {
      await request(path + "filter.project_id=" + bad, "GET", undefined, 400);
    }
    await request(path + "filter.day=2", "GET", undefined, 400);
  }
}
// Single-project reads supply the full wire rows in insertion order. Use
// stable full sorts as an independent oracle for the bounded window path.
async function checkExpenseWindows(parents, failed, valid) {
  assert.equal(await request("expense"), "[]");
  assert.equal(parents[1].expenses, 12);
  for (const [filter, matches] of [["&q=window", parents], ["", [failed, valid, ...parents]]]) {
    const key = row => row.expenses.error === "non_finite" ? Infinity : row.expenses;
    for (const dir of ["asc", "desc"]) {
      const sorted = matches.slice().sort((a, b) => dir === "asc" ? key(a) - key(b) : key(b) - key(a));
      if (filter) assert.equal(key(sorted[24]), key(sorted[25]), "tie across page boundary");
      else assert.deepEqual(sorted.at(dir === "asc" ? -1 : 0).expenses, { error: "non_finite" });
      for (const requested of [1, 2, 99]) {
        const page = Math.min(requested, Math.ceil(matches.length / 25));
        const rows = sorted.slice((page - 1) * 25, page * 25);
        const path = "project/window?sort=expenses&dir=" + dir + "&page=" + requested + filter;
        assert.equal(await request(path), JSON.stringify({ page, total: matches.length, rows }), path);
      }
    }
  }
}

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
  const inactive = JSON.parse(await create("member", { ...member("ReaderDisabled", "Viewer"), active: false }));
  await create("member", { ...member("Other", "Viewer"), active: false });
  await create("member", { ...member("ReaderAgent", "Agent"), active: false });
  const combined = "q=reader&filter.role=Viewer&filter.active=false";
  const disabled = JSON.parse(await request("member/" + inactive.id));
  const memberCsv = (await request("member?format=csv")).split("\r\n");
  const disabledLine = memberCsv.find(line => line.includes("ReaderDisabled"));
  assert.ok(disabledLine);
  assert.equal(await request("member?format=csv&" + combined), [memberCsv[0], disabledLine, ""].join("\r\n"));
  assert.deepEqual(JSON.parse(await request("member?" + combined)), [disabled]);
  assert.deepEqual(JSON.parse(await request("member/page?limit=1&" + combined)), { rows: [disabled], next_after: null });
  assert.deepEqual(JSON.parse(await request("member/window?page=1&" + combined)), { page: 1, total: 1, rows: [disabled] });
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
  const invoiceHeader = await checkPaidFilters();
  await request("session", "POST", { login: viewer.email, password });
  const viewerSid = sid;
  assert.equal(await request("invoice?filter.paid=false"), "[]");
  assert.equal(await request("invoice?format=csv&filter.paid=false"), invoiceHeader);
  assert.deepEqual(JSON.parse(await request("invoice/page?limit=1&filter.paid=false")), { rows: [], next_after: null });
  assert.deepEqual(JSON.parse(await request("invoice/window?page=1&labels=page&filter.paid=false")), {
    page: 1, total: 0, rows: [], labels: [{ entity: "customer", labels: [] }],
  });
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
    // Tie projects 1 and 25 at the largest sum for ascending windows.
    if (i === 1 || i >= 24) await create("expense", { ...item, amount: 10 });
    expenses.push(JSON.parse(await create("expense", { ...item, member_id: owner.id, amount: budget })));
    projects.push(project.id);
  }
  await create("expense", { ...expense, member_id: owner.id, amount: 20, description: "Unrelated" });
  // Admin sees both expenses for this project. The agent sees only the second.
  const cursor = "expense/page?limit=1&filter.project_id=" + projects[24];
  const first = JSON.parse(await request(cursor));
  assert.equal(first.rows.length, 1);
  assert.equal(first.rows[0].project_id, projects[24]);
  assert.equal(first.rows[0].member_id, 1);
  assert.equal(first.next_after, first.rows[0].id);
  assert.deepEqual(JSON.parse(await request(cursor + "&after=" + first.next_after)), {
    rows: [expenses[24]], next_after: null,
  });
  await checkProjectLinks(projects[24], [first.rows[0], expenses[24]]);
  await request("session", "POST", { login: agent.email, password });
  await checkProjectLinks(projects[24], [expenses[24]]);
  await request("expense/" + first.rows[0].id + "/links?limit=0", "GET", undefined, 404);
  await checkProjectFilter(expenses[24], owner);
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
  sid = viewerSid;
  await checkExpenseWindows(parents, failed, valid);
  console.log("TeamDesk project rollups passed for JSON, CSV, filters, edits and hidden expenses");
} finally {
  await stop(fixture);
}
