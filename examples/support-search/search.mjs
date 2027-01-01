import { readFile, open } from "node:fs/promises";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { SearchIndex } from "./index.mjs";
import { fit } from "./model.mjs";

// The caller selects the trusted compiler output directory explicitly.
export async function load(directory) {
  const bindings = await import(pathToFileURL(resolve(directory, "semaprax.bindings.js")));
  return bindings.instantiate(new Uint8Array(await readFile(join(directory, "app.wasm"))));
}

export async function corpus(file) {
  const handle = await open(file, "r");
  try {
    const maximum = 256 * 1024;
    if (!(await handle.stat()).isFile()) throw new Error("expected a regular file");
    const buffer = Buffer.alloc(maximum + 1);
    let used = 0;
    while (used < buffer.length) {
      const { bytesRead } = await handle.read(buffer, used, buffer.length - used, used);
      if (bytesRead === 0) break;
      used += bytesRead;
    }
    if (used > maximum) throw new RangeError("corpus too large");
    const rows = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(buffer.subarray(0, used)));
    if (!Array.isArray(rows) || rows.length < 1 || rows.length > 64 ||
        rows.some(row => !row || typeof row.text !== "string" ||
          typeof row.id !== "string" || Object.keys(row).length !== 2) ||
        new Set(rows.map(row => row.id)).size !== rows.length) throw new Error("invalid corpus");
    return rows;
  } finally {
    await handle.close();
  }
}

export function localDesk(runtime, rows) {
  const provider = fit(rows.map(row => row.text));
  const scope = { namespace: "desk", revision: provider.revision };
  const index = new SearchIndex(runtime, scope.namespace, scope.revision, provider);
  for (const { id, text } of rows) index.upsert({ ...scope, id, text });
  return { index, provider, scope };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [directory, file, text, count = "3", limit = "64"] = process.argv.slice(2);
  if (!directory || !file || !text) {
    console.error("usage: node search.mjs <web-package> <corpus.json> <query> [k] [scan]");
    process.exitCode = 2;
  } else {
    try {
      const { index, scope } = localDesk(await load(directory), await corpus(file));
      const request = { ...scope, text, k: Number(count), scan: Number(limit) };
      const receipt = index.receipt(request);
      console.log(JSON.stringify({ ...index.replay(request, receipt), receipt }, null, 2));
    } catch {
      console.error("Search refused. Check the package, corpus, query and limits.");
      process.exitCode = 1;
    }
  }
}
