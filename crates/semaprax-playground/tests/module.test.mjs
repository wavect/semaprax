// PLAYGROUND=<built page> node --test crates/semaprax-playground/tests/module.test.mjs
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { test } from "node:test";
import { ask } from "../web/compiler.js";
import { EXAMPLES } from "../web/examples.js";

const page = process.env.PLAYGROUND;
assert.ok(page, "PLAYGROUND names the directory that scripts/build-playground.sh wrote");
const module = await WebAssembly.compile(await readFile(join(page, "semaprax_playground.wasm")));
const { exports } = await WebAssembly.instantiate(module, {});

test("the module asks its host for nothing", () => {
  assert.deepEqual(WebAssembly.Module.imports(module), []);
});

const EXPECTED = {
  hello: { ok: true, stdout: "line 1: hello\nline 2: hello\nline 3: hello\n", value: "0" },
  contracts: { ok: true, stdout: "", value: "75" },
  "broken-contract": { ok: false, stdout: "", value: null },
  shapes: { ok: true, stdout: "", value: "326" },
  "matching-lines": { ok: true, stdout: "one apple\nan apple pie\n2 matching lines\n", exit: 0 },
};

for (const { file, arguments: list = [], stdin = "" } of EXAMPLES) {
  test(`${file} runs`, async () => {
    const source = await readFile(join(page, "examples", `${file}.spx`), "utf8");
    assert.equal(ask(exports, { command: "check", source }).ok, true);
    assert.equal(ask(exports, { command: "fmt", source }).source, source);
    const answer = ask(exports, { command: "run", source, arguments: list, stdin });
    for (const [key, value] of Object.entries(EXPECTED[file])) {
      assert.deepEqual(answer[key], value, `${key}: ${JSON.stringify(answer)}`);
    }
  });
}

test("recursion ends with a refusal that names the depth", () => {
  const source = `module app;

@id("app.down")
fn down(n: i64) -> i64 {
    if n == 0 { 0 } else { 1 + down(n - 1) }
}

fn main() -> i64 {
    down(100000)
}
`;
  const answer = ask(exports, { command: "run", source });
  assert.match(answer.failure, /call-depth limit|call depth/);
  assert.match(answer.failure, /evaluation stack space at call depth 128, before the 256-frame limit/);
  assert.equal(answer.value, null);
  const retry = ask(exports, { command: "run", source: source.replace("down(100000)", "down(8)") });
  assert.equal(retry.value, "8", JSON.stringify(retry));
  assert.equal(retry.ok, true);
  // Iterative scalar calls do not use one engine frame per source call.
  const deep = ask(exports, { command: "run", source: source.replace("down(100000)", "down(192)") });
  assert.equal(deep.value, "192", JSON.stringify(deep));
  assert.equal(deep.ok, true);
});

test("failed commands withhold both streams and report their UTF-8 byte count", () => {
  const source = `module app;
permit { process.stdout.write, process.stderr.write }

@id("app.positive")
fn positive(n: i64) -> i64
    requires n > 0
{
    n
}

@id("app.main")
fn main() -> i64
    uses { process.stdout.write, process.stderr.write }
{
    println("ready");
    eprintln("é");
    positive(0)
}
`;
  const answer = ask(exports, { command: "run", source });
  assert.equal(answer.ok, false);
  assert.equal(answer.stdout, "");
  assert.equal(answer.stderr, "");
  assert.match(answer.failure, /status semaprax\.contract\.v1\/1/);
  assert.match(answer.failure, /not published: 2 lines \(9 bytes\)/);
});

test("the 32-bit checker handles owned values across successive branches", () => {
  const source = `module app;

@id("app.pick")
fn pick(n: i64) -> i64 {
    let a = if n > 0 { string_concat("a", "b") } else { string_concat("c", "de") };
    let b = if n < 0 { string_concat("x", "yz") } else { string_concat("x", "y") };
    string_len(a) * 10 + string_len(b)
}

@id("app.main")
fn main() -> i64 { pick(-1) * 10000 + pick(0) * 100 + pick(1) }
`;
  const answer = ask(exports, { command: "run", source });
  assert.equal(answer.value, "333222", JSON.stringify(answer));
  assert.equal(answer.ok, true);
});
