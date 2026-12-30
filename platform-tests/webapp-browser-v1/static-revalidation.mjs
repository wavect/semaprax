// node static-revalidation.mjs /path/to/generated/workboard
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { copyFileSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { get } from "node:http";
import { join, resolve } from "node:path";
import { brotliDecompressSync, gunzipSync } from "node:zlib";
import { start, stop } from "./tests/fixture.mjs";

assert.equal(process.argv.length, 3, "expected one generated Workboard directory");
const site = resolve(process.argv[2]);
const root = mkdtempSync(join(tmpdir(), "webapp-revalidation-"));
let fixture;

async function request(path, headers = {}, method = "GET") {
  const response = await new Promise((done, reject) => {
    get(new URL(path, fixture.baseURL), { method, headers, signal: AbortSignal.timeout(10000) }, done)
      .on("error", reject);
  });
  const chunks = [];
  for await (const chunk of response) chunks.push(chunk);
  return { status: response.statusCode, headers: response.headers, body: Buffer.concat(chunks) };
}
function validator(coding, body) {
  return `"${coding}-${createHash("sha256").update(body).digest("hex")}"`;
}
function notModified(response, initial) {
  assert.equal(response.status, 304);
  assert.equal(response.body.length, 0);
  assert.equal(response.headers["content-length"], undefined);
  for (const header of ["etag", "vary", "cache-control"]) {
    assert.equal(response.headers[header], initial.headers[header]);
  }
}

try {
  for (const name of ["app.js", "runtime.js", "style.css", "index.html", "server.mjs", "security.mjs", "state.mjs", "schema.js"]) {
    copyFileSync(join(site, name), join(root, name));
  }
  fixture = await start(root);
  const disabled = await request("app.js", { "if-none-match": "*" });
  assert.equal(disabled.status, 200);
  assert.equal(disabled.headers["cache-control"], "no-store");
  assert.equal(disabled.headers.etag, undefined);
  await stop(fixture);

  fixture = await start(root, undefined, { revalidateAssets: true });
  for (const name of ["app.js", "runtime.js", "style.css"]) {
    const original = readFileSync(join(root, name));
    const tags = {};
    for (const coding of ["identity", "gzip", "br"]) {
      const headers = { "accept-encoding": coding };
      const initial = await request(name, headers);
      assert.equal(initial.status, 200);
      assert.equal(initial.headers["cache-control"], "private, no-cache, must-revalidate");
      assert.match(initial.headers.vary ?? "", /(?:^|,)\s*accept-encoding\s*(?:,|$)/i);
      assert.equal(initial.headers["content-encoding"], coding === "identity" ? undefined : coding);
      assert.equal(initial.headers.etag, validator(coding, initial.body));
      assert.deepEqual(coding === "gzip" ? gunzipSync(initial.body) : coding === "br" ? brotliDecompressSync(initial.body) : initial.body, original);
      tags[coding] = initial.headers.etag;
      const head = await request(name, headers, "HEAD");
      assert.equal(head.status, 200);
      assert.equal(head.body.length, 0);
      assert.equal(head.headers.etag, initial.headers.etag);
      assert.equal(head.headers["content-length"], String(initial.body.length));
      for (const condition of [initial.headers.etag, `W/${initial.headers.etag}`, `"other,tag", W/${initial.headers.etag}`, "*"]) {
        notModified(await request(name, { ...headers, "if-none-match": condition }), initial);
        notModified(await request(name, { ...headers, "if-none-match": condition }, "HEAD"), initial);
      }
      for (const malformed of ["not-a-tag", '"unterminated', `W/${initial.headers.etag} garbage`, `${initial.headers.etag}, *`]) {
        const result = await request(name, { ...headers, "if-none-match": malformed });
        assert.equal(result.status, 200);
        assert.deepEqual(result.body, initial.body);
      }
      assert.equal((await request(name, { ...headers, "if-match": "*" })).status, 200);
      const mismatch = await request(name, { ...headers, "if-match": '"different"', "if-none-match": initial.headers.etag });
      assert.equal(mismatch.status, 412);
      assert.equal(mismatch.headers["cache-control"], "no-store");
      const weak = await request(name, { ...headers, "if-match": `W/${initial.headers.etag}` });
      assert.equal(weak.status, 412);
      assert.equal(weak.headers["cache-control"], "no-store");
      notModified(await request(name, { ...headers, "if-match": initial.headers.etag, "if-none-match": initial.headers.etag }), initial);
    }
    assert.equal(new Set(Object.values(tags)).size, 3);
    const cross = await request(name, { "accept-encoding": "br", "if-none-match": tags.gzip });
    assert.equal(cross.status, 200);
    assert.equal(cross.headers.etag, tags.br);
  }
  for (const [path, status] of [["/", 200], ["index.html", 200], ["schema.js", 200], ["api/task", 200], ["missing.js", 404]]) {
    const result = await request(path, { "accept-encoding": "br", "if-none-match": "*" });
    assert.equal(result.status, status);
    assert.equal(result.headers["cache-control"], "no-store");
    assert.equal(result.headers.etag, undefined);
  }
  for (const method of ["GET", "HEAD"]) {
    const refused = await request("style.css", { "accept-encoding": "identity;q=0, gzip;q=0, br;q=0, *;q=0" }, method);
    assert.equal(refused.status, 406);
    assert.equal(refused.headers["cache-control"], "no-store");
  }
  const old = await request("style.css", { "accept-encoding": "br" });
  const changed = Buffer.from(readFileSync(join(root, "style.css")));
  changed[0] ^= 1;
  writeFileSync(join(root, "style.css"), changed);
  const fresh = await request("style.css", { "accept-encoding": "br", "if-none-match": old.headers.etag });
  assert.equal(fresh.status, 200);
  assert.notEqual(fresh.headers.etag, old.headers.etag);
  assert.equal(fresh.headers.etag, validator("br", fresh.body));
  assert.deepEqual(brotliDecompressSync(fresh.body), changed);
  console.log("static representation validators and conditional requests passed");
} finally {
  if (fixture) await stop(fixture);
  rmSync(root, { recursive: true, force: true });
}
