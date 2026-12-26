// node --test crates/semaprax-playground/tests/link.test.mjs
import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { test } from "node:test";
import { ask, describeTrap } from "../web/compiler.js";
import { EXAMPLES } from "../web/examples.js";
import { decode, encode, readArguments, showArguments } from "../web/link.js";

test("a link gives back its program", async () => {
  const program = { source: "module app;\n// é 😀 +/=\n", arguments: ["a b", ""], stdin: "x\n" };
  const link = await encode(program);
  assert.match(link, /^1\.[A-Za-z0-9_-]+$/);
  assert.deepEqual(await decode(`#${link}`), program);
  assert.equal(await decode(""), null);
});

test("opening a link gives Run the same arguments, including empty lines", async () => {
  for (const [editor, expected] of [
    ["", []], ["\n", [""]], ["\n\n", ["", ""]],
    ["a b\n", ["a b"]], ["a b\n\n", ["a b", ""]],
    ["é\n\n😀", ["é", "", "😀"]], ["a\n\n\n", ["a", "", ""]],
  ]) {
    const list = readArguments(editor);
    assert.deepEqual(list, expected);
    const link = await encode({ source: "", arguments: list, stdin: "" });
    const reopened = showArguments((await decode(link)).arguments);
    assert.deepEqual(readArguments(reopened), expected);
  }
  for (const value of ["a\nb", "a\rb", "a\r\nb"]) {
    assert.throws(() => showArguments([value]), /one line/);
  }
});

test("a link of another form is refused", async () => {
  await assert.rejects(decode("#2.abc"), /unknown form/);
  await assert.rejects(decode("#1.%%%"));
  await assert.rejects(decode("#1.AAAA"));
  const wrong = await encode({ source: 1, arguments: [], stdin: "" });
  await assert.rejects(decode(`#${wrong}`), /no program/);
});

test("the share limit counts UTF-8 bytes of the complete JSON state", async () => {
  const max = 1024 * 1024;
  const program = { source: "é 😀", arguments: ["abc"], stdin: "中" };
  const size = () => new TextEncoder().encode(
    JSON.stringify([program.source, program.arguments, program.stdin]),
  ).length;
  program.stdin += "x".repeat(max - size());
  assert.equal(size(), max);
  assert.deepEqual(await decode(`#${await encode(program)}`), program);
  program.stdin += "x";
  assert.equal(size(), max + 1);
  await assert.rejects(encode(program), /too much text/);
});

test("oversized incoming links are refused before base64 decoding and during inflation", async () => {
  // Invalid base64 would fail differently if it reached atob.
  const bodyLimit = Math.ceil((1024 * 1024 + 64 * 1024) * 4 / 3);
  await assert.rejects(decode(`#1.${"!".repeat(bodyLimit + 1)}`), /too much text/);
  // Construct a hostile link independently of the size-checked encoder.
  const json = JSON.stringify(["x".repeat(2_000_000), [], ""]);
  const stream = new Blob([json]).stream().pipeThrough(new CompressionStream("deflate-raw"));
  const packed = new Uint8Array(await new Response(stream).arrayBuffer());
  const body = Buffer.from(packed).toString("base64url");
  await assert.rejects(decode(`#1.${body}`), /too much text/);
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
