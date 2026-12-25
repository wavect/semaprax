// node --test crates/semaprax-playground/tests/link.test.mjs
import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { test } from "node:test";
import { ask, describeTrap } from "../web/compiler.js";
import { EXAMPLES } from "../web/examples.js";
import { decode, encode } from "../web/link.js";

test("a link gives back its program", async () => {
  const program = { source: "module app;\n// é 😀 +/=\n", arguments: ["a b", ""], stdin: "x\n" };
  const link = await encode(program);
  assert.match(link, /^1\.[A-Za-z0-9_-]+$/);
  assert.deepEqual(await decode(`#${link}`), program);
  assert.equal(await decode(""), null);
});

test("a link of another form is refused", async () => {
  await assert.rejects(decode("#2.abc"), /unknown form/);
  await assert.rejects(decode("#1.%%%"));
  await assert.rejects(decode("#1.AAAA"));
  const huge = await encode({ source: "x".repeat(2_000_000), arguments: [], stdin: "" });
  await assert.rejects(decode(`#${huge}`), /too much text/);
  const wrong = await encode({ source: 1, arguments: [], stdin: "" });
  await assert.rejects(decode(`#${wrong}`), /no program/);
});

test("every example has its file", () => {
  for (const { file } of EXAMPLES) {
    assert.ok(existsSync(new URL(`../web/examples/${file}.spx`, import.meta.url)), file);
  }
});

test("a request goes through the memory of the module", () => {
  const memory = new WebAssembly.Memory({ initial: 1 });
  let length = 0;
  const exports = {
    memory,
    playground_input: (bytes) => ((length = bytes), bytes > 1000 ? 0 : 64),
    playground_answer: () => length,
    playground_output: () => 64,
    playground_output_length: () => length,
  };
  assert.deepEqual(ask(exports, { source: "é" }), { source: "é" });
  assert.ok(ask(exports, { source: "x".repeat(1000) }).refused);
  assert.match(describeTrap(new RangeError("Maximum call stack"), exports), /more stack/);
  new Uint8Array(memory.buffer, 64, 4).set(new TextEncoder().encode("oops"));
  length = 4;
  assert.equal(describeTrap(new Error("unreachable"), exports), "The compiler stopped: oops");
});
