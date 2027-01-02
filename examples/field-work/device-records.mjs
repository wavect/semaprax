// Browser regression helper for private device records (#4209), called from
// offline-shell.mjs. `page` must be on the generated origin with runtime.js
// already loaded from `runtimeUrl`, its absolute pinned URL. prepareRecords
// needs the server reachable, because it opens a second tab on the same
// address; recoverRecords runs after the cold offline restart with what
// prepareRecords returned. Rejections are generic, so only refusal is checked.
import assert from "node:assert/strict";
import { recordFaults } from "./device-record-faults.mjs";

const DATABASE = "spx-device-v1", STORE = "records";
const MAIN = "field-work.records:main", BOUNDS = "field-work.records:bounds";
const RACE = "field-work.records:race", ABSENT = "field-work.records:absent";
const LIMIT = 65536;
// Decomposed and astral characters: any normalization or lossy step shows.
const TEXT = "\ufeffspx-device-marker e\u0301 \u00e9 \u{1f512} \u0000 line\r\nend";
// Built in the page, so that no serializer rewrites an ill-formed string.
const units = (codes, times = 1) => ({ units: codes, times });
const LONE = units([0xd800]), FULL = units([0xd83d, 0xde00], LIMIT / 4);

// ---- Functions evaluated in the page. They use nothing from this module. ----
// Slots keep live snapshots in the tab, because they cannot cross to Node.
async function acquire([url, verb, scope, key, text, slot]) {
  const runtime = await import(url);
  const made = text && typeof text === "object" ? String.fromCharCode(...text.units).repeat(text.times) : text;
  const held = (globalThis.__spxRecords ??= {});
  let record;
  try {
    record = verb === "create" ? await runtime.createDeviceRecord(scope, key, made) : await runtime.openDeviceRecord(scope, key);
  } catch { return { ok: false }; }
  if (slot) held[slot] = record;
  return { ok: true, text: record.text, frozen: Object.isFrozen(record), replace: typeof record.replace };
}
async function replace([slot, text, into]) {
  const record = globalThis.__spxRecords?.[slot];
  if (!record) throw new Error("no snapshot in slot " + slot);
  const made = text && typeof text === "object" ? String.fromCharCode(...text.units).repeat(text.times) : text;
  let next;
  try { next = await record.replace(made); } catch { return { ok: false }; }
  if (into) globalThis.__spxRecords[into] = next;
  return { ok: true, text: next.text, frozen: Object.isFrozen(next), fresh: next !== record };
}
async function keys(url) {
  const { newDeviceKey } = await import(url);
  return [newDeviceKey(), newDeviceKey()];
}
const databases = async () => (await indexedDB.databases()).map(item => [item.name, item.version]);
// The raw stored value. Never opens a database that does not exist yet.
async function stored([database, store, scope]) {
  if (!(await indexedDB.databases()).some(item => item.name === database)) return null;
  const db = await new Promise((ok, fail) => {
    const opening = indexedDB.open(database);
    opening.onsuccess = () => ok(opening.result);
    opening.onerror = opening.onblocked = () => fail(new Error("cannot open " + database));
  });
  try {
    const records = db.transaction(store, "readonly").objectStore(store);
    const value = await new Promise((ok, fail) => {
      const reading = records.get(scope);
      reading.onsuccess = () => ok(reading.result);
      reading.onerror = () => fail(reading.error);
    });
    return { value, keyPath: records.keyPath, autoIncrement: records.autoIncrement, stores: Array.from(db.objectStoreNames) };
  } finally { db.close(); }
}
const webStorage = () => JSON.stringify([Object.entries(localStorage), Object.entries(sessionStorage)]);

const create = (page, url, scope, key, text, slot) => page.evaluate(acquire, [url, "create", scope, key, text, slot]);
const open = (page, url, scope, key, slot) => page.evaluate(acquire, [url, "open", scope, key, undefined, slot]);
const swap = (page, slot, text, into) => page.evaluate(replace, [slot, text, into]);
const raw = (page, scope) => page.evaluate(stored, [DATABASE, STORE, scope]);
const refused = (result, what) => assert.equal(result.ok, false, "accepted: " + what);
function accepted(result, text, what) {
  assert.equal(result.ok, true, "refused: " + what);
  assert.equal(result.text, text, what);
  assert.equal(result.frozen, true, "mutable snapshot: " + what);
}
const reads = async (page, url, scope, key, text, what) => accepted(await open(page, url, scope, key), text, what);

