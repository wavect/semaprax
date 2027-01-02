// node examples/support-desk/history-policy.mjs /absolute/compiler /private/empty/scratch
// Damaged stored history of a row-restricted entity reads as [] after a restart.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { password, start, succeed } from "./client.mjs";

const [compiler, root] = process.argv.slice(2);
assert.ok(process.argv.length === 4 && path.isAbsolute(compiler) && path.isAbsolute(root));
assert.deepEqual(fs.readdirSync(root), [], "use an empty scratch directory");
const at = (name) => path.join(root, name);
fs.writeFileSync(at("history.spx"), `module history;

record Member {
    email: string,
    active: bool,
}

fn member_account(email: string, active: bool) -> bool { active }

record Memo {
    member_id: i64,
    text: string,
    serial: i64,
}

fn memo_can_read(member_id: i64, me: i64) -> bool { member_id == me }

record Notice {
    text: string,
}
`, { flag: "wx" });
const build = spawnSync(compiler, ["webapp", at("history.spx"), "-o", at("site")], { encoding: "utf8", timeout: 30000 });
if (build.error) throw build.error;
assert.equal(build.status, 0, build.stderr);

// As doubles these two are equal, so only exact i64 handling tells them apart.
const MAX = "9223372036854775807", NEAR = "9223372036854775806";
const edit = (line, from, to) => {
  assert.ok(line.includes(from), `${from} is not in ${line}`);
  return line.replace(from, () => to);
};
// Each case rewrites the create entry and two updates of its own memo.
const damage = {
  truncated_line: ([a, b, c]) => [a, b.slice(0, -1), c],
  missing_create: ([, b, c]) => [b, c],
  missing_middle: ([a, , c]) => [a, c],
  missing_latest: ([a, b]) => [a, b],
  repeated_entry: ([a, b, c]) => [a, b, b, c],
  reordered: ([a, b, c]) => [b, a, c],
  unknown_action: ([a, b, c]) => [a, b, edit(c, '"update"', '"archive"')],
  retired_field: ([a, b, c]) => [a, edit(b, '"changes":{', '"changes":{"retired":[null,"old"],'), c],
  incomplete_create: ([a, b, c]) => [edit(a, '"text":[null,"first"],', ""), b, c],
  wrong_type: ([a, b, c]) => [edit(a, `[null,${MAX}]`, '[null,"unknown"]'), b, c],
  beyond_i64: ([a, b, c]) => [edit(a, `[null,${MAX}]`, "[null,9223372036854775808]"), b, c],
  adjacent_i64: ([a, b, c]) => [edit(a, `[null,${MAX}]`, `[null,${NEAR}]`), b, c],
  short_pair: ([a, b, c]) => [a, b, edit(c, '["second","third"]', '["third"]')],
  repeated_member: ([a, b, c]) => [a, b, edit(c, '"text":[', '"text":["old","third"],"text":[')],
};

const OWNER = "owner@example.test", OTHER = "other@example.test", state = at("data/state.json");
const account = (email) => ({ email, active: true, password: password(email) });
const stored = () => JSON.parse(fs.readFileSync(state, "utf8"));
succeed(at("site"), ["--init-account", "--data", at("data")], JSON.stringify(account(OWNER)));
let desk = await start(at("site"), at("data"), []);
try {
  const ok = async (status, reply) => {
    const actual = await reply;
    assert.equal(actual.status, status, actual.text);
    return actual;
  };
  let owner = await desk.signIn(OWNER);
  await ok(201, desk.create(owner, "member", account(OTHER)));
  const notice = `/api/notice/${(await ok(201, desk.create(owner, "notice", { text: "first" }))).value.id}`;
  await ok(200, desk.put(owner, notice, { text: "second" }));
  const routes = {};
  // An unexplained gap could have concealed a transfer of an older row.
  // Place the intact control and the shape-only cases after all sequence gaps.
  for (const name of ["before_gap", ...Object.keys(damage), "control"]) {
    // Emit an unquoted integer token without passing it through binary64.
    const memo = (text, serial) => Buffer.from(`{"member_id":${owner.id},"text":${JSON.stringify(text)},"serial":${serial}}`);
    routes[name] = `/api/memo/${(await ok(201, desk.create(owner, "memo", memo("first", MAX)))).value.id}`;
    await ok(200, desk.put(owner, routes[name], memo("second", NEAR)));
    await ok(200, desk.put(owner, routes[name], memo("third", NEAR)));
    assert.equal((await ok(200, desk.get(owner, routes[name] + "/history"))).value.length, 3, name);
  }
  const control = (await ok(200, desk.get(owner, routes.control + "/history"))).text;
  assert.ok(control.includes(`"serial":[null,${MAX}]`) && control.includes(`"serial":[${MAX},${NEAR}]`), control);
  await desk.stop();

  const snapshot = stored(), lines = snapshot.audit.split("\n").slice(0, -1);
  const slots = lines.map((line) => [line]);
  const positions = (route) => lines.flatMap((line, n) => {
    const { entity, id } = JSON.parse(line);
    return `/api/${entity}/${id}` === route ? [n] : [];
  });
  for (const [name, change] of Object.entries(damage)) {
    const own = positions(routes[name]), changed = change(own.map((n) => lines[n]));
    own.forEach((n, i) => { slots[n] = i < 2 ? changed.slice(i, i + 1) : changed.slice(2); });
  }
  const [created, updated] = positions(notice);
  slots[created] = [];
  const damaged = slots.flat();
  fs.writeFileSync(state, JSON.stringify({ ...snapshot, audit: damaged.join("\n") + "\n" }) + "\n");

  desk = await start(at("site"), at("data"), []);
  owner = await desk.signIn(OWNER);
  const other = await desk.signIn(OTHER);
  for (const [name, route] of Object.entries(routes)) {
    assert.equal((await ok(200, desk.get(owner, route))).value.text, "third", name);
    assert.equal((await ok(200, desk.get(owner, route + "/history"))).text, name === "control" ? control : "[]", name);
    for (const hidden of [route, route + "/history"]) await ok(404, desk.get(other, hidden));
  }
  // Without a read policy the stored entries are returned as they are.
  assert.equal((await ok(200, desk.get(owner, notice + "/history"))).text, `[${lines[updated]}]`);
  // Startup drops only the line that is not JSON. Reading history repairs nothing.
  const kept = damaged.filter((line) => line.endsWith("}}"));
  assert.equal(kept.length, damaged.length - 1);
  assert.equal((await ok(200, desk.get(owner, "/api/audit"))).text, `[${kept.join(",")}]`);
  assert.equal(stored().audit, kept.join("\n") + "\n");
  console.log(`history-policy-ok damaged=${Object.keys(damage).length}`);
} finally {
  await desk.stop();
}
