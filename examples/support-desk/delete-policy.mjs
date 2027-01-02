// node examples/support-desk/delete-policy.mjs /absolute/compiler /private/empty/scratch
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { password, start, succeed } from "./client.mjs";

const [compiler, root] = process.argv.slice(2);
assert.ok(process.argv.length === 4 && path.isAbsolute(compiler) && path.isAbsolute(root));
assert.deepEqual(fs.readdirSync(root), [], "use an empty scratch directory");
const at = (name) => path.join(root, name);
const account = `
record Member {
    email: string,
    active: bool,
}

fn member_account(email: string, active: bool) -> bool
{
    active
}
`;
function fixture(name, policy, accounts = account, declaration = "memo_can_delete") {
  const file = at(name + ".spx");
  fs.writeFileSync(file, `module retention;

record Memo {
    locked: bool,
}
${accounts}
fn ${declaration}${policy}
`, { flag: "wx" });
  return file;
}
function webapp(file, ...args) {
  const run = spawnSync(compiler, ["webapp", file, ...args], { encoding: "utf8", timeout: 30000 });
  if (run.error) throw run.error;
  assert.equal(run.signal, null);
  return run;
}

for (const [name, policy, accounts, declaration] of [
  ["unknown_entity", "() -> bool { false }", account, "typo_can_delete"],
  ["no_default", "() -> bool { false }", account, "can_delete"],
  ["named_default", "() -> bool { false }", account, "can_delete_all"],
  ["named_entity", "() -> bool { false }", account, "memo_can_delete_all"],
  ["shadowed", "() -> bool { false }", account + "\nrecord MemoCan { flag: bool, }\n"],
  ["duplicate", "() -> bool { false }", account + "\nrecord LogItem { flag: bool, }\nfn logitem_can_delete() -> bool { true }\n", "log_item_can_delete"],
  ["wrong_return", "() -> i64 { 1 }"],
  ["missing_account", "() -> bool { false }", ""],
  ["unknown_field", "(missing: bool) -> bool { missing }"],
]) {
  const output = at(name);
  const run = webapp(fixture(name, policy, accounts, declaration), "-o", output);
  assert.notEqual(run.status, 0, name);
  assert.match(run.stderr + run.stdout, /\bSPX-WA102\b/, name);
  assert.ok(!fs.existsSync(output), name);
}

const file = fixture("valid", "(locked: bool, my_active: bool) -> bool { my_active && locked == false }");
const api = webapp(file, "--api", "--json");
assert.equal(api.status, 0, api.stderr);
const { entities } = JSON.parse(api.stdout);
const memo = entities.find((e) => e.path === "memo");
assert.equal(memo.delete_policy, true);
assert.equal(memo.write_policy, false);
assert.ok(!Object.hasOwn(entities.find((e) => e.path === "member"), "delete_policy"));

const site = at("site"), data = at("data");
const build = webapp(file, "-o", site);
assert.equal(build.status, 0, build.stderr);
const email = "writer@example.test";
succeed(site, ["--init-account", "--data", data], JSON.stringify({ email, active: true, password: password(email) }));
const desk = await start(site, data, []);
try {
  const writer = await desk.signIn(email);
  const create = async (locked) => {
    const reply = await desk.create(writer, "memo", { locked });
    assert.equal(reply.status, 201, reply.text);
    return `/api/memo/${reply.value.id}`;
  };
  const remove = async (route, tag) => desk.send("DELETE", route, {
    ...(await desk.prepare(writer)), ...(tag && { "x-semaprax-if-row": tag }),
  });
  const retained = await create(true);
  const tag = await desk.tag(writer, retained);
  assert.match(tag, /^[0-9a-f]{64}$/);
  for (const condition of [undefined, tag, tag === "0".repeat(64) ? "1".repeat(64) : "0".repeat(64)]) {
    const denied = await remove(retained, condition);
    assert.equal(denied.status, 403, denied.text);
    assert.deepEqual(denied.value, { error: "not allowed to delete this Memo" });
    assert.equal(await desk.tag(writer, retained), tag);
  }
  const ordinary = await create(false);
  assert.equal((await remove(ordinary)).status, 204);
  assert.equal((await desk.get(writer, ordinary)).status, 404);
  const edit = await desk.put(writer, retained, { locked: false }, tag);
  assert.equal(edit.status, 200, edit.text);
  assert.equal((await remove(retained, tag)).status, 412);
  assert.equal((await remove(retained, await desk.tag(writer, retained))).status, 204);
  assert.equal((await desk.get(writer, retained)).status, 404);
} finally {
  await desk.stop();
}
