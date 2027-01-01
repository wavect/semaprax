// Use private output directories from replay.py and webapp --verify-site.
// These local checks detect mixed revisions. They do not authenticate code.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

// Compare generated webapp actions with the independently instantiated Wasm export.
function compare(entity, step) {
  const names = ["start", "cancel", "finish"];
  const actions = names.map(name => {
    const action = entity.actions.find(item => item.name === name);
    assert.ok(action, "missing action " + name);
    return action;
  });
  const ticketColumn = entity.computed.find(item => item.name === "ticket");
  const phaseColumn = entity.computed.find(item => item.name === "phase");
  assert.ok(ticketColumn && phaseColumn, "missing computed fields");
  const maxTicket = (1n << 61n) - 1n;
  const large = (1n << 53n) + 1n;
  const states = [0n, 4n, 5n, 6n, 36n, 37n, 38n,
    (large << 2n) + 1n, (maxTicket << 2n) + 2n];
  const tickets = [1n, 2n, 9n, large, large + 1n, maxTicket];
  let valid = 0, invalid = 0;
  for (const [event, action] of actions.entries()) {
    for (const state of states) {
      for (const ticket of tickets) {
        const row = { id: 1n, title: "A", state };
        const expected = step(state, BigInt(event), ticket);
        assert.equal(expected.ok, true, "Wasm rejected valid input");
        const result = action.apply(row, { input_ticket: ticket });
        assert.equal(result.state, expected.value, "action and Wasm disagree");
        // The server supplies the ID after validating the proposed fields.
        assert.equal(Object.hasOwn(result, "id"), false);
        assert.equal(result.title, row.title);
        assert.equal(ticketColumn.value(result), result.state >> 2n);
        const phase = result.state & 3n;
        assert.equal(phaseColumn.value(result), phase === 0n ? "Idle" : phase === 1n ? "Waiting" : "Visible");
        valid++;
      }
    }
    for (const [state, ticket] of [[0n, 0n], [0n, -1n], [0n, maxTicket + 1n],
      [-1n, 1n], [3n, 1n], [(1n << 63n) - 1n, 1n]]) {
      const expected = step(state, BigInt(event), ticket);
      assert.equal(expected.ok, false, "Wasm accepted invalid input");
      assert.equal(expected.status.domain_id, "semaprax.contract.v1");
      assert.equal(expected.status.code, 1);
      assert.throws(() => action.apply({ id: 1n, title: "A", state }, { input_ticket: ticket }),
        error => error?.code === "precondition");
      invalid++;
    }
  }
  return { valid, invalid };
}

assert.equal(process.argv.length, 4, "usage: node compare.mjs REPLAY_DIR TRACKER_SITE");
const [work, site] = process.argv.slice(2);
const digest = data => "sha256:" + createHash("sha256").update(data).digest("hex");
const source = readFileSync(new URL("./requests.spx", import.meta.url), "utf8");
const tracker = readFileSync(new URL("./tracker.spx", import.meta.url), "utf8");
const marker = '@id("requests.step")';
const [prefix, tail, ...duplicates] = source.split(marker);
assert.ok(prefix && tail && !duplicates.length);
const end = '\n\n@id("requests.cancelled")';
assert.ok(tail.includes(end));
assert.equal(tracker.split(marker).length, 2);
assert.equal(tracker.slice(tracker.indexOf(marker)), marker + tail.slice(0, tail.indexOf(end)) + "\n",
  "tracker reducer differs from the scalar source");

function receipt(name, status) {
  const full = readFileSync(resolve(work, name + ".json"));
  const verdict = JSON.parse(readFileSync(resolve(work, name + "-verdict.json")));
  assert.equal(verdict.full, digest(full));
  assert.equal(verdict.status, status);
  const proof = JSON.parse(full);
  assert.equal(proof.status, status);
  return proof;
}
const proof = receipt("module", "proved"), unique = receipt("unique", "unique");
assert.equal(proof.input.source, digest(source));
assert.equal(unique.root, "requests.step");
for (const key of ["source", "compiler", "graph", "revision", "schema"])
  assert.equal(unique.snapshot[key], proof.input[key]);

const dir = resolve(work, "site/generated");
const manifest = JSON.parse(readFileSync(resolve(dir, "semaprax.scalar-exports.json")));
assert.equal(manifest.graph_revision, proof.input.revision);
assert.deepEqual(manifest.capabilities, []);
for (const name of ["app.wasm", "semaprax.bindings.js", "semaprax.js", "package.json"]) {
  const entry = manifest.artifacts.find(item => item.path === name);
  assert.equal(digest(readFileSync(resolve(dir, name))), "sha256:" + entry.sha256);
}
const { instantiateBytes } = await import(pathToFileURL(resolve(dir, "semaprax.bindings.js")));
const binding = await instantiateBytes(readFileSync(resolve(dir, "app.wasm")));
const step = binding.functions["requests.step"];
const schema = await import(pathToFileURL(resolve(site, "schema.js")));
assert.equal(schema.sourceDigest, digest(tracker));
const entity = schema.entities.find(item => item.path === "request");
const result = compare(entity, step);

// Reuse the same check with the start button wired to cancellation.
const cancel = entity.actions.find(a => a.name === "cancel");
const actions = entity.actions.map(a => a.name === "start" ? { ...a, apply: cancel.apply } : a);
assert.throws(() => compare({ ...entity, actions }, step), /action and Wasm disagree/);
console.log(JSON.stringify({ ...result, rejectedMiswiredStart: true, revision: proof.input.revision }));
