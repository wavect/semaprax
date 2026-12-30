// node pin-assets.mjs /absolute/generated/workboard
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { cpSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

assert.equal(process.argv.length, 3, "pass the generated Workboard directory");
const root = resolve(process.argv[2]);
const scratch = mkdtempSync(join(tmpdir(), "semaprax-pin-assets-"));

function run(site, args) {
  const result = spawnSync(process.execPath, [join(site, "server.mjs"), ...args], {
    encoding: "utf8", input: "", timeout: 10000,
  });
  assert.equal(result.error, undefined, "startup timed out or failed to start");
  assert.equal(result.status, 2, "expected refusal");
  assert.equal(result.stdout, "");
  return result.stderr;
}

try {
  for (const kind of ["app", "schema", "state", "digest", "missing"]) {
    const site = join(scratch, "site-" + kind), data = join(scratch, "data-" + kind);
    cpSync(root, site, { recursive: true });
    if (kind === "missing") {
      rmSync(join(site, "style.css"));
    } else {
      const file = join(site, kind === "app" ? "app.js" : kind === "state" ? "state.mjs" : "schema.js");
      const source = readFileSync(file, "utf8");
      if (kind === "schema") {
        const changed = source.replace("export const app =", "/* changed */ export const app =");
        assert.notEqual(changed, source);
        writeFileSync(file, changed);
      } else if (kind === "digest") {
        const pattern = /(export const projectionDigest = "sha256:)([0-9a-f])([0-9a-f]{63}";)/;
        assert.match(source, pattern);
        writeFileSync(file, source.replace(pattern, (_, prefix, digit, suffix) =>
          prefix + (digit === "0" ? "1" : "0") + suffix));
      } else {
        writeFileSync(file, source + "\n// mixed asset control\n");
      }
    }
    const error = run(site, ["--pin-assets", "--host", "127.0.0.1", "--port", "0", "--data", data, "--setup"]);
    assert.match(error, /asset projection mismatch/i, kind);
    assert.equal(existsSync(data), false, "refusal created data");
    if (kind === "app") {
      const cachedData = join(scratch, "data-mixed-cached");
      const cachedError = run(site, ["--pin-assets", "--cache-pinned-assets", "--host", "127.0.0.1", "--port", "0", "--data", cachedData, "--setup"]);
      assert.match(cachedError, /asset projection mismatch/i);
      assert.equal(existsSync(cachedData), false, "cached refusal created data");
    }
  }
  for (const [index, options] of [
    ["--self-test-offline"],
    ["--self-test", "--data", join(scratch, "self-test-data")],
    ["--init-account", "--data", join(scratch, "init-data")],
    ["--backup-to", join(scratch, "backup"), "--data", join(scratch, "backup-data")],
  ].entries()) {
    const error = run(root, ["--pin-assets", ...options]);
    assert.match(error, /usage:/i, "offline combination " + index);
  }
  for (const name of ["self-test-data", "init-data", "backup", "backup-data"])
    assert.equal(existsSync(join(scratch, name)), false, "offline refusal created data");
  for (const [index, options] of [
    ["--cache-pinned-assets"],
    ["--pin-assets", "--cache-pinned-assets", "--revalidate-assets"],
    ["--pin-assets", "--cache-pinned-assets", "--cache-pinned-assets"],
    ["--pin-assets", "--cache-pinned-assets", "--self-test-offline"],
    ["--pin-assets", "--cache-pinned-assets", "--self-test"],
    ["--pin-assets", "--cache-pinned-assets", "--init-account"],
    ["--pin-assets", "--cache-pinned-assets", "--backup-to", join(scratch, "cached-backup")],
  ].entries()) {
    const data = join(scratch, "cache-refusal-" + index);
    const error = run(root, [...options, "--data", data]);
    assert.match(error, /usage:/i, "cache combination " + index);
    assert.equal(existsSync(data), false, "cache refusal created data");
  }
  assert.equal(existsSync(join(scratch, "cached-backup")), false);
  console.log("Asset pinning rejected mixed files and offline combinations");
} finally {
  rmSync(scratch, { recursive: true, force: true });
}
