// node render-dispatch.mjs DISPATCH_ROOT
import assert from "node:assert/strict";
import { resolve } from "node:path";
import { start, stop } from "./tests/fixture.mjs";

assert.equal(process.argv.length, 3, "pass the generated Dispatch directory");
const root = resolve(process.argv[2]);
for (const grams of ["9007199254740992", "9223372036854775807"]) {
  const database = {
    version: 1,
    rows: {
      shipment: [{ id: "1", destination: "Private depot", stage: "Ready" }],
      parcel: [{ id: "1", shipment_id: "1", grams }, { id: "2", shipment_id: "1", grams: "1" }],
    },
    next: { shipment: "2", parcel: "3" },
  };
  const fixture = await start(root, database, { renderDashboard: true });
  const read = path => fetch(new URL(path, fixture.baseURL), { signal: AbortSignal.timeout(10000) });
  try {
    const response = await read("/");
    assert.equal(response.status, 200);
    const html = await response.text();
    const api = await (await read("/api/~dashboard")).json();
    assert.deepEqual(api.shipment.enums.stage, { Ready: "1", Loaded: "0", Delivered: "0" });
    for (const [stage, count] of Object.entries(api.shipment.enums.stage)) {
      assert.ok(html.includes(`<p>${stage}: ${count}</p>`));
    }
    assert.ok(!html.includes("Private depot"));
    if (grams === "9223372036854775807") {
      assert.deepEqual(api.parcel, { error: "overflow" });
      assert.match(html, /role="status">Summary unavailable</);
    } else {
      assert.deepEqual(api.parcel.inputs, { count_rows: "2", sum_grams: "9007199254740993" });
      assert.match(html, /class="summary is-highlighted"/);
      assert.match(html, /class="big">9007199254740993</);
      assert.match(html, /<p>Parcels: 2<\/p>/);
    }
  } finally { await stop(fixture); }
}
console.log("Dispatch enum counts, exact weight and isolated overflow passed");
