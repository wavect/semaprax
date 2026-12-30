// node dashboard-repeat.mjs FLAGS_ROOT
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { get } from "node:http";
import { join, resolve } from "node:path";
import { brotliDecompressSync, gunzipSync } from "node:zlib";
import { flagsData } from "./tests/dashboard-fixture.mjs";
import { start, stop } from "./tests/fixture.mjs";

assert.equal(process.argv.length, 3, "pass the generated Flags directory");
const root = resolve(process.argv[2]);
const fixed = ["/app.js", "/runtime.js", "/style.css"];
const expected = { flag: { inputs: { count_active: "2" } } };

async function request(base, path, offer, etag) {
  const headers = { "accept-encoding": offer };
  if (etag) headers["if-none-match"] = etag;
  const response = await new Promise((ok, fail) => {
    get(new URL(path, base), { headers, signal: AbortSignal.timeout(10000) }, ok).on("error", fail);
  });
  const chunks = [];
  for await (const chunk of response) chunks.push(chunk);
  return { status: response.statusCode, headers: response.headers, body: Buffer.concat(chunks) };
}

function dashboard(html) {
  const raw = html.toString("utf8").match(/\bdata-dashboard="([^"]*)"/)?.[1];
  assert.ok(raw, "missing rendered dashboard data");
  return JSON.parse(raw.replace(/&quot;/g, '"').replace(/&#39;/g, "'")
    .replace(/&lt;/g, "<").replace(/&gt;/g, ">").replace(/&amp;/g, "&"));
}

async function measure(offer, renderDashboard) {
  const fixture = await start(root, flagsData, { revalidateAssets: true, renderDashboard });
  try {
    const paths = ["/", "/schema.js", ...fixed, ...(!renderDashboard ? ["/api/~dashboard"] : [])];
    const cold = {}, repeat = {}, etags = {};
    for (const path of paths) {
      const response = await request(fixture.baseURL, path, offer);
      assert.equal(response.status, 200, path);
      cold[path] = response.body.length;
      if (fixed.includes(path)) {
        assert.match(response.headers["cache-control"] ?? "", /private/i);
        assert.match(response.headers["cache-control"] ?? "", /no-cache/i);
        assert.match(response.headers["cache-control"] ?? "", /must-revalidate/i);
        assert.match(response.headers.vary ?? "", /(?:^|,)\s*accept-encoding\s*(?:,|$)/i);
        assert.ok(response.headers.etag, path);
        assert.equal(response.headers["content-encoding"], offer);
        etags[path] = response.headers.etag;
        const decoded = offer === "gzip" ? gunzipSync(response.body) : brotliDecompressSync(response.body);
        assert.deepEqual(decoded, readFileSync(join(root, path.slice(1))));
      } else {
        assert.match(response.headers["cache-control"] ?? "", /no-store/i);
        assert.equal(response.headers["content-encoding"], undefined);
        if (path === "/" && renderDashboard) assert.deepEqual(dashboard(response.body), expected);
        if (path === "/api/~dashboard") assert.deepEqual(JSON.parse(response.body), expected);
      }
    }
    let notModified = 0;
    for (const path of paths) {
      const response = await request(fixture.baseURL, path, offer, etags[path]);
      repeat[path] = response.body.length;
      if (fixed.includes(path)) {
        assert.equal(response.status, 304, path);
        assert.equal(response.body.length, 0, path);
        assert.equal(response.headers.etag, etags[path]);
        assert.match(response.headers.vary ?? "", /(?:^|,)\s*accept-encoding\s*(?:,|$)/i);
        for (const directive of [/private/i, /no-cache/i, /must-revalidate/i])
          assert.match(response.headers["cache-control"] ?? "", directive);
        notModified++;
      } else {
        assert.equal(response.status, 200, path);
        assert.match(response.headers["cache-control"] ?? "", /no-store/i);
        assert.equal(response.headers["content-encoding"], undefined);
        if (path === "/" && renderDashboard) assert.deepEqual(dashboard(response.body), expected);
        if (path === "/api/~dashboard") assert.deepEqual(JSON.parse(response.body), expected);
      }
    }
    assert.equal(notModified, 3);
    const total = values => Object.values(values).reduce((a, b) => a + b, 0);
    return { get_count: paths.length, not_modified: notModified,
      cold: { body_bytes: cold, total_body_bytes: total(cold) },
      repeat: { body_bytes: repeat, total_body_bytes: total(repeat) }, dashboard: expected };
  } finally { await stop(fixture); }
}

const results = {};
for (const offer of ["gzip", "br"]) {
  results[offer] = {};
  for (const render of [false, true]) {
    const key = render ? "rendered" : "client";
    results[offer][key] = await measure(offer, render);
    assert.equal(results[offer][key].get_count, render ? 5 : 6);
  }
  assert.deepEqual(results[offer].client.dashboard, results[offer].rendered.dashboard);
}
console.log(JSON.stringify(results));
