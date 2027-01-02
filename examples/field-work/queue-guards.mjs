// Run against the same CLI that generated the dashboard. Test invalid
// declarations on copies before any output is published.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { isAbsolute, join } from "node:path";

const [compiler, scratch] = process.argv.slice(2);
assert.ok(isAbsolute(compiler) && isAbsolute(scratch), "pass an absolute compiler and scratch directory");
const original = readFileSync(new URL("./dashboard.spx", import.meta.url), "utf8");
const trials = [
  ["missing", "offline_capture(", "offline_captur("],
  ["field", '    "sequence"\n}', '    "team"\n}'],
  ["entity", '    "assignment"\n}', '    "device"\n}'],
  ["id", '@id("fieldwork.offline.hold")\n', ""],
  ["shape", "fn offline_text(key: string)", "fn offline_text(key: string, extra: i64)"],
];
for (const [name, before, after] of trials) {
  const file = join(scratch, name + ".spx"), output = join(scratch, name);
  const source = original.replaceAll(before, after);
  assert.notEqual(source, original, name);
  writeFileSync(file, source, { flag: "wx" });
  const result = spawnSync(compiler, ["webapp", file, "-o", output], { encoding: "utf8", timeout: 20000 });
  assert.ifError(result.error);
  assert.notEqual(result.status, 0, name);
  assert.match(result.stderr, /SPX-WA102.*invalid offline queue/, name + ": " + result.stderr.slice(0, 400));
  assert.ok(!existsSync(output), name + " published a partial site");
}
console.log(JSON.stringify({ status: "passed", refusals: trials.length }));
