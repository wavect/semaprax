// Run only with trusted tools and source, inside an operator-provided sandbox.
import assert from "node:assert/strict";
import {encode, decode} from "./bytes.mjs";
import { createHash } from "node:crypto";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { isAbsolute, join } from "node:path";
import { pathToFileURL } from "node:url";
const { SPX, AILANG, AILANG_UPSTREAM, TMPDIR } = process.env;
assert.ok([SPX, AILANG, AILANG_UPSTREAM, TMPDIR].every(x => x && isAbsolute(x)), "absolute SPX, AILANG, AILANG_UPSTREAM and TMPDIR required");
const project = import.meta.dirname;
const temp = mkdtempSync(join(TMPDIR, "base64url-pair-"));
const RELEASE_SHA256 = "900c7649b0a0056e3ce677a3e2f7a0928947eeb6fb1e12698c4cc00e4835683a";
const SOURCE_COMMIT = "9c6c8959b60d167857ad61da893caf8cb045e61e";
// Stable logical labels keep the receipt independent of checkout and scratch paths.
const tracked = {
  semaprax: SPX,
  ailang: AILANG,
  "upstream/std/bytes.ail": join(AILANG_UPSTREAM, "std/bytes.ail"),
  "upstream/std/option.ail": join(AILANG_UPSTREAM, "std/option.ail"),
  "upstream/internal/builtins/bytes.go": join(AILANG_UPSTREAM, "internal/builtins/bytes.go"),
  "project/bytes.mjs": join(project, "bytes.mjs"),
  "project/compare.mjs": join(project, "compare.mjs"),
  "project/src/codec.spx": join(project, "src/codec.spx"),
  "project/src/web.spx": join(project, "src/web.spx"),
  "project/src/app.spx": join(project, "src/app.spx"),
  "project/src/tests.spx": join(project, "src/tests.spx"),
  "project/semaprax.toml": join(project, "semaprax.toml"),
};
const digest = data => createHash("sha256").update(data).digest("hex");
const pins = () => Object.fromEntries(Object.entries(tracked).map(([name, path]) => [name, digest(readFileSync(path))]));
const initialPins = pins();
assert.equal(initialPins.ailang, RELEASE_SHA256, "unexpected AILANG release binary");
function execute(tool, args) {
  const child = spawnSync(tool, args, {cwd: temp, env: {HOME: temp, TMPDIR: temp, AILANG_HOME: temp, AILANG_STDLIB_PATH: join(AILANG_UPSTREAM, "std"), PATH: "/usr/bin:/bin", LC_ALL: "C", GIT_CONFIG_NOSYSTEM: "1", GIT_CONFIG_GLOBAL: "/dev/null", GIT_OPTIONAL_LOCKS: "0"}, encoding: "utf8", timeout: 60000, maxBuffer: 1024 * 1024});
  assert.ifError(child.error); return {exit: child.status, stdout: child.stdout, stderr: child.stderr};
}
function runOk(tool, args) { const result = execute(tool, args); assert.equal(result.exit, 0, result.stderr + result.stdout); return result.stdout; }
function checkSourceCommit() {
  const command = (...args) => runOk("/usr/bin/git", ["-C", AILANG_UPSTREAM, "-c", "core.fsmonitor=false", ...args]);
  assert.equal(command("rev-parse", "HEAD").trim(), SOURCE_COMMIT, "unexpected upstream source commit");
  const status = command("status", "--porcelain=v1", "--untracked-files=all", "--", "std", "internal/builtins/bytes.go");
  assert.equal(status, "", "upstream stdlib or builtin source is modified");
}
const enc = new TextEncoder();
function ailang(body) {
  const source = `module probe\nimport std/bytes (fromInts, toBase64URL, fromBase64URL)\nimport std/option (Option, Some, None)\nexport pure func main() -> string { ${body} }\n`;
  const path = join(temp, "probe.ail"); writeFileSync(path, source);
  const row = execute(AILANG, ["run", "--stdlib-path", join(AILANG_UPSTREAM, "std"), "--entry", "main", "probe.ail"]);
  assert.equal(readFileSync(path, "utf8"), source); assert.equal(row.exit, 0, row.stderr + row.stdout); assert.equal(row.stderr, "");
  // `ailang run` prints a top-level string with eval.Show, not JSON quoting.
  assert.ok(row.stdout.endsWith("\n") && !row.stdout.slice(0, -1).includes("\n"), "unexpected AILANG result framing");
  row.value = row.stdout.slice(0, -1);
  assert.match(row.value, /^(?:[A-Za-z0-9_-]*|![A-Za-z0-9_-]*|\?)$/, "unexpected AILANG result");
  row.source = digest(Buffer.from(source)); return row;
}
try {
  checkSourceCommit();
  const version = runOk(AILANG, ["version"]); assert.match(version, /AILANG v1\.3\.0/);
  const query = JSON.parse(runOk(SPX, ["query", project, "--id", "base64url.", "--json"]));
  assert.equal(query.schema, "semaprax.project-query.v1");
  assert.match(query.graph_revision, /^sha256:[0-9a-f]{64}$/);
  const web = join(temp, "web"); runOk(SPX, ["build", project, "--target", "web", "-o", web]);
  const binding = await import(pathToFileURL(join(web, "semaprax.bindings.js")));
  const wasmBytes = readFileSync(join(web, "app.wasm")); const runtime = await binding.instantiate(new Uint8Array(wasmBytes));
  const inputs = [[], [0], [255], [255, 255], [0, 1, 2, 253, 254, 255], Array.from({length: 256}, (_, i) => i)];
  const encodes = [];
  for (const list of inputs) {
    const input = Uint8Array.from(list); const expected = Buffer.from(input).toString("base64url");
    const upstream = ailang(`toBase64URL(fromInts([${list.join(", ")}]))`);
    const {status, bytes: output} = encode(runtime, input);
    assert.equal(status, 0);
    const local = Buffer.from(output).toString("ascii"); assert.equal(upstream.value, expected); assert.equal(local, expected);
    encodes.push({input: list, expected, local, upstream});
  }
  const strings = ["", "AA", "_w", "__8", "AAE", "A", "_x", "__9", "AA=", "a+", "a/", "AA\n", "é"];
  const decodes = [];
  for (const text of strings) {
    const upstream = ailang(`match fromBase64URL(${JSON.stringify(text)}) { Some(b) => "!\${toBase64URL(b)}", None => "?" }`);
    const result = decode(runtime, enc.encode(text));
    const canonical = /^[A-Za-z0-9_-]*$/.test(text) && Buffer.from(text, "base64url").toString("base64url") === text;
    assert.equal(result.status === 0, canonical);
    const local = canonical ? Buffer.from(result.bytes).toString("base64url") : null;
    if (canonical) {
      assert.equal(local, text);
      assert.equal(upstream.value, "!" + text);
    }
    decodes.push({input: text, localStatus: result.status, errorIndex: result.index, local, upstream});
  }
  assert.deepEqual(pins(), initialPins);
  checkSourceCommit();
  process.stdout.write(JSON.stringify({schema: "semaprax.ailang-base64url.v1", authority: "none", pinnedRevision: SOURCE_COMMIT, sourceIdentity: "HEAD and clean stdlib/builtin source verified", pins: initialPins, graph: query.graph_revision, version, wasm: digest(wasmBytes), encodes, decodes}) + "\n");
} finally { rmSync(temp, {recursive: true, force: true}); }
