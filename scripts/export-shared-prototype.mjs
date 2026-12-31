// One-time bridge for the pre-export Node 24 SQLite prototype at 81134fdf20.
// The operator supplies a trusted digest and keeps the original site and
// parent directories immutable. Never execute an unverified deployment.
import { createHash } from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { verifyPrototypeSite } from "./shared-prototype-site.mjs";

const sha = value => createHash("sha256").update(value).digest("hex");
const schema = "semaprax.webapp-shared-backup.v1";

function parse(args) {
  const keys = ["--old-site", "--expect-projection", "--data", "--backup-to"];
  const options = new Map();
  for (let i = 0; i < args.length; i += 2) {
    const key = args[i], value = args[i + 1];
    if (!keys.includes(key) || options.has(key) || !value ||
        (key === "--expect-projection" ? !/^sha256:[0-9a-f]{64}$/.test(value) :
          !path.isAbsolute(value) || path.resolve(value) !== value)) return null;
    options.set(key, value);
  }
  return options.size === keys.length ? keys.map(k => options.get(k)) : null;
}

// Frozen encoding used by the original server. Re-encode validated rows
// through that deployment's runtime so no cursor or field can disappear.
function encoder(rt, stateSchema) {
  return (source, enums) => {
    const rows = [], next = [];
    for (const [key, table] of source) {
      const values = [...table.rows.values()].map(row => rt.toJSON(table.ent, row, { strInts: true }));
      rows.push(JSON.stringify(key) + ":[" + values.join(",") + "]");
      next.push(JSON.stringify(key) + ":" + JSON.stringify(table.next.toString()));
    }
    const descriptor = stateSchema([...source.values()].map(t => t.ent), enums);
    return `{"version":2,"schema":${JSON.stringify(descriptor)},"next":{${next.join(",")}},"rows":{${rows.join(",")}}}\n`;
  };
}

function flush(dir) {
  const fd = fs.openSync(dir, "r");
  try { fs.fsyncSync(fd); } finally { fs.closeSync(fd); }
}

function publish(destination, text) {
  fs.mkdirSync(destination, { mode: 0o700 });
  const stage = path.join(destination, "state.json.tmp");
  const fd = fs.openSync(stage, "wx", 0o600);
  try { fs.writeFileSync(fd, text); fs.fsyncSync(fd); } finally { fs.closeSync(fd); }
  fs.renameSync(stage, path.join(destination, "state.json"));
  flush(destination);
  flush(path.dirname(destination));
}

async function exportGeneration(directory, projection, live, destination) {
  const site = verifyPrototypeSite(directory, projection);
  const parent = path.dirname(destination);
  if (fs.realpathSync(parent) !== parent || fs.realpathSync(live) !== live) throw new Error();
  for (const source of [live, site]) {
    const a = fs.statSync(source, { bigint: true }), b = fs.statSync(parent, { bigint: true });
    const relative = path.relative(source, parent);
    if ((a.dev === b.dev && a.ino === b.ino) ||
        !(relative === ".." || relative.startsWith(".." + path.sep))) throw new Error();
  }

  const load = name => import(pathToFileURL(path.join(site, name)).href);
  const S = await load("schema.js");
  const rt = await load("runtime.js");
  const { openSharedStore, sharedTables, recoverySnapshot, stateSchema } = await load("state.mjs");
  const { createTickets } = await load("security.mjs");
  if (S.projectionDigest !== projection) throw new Error();
  const account = S.account ? [S.account.entity, S.account.login] : null;
  const args = [S.entities, S.enums, S.account ?? null, encoder(rt, stateSchema)];
  const source = await openSharedStore(live, projection, false);
  let row, state;
  try {
    row = source.read();
    const snapshot = JSON.parse(row.text);
    sharedTables(snapshot, ...args);
    createTickets({ sharedSecret: row.secret }).restore(snapshot.tickets);
    state = JSON.parse(recoverySnapshot(row.text, ...args));
  } finally { source.close(); }

  verifyPrototypeSite(site, projection);
  const receipt = { schema, projection_digest: projection, generation: row.generation };
  const binding_sha256 = sha(JSON.stringify([schema, projection, account, row.generation, row.text, row.secret]));
  const text = JSON.stringify({ ...receipt, account, binding_sha256, state });
  publish(destination, text);
  return { ...receipt, sha256: sha(text) };
}

const options = parse(process.argv.slice(2));
if (!options) {
  console.error("usage: node scripts/export-shared-prototype.mjs --old-site DIR --expect-projection sha256:HEX --data DIR --backup-to NEW_DIR");
  process.exitCode = 2;
} else {
  try { console.log(JSON.stringify(await exportGeneration(...options))); }
  catch {
    console.error("Prototype export failed. Verify the original site, projection, private database and fresh backup path.");
    process.exitCode = 1;
  }
}
