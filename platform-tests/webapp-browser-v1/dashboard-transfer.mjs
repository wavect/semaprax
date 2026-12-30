import { flagsData } from "./tests/dashboard-fixture.mjs";
// node dashboard-transfer.mjs FLAGS_ROOT
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { get } from "node:http";
import { join, resolve } from "node:path";
import { brotliDecompressSync, gunzipSync } from "node:zlib";
import { start, stop } from "./tests/fixture.mjs";

assert.equal(process.argv.length, 3, "pass the generated Flags directory");
const root = resolve(process.argv[2]);
const expected = { flag: { inputs: { count_active: "2" } } };
const assets = ["app.js", "schema.js", "runtime.js", "style.css"];

async function request(base, path, offer) {
  const response = await new Promise((ok, fail) => {
    get(new URL(path, base), { headers: { "accept-encoding": offer },
      signal: AbortSignal.timeout(10000) }, ok).on("error", fail);
  });
  const chunks = [];
  for await (const chunk of response) chunks.push(chunk);
  const body = Buffer.concat(chunks);
  assert.equal(response.statusCode, 200, path);
  if (path !== "/api/~dashboard" || response.headers["content-length"] !== undefined) {
    assert.equal(response.headers["content-length"], String(body.length), path);
  }
  return { headers: response.headers, body };
}

async function measure(offer, renderDashboard) {
  const fixture = await start(root, flagsData, { renderDashboard });
  try {
    const bytes = {};
    const page = await request(fixture.baseURL, "/", offer);
    assert.equal(page.headers["content-encoding"], undefined);
    bytes["/"] = page.body.length;
    if (renderDashboard) {
      const html = page.body.toString("utf8");
      const raw = html.match(/\bdata-dashboard="([^"]*)"/)?.[1];
      assert.ok(raw, "missing rendered dashboard data");
      const decoded = raw.replace(/&quot;/g, '"').replace(/&#39;/g, "'")
        .replace(/&lt;/g, "<").replace(/&gt;/g, ">").replace(/&amp;/g, "&");
      assert.deepEqual(JSON.parse(decoded), expected);
      assert.match(html, /class="big"[^>]*>2</);
    } else {
      assert.deepEqual(page.body, readFileSync(join(root, "index.html")));
    }
    for (const name of assets) {
      const response = await request(fixture.baseURL, "/" + name, offer);
      bytes["/" + name] = response.body.length;
      if (name === "schema.js") {
        assert.equal(response.headers["content-encoding"], undefined);
        assert.deepEqual(response.body, readFileSync(join(root, name)));
      } else {
        assert.match(response.headers.vary ?? "", /(?:^|,)\s*accept-encoding\s*(?:,|$)/i);
        assert.equal(response.headers["content-encoding"], offer);
        const decoded = offer === "gzip" ? gunzipSync(response.body) : brotliDecompressSync(response.body);
        assert.deepEqual(decoded, readFileSync(join(root, name)));
      }
    }
    if (!renderDashboard) {
      const dashboard = await request(fixture.baseURL, "/api/~dashboard", offer);
      assert.equal(dashboard.headers["content-encoding"], undefined);
      assert.deepEqual(JSON.parse(dashboard.body.toString("utf8")), expected);
      bytes["/api/~dashboard"] = dashboard.body.length;
    }
    return { get_count: Object.keys(bytes).length, body_bytes: bytes,
      total_body_bytes: Object.values(bytes).reduce((a, b) => a + b, 0), dashboard: expected };
  } finally { await stop(fixture); }
}

const results = {};
for (const offer of ["gzip", "br"]) {
  results[offer] = {};
  for (const render of [false, true]) {
    const key = render ? "rendered" : "default";
    results[offer][key] = await measure(offer, render);
    assert.equal(results[offer][key].get_count, render ? 5 : 6);
  }
  assert.deepEqual(results[offer].default.dashboard, results[offer].rendered.dashboard);
}
console.log(JSON.stringify(results));
