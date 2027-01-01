// node check-migration.mjs /absolute/path/to/semaprax
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { isAbsolute, join } from "node:path";
import { fileURLToPath } from "node:url";

const compiler = process.argv[2];
assert.ok(compiler && isAbsolute(compiler), "pass an absolute SEMAPRAX executable path");
const scratch = mkdtempSync(join(tmpdir(), "workboard-upgrade-"));
const run = (...args) => execFileSync(compiler, ["webapp", ...args], { cwd: scratch, stdio: "inherit" });
try {
  run("--new", "old");
  run("old/workboard.spx", "--verify-site", "old/site");
  const source = readFileSync(join(scratch, "old/workboard.spx"), "utf8");
  const upgraded = source
    .replace("record Task {", "record Task {\n    priority: i64,")
    .replace("record TaskForm {", "record TaskForm {\n    priority: string,")
    .replace('TaskForm { title:', 'TaskForm { priority: "Priority", title:') +
    "\nfn task_migrate_priority() -> i64 { 42 }\n";
  // A second candidate violates the original points >= 0 rule on every stored task.
  writeFileSync(join(scratch, "next.spx"), upgraded);
  writeFileSync(join(scratch, "bad.spx"), upgraded + "fn task_migrate_points() -> i64 { -1 }\n");
  const fourth = upgraded.replace("    Done,\n", "    Done,\n    Deferred,\n") +
    "fn task_migrate_points(old_points: i64) -> i64 { old_points + 1 }\n";
  writeFileSync(join(scratch, "fourth.spx"), fourth);
  for (const app of ["next", "bad", "fourth"]) run(app + ".spx", "-o", app);
  const check = fileURLToPath(new URL("migration.mjs", import.meta.url));
  execFileSync(process.execPath, [check, "old/site", "next", "bad", "fourth"], { cwd: scratch, stdio: "inherit" });
} finally {
  rmSync(scratch, { recursive: true, force: true });
}
