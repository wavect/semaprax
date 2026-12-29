// node computed-windows.mjs BASELINE_REPAIRS_DIR CANDIDATE_REPAIRS_DIR
import assert from "node:assert/strict";
import { resolve } from "node:path";
import { start, stop } from "./tests/fixture.mjs";

const roots = process.argv.slice(2);
assert.equal(roots.length, 2, "expected baseline and candidate Repairs directories");

const base = 1n << 53n;
const technician = Array.from({ length: 7 }, (_, i) => ({ id: String(i + 1), name: 'Lee "雪" ' + i }));
const customer = [{ id: "1", name: "Not displayed" }];
const repair = [];
function add(notes, remaining) {
  const index = repair.length;
  // Descending IDs expose any tie-break by id instead of insertion order.
  const offset = BigInt(index % 31);
  repair.push({
    id: String(base + 10000n - BigInt(index)), item: "Bike " + index, customer_id: "1",
    technician_id: technician[index % technician.length].id, notes,
    estimated: String(offset + (remaining > 0n ? remaining : 0n)),
    spent: String(offset + (remaining < 0n ? -remaining : 0n)),
    stage: index % 3 ? "Open" : "Ready",
  });
}

// Each run displaces more than two full pages before an inversion forces
// heap selection. The equal keys that follow cross both page boundaries.
for (const [notes, sign] of [["falling", 1n], ["rising", -1n]]) {
  for (let i = 160; i > 0; i--) add(notes, sign * (base + BigInt(i)));
  add(notes, sign * (base + 200n));
  for (let i = 0; i < 160; i++) add(notes, sign * (base + BigInt((i * 13) % 4)));
}
for (let i = 0; i < 90; i++) add("equal", 0n);
const database = {
  version: 1, rows: { customer, technician, repair },
  next: { customer: "2", technician: "8", repair: String(base + 10001n) },
};

// Construct the complete response without parsing JSON numbers as doubles.
const remaining = row => BigInt(row.estimated) - BigInt(row.spent);
const numeric = new Set(["id", "customer_id", "technician_id", "estimated", "spent", "remaining"]);
function encode(row) {
  const fields = { ...row, remaining: String(remaining(row)) };
  return "{" + Object.entries(fields).map(([name, value]) =>
    JSON.stringify(name) + ":" + (numeric.has(name) ? value : JSON.stringify(value))).join(",") + "}";
}
function expected(matches, requested, dir, labels) {
  const sorted = repair.filter(matches).sort((a, b) => {
    const x = remaining(a), y = remaining(b);
    return (dir === "asc" ? 1 : -1) * (x < y ? -1 : x > y ? 1 : 0);
  });
  const page = Math.min(requested, Math.max(1, Math.ceil(sorted.length / 25)));
  const rows = sorted.slice((page - 1) * 25, page * 25);
  let result = '{"page":' + page + ',"total":' + sorted.length + ',"rows":[' + rows.map(encode).join(",") + "]";
  if (labels) {
    const ids = new Set(rows.map(row => row.technician_id));
    const pairs = Array.from(ids, id => ({ id: Number(id), label: technician[Number(id) - 1].name }));
    result += ',"labels":' + JSON.stringify([{ entity: "technician", labels: pairs }]);
  }
  return Buffer.from(result + "}");
}

const scenarios = [
  ["", () => true],
  ["&q=FALLING", row => row.notes === "falling"],
  ["&q=rising", row => row.notes === "rising"],
  ["&q=equal", row => row.notes === "equal"],
  ["&filter.stage=Open", row => row.stage === "Open"],
  ["&filter.technician_id=3&filter.stage=Ready", row => row.technician_id === "3" && row.stage === "Ready"],
  ["&q=absent", () => false],
];
const servers = [];
let checked = 0;
try {
  for (const root of roots) servers.push(await start(resolve(root), database));
  for (const [filter, matches] of scenarios) {
    for (const dir of ["asc", "desc"]) {
      for (const page of [1, 2, 999]) {
        const labels = page !== 999 || filter !== "";
        const path = "api/repair/window?page=" + page + "&sort=remaining&dir=" + dir + filter + (labels ? "&labels=page" : "");
        const bytes = expected(matches, page, dir, labels);
        for (const [index, server] of servers.entries()) {
          const response = await fetch(server.baseURL + path, { redirect: "error", signal: AbortSignal.timeout(10000) });
          const body = Buffer.from(await response.arrayBuffer());
          assert.equal(response.status, 200, path);
          assert.ok(body.equals(bytes), roots[index] + " disagrees with stable sort for " + path);
        }
        checked++;
      }
    }
  }
  console.log("Both Repairs projections matched " + checked + " complete computed windows over " + repair.length + " rows");
} finally {
  for (const server of servers) await stop(server);
}
