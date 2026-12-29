// node static-gzip.mjs /path/to/generated/workboard (Node.js 22+)
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { get } from "node:http";
import { join, resolve } from "node:path";
import { gunzipSync } from "node:zlib";
import { start, stop } from "./tests/fixture.mjs";

assert.equal(process.argv.length, 3, "expected one generated Workboard directory");
const root = resolve(process.argv[2]);
const fixture = await start(root);

// node:http preserves the encoded body and sends no implicit Accept-Encoding.
async function request(path, accept, method = "GET", status = 200) {
  const headers = accept === undefined ? {} : { "accept-encoding": accept };
  const response = await new Promise((resolveResponse, reject) => {
    get(new URL(path, fixture.baseURL), { method, headers, signal: AbortSignal.timeout(10000) }, resolveResponse)
      .on("error", reject);
  });
  const chunks = [];
  for await (const chunk of response) chunks.push(chunk);
  const body = Buffer.concat(chunks);
  const context = [method, path, JSON.stringify(accept)].join(" ");
  assert.equal(response.statusCode, status, context);
  assert.equal(response.headers["cache-control"], "no-store", context);
  if (method === "HEAD") assert.equal(body.length, 0, context);
  return { headers: response.headers, body, context };
}

async function representation(name, accept, encoding, original) {
  const res = await request(name, accept);
  const head = await request(name, accept, "HEAD");
  for (const { headers, context } of [res, head]) {
    assert.match(headers.vary ?? "", /(?:^|,)\s*accept-encoding\s*(?:,|$)/i, context);
    assert.equal(headers["content-encoding"], encoding, context);
    assert.equal(headers["content-length"], String(res.body.length), context);
    assert.equal(headers["content-type"], res.headers["content-type"], context);
  }
  const decoded = encoding === "gzip" ? gunzipSync(res.body) : res.body;
  assert.ok(decoded.equals(original), res.context);
  return res.body.length;
}

try {
  let identityBytes = 0, gzipBytes = 0;
  for (const name of ["app.js", "runtime.js", "style.css"]) {
    const original = readFileSync(join(root, name));
    identityBytes += await representation(name, "identity", undefined, original);
    gzipBytes += await representation(name, "gzip", "gzip", original);
  }
  assert.ok(gzipBytes < identityBytes);

  const css = readFileSync(join(root, "style.css"));
  for (const accept of [undefined, "", "br", "gzip;q=0", "gzip;q=0, *;q=1", "gzip;q=0.4, identity;q=0.8"]) {
    await representation("style.css", accept, undefined, css);
  }
  for (const accept of ["br, GZip", "*", "identity;q=0, *;q=0.5", "gzip;q=0.6, identity;q=0.2", "gzip, *;q=0"]) {
    await representation("style.css", accept, "gzip", css);
  }
  for (const accept of ["*;q=0", "identity;q=0, gzip;q=0", "br, gzip;q=0, identity;q=0, *"]) {
    for (const method of ["GET", "HEAD"]) {
      const { headers, context } = await request("style.css", accept, method, 406);
      assert.match(headers.vary ?? "", /(?:^|,)\s*accept-encoding\s*(?:,|$)/i, context);
      assert.equal(headers["content-encoding"], undefined, context);
    }
  }

  for (const [path, status] of [["/", 200], ["index.html", 200], ["schema.js", 200],
    ["api/task", 200], ["missing.js", 404], ["api/task/1", 404]]) {
    const { headers, body, context } = await request(path, "gzip", "GET", status);
    assert.equal(headers["content-encoding"], undefined, context);
    if (!path.startsWith("api/") && status === 200) {
      assert.ok(body.equals(readFileSync(join(root, path === "/" ? "index.html" : path))), context);
    }
  }
  console.log(JSON.stringify({ identityBytes, gzipBytes, savedBytes: identityBytes - gzipBytes }));
} finally {
  await stop(fixture);
}
