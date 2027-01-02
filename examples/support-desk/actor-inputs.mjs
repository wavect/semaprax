// node examples/support-desk/actor-inputs.mjs /absolute/compiler /private/empty/scratch
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

const [compiler, root] = process.argv.slice(2);
assert.ok(process.argv.length === 4 && path.isAbsolute(compiler) && path.isAbsolute(root));
assert.deepEqual(fs.readdirSync(root), [], "use an empty scratch directory");

function project(name, fields, policies, refuse = false) {
  const file = path.join(root, name + ".spx");
  const output = path.join(root, name);
  fs.writeFileSync(file, `module permissions;

record Member {
    email: string,
    active: bool,
}

fn member_account(email: string, active: bool) -> bool { active }

record Memo {
    locked: bool,
    ${fields}
}

record Notice {
    visible: bool,
}

${policies}
`, { flag: "wx" });
  const args = refuse ? ["-o", output] : ["--api", "--json"];
  const run = spawnSync(compiler, ["webapp", file, ...args], { encoding: "utf8", timeout: 30000 });
  if (run.error) throw run.error;
  assert.equal(run.signal, null, name);
  if (refuse) {
    assert.notEqual(run.status, 0, name);
    assert.match(run.stderr + run.stdout, /\bSPX-WA102\b/, name);
    assert.ok(!fs.existsSync(output), name);
    return;
  }
  assert.equal(run.status, 0, `${name} ${run.stderr}`);
  return JSON.parse(run.stdout).entities;
}

for (const policy of ["memo_can_read", "memo_can_write", "memo_can_delete", "can_read", "can_write"]) {
  for (const [field, type, condition] of [["me", "i64", "me > 0"], ["my_active", "bool", "my_active"]]) {
    project(`${policy}_${field}`, `${field}: ${type},`,
      `fn ${policy}(locked: bool, ${field}: ${type}) -> bool { ${condition} && locked == false }`, true);
  }
}

const policies = `
fn memo_can_read(me: i64) -> bool { me > 0 }
fn memo_can_write(my_active: bool) -> bool { my_active }
fn memo_can_delete(me: i64, my_active: bool) -> bool { me > 0 && my_active }
`;
for (const [name, fields] of [["distinct", ""], ["different_types", "me: bool, my_active: i64,"]]) {
  const memo = project(name, fields, policies).find((entity) => entity.path === "memo");
  assert.equal(memo.read_policy, true);
  assert.equal(memo.write_policy, true);
  assert.equal(memo.delete_policy, true);
}

// Only Notice has visible, so neither default can bind a Memo row.
const entities = project("unrelated", "me: i64, my_active: bool,", `
fn can_read(visible: bool, me: i64) -> bool { visible && me > 0 }
fn can_write(visible: bool, my_active: bool) -> bool { visible && my_active }
`);
for (const entityPath of ["notice", "memo"]) {
  const entity = entities.find((entry) => entry.path === entityPath);
  assert.equal(entity.read_policy, entityPath === "notice");
  assert.equal(entity.write_policy, entityPath === "notice");
}
