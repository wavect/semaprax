import { createHash } from "node:crypto";
import { get } from "node:http";
import { cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { expect, test } from "@playwright/test";
import { start, stop } from "./fixture.mjs";

const root = process.env.SEMAPRAX_WORKBOARD_ROOT;
const assets = ["app.js", "schema.js", "runtime.js", "style.css"];

test("pinned assets serve startup bytes only at their projection routes", async ({ request }) => {
  test.skip(!root, "set SEMAPRAX_WORKBOARD_ROOT to the workboard.spx projection");
  const dir = mkdtempSync(join(tmpdir(), "pin-assets-test-"));
  const copy = join(dir, "projection");
  let fixture;
  try {
    cpSync(resolve(root), copy, { recursive: true });
    fixture = await start(copy, undefined, { pinAssets: true, revalidateAssets: true });
    const get = path => request.get(new URL(path, fixture.baseURL).href, { headers: { "accept-encoding": "identity" } });
    const index = await get("/");
    expect(index.status()).toBe(200);
    const html = await index.text();
    const match = html.match(/\/assets\/([0-9a-f]{64})\/(?:app\.js|schema\.js|runtime\.js|style\.css)/);
    expect(match).not.toBeNull();
    const prefix = `/assets/${match[1]}/`;
    const saved = new Map();
    for (const asset of assets) {
      if (asset === "style.css" || asset === "app.js") expect(html).toContain(prefix + asset);
      const response = await get(prefix + asset);
      expect(response.status(), asset).toBe(200);
      saved.set(asset, readFileSync(join(copy, asset)));
      expect((await response.body()).equals(saved.get(asset))).toBe(true);
      expect((await get(`/${asset}`)).status()).toBe(404);
    }
    for (const path of [`/assets/${"0".repeat(64)}/app.js`, `${prefix}index.html`, `${prefix}server.mjs`, "/server.mjs"]) {
      expect((await get(path)).status(), path).toBe(404);
    }
    expect(await (await get("/index.html")).body()).toEqual(await index.body());
    for (const asset of [...assets, "index.html"]) writeFileSync(join(copy, asset), "changed after startup\n");
    expect(await (await get("/")).body()).toEqual(await index.body());
    for (const asset of assets) expect((await (await get(prefix + asset)).body()).equals(saved.get(asset))).toBe(true);
    const assetURL = new URL(prefix + "app.js", fixture.baseURL).href;
    const head = await request.head(assetURL, { headers: { "accept-encoding": "identity" } });
    expect(head.status()).toBe(200);
    expect((await head.body()).length).toBe(0);
    const response = await request.get(assetURL, { headers: { "accept-encoding": "identity" } });
    const etag = response.headers().etag;
    expect(etag).toBeTruthy();
    expect((await request.get(assetURL, { headers: { "accept-encoding": "identity", "if-none-match": etag } })).status()).toBe(304);
    const compressed = await request.get(assetURL, { headers: { "accept-encoding": "br" } });
    expect(compressed.status()).toBe(200);
    expect(compressed.headers()["content-encoding"]).toBe("br");
  } finally {
    if (fixture) await stop(fixture);
    rmSync(dir, { recursive: true, force: true });
  }
});

test("default asset routes remain unversioned", async ({ request }) => {
  test.skip(!root, "set SEMAPRAX_WORKBOARD_ROOT to the workboard.spx projection");
  const fixture = await start(resolve(root));
  try {
    for (const asset of assets) {
      expect((await request.get(new URL(asset, fixture.baseURL).href)).status(), asset).toBe(200);
    }
    expect((await request.get(new URL(`/assets/${"0".repeat(64)}/app.js`, fixture.baseURL).href)).status()).toBe(404);
  } finally { await stop(fixture); }
});

test("pinned fixed assets cache by representation, while other responses do not", async () => {
  test.skip(!root, "set SEMAPRAX_WORKBOARD_ROOT to the workboard projection");
  const schema = readFileSync(join(resolve(root), "schema.js"), "utf8");
  const pin = /^export const projectionDigest = "sha256:([a-f0-9]{64})";$/m.exec(schema);
  expect(pin).not.toBeNull();
  const digest = pin[1];
  const fixture = await start(resolve(root), undefined, { pinAssets: true, cachePinnedAssets: true });
  async function request(path, headers = {}, method = "GET") {
    const response = await new Promise((done, reject) => {
      get(new URL(path, fixture.baseURL), { method, headers, signal: AbortSignal.timeout(10000) }, done).on("error", reject);
    });
    const chunks = [];
    for await (const chunk of response) chunks.push(chunk);
    return { status: response.statusCode, headers: response.headers, body: Buffer.concat(chunks) };
  }
  try {
    for (const name of ["app.js", "style.css", "runtime.js"]) {
      const path = `/assets/${digest}/${name}`;
      const tags = [];
      for (const coding of ["identity", "br", "gzip"]) {
        const headers = { "accept-encoding": coding };
        const response = await request(path, headers);
        expect(response.status).toBe(200);
        expect(response.headers["cache-control"]).toBe("private, max-age=86400, immutable");
        expect(response.headers.vary).toMatch(/accept-encoding/i);
        expect(response.headers["content-encoding"]).toBe(coding === "identity" ? undefined : coding);
        const tag = `"${coding}-${createHash("sha256").update(response.body).digest("hex")}"`;
        expect(response.headers.etag).toBe(tag);
        tags.push(tag);
        const head = await request(path, headers, "HEAD");
        expect(head.status).toBe(200);
        expect(head.body.length).toBe(0);
        expect(head.headers.etag).toBe(tag);
        expect(head.headers["content-length"]).toBe(String(response.body.length));
        expect(head.headers["cache-control"]).toBe(response.headers["cache-control"]);
        for (const method of ["GET", "HEAD"]) {
          const cached = await request(path, { ...headers, "if-none-match": tag }, method);
          expect(cached.status).toBe(304);
          expect(cached.body.length).toBe(0);
          expect(cached.headers["content-length"]).toBeUndefined();
          expect(cached.headers.etag).toBe(tag);
          expect(cached.headers["cache-control"]).toBe(response.headers["cache-control"]);
        }
      }
      expect(new Set(tags).size).toBe(3);
      const wrongTag = await request(path, { "accept-encoding": "br", "if-none-match": tags[2] });
      expect(wrongTag.status).toBe(200);
      expect(wrongTag.headers.etag).toBe(tags[1]);
      for (const [headers, status] of [
        [{ "accept-encoding": "identity;q=0, br;q=0, gzip;q=0, *;q=0" }, 406],
        [{ "if-match": '"different"' }, 412],
      ]) {
        const error = await request(path, headers);
        expect(error.status).toBe(status);
        expect(error.headers["cache-control"]).toBe("no-store");
      }
    }
    const wrong = (digest[0] === "0" ? "1" : "0") + digest.slice(1);
    for (const path of ["/", `/assets/${digest}/schema.js`, "/api/session", `/assets/${wrong}/app.js`]) {
      const response = await request(path);
      expect(response.headers["cache-control"], path).toBe("no-store");
      expect(response.headers.etag, path).toBeUndefined();
      expect(response.status, path).toBe(path.includes(wrong) ? 404 : 200);
    }
  } finally { await stop(fixture); }
});
