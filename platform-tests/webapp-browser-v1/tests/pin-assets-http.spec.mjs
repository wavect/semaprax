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
