import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { FrameSession } from "./session.mjs";

const [directory, trace] = process.argv.slice(2);
assert.ok(directory && trace, "usage: node replay.mjs <web-package> <trace>");

const bindings = await import(pathToFileURL(resolve(directory, "semaprax.bindings.js")));
const runtime = await bindings.instantiateBytes(await readFile(join(directory, "app.wasm")));
const sessions = new Map();

for (const line of (await readFile(trace, "utf8")).split("\n")) {
  if (line === "") continue;
  const fields = line.split(" ");
  const restore = fields[0] === "restore";
  if (restore) fields.shift();
  assert.equal(fields.length, 5, line);
  const id = fields[0];
  const [first, second, third, fourth] = fields.slice(1).map(BigInt);
  if (restore) {
    sessions.set(id, new FrameSession(runtime, {
      sequence: first, elapsedUs: second, mode: third, world: fourth,
    }));
    continue;
  }
  if (!sessions.has(id)) sessions.set(id, new FrameSession(runtime));
  const session = sessions.get(id);
  const before = session.world;
  const result = session.submit({ sequence: first, elapsedUs: second, deltaUs: third, mode: fourth });
  if (result.ok) {
    console.log(`${id} ${session.world}`);
  } else {
    assert.equal(result.status.domain_id, "semaprax.contract.v1");
    assert.equal(session.world, before);
    console.log(`${id} refused`);
  }
}
