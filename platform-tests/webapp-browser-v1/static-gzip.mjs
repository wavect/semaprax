// node static-gzip.mjs /path/to/generated/workboard (Node.js 22+)
import assert from "node:assert/strict";
import { copyFileSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { get } from "node:http";
import { join, resolve } from "node:path";
import { brotliDecompressSync, gunzipSync } from "node:zlib";
import { start, stop } from "./tests/fixture.mjs";

assert.equal(process.argv.length, 3, "expected one generated Workboard directory");
const site = resolve(process.argv[2]);
const root = mkdtempSync(join(tmpdir(), "webapp-gzip-"));
let fixture;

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
    const type = name.endsWith(".js") ? "text/javascript" : "text/css";
    assert.equal(headers["content-type"], type + "; charset=utf-8", context);
    assert.equal(headers["x-content-type-options"], "nosniff", context);
  }
  const decoded = encoding === "gzip" ? gunzipSync(res.body)
    : encoding === "br" ? brotliDecompressSync(res.body) : res.body;
  assert.ok(decoded.equals(original), res.context);
  return res.body.length;
}

try {
  for (const name of ["app.js", "runtime.js", "style.css", "index.html", "server.mjs", "security.mjs", "state.mjs", "schema.js"]) {
    copyFileSync(join(site, name), join(root, name));
  }
  fixture = await start(root);
  let identityBytes = 0, gzipBytes = 0, brBytes = 0;
  for (const name of ["app.js", "runtime.js", "style.css"]) {
    const original = readFileSync(join(root, name));
    identityBytes += await representation(name, "identity", undefined, original);
    gzipBytes += await representation(name, "gzip", "gzip", original);
    brBytes += await representation(name, "br", "br", original);
  }
  assert.ok(gzipBytes < identityBytes);
  assert.ok(brBytes < identityBytes);

  const css = readFileSync(join(root, "style.css"));
  for (const accept of [undefined, "", "compress", "gzip;q=0", "gzip, gzip;q=0", "gzip;q=1.5", "gzip;q=0, *;q=1", "gzip;q=0.4, identity;q=0.8"]) {
    await representation("style.css", accept, undefined, css);
  }
  for (const accept of ["*", "compress, gzip", "br;q=0, *", "identity;q=0, *;q=0.5", "gzip;q=0.6, identity;q=0.2", "gzip, *;q=0"]) {
    await representation("style.css", accept, "gzip", css);
  }
  for (const accept of ["br", "br, GZip", "br;q=0.8, gzip;q=0.7, identity;q=0.1", "br;q=0.6, gzip;q=0.6, identity;q=0.1", "br, gzip;q=0, identity;q=0, *"]) {
    await representation("style.css", accept, "br", css);
  }
  for (const accept of ["gzip;q=0.8, br;q=0.7, identity;q=0.1", "br;q=0, gzip", "br;q=0.4, gzip;q=0.7, identity;q=0.1"]) {
    await representation("style.css", accept, "gzip", css);
  }
  for (const accept of ["br;q=0", "br;q=0.4, identity;q=0.8", "br;q=0.8, gzip;q=0.7", "br;q=1.5", "BR, br;q=0"]) {
    await representation("style.css", accept, undefined, css);
  }
  for (const accept of ["*;q=0", "identity;q=0, gzip;q=0", "br;q=0, gzip;q=0, identity;q=0, *", "compress, gzip;q=0, identity;q=0, *"]) {
    for (const method of ["GET", "HEAD"]) {
      const { headers, context } = await request("style.css", accept, method, 406);
      assert.match(headers.vary ?? "", /(?:^|,)\s*accept-encoding\s*(?:,|$)/i, context);
      assert.equal(headers["content-encoding"], undefined, context);
    }
  }

  for (const [path, status] of [["/", 200], ["index.html", 200], ["schema.js", 200],
    ["api/task", 200], ["missing.js", 404], ["api/task/1", 404]]) {
    for (const accept of ["gzip", "br, gzip"]) {
      const { headers, body, context } = await request(path, accept, "GET", status);
      assert.equal(headers["content-encoding"], undefined, context);
      if (!path.startsWith("api/") && status === 200) {
        assert.ok(body.equals(readFileSync(join(root, path === "/" ? "index.html" : path))), context);
      }
    }
  }
  // Same name and byte length, different contents. Never serve a stale buffer.
  const changed = Buffer.from(css);
  changed[0] ^= 1;
  writeFileSync(join(root, "style.css"), changed);
  await Promise.all([
    representation("style.css", "gzip", "gzip", changed),
    representation("style.css", "br", "br", changed),
    representation("style.css", "br, gzip", "br", changed),
    representation("style.css", "gzip;q=1, br;q=0.5", "gzip", changed),
  ]);
  const large = Buffer.alloc(128 * 1024 + 1, 32);
  writeFileSync(join(root, "style.css"), large);
  await representation("style.css", "gzip", undefined, large);
  await representation("style.css", "br", undefined, large);
  await request("style.css", "gzip, identity;q=0", "GET", 406);
  await request("style.css", "br, identity;q=0", "GET", 406);
  console.log(JSON.stringify({ identityBytes, gzipBytes, brBytes, savedBytes: identityBytes - gzipBytes }));
} finally {
  if (fixture) await stop(fixture);
  rmSync(root, { recursive: true, force: true });
}