export async function prepareRecords(page, runtimeUrl) {
  const url = runtimeUrl, named = async () => (await page.evaluate(databases)).map(([name]) => name);
  // Loading the runtime and generating keys touch no storage.
  assert.equal((await named()).includes(DATABASE), false, "the database exists before any record call");
  const [key, wrong] = await page.evaluate(keys, url);
  for (const value of [key, wrong]) assert.match(value, /^[0-9a-f]{64}$/);
  assert.notEqual(key, wrong);
  assert.equal((await named()).includes(DATABASE), false, "key generation touched storage");

  // No record is created by a failed open or by refused input.
  refused(await open(page, url, MAIN, key), "missing record");
  for (const scope of ["", "a b", "caf\u00e9", "a/b", "s".repeat(161), 7, null])
    refused(await create(page, url, scope, key, TEXT), "scope " + JSON.stringify(scope));
  for (const bad of ["A" + key.slice(1), key.slice(1), key + "00", " " + key.slice(1), "g" + key.slice(1), "", 7, null])
    refused(await create(page, url, MAIN, bad, TEXT), "key shape " + (typeof bad === "string" ? bad.length : bad));
  for (const [text, what] of [[LONE, "lone surrogate"], [units([0x61], LIMIT + 1), "oversize ASCII"],
    [units([0xe9], LIMIT / 2 + 1), "oversize UTF-8"], [7, "number"], [null, "null"]])
    refused(await create(page, url, MAIN, key, text), what + " text");
  refused(await open(page, url, MAIN, key), "record created by refused input");

  // Both bounds, measured in UTF-8 bytes, round trip exactly.
  const full = "\u{1f600}".repeat(LIMIT / 4);
  accepted(await create(page, url, BOUNDS, key, FULL, "bounds"), full, "full record");
  assert.equal((await raw(page, BOUNDS)).value.length, 2 * (12 + LIMIT + 16));
  for (const [text, what] of [[LONE, "lone surrogate"], [units([0xd83d, 0xde00, 0x61], LIMIT / 4), "oversize"], [7, "number"]])
    refused(await swap(page, "bounds", text), what + " replacement");
  await reads(page, url, BOUNDS, key, full, "full record after refused replacements");
  await open(page, url, BOUNDS, key, "bounds");
  accepted(await swap(page, "bounds", ""), "", "empty replacement");
  await reads(page, url, BOUNDS, key, "", "empty record");
  assert.equal((await raw(page, BOUNDS)).value.length, 2 * (12 + 16));

  // Creation, duplicate creation and the wrong key.
  const made = await create(page, url, MAIN, key, TEXT, "a");
  accepted(made, TEXT, "creation");
  assert.equal(made.replace, "function");
  refused(await create(page, url, MAIN, key, TEXT), "duplicate creation");
  refused(await create(page, url, MAIN, wrong, "other"), "duplicate creation under another key");
  refused(await open(page, url, MAIN, wrong), "wrong key");
  await reads(page, url, MAIN, key, TEXT, "record after refusals");

  // What is stored: one out-of-line store holding canonical hex of IV,
  // ciphertext and tag. Scope and length are visible, content and key are not.
  assert.deepEqual((await page.evaluate(databases)).filter(([name]) => name === DATABASE), [[DATABASE, 1]]);
  const first = await raw(page, MAIN);
  assert.deepEqual([first.stores, first.keyPath, first.autoIncrement], [[STORE], null, false]);
  assert.match(first.value, /^[0-9a-f]+$/);
  assert.equal(first.value.length, 2 * (12 + Buffer.byteLength(TEXT) + 16));
  for (const secret of [key, Buffer.from(TEXT).toString("hex"), Buffer.from("spx-device-marker").toString("hex")])
    assert.equal(first.value.includes(secret), false, "stored value exposes key or content");
  const web = await page.evaluate(webStorage);
  for (const secret of [key, "spx-device-marker"]) assert.equal(web.includes(secret), false, "web storage holds key or content");

  // A second tab is a real second writer on the same origin.
  const other = await page.context().newPage();
  try {
    other.setDefaultTimeout(15_000);
    other.setDefaultNavigationTimeout(15_000);
    await other.goto(page.url());
    accepted(await open(other, url, MAIN, key, "b"), TEXT, "second tab");

    // Identical content rewritten elsewhere still makes the first read stale.
    accepted(await swap(other, "b", TEXT, "b"), TEXT, "identical rewrite");
    const second = await raw(page, MAIN);
    assert.equal(second.value.length, first.value.length);
    assert.notEqual(second.value.slice(0, 24), first.value.slice(0, 24), "the IV was reused");
    refused(await swap(page, "a", "stale"), "stale replacement after an identical rewrite");
    await reads(page, url, MAIN, key, TEXT, "record after a stale writer");

    // A replacement returns a fresh snapshot and retires the one it came from.
    await open(page, url, MAIN, key, "a");
    const next = await swap(page, "a", TEXT + " 2", "a2");
    accepted(next, TEXT + " 2", "replacement");
    assert.equal(next.fresh, true);
    refused(await swap(page, "a", "again"), "reuse of a replaced snapshot");
    refused(await swap(other, "b", "stale"), "stale second tab");
    accepted(await swap(page, "a2", TEXT, "a"), TEXT, "chained replacement");
    refused(await open(other, url, MAIN, wrong), "wrong key in the second tab");

    // Two tabs replacing the same read at once: exactly one is published.
    for (let round = 0; round < 5; round++) {
      await open(page, url, MAIN, key, "race");
      await open(other, url, MAIN, key, "race");
      const texts = [`first ${round}`, `second ${round}`];
      const results = await Promise.all([swap(page, "race", texts[0]), swap(other, "race", texts[1])]);
      assert.equal(results.filter(result => result.ok).length, 1, "racing replacements: " + JSON.stringify(results));
      await reads(other, url, MAIN, key, texts[results[0].ok ? 0 : 1], "racing replacement winner");
    }
    // Likewise two tabs creating the same record.
    const creations = await Promise.all([create(page, url, RACE, key, "first"), create(other, url, RACE, key, "second")]);
    assert.equal(creations.filter(result => result.ok).length, 1, "racing creations: " + JSON.stringify(creations));
    await reads(page, url, RACE, key, creations[0].ok ? "first" : "second", "racing creation winner");

    // Leave the record as the second tab's last complete write.
    await open(other, url, MAIN, key, "b");
    accepted(await swap(other, "b", TEXT, "b"), TEXT, "final write");
  } finally {
    await other.close();
  }

  await recordFaults(page, runtimeUrl);
  return { scope: MAIN, key, text: TEXT };
}

// After the browser was closed and reopened with the server stopped.
export async function recoverRecords(page, runtimeUrl, saved) {
  const url = runtimeUrl, { scope, key, text } = saved;
  const [wrong] = await page.evaluate(keys, url);
  refused(await open(page, url, ABSENT, key), "missing record offline");
  refused(await open(page, url, ABSENT, key), "record created by a failed open");
  refused(await open(page, url, scope, wrong), "wrong key offline");
  accepted(await open(page, url, scope, key, "cold"), text, "record after a cold offline restart");
  refused(await create(page, url, scope, key, "again"), "creation over a recovered record");
  await reads(page, url, BOUNDS, key, "", "empty record after restart");

  // The recovered record is still replaceable, and still refuses stale writers.
  accepted(await swap(page, "cold", text + " offline", "next"), text + " offline", "offline replacement");
  refused(await swap(page, "cold", "stale"), "stale offline replacement");
  await reads(page, url, scope, key, text + " offline", "offline replacement read back");
  accepted(await swap(page, "next", text), text, "restoring replacement");
  await reads(page, url, scope, key, text, "restored record");
  const web = await page.evaluate(webStorage);
  assert.equal(web.includes(key), false, "web storage holds the key");
}
