// node computed-failures.mjs /path/to/generated/repairs (Node.js 22+)
import assert from "node:assert/strict";
import { once } from "node:events";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { start, stop } from "./tests/fixture.mjs";

const root = resolve(process.argv[2]);
const moduleURL = name => JSON.stringify(pathToFileURL(join(root, name)).href);
// The child shares these exact module instances with server.mjs. Wrap only
// the existing column, leaving evaluation, failure encoding and ordering intact.
const preload = new URL("data:text/javascript," + encodeURIComponent(`
  import { entities } from ${moduleURL("schema.js")};
  import { Trap } from ${moduleURL("runtime.js")};
  const column = entities.find(e => e.path === "repair").computed.find(c => c.name === "remaining");
  const original = column.value, calls = [];
  column.value = row => {
    calls.push(Number(row.id));
    if (row.id % 3n === 0n) throw new Trap(row.id % 2n ? "overflow" : "division_by_zero");
    return original(row);
  };
  process.on("message", message => {
    if (message === "take-calls") process.send(calls.splice(0));
  });
`));

// Permute IDs so ties must follow insertion order. Both failures and
// successful zeroes span pages. Bucket order alone changes on descending.
const repair = Array.from({ length: 125 }, (_, i) => ({
  id: String(1 + i * 47 % 125), item: "Bike " + i, customer_id: "1", technician_id: "1",
  notes: "", estimated: "1", spent: String([0, 1, 1, 2][i % 4]), stage: "Open",
}));
const rows = { repair, technician: [{ id: "1", name: "Lee" }], customer: [{ id: "1", name: "Jordan" }] };
const buckets = [[], [], [], []];
for (const row of repair) {
  const id = Number(row.id), key = Number(row.estimated) - Number(row.spent);
  const failed = id % 3 === 0;
  const remaining = failed ? { error: id % 2 ? "overflow" : "division_by_zero" } : key;
  buckets[failed ? 3 : key + 1].push({ id, remaining });
}
const next = { repair: "126", technician: "2", customer: "2" };
const fixture = await start(root, { version: 1, rows, next }, { preload, restartable: true });
try {
  for (const dir of ["asc", "desc"]) {
    const expected = (dir === "asc" ? buckets : [...buckets].reverse()).flat();
    for (const requested of [1, 2, 3, 4, 5, 999]) {
      const url = new URL("api/repair/window?page=" + requested + "&sort=remaining&dir=" + dir, fixture.baseURL);
      const response = await fetch(url, { signal: AbortSignal.timeout(10000) });
      assert.equal(response.status, 200);
      const result = await response.json();
      const page = Math.min(requested, 5), wanted = expected.slice(25 * (page - 1), 25 * page);
      assert.equal(result.page, page);
      assert.equal(result.total, repair.length);
      assert.deepEqual(result.rows.map(({ id, remaining }) => ({ id, remaining })), wanted, url.search);

      // Every candidate supplies one sort key. Encoding the page evaluates
      // each of its 25 rows one more time, including failed computations.
      const reply = once(fixture.server, "message", { signal: AbortSignal.timeout(5000) });
      fixture.server.send("take-calls");
      const [calls] = await reply;
      const expectedCalls = repair.map(row => Number(row.id)).concat(wanted.map(row => row.id));
      assert.deepEqual(calls.sort(), expectedCalls.sort(), url.search);
    }
  }
  console.log("Repairs computed failures, stable windows and per-row evaluation counts passed");
} finally { await stop(fixture); }
