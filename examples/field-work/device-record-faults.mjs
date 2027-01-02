// Storage faults for the private device record in the generated runtime (#4209).
// `page` shows the generated host and `runtimeUrl` is the absolute pinned URL
// of its runtime.js. Every scope is fresh, starts with "fault-" and is removed
// at the end, so other records in the profile are left alone.
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";

export async function recordFaults(page, runtimeUrl) {
  const marker = "private-" + randomUUID(), seen = [];
  const logged = message => seen.push("console: " + message.text());
  const requested = request => seen.push("request: " + request.url() + " " + JSON.stringify(request.headers()) + " " + (request.postData() ?? ""));
  page.on("console", logged);
  page.on("request", requested);
  let timer;
  try {
    const late = new Promise((_, fail) => { timer = setTimeout(() => fail(new Error("record faults timed out")), 60_000); });
    const needles = await Promise.race([
      page.evaluate(inject, { runtimeUrl, marker, prefix: "fault-" + randomUUID() }), late]);
    for (const line of seen)
      assert.equal(needles.some(needle => line.includes(needle)), false, "a secret reached the console or network");
  } finally {
    clearTimeout(timer);
    page.off("console", logged);
    page.off("request", requested);
  }
}

// Evaluated in the page. It uses nothing from this module.
async function inject({ runtimeUrl, marker, prefix }) {
  const { newDeviceKey, createDeviceRecord, openDeviceRecord } = await import(runtimeUrl);
  const check = (condition, what) => { if (!condition) throw new Error("device record: " + what); };
  const rejects = async (promise, what) => {
    let timer;
    const late = new Promise(done => { timer = setTimeout(done, 10_000, "never settled"); });
    const outcome = await Promise.race([promise.then(() => "was accepted", () => "rejected"), late]);
    clearTimeout(timer);
    check(outcome === "rejected", `${what} ${outcome}`);
  };

  // Direct storage access, independent of the runtime. Never creates a database.
  const connect = name => new Promise((resolve, reject) => {
    const request = indexedDB.open(name);
    request.onupgradeneeded = () => request.transaction.abort();
    request.onerror = () => reject(request.error);
    request.onsuccess = () => resolve(request.result);
  });
  const raw = async (mode, use) => {
    const db = await connect("spx-device-v1");
    try {
      return await new Promise((resolve, reject) => {
        const transaction = db.transaction("records", mode), request = use(transaction.objectStore("records"));
        transaction.oncomplete = () => resolve(request.result);
        transaction.onabort = () => reject(transaction.error);
      });
    } finally { db.close(); }
  };
  const read = scope => raw("readonly", store => store.get(scope));
  const write = (scope, value) => raw("readwrite", store => store.put(value, scope));
  const shape = value => typeof value + JSON.stringify(value);

  // Abort the runtime's own transaction once its write request has succeeded.
  const aborting = async (scope, operation, what) => {
    const store = IDBObjectStore.prototype, originals = { put: store.put, add: store.add };
    let written = 0, aborted = 0;
    const observed = Promise.withResolvers();
    for (const name of ["put", "add"]) store[name] = function (value, ...key) {
      const request = originals[name].call(this, value, ...key);
      if (key[0] !== scope) return request;
      const { transaction } = this;
      transaction.addEventListener("abort", () => { aborted++; observed.resolve(); });
      transaction.addEventListener("complete", () => observed.reject(new Error("committed during abort")));
      request.addEventListener("success", () => { written++; transaction.abort(); });
      return request;
    };
    try { await rejects(operation(), what); } finally { Object.assign(store, originals); }
    // A promise reaction can run between listeners of the same event.
    // Wait for our own listener too. The outer timeout bounds both.
    check(written === 1, what + ": the write did not fire exactly once");
    await observed.promise;
    check(written === 1 && aborted === 1, `${what}: expected one successful write and one abort, saw ${written} and ${aborted}`);
  };

  const a = prefix + "-a", b = prefix + "-b", c = prefix + "-c";
  const key = newDeviceKey(), first = marker + " first \u{1F527}", second = marker + " second", other = marker + " other";
  const opens = async (scope, text, what) => {
    const record = await openDeviceRecord(scope, key);
    check(record.text === text, what);
    return record;
  };
  // Neither opening nor creating may accept, repair or replace a bad row.
  const refused = async (scope, value, what) => {
    await write(scope, value);
    await rejects(openDeviceRecord(scope, key), `opening ${what}`);
    await rejects(createDeviceRecord(scope, key, second), `creating over ${what}`);
    check(shape(await read(scope)) === shape(value), `${what} was changed`);
  };

  try {
    await createDeviceRecord(a, key, first);
    await createDeviceRecord(b, key, other);

    // An interrupted replacement keeps the previous bytes, and work continues.
    const before = await read(a);
    const held = await opens(a, first, "created text");
    await aborting(a, () => held.replace(second), "interrupted replacement");
    check(await read(a) === before, "an interrupted replacement changed the record");
    await (await opens(a, first, "text after an interruption")).replace(second);
    await opens(a, second, "replacement after an interruption");

    // An interrupted creation leaves no record behind.
    await aborting(c, () => createDeviceRecord(c, key, first), "interrupted creation");
    check(await read(c) === undefined, "an interrupted creation left a record");
    await rejects(openDeviceRecord(c, key), "opening an absent record");
    await createDeviceRecord(c, key, first);
    await opens(c, first, "creation after an interruption");

    // Altered IV, ciphertext and tag. Restoring the exact bytes recovers.
    const good = await read(a), foreign = await read(b);
    const open = await opens(a, second, "text before corruption");
    const flip = at => good.slice(0, at) + (parseInt(good[at], 16) ^ 1).toString(16) + good.slice(at + 1);
    for (const [what, at] of [["an altered IV", 0], ["altered ciphertext", 24], ["an altered tag", good.length - 1]]) {
      await refused(a, flip(at), what);
      await rejects(open.replace(first), `replacing ${what}`);
      check(await read(a) === flip(at), `${what} was overwritten`);
    }
    await write(a, good);
    await opens(a, second, "text after restoring the bytes");

    // Authentic records under the same key still belong to their own scope.
    await refused(a, foreign, "a record swapped from another scope");
    await refused(b, good, "the other half of the swap");
    await write(a, good);
    await write(b, foreign);
    await opens(a, second, "first record after the swap");
    await opens(b, other, "second record after the swap");
    await rejects(openDeviceRecord(a, newDeviceKey()), "opening with another key");

    // Rows that are not one canonical, bounded lowercase hex string.
    const malformed = { "an empty row": "", "a short row": "00", "an all-zero row": "0".repeat(56),
      "an odd row": good.slice(0, -1), "a truncated row": good.slice(0, -2), "an extended row": good + "00",
      "an uppercase row": good.toUpperCase(), "a padded row": good + "\n", "a non-hex row": "zz" + good.slice(2),
      "an oversize row": "00".repeat(12 + 65_536 + 16 + 1), "an undefined row": undefined, "a null row": null, "a numeric row": 0,
      "an object row": { value: good }, "an array row": [good], "a binary row": new Uint8Array(64) };
    for (const [what, value] of Object.entries(malformed)) await refused(a, value, what);
    await write(a, good);
    const last = await (await opens(a, second, "text after malformed rows")).replace(second);
    check(last.text === second, "the fresh snapshot text");

    // Rewriting equal text uses a fresh IV. Storage holds only ciphertext.
    const rewritten = await read(a);
    check(rewritten.slice(0, 24) !== good.slice(0, 24), "an IV was reused");
    for (const scope of [a, b, c]) check(/^(?:[0-9a-f]{2}){28,}$/.test(await read(scope)), "a stored row is not canonical");
    const hex = Array.from(new TextEncoder().encode(marker), byte => byte.toString(16).padStart(2, "0")).join("");
    const needles = [marker, hex, btoa(marker).replace(/=+$/, ""), key];
    const stored = [JSON.stringify({ ...localStorage }), JSON.stringify({ ...sessionStorage }), document.cookie];
    for (const { name, version } of await indexedDB.databases()) {
      stored.push(name);
      const db = await connect(name);
      try {
        const stores = [...db.objectStoreNames];
        if (name === "spx-device-v1") check(version === 1 && stores.join() === "records", "unexpected database layout");
        for (const store of stores) for (const method of ["getAllKeys", "getAll"])
          stored.push(await new Promise((resolve, reject) => {
            const request = db.transaction(store).objectStore(store)[method]();
            request.onsuccess = () => resolve(JSON.stringify(request.result));
            request.onerror = () => reject(request.error);
          }));
      } finally { db.close(); }
    }
    for (const name of await caches.keys()) {
      const cache = await caches.open(name);
      for (const item of await cache.keys()) stored.push(name + item.url + await (await cache.match(item)).text());
    }
    check(!stored.some(text => needles.some(needle => text.includes(needle))), "a secret is readable in browser storage");
    return needles;
  } finally {
    for (const scope of [a, b, c]) await raw("readwrite", store => store.delete(scope)).catch(() => {});
  }
}
