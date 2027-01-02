// node server.mjs [--port N] [--host 127.0.0.1] [--data DIR] [--setup] [--migrate] [--self-service-password]
// node server.mjs --data DIR --backup-to NEW_DIR [--for-migration]
// node server.mjs --plan-migration BACKUP_DIR --expect-migration-sha256 HEX
// node server.mjs --migrate-from BACKUP_DIR --expect-migration-sha256 HEX --expect-plan HEX --data NEW_DIR
// node server.mjs --restore-from BACKUP_DIR --expect-sha256 HEX --data NEW_DIR
// node server.mjs --init-account --data EMPTY_DIR < account.json
// node server.mjs --check-https --https-origin https://app.example --tls-cert CHAIN.pem --tls-key KEY.pem
// node server.mjs --https-origin https://app.example --tls-cert CHAIN.pem --tls-key KEY.pem [--host H] [--data DIR]
// node --import ./identity-host.mjs server.mjs ...   (required to serve an app with verified:<name> routes)
// node server.mjs --self-test [--data DIR]   (verify the whole app against its schema; exit 0/1)
// node server.mjs --self-test-offline       (verify pure schema/runtime behavior without IO)
// With accounts, --setup admits unauthenticated requests as an unrestricted setup user while no account
// has a password: create the first account with a password, then sign in. Setup ends with the first password.
import http from "node:http";
import { brotliCompress, constants as zlib, gzip } from "node:zlib";
import { promisify } from "node:util";
import https from "node:https";
import { isIP } from "node:net";
import fs from "node:fs";
import path from "node:path";
import os from "node:os";
import crypto from "node:crypto";
import { spawn } from "node:child_process";
import { fileURLToPath } from "node:url";
import * as S from "./schema.js";
import * as rt from "./runtime.js";
import { acceptOrigin, security, createTickets, hashPw, verifyPassword, preparePassword } from "./security.mjs";
import { openSharedStore, sharedTables, loadState, stateSchema, liveConstraintErrors, recoverySnapshot, migrateSnapshot, MigrationError, jsonMemberCount } from "./state.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
// schema.js is public. An application with a projected entity keeps its
// stored fields, policies and action bodies in model.mjs, which is never
// served. Everything below runs on that model. S describes only the wire.
const RESTRICTED = S.entities.some((ent) => ent.projected);
function projectionMismatch() {
  console.error("asset projection mismatch; verify and redeploy the complete site");
  process.exit(2);
}
if (!RESTRICTED && fs.lstatSync(path.join(here, "model.mjs"), { throwIfNoEntry: false })) projectionMismatch();
const M = RESTRICTED ? await import("./model.mjs").catch(projectionMismatch) : S;
const { app } = S;
const { entities, enums } = M, ACCOUNT = M.account ?? null;
const PUBLIC = new Map(S.entities.map((ent) => [ent.path, ent]));
const opt = { port: "8080", host: "127.0.0.1", data: "./data" };
const tlsFlags = ["https-origin", "tls-key", "tls-cert"];
const flags = new Set(["shared-sqlite", "init-shared", "self-test", "self-test-offline", "setup", "migrate", "render-dashboard", "revalidate-assets", "pin-assets", "offline-shell", "cache-pinned-assets", "init-account", "check-https", "self-service-password", "require-row-guards", "require-create-ticket", "require-session-pin", "clear-on-hide", "require-projection", "verified-routes-only", "for-migration", "allow-uploads", "live-updates"]);
const migrationOptions = ["plan-migration", "migrate-from", "expect-migration-sha256", "expect-plan"];
const optionsSeen = new Set();
function usage() {
  console.error("usage: node server.mjs [--host H] [--data DIR] [--shared-sqlite] [--migrate] [--render-dashboard] [--pin-assets] [--offline-shell] [--revalidate-assets | --cache-pinned-assets] [--self-service-password] [--require-row-guards] [--require-create-ticket] [--require-session-pin] [--clear-on-hide] [--require-projection] [--verified-routes-only] [--allow-uploads] [--live-updates] [--port N [--setup] | --https-origin https://HOST[:PORT] --tls-key FILE --tls-cert FILE] | --check-https --https-origin https://HOST[:PORT] --tls-key FILE --tls-cert FILE | --data DIR --backup-to NEW_DIR [--for-migration] | --plan-migration BACKUP_DIR --expect-migration-sha256 HEX | --migrate-from BACKUP_DIR --expect-migration-sha256 HEX --expect-plan HEX --data NEW_DIR | --restore-from BACKUP_DIR --expect-sha256 HEX --data NEW_DIR | --init-account [--shared-sqlite] --data EMPTY_DIR | --init-shared --shared-sqlite --data EMPTY_DIR | --self-test [--data DIR] | --self-test-offline");
  process.exit(2);
}
for (let i = 2; i < process.argv.length; i++) {
  const name = process.argv[i].slice(2);
  if (!process.argv[i].startsWith("--") || optionsSeen.has(name)) usage();
  optionsSeen.add(name);
  if (flags.has(name)) continue;
  if (!Object.hasOwn(opt, name) && !tlsFlags.includes(name) && !migrationOptions.includes(name) && !["backup-to", "restore-from", "expect-sha256"].includes(name)) usage();
  const value = process.argv[++i];
  if (!value || value.startsWith("--")) usage();
  opt[name] = value;
}
const SELF = optionsSeen.has("self-test"), SELF_OFFLINE = optionsSeen.has("self-test-offline");
const SETUP = optionsSeen.has("setup"), MIGRATE = optionsSeen.has("migrate");
const RENDER_DASHBOARD = optionsSeen.has("render-dashboard");
const OFFLINE_SHELL = optionsSeen.has("offline-shell");
if (OFFLINE_SHELL && (!optionsSeen.has("pin-assets") ||
    ["setup", "init-account", "render-dashboard", "migrate", "self-test", "self-test-offline",
      "init-shared", "check-https", "backup-to", "restore-from", "for-migration", "expect-sha256",
      ...migrationOptions].some(name => optionsSeen.has(name)))) usage();
const REVALIDATE_ASSETS = optionsSeen.has("revalidate-assets");
const CACHE_PINNED_ASSETS = optionsSeen.has("cache-pinned-assets");
if (CACHE_PINNED_ASSETS && (!optionsSeen.has("pin-assets") || REVALIDATE_ASSETS)) usage();
if (RENDER_DASHBOARD && ACCOUNT) usage();
const REQUIRE_CREATE_TICKET = optionsSeen.has("require-create-ticket");
const REQUIRE_ROW_GUARDS = optionsSeen.has("require-row-guards");
const SELF_PASSWORD = optionsSeen.has("self-service-password");
const REQUIRE_SESSION_PIN = optionsSeen.has("require-session-pin");
const CLEAR_ON_HIDE = optionsSeen.has("clear-on-hide");
const REQUIRE_PROJECTION = optionsSeen.has("require-projection");
const VERIFIED_ONLY = optionsSeen.has("verified-routes-only");
if (VERIFIED_ONLY && [...optionsSeen].some((name) => ![
  "verified-routes-only", "host", "port", "data", "shared-sqlite", "https-origin",
  "tls-key", "tls-cert", "require-projection", "require-row-guards",
].includes(name))) usage();
// A declared field grants nothing. The operator separately allows storage.
const ALLOW_UPLOADS = optionsSeen.has("allow-uploads");
const uploadFields = (ent) => ent.fields.filter((f) => f.type === "upload");
const HAS_UPLOADS = entities.some((ent) => uploadFields(ent).length);
if (ALLOW_UPLOADS && !HAS_UPLOADS) usage();
const { isMultipart, readUpload, STORED_LIMIT } = HAS_UPLOADS ? await import("./uploads.mjs") : {};
if (HAS_UPLOADS && (SELF || SELF_OFFLINE)) {
  console.error("self-test cannot synthesize uploads; test this application with its own files");
  process.exit(2);
}
// A route with access verified:<name> takes its caller from the verifier
// that the operator preloaded under that name, never from a session.
const verifierOf = (route) => route.access.startsWith("verified:") ? route.access.slice(9) : null;
const VERIFIERS = new Set(entities.flatMap((ent) => (ent.routes || []).map(verifierOf)).filter((name) => name !== null));
if (VERIFIERS.size && (!ACCOUNT || ![...VERIFIERS].every((name) => /^[a-z][a-z0-9_]{0,31}$/.test(name)))) projectionMismatch();
if (VERIFIED_ONLY && !VERIFIERS.size) {
  console.error("--verified-routes-only requires at least one verified route");
  process.exit(2);
}
if (REQUIRE_ROW_GUARDS && entities.some(({ routes }) => routes?.some((post) =>
  post.method === "POST" && verifierOf(post) &&
  !routes.some((get) => get.method === "GET" && get.access === post.access)))) {
  console.error("verified actions with --require-row-guards need a GET with the same verifier on the same entity");
  process.exit(2);
}
if (VERIFIERS.size && SETUP) {
  console.error("--setup cannot serve verified routes; create the first account with --init-account");
  process.exit(2);
}
if (VERIFIERS.size && SELF) {
  console.error("self-test cannot supply a trusted verifier; test this application with its own identity host");
  process.exit(2);
}
if ((SELF_PASSWORD || REQUIRE_SESSION_PIN || CLEAR_ON_HIDE) && !ACCOUNT) usage();
const CHECK_HTTPS = optionsSeen.has("check-https");
if (CHECK_HTTPS && (optionsSeen.size !== 1 + tlsFlags.length || !tlsFlags.every(name => optionsSeen.has(name)))) usage();
const SHARED = optionsSeen.has("shared-sqlite");
const EMPTY = optionsSeen.has("init-shared");
const INIT = optionsSeen.has("init-account") || EMPTY;
// A declared feed is served only when the operator also allows it. Another
// process sharing the database would commit changes this feed cannot see.
const HAS_LIVE = entities.some((ent) => ent.live);
const { createLive } = HAS_LIVE ? await import("./live.mjs") : {};
const LIVE_UPDATES = optionsSeen.has("live-updates");
if (LIVE_UPDATES && (SHARED || !ACCOUNT || !HAS_LIVE)) usage();
let live = null;
if (EMPTY && (!SHARED || ACCOUNT || optionsSeen.size !== 3)) usage();
if (SHARED && ((!optionsSeen.has("data") && !optionsSeen.has("plan-migration")) || SELF || SELF_OFFLINE || MIGRATE || CHECK_HTTPS)) usage();
const sha = (s) => crypto.createHash("sha256").update(s).digest("hex");
const STATIC = new Set(["index.html", "app.js", "style.css", "schema.js", "runtime.js"]);
// Before any storage command, self-test or listener, bind the private model
// to the public schema. No flag can skip this for a restricted application.
let verified = null;
if (RESTRICTED) {
  try {
    checkModel();
    verified = pinAssets();
  } catch { projectionMismatch(); }
}
// The compiler refuses these shapes. Refuse them here too, because each
// would reach a response path that has no projection.
function checkModel() {
  const require = (ok) => { if (!ok) throw new Error(); };
  const text = JSON.stringify;
  require(M.sourceDigest === S.sourceDigest && !Object.hasOwn(M, "projectionDigest"));
  require(M.app.module === app.module && ACCOUNT && typeof ACCOUNT.allowed === "function");
  require(ACCOUNT.entity === S.account?.entity && ACCOUNT.login === S.account.login);
  require(entities.length === S.entities.length);
  entities.forEach((ent, i) => {
    const shown = S.entities[i];
    require(ent.path === shown.path && ent.name === shown.name && !!ent.projected === !!shown.projected);
    if (!ent.projected) return require(text(ent.fields) === text(shown.fields));
    const routes = ent.routes || [];
    require(ent.path !== ACCOUNT.entity && typeof ent.view === "function" && typeof ent.canRead?.test === "function");
    require(routes.some((r) => r.method === "GET" && r.access === "projected"));
    require(routes.every((r) => r.method === "GET" ? r.access === "projected" : r.access === "signed-in"));
    require(!ent.actions?.length || typeof ent.canWrite?.test === "function");
    require(!ent.live && !ent.dashboard && !ent.computed?.length && !ent.rollups?.length && !uploadFields(ent).length);
    require(entities.every((other) => !other.fields.some((f) => f.ref === ent.path) &&
      !(other.rollups || []).some((u) => u.child === ent.path)));
    require(shown.fields.length && shown.fields.every((f) => f.type === "string" || f.type === "bool"));
    require(shown.label === "id" || shown.fields.some((f) => f.name === shown.label));
    require(!shown.live && !shown.dashboard && !shown.computed?.length && !shown.rollups?.length);
  });
}
if (SHARED && [...migrationOptions, "backup-to", "for-migration", "restore-from", "expect-sha256"].some(key => optionsSeen.has(key))) {
  try {
    const report = await sharedOperation();
    await new Promise(resolve => process.stdout.write(JSON.stringify(report) + "\n", resolve));
    process.exit(0);
  } catch {
    console.error("shared storage operation failed. Check private directories, projections, generation and saved digests before retrying.");
    process.exit(1);
  }
}
// Only the trusted old app knows which table and login the password
// records belong to. Bind that identity to the session-free backup.
function migrationDigest(input) {
  return sha(JSON.stringify(["semaprax.webapp-migration-input.v1", input,
    ACCOUNT ? [ACCOUNT.entity, ACCOUNT.login] : null]));
}
if (migrationOptions.some(key => optionsSeen.has(key))) {
  const preview = optionsSeen.has("plan-migration");
  const required = preview ? ["plan-migration", "expect-migration-sha256"] :
    ["migrate-from", "expect-migration-sha256", "expect-plan", "data"];
  const hex = key => /^[0-9a-f]{64}$/.test(opt[key]);
  if (optionsSeen.size !== required.length || !required.every(key => optionsSeen.has(key)) ||
      !hex("expect-migration-sha256") || (!preview && !hex("expect-plan"))) usage();
  let report;
  try { report = reviewMigration(preview); }
  catch (error) {
    // Select fixed text only. Paths, rule messages, input values, digests
    // and underlying Node exception strings never cross this boundary.
    const hints = {
      INVALID_BACKUP: "Check that the backup contains one canonical, session-free state.json.",
      INPUT_MISMATCH: "Check the migration receipt, backup, account entity and login field.",
      MIGRATION_FAILED: "Review field types, migration functions and removal of populated tables.",
      CONSTRAINT_FAILED: "Review row rules, keys, references and cross-row constraints in the new app.",
      ACCOUNT_CHANGED: "Keep the original login value for every account ID.",
      PLAN_MISMATCH: "Run the plan again with the verified target app and review the new result.",
      PUBLICATION_FAILED: "Check the destination before retrying. It may contain a partial or complete copy. Use a fresh directory.",
    };
    const code = error instanceof MigrationError && Object.hasOwn(hints, error.code)
      ? error.code : "INVALID_BACKUP";
    console.error(JSON.stringify({ schema: "semaprax.webapp-migration-error.v1", code, hint: hints[code] }));
    process.exit(1);
  }
  // Large reports can exceed the stdout pipe buffer.
  await new Promise(resolve => process.stdout.write(JSON.stringify(report) + "\n", resolve));
  process.exit(0);
}
if (optionsSeen.has("restore-from") || optionsSeen.has("expect-sha256")) {
  if (optionsSeen.size !== 3 || !optionsSeen.has("data") || !optionsSeen.has("restore-from") ||
      !/^[0-9a-f]{64}$/.test(opt["expect-sha256"])) usage();
  try { copySnapshot(opt["restore-from"], opt.data, opt["expect-sha256"]); }
  catch {
    console.error("restore failed; check the backup, saved digest, app version and fresh destination");
    process.exit(1);
  }
  console.log("restore complete; verify the new copy locally before deployment");
  process.exit(0);
}
if (optionsSeen.has("backup-to") || optionsSeen.has("for-migration")) {
  const prepare = optionsSeen.has("for-migration");
  if (optionsSeen.size !== (prepare ? 3 : 2) || !optionsSeen.has("data") || !optionsSeen.has("backup-to")) usage();
  let digest;
  try { digest = copySnapshot(opt.data, opt["backup-to"]); }
  catch {
    console.error("backup failed; use a current snapshot and a fresh destination outside the source directory");
    process.exit(1);
  }
  console.log("backup complete; restored users must sign in again");
  console.log("sha256=" + digest);
  if (prepare) console.log("migration_sha256=" + migrationDigest(digest));
  process.exit(0);
}
if (INIT && !EMPTY && (!ACCOUNT || !optionsSeen.has("data") || optionsSeen.size !== (SHARED ? 3 : 2) || process.stdin.isTTY)) usage();
if (SELF_OFFLINE && optionsSeen.size !== 1) usage();
if (SELF && [...optionsSeen].some((name) => !["self-test", "data"].includes(name))) usage();
const secure = tlsFlags.some((name) => optionsSeen.has(name));
if (secure && (SETUP || optionsSeen.has("port") || !tlsFlags.every((name) => optionsSeen.has(name)))) usage();
if (SETUP || ((SHARED || VERIFIERS.size || OFFLINE_SHELL) && !INIT && !secure)) {
  // Never resolve a name for the unrestricted listener.
  if (opt.host === "localhost") opt.host = "127.0.0.1";
  if (opt.host !== "127.0.0.1" && opt.host !== "::1") {
    console.error(SETUP ? "--setup requires a loopback host (127.0.0.1, ::1 or localhost)" :
      OFFLINE_SHELL ? "--offline-shell over HTTP requires a loopback host" :
      SHARED ? "shared HTTP requires a loopback host" : "verified routes over HTTP require a loopback host");
    usage();
  }
  if (!/^[0-9]+$/.test(opt.port) || Number(opt.port) > 65535) usage();
}
if (SELF) process.exit(await selfTest());
// Keep this dispatch before data-directory initialization, lock creation, and listener setup.
if (SELF_OFFLINE) process.exit(offlineSelfTest());
// Check the compiler's projection framing before creating application state.
// The generated modules have already loaded. Deploy trusted files together
// and keep the directory immutable throughout startup.
function pinAssets() {
  const digest = /^sha256:[0-9a-f]{64}$/;
  if (!digest.test(S.sourceDigest) || !digest.test(S.projectionDigest)) throw new Error();
  const read = name => {
    const file = path.join(here, name);
    if (!fs.lstatSync(file).isFile()) throw new Error();
    return fs.readFileSync(file);
  };
  const schema = read("schema.js");
  const text = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(schema);
  const title = "// Generated by `semaprax webapp`. Do not edit.\n";
  const end = text.indexOf("\n", title.length);
  const footer = `export const projectionDigest = "${S.projectionDigest}";\nexport const sourceDigest = "${S.sourceDigest}";\n`;
  const comment = text.slice(title.length, end);
  if (!text.startsWith(title) || end < 0 || !comment.startsWith("// Source: ") ||
      /[\r\u2028\u2029]/.test(comment) || !comment.endsWith(" " + S.sourceDigest) ||
      !text.endsWith(footer)) throw new Error();

  // Match projection_digest and RUNTIME_FILES in src/webapp.rs. Lengths
  // count UTF-8 bytes, including newlines, even for non-ASCII app titles.
  const hash = crypto.createHash("sha256").update("semaprax.webapp.projection.v1\0");
  const item = bytes => {
    const count = Buffer.alloc(8);
    count.writeBigUInt64BE(BigInt(Buffer.byteLength(bytes)));
    hash.update(count).update(bytes);
  };
  item(S.sourceDigest);
  item(text.slice(end + 1, -footer.length));
  const files = new Map([["schema.js", schema]]);
  for (const name of ["runtime.js", "server.mjs", "security.mjs", "state.mjs", "index.html", "app.js", "style.css", ...(HAS_UPLOADS ? ["uploads.mjs"] : []), ...(HAS_LIVE ? ["live.mjs"] : []), ...(RESTRICTED ? ["model.mjs"] : [])]) {
    const bytes = read(name);
    item(name);
    item(bytes);
    if (STATIC.has(name)) files.set(name, bytes);
  }
  const hex = hash.digest("hex");
  if ("sha256:" + hex !== S.projectionDigest) throw new Error();
  // Keep the module graph together. Both modules import their siblings
  // using relative URLs. No schema text or dashboard data is rewritten.
  const index = files.get("index.html").toString("utf8");
  if (!index.includes('href="style.css"') || !index.includes('src="app.js"')) throw new Error();
  const prefix = `/assets/${hex}/`;
  // Discover both relative imports while app.js is still in flight.
  const preload = ["schema.js", "runtime.js"].map(name =>
    `<link rel="modulepreload" href="${prefix}${name}">\n`).join("");
  files.set("index.html", Buffer.from(index
    .replace('href="style.css"', `href="${prefix}style.css"`)
    .replace("</head>", preload + "</head>")
    .replace('src="app.js"', `src="${prefix}app.js"`)
    .replace("</main>", '</main><a id="spx-reload" href="/">Reload page</a>')));
  return { hex, files };
}
let pinned;
if (optionsSeen.has("pin-assets") || SHARED || VERIFIERS.size) {
  try {
    const checked = verified ?? pinAssets();
    if (optionsSeen.has("pin-assets")) pinned = checked;
  }
  catch { projectionMismatch(); }
}
// The generated worker contains only this closed function and a digest
// inventory. In particular it never imports the server or copies its model.
function offlineWorker(version, inventory) {
  const name = "semaprax-offline-v1-" + version;
  const home = "/offline/";
  const origin = self.location.origin;
  const allowed = new Map(inventory.map(item => [origin + item.path, item]));
  const asset = async (item, response) => {
    if (!response || response.status !== 200 || response.redirected ||
        response.headers.get("content-type") !== item.type || !response.body) {
      throw new Error("offline asset unavailable");
    }
    const reader = response.body.getReader(), data = new Uint8Array(item.size);
    let at = 0;
    for (;;) {
      const { value, done } = await reader.read();
      if (done) break;
      if (value.length > data.length - at) {
        await reader.cancel();
        throw new Error("oversized offline asset");
      }
      data.set(value, at);
      at += value.length;
    }
    const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", data));
    const hex = Array.from(digest, b => b.toString(16).padStart(2, "0")).join("");
    if (at !== data.length || hex !== item.sha) throw new Error("offline deployment changed");
    // Discard transport metadata and any cookies or proxy-specific headers.
    // Reconstruct the same locked-down response even on cache reads.
    return new Response(data, { headers: {
      "content-type": item.type, "cache-control": "no-store", "x-content-type-options": "nosniff",
      "content-security-policy": "default-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'",
      "x-frame-options": "DENY", "referrer-policy": "no-referrer",
    } });
  };
  self.addEventListener("install", event => event.waitUntil((async () => {
    // No installation writes until all five public files agree. Another
    // generation has a different name and survives any failed installation.
    const files = [];
    for (const [url, item] of allowed) {
      const reply = await fetch(url, { credentials: "omit", redirect: "error", cache: "no-store",
        mode: "same-origin", signal: AbortSignal.timeout(15000) });
      files.push([url, await asset(item, reply)]);
    }
    const existed = await caches.has(name);
    try {
      const cache = await caches.open(name);
      for (const [url, reply] of files) await cache.put(url, reply);
    } catch (error) {
      if (!existed) await caches.delete(name);
      throw error;
    }
  })()));
  // Use the ordinary waiting phase. Existing pages retain their worker
  // until they close, so removal of the prior generation is safe here.
  self.addEventListener("activate", event => event.waitUntil((async () => {
    for (const key of await caches.keys()) {
      if (key !== name && /^semaprax-offline-v1-[0-9a-f]{64}$/.test(key)) await caches.delete(key);
    }
  })()));
  self.addEventListener("fetch", event => {
    const req = event.request, item = allowed.get(req.url);
    if (!item || req.method !== "GET" || (item.path === home) !== (req.mode === "navigate") ||
        [...req.headers.keys()].some(k => k === "range" || k === "authorization" || k.startsWith("if-"))) return;
    event.respondWith((async () => {
      if (item.path === home) {
        // HTTP errors, including 403, 404 and 5xx, are authoritative.
        try { return await fetch(req); } catch { /* disconnected */ }
      }
      const saved = await caches.match(req.url, { cacheName: name });
      if (!saved) return item.path === home ? Response.error() : fetch(req);
      return asset(item, saved);
    })());
  });
}

function offlineSnapshot({ hex, files }) {
  const index = files.get("index.html").toString("utf8");
  if (!index.includes("</body>")) projectionMismatch();
  const html = Buffer.from(index.replace("</body>", '<aside id="spx-offline"></aside></body>'));
  const entry = (path, type, bytes) => ({ path, type, size: bytes.length, sha: sha(bytes) });
  const inventory = [entry("/offline/", "text/html; charset=utf-8", html)];
  for (const name of ["app.js", "runtime.js", "schema.js", "style.css"]) {
    const type = name.endsWith(".css") ? "text/css" : "text/javascript";
    inventory.push(entry("/assets/" + hex + "/" + name, type + "; charset=utf-8", files.get(name)));
  }
  const manifest = JSON.stringify(inventory);
  const worker = Buffer.from("(" + offlineWorker.toString() + ")(" + JSON.stringify(sha(manifest)) + "," + manifest + ");\n");
  return { html, worker };
}
const offline = OFFLINE_SHELL ? offlineSnapshot(pinned) : null;

// The operator's trusted module installs its verifier before this file
// loads. Read it once, before any listener or data directory is opened.
// Its projection must name the deployment whose files were just checked.
function identityHost() {
  try {
    const host = globalThis[Symbol.for("semaprax.web.identity.v1")];
    if (host === undefined && !VERIFIERS.size) return null;
    const { projection, names, resolve } = host;
    if (VERIFIERS.size && Object.isFrozen(host) && Object.isFrozen(names) && Object.keys(host).sort().join() === "names,projection,resolve" &&
        projection === S.projectionDigest && typeof resolve === "function" && Array.isArray(names) &&
        names.length === VERIFIERS.size && new Set(names).size === names.length &&
        names.every((name) => VERIFIERS.has(name))) return (name, token) => Reflect.apply(resolve, host, [name, token]);
  } catch { /* never print a host error, which could carry configuration */ }
  console.error("identity host mismatch; preload one frozen host for this projection and exactly its verified route names");
  process.exit(2);
}
const resolveIdentity = INIT || CHECK_HTTPS ? null : identityHost();
const LIMIT = 1 << 20;
// Set up the listener before opening the data directory. An invalid TLS
// configuration must never mutate state or start an HTTP fallback.
function listener() {
  if (!secure) return { server: http.createServer() };
  try {
    const origin = new URL(opt["https-origin"]);
    if (origin.protocol !== "https:" || origin.origin !== opt["https-origin"] || origin.port === "0") usage();
    opt.port = origin.port || "443";
    const cert = fs.readFileSync(opt["tls-cert"]), key = fs.readFileSync(opt["tls-key"]);
    const leaf = new crypto.X509Certificate(cert), now = Date.now();
    const host = origin.hostname.replace(/^\[|\]$/g, "");
    const match = isIP(host) ? leaf.checkIP(host) : leaf.checkHost(host, { subject: "never" });
    if (!match || !(Date.parse(leaf.validFrom) <= now && now < Date.parse(leaf.validTo))) {
      console.error("HTTPS certificate must be current and cover the configured origin");
      process.exit(2);
    }
    // A TLS context can accept unrelated keys of a different algorithm.
    // Check the configured leaf explicitly before opening application state.
    if (!leaf.checkPrivateKey(crypto.createPrivateKey(key))) {
      console.error("HTTPS private key must match the leaf certificate");
      process.exit(2);
    }
    const server = https.createServer({ cert, key, minVersion: "TLSv1.2" });
    if (CHECK_HTTPS) {
      console.log("HTTPS configuration valid, leaf expires " + new Date(leaf.validTo).toISOString());
      process.exit(0);
    }
    return { origin, server };
  } catch {
    console.error("invalid HTTPS origin, certificate or private key");
    process.exit(2);
  }
}
const { server, origin: tlsOrigin } = INIT ? {} : listener();
let origin = tlsOrigin;
// Retain the byte limit on every listener. Header-count truncation could
// otherwise hide a duplicate origin or a late deployment precondition.
if (server) server.maxHeadersCount = 0;
const dataPath = path.resolve(opt.data);
if (!SHARED) fs.mkdirSync(dataPath, { recursive: true, ...(INIT && { mode: 0o700 }) });
const dir = SHARED ? dataPath : fs.realpathSync(dataPath);
const dbFile = path.join(dir, "db.json"), authFile = path.join(dir, "auth.json"), auditFile = path.join(dir, "audit.jsonl");
const stateFile = path.join(dir, "state.json");
let store, sharedSecret, generation = 0;
async function openStore(initialize) {
  try {
    store = await openSharedStore(dir, S.projectionDigest, initialize);
    sharedSecret = store.read().secret;
    process.on("exit", () => store.close());
  } catch {
    console.error("shared storage unavailable; check the private directory, initialization and projection");
    process.exit(1);
  }
}
// Wait for a valid first account before creating a new database.
if (SHARED && !INIT) await openStore(false);
const protection = security({ secure, sharedSecret, sharedAttempt: store?.attempt });
let tickets = createTickets({ sharedSecret });
const ticketHeader = "x-semaprax-create-ticket";
const { sid, sessionCookie } = protection;
if (!SHARED) {
  // One exclusive claim over the canonical directory. A crash leaves a conservative
  // stale claim: the operator may remove it only after confirming its PID is dead.
  const lockDir = path.join(dir, ".writer-lock"), lockOwner = path.join(lockDir, "owner.json");
  const lockToken = crypto.randomBytes(16).toString("hex");
  try { fs.mkdirSync(lockDir); }
  catch (e) { throw new Error(`data directory already has a writer claim (${lockOwner}); after a crash confirm that the recorded PID is dead before removing .writer-lock: ${e.message}`); }
  fs.writeFileSync(lockOwner, JSON.stringify({ pid: process.pid, token: lockToken }), { flag: "wx", mode: 0o600 });
  process.on("exit", () => {
    try { if (JSON.parse(fs.readFileSync(lockOwner, "utf8")).token === lockToken) { fs.unlinkSync(lockOwner); fs.rmdirSync(lockDir); } } catch { /* retain an uncertain claim */ }
  });
  if (fs.lstatSync(path.join(dir, "shared.sqlite"), { throwIfNoEntry: false })) {
    console.error("shared data directory requires --shared-sqlite");
    process.exit(1);
  }
  // Diagnose interrupted saves before changing any mirror. lstat also sees
  // dangling links. Never infer publication from a leftover stage.
  for (const file of [stateFile, dbFile, authFile, auditFile]) {
    if (fs.lstatSync(file + ".tmp", { throwIfNoEntry: false })) {
      console.error(`unfinished storage stage: ${path.basename(file)}.tmp; preserve the data directory and move the stage aside before restarting`);
      process.exit(1);
    }
  }
  if (INIT && fs.readdirSync(dir).some(name => name !== ".writer-lock")) {
    console.error("account initialization requires an empty data directory");
    process.exit(1);
  }
}
// Offline initialization may be waiting for stdin. It has no listener to drain.
for (const signal of ["SIGINT", "SIGTERM"]) process.on(signal, INIT ? () => process.exit(1) : shutdown);
// Windows process termination cannot run cleanup. A spawning parent can
// request the same drain through its explicit private IPC channel.
if (!INIT && process.connected) process.on("message", (message) => {
  if (message === "semaprax.webapp.stop.v1") shutdown();
});

// Node cannot open directory descriptors on Windows. Flush the published
// file there; staged bytes are already flushed before the atomic rename.
// POSIX also flushes the containing directory. Every flush error propagates.
function syncPublication(file, directory = dir) {
  const windows = process.platform === "win32";
  const fd = fs.openSync(windows ? file : directory, windows ? "r+" : "r");
  try { fs.fsyncSync(fd); } finally { fs.closeSync(fd); }
}

// Keep any BOM in the text, as with the original UTF-8 file reads. Never
// silently replace malformed bytes in a value that may later be published.
function decodeStorage(bytes) {
  try { return new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes); }
  catch { throw new Error("invalid UTF-8 in stored data"); }
}

// Read exactly one committed file. The writer publishes by rename and
// never edits its contents in place. Do not initialize or lock the source.
function snapshotInput(source, restoring) {
  const root = path.resolve(source);
  if (restoring && !fs.lstatSync(root).isDirectory()) throw new Error("expected a backup directory");
  const live = fs.realpathSync.native(root);
  if (restoring) {
    const names = fs.readdirSync(live);
    if (names.length !== 1 || names[0] !== "state.json") throw new Error("invalid backup inventory");
  }
  const file = path.join(live, "state.json");
  const info = fs.lstatSync(file);
  if (!info.isFile() || (restoring && info.nlink !== 1)) throw new Error("expected a regular snapshot");
  // Check and decode one read. Never reopen the path to publish the copy.
  const bytes = fs.readFileSync(file);
  return { live, bytes };
}

async function sharedOperation() {
  const has = key => optionsSeen.has(key);
  const backup = has("backup-to"), restore = has("restore-from"), preview = has("plan-migration");
  const required = backup ? ["backup-to", "data"] : restore ? ["restore-from", "expect-sha256", "data"] :
    preview ? ["plan-migration", "expect-migration-sha256"] :
    ["migrate-from", "expect-migration-sha256", "expect-plan", "data"];
  const hex = s => typeof s === "string" && /^[0-9a-f]{64}$/.test(s);
  if (optionsSeen.size !== required.length + 1 || !required.every(has) ||
      required.some(key => key.startsWith("expect-") ? !hex(opt[key]) : !path.isAbsolute(opt[key]))) usage();

  pinAssets();
  const schema = "semaprax.webapp-shared-backup.v1";
  const account = ACCOUNT ? [ACCOUNT.entity, ACCOUNT.login] : null;
  const projection = S.projectionDigest;
  const binding = (source, row) => sha(JSON.stringify([schema, source, account, row.generation, row.text, row.secret]));
  const fresh = (copy, sharedSecret) => JSON.stringify({
    ...JSON.parse(copy), tickets: createTickets({ sharedSecret }).snapshot(),
  });
  if (backup) {
    const parent = path.dirname(path.resolve(opt["backup-to"]));
    if (fs.realpathSync(parent) !== parent) throw new Error();
    const source = await openSharedStore(opt.data, projection, false);
    try {
      // One SQLite row contains every part of this committed generation.
      const row = source.read(), state = JSON.parse(row.text);
      sharedTables(state, entities, enums, ACCOUNT, databaseText);
      createTickets({ sharedSecret: row.secret }).restore(state.tickets);
      const copy = recoverySnapshot(row.text, entities, enums, ACCOUNT, databaseText);
      const receipt = { schema, projection_digest: projection, generation: row.generation };
      const text = JSON.stringify({ ...receipt, account, binding_sha256: binding(projection, row), state: JSON.parse(copy) });
      publishSnapshot(path.resolve(opt.data), opt["backup-to"], text, true);
      return { ...receipt, sha256: sha(text) };
    } finally { source.close(); }
  }

  const root = path.resolve(opt[restore ? "restore-from" : preview ? "plan-migration" : "migrate-from"]);
  if (fs.realpathSync(root) !== root) throw new Error();
  for (const name of [root, path.join(root, "state.json")]) {
    const info = fs.lstatSync(name);
    if (info.uid !== process.getuid() || (info.mode & 0o077)) throw new Error();
  }
  const { bytes } = snapshotInput(root, true);
  const input = sha(bytes);
  if (input !== opt[restore ? "expect-sha256" : "expect-migration-sha256"]) throw new Error();
  const text = decodeStorage(bytes);
  const { projection_digest: from, generation, binding_sha256, state } = JSON.parse(text);
  if (typeof from !== "string" || !/^sha256:[0-9a-f]{64}$/.test(from) || !hex(binding_sha256) ||
      !Number.isSafeInteger(generation) || generation < 1 ||
      JSON.stringify({ schema, projection_digest: from, generation, account, binding_sha256, state }) !== text)
    throw new Error();
  const copy = JSON.stringify(state) + "\n";
  if (restore) {
    if (from !== projection || recoverySnapshot(copy, entities, enums, ACCOUNT, databaseText) !== copy)
      throw new Error();
    const target = await openSharedStore(opt.data, projection, true);
    try {
      if (target.save(0, fresh(copy, target.read().secret)) !== 1) throw new Error();
      syncPublication(path.join(opt.data, "shared.sqlite"), opt.data);
      return { schema: "semaprax.webapp-shared-restore.v1", projection_digest: projection,
        input_sha256: input, source_generation: generation, generation: 1 };
    } finally { target.close(); }
  }

  if (from === projection || generation >= Number.MAX_SAFE_INTEGER) throw new Error();
  const candidate = migrateSnapshot(copy, entities, enums, ACCOUNT, databaseText);
  const report = {
    schema: "semaprax.webapp-shared-migration.v1", from_projection_digest: from,
    projection_digest: projection, generation, input_sha256: input, output_sha256: sha(candidate.copy),
    changed: candidate.changed, entities: candidate.entities, enum_changes: candidate.enum_changes,
  };
  report.plan_sha256 = sha(JSON.stringify(report));
  if (preview) return report;
  if (opt["expect-plan"] !== report.plan_sha256) throw new Error();
  const source = await openSharedStore(opt.data, from, false);
  try {
    const row = source.read();
    if (row.generation !== generation || binding(from, row) !== binding_sha256) throw new Error();
    // Independently tie the supplied session-free state to the actual live
    // rows. A caller cannot splice a different candidate onto a valid binding.
    const live = JSON.parse(row.text), auth = JSON.parse(live.auth);
    const clean = JSON.stringify({ version: 2, passwords: auth.passwords, sessions: {} }) + "\n";
    if (JSON.stringify({ version: live.version, db: live.db, auth: clean, audit: live.audit }) + "\n" !== copy)
      throw new Error();
    if (source.cutover(row, projection, secret => fresh(candidate.copy, secret)) !== generation + 1)
      throw new Error();
    return report;
  } finally { source.close(); }
}

function copySnapshot(source, destination, expected) {
  const restoring = expected !== undefined;
  const { live, bytes } = snapshotInput(source, restoring);
  if (restoring && sha(bytes) !== expected) throw new Error("unexpected backup digest");
  const text = decodeStorage(bytes);
  const copy = recoverySnapshot(text, entities, enums, ACCOUNT, databaseText);

  // Backup may strip sessions. Restore must reproduce the verified bytes exactly.
  if (restoring && text !== copy) throw new Error("expected a canonical recovery copy");

  publishSnapshot(live, destination, copy, restoring);
  return expected ?? sha(copy);
}

// Rebuild the complete candidate for each invocation. Nothing supplied by
// the reviewer can substitute for live migration and constraint checks.
function reviewMigration(preview) {
  const { live, bytes } = snapshotInput(opt[preview ? "plan-migration" : "migrate-from"], true);
  const input = sha(bytes);
  if (migrationDigest(input) !== opt["expect-migration-sha256"]) throw new MigrationError("INPUT_MISMATCH");
  const candidate = migrateSnapshot(decodeStorage(bytes), entities, enums, ACCOUNT, databaseText);
  const report = {
    schema: "semaprax.webapp-migration.v1",
    source_digest: S.sourceDigest, projection_digest: S.projectionDigest,
    input_sha256: input, output_sha256: sha(candidate.copy),
    changed: candidate.changed, entities: candidate.entities,
  };
  if (candidate.enum_changes.length) report.enum_changes = candidate.enum_changes;
  report.plan_sha256 = sha(JSON.stringify(report));
  if (!preview) {
    if (opt["expect-plan"] !== report.plan_sha256) throw new MigrationError("PLAN_MISMATCH");
    try { publishSnapshot(live, opt.data, candidate.copy, true); }
    catch { throw new MigrationError("PUBLICATION_FAILED"); }
  }
  return report;
}

function publishSnapshot(live, destination, copy, restoring) {
  const target = path.resolve(destination);
  const parent = fs.realpathSync.native(path.dirname(target));
  if (restoring) {
    // The archive has no subdirectories. Also catch alternate spellings
    // of the directory on case-insensitive filesystems.
    const a = fs.statSync(live, { bigint: true }), b = fs.statSync(parent, { bigint: true });
    if (a.dev === b.dev && a.ino === b.ino) throw new Error("destination inside backup");
  }
  const relative = path.relative(live, parent);
  if (relative !== ".." && !relative.startsWith(".." + path.sep) && !path.isAbsolute(relative))
    throw new Error("destination inside source");
  // The trusted parent must already exist. Claim a fresh directory only
  // after validation, excluding a normal writer until the file is complete.
  const result = path.join(target, "state.json"), claim = path.join(target, ".writer-lock");
  fs.mkdirSync(target, { mode: 0o700 });
  fs.mkdirSync(claim, { mode: 0o700 });
  if (fs.readdirSync(target).some(name => name !== ".writer-lock")) {
    fs.rmdirSync(claim);
    throw new Error("destination changed");
  }
  writeAtomic(result, copy, target);
  fs.rmdirSync(claim);
  if (process.platform !== "win32") {
    syncPublication(result, target);
    syncPublication(result, parent);
  }
}

// Under the single-writer claim in a trusted directory, track only paths
// acquired by this operation. Record ownership before any write or flush
// can fail, and relinquish it as soon as the rename succeeds.
function storageStages() {
  const owned = new Set();
  return {
    stage(file, text) {
      const temp = file + ".tmp";
      const fd = fs.openSync(temp, "wx", 0o600);
      owned.add(temp);
      try { fs.writeFileSync(fd, text); fs.fsyncSync(fd); } finally { fs.closeSync(fd); }
    },
    publish(file) {
      const temp = file + ".tmp";
      fs.renameSync(temp, file);
      owned.delete(temp);
    },
    discard() {
      for (const temp of owned) {
        try { fs.unlinkSync(temp); } catch { /* startup detects any remaining stage */ }
      }
    },
  };
}

function writeAtomic(file, text, directory = dir) {
  const stages = storageStages();
  try {
    stages.stage(file, text);
    stages.publish(file);
    syncPublication(file, directory);
  } finally { stages.discard(); }
}

// state.json is the publication boundary, including all required audit facts.
// Legacy files remain readable mirrors; a restart repairs them from this snapshot.
const log = []; let seq = 1;
const hasSnapshot = !SHARED && fs.existsSync(stateFile);
if (hasSnapshot) {
  const state = JSON.parse(decodeStorage(fs.readFileSync(stateFile)));
  if (state.version !== 1 || ![state.db, state.auth, state.audit].every((v) => typeof v === "string")) throw new Error("corrupt state snapshot");
  loadAudit(state.audit); // refuse invalid counters before repairing any mirrors
  writeAtomic(dbFile, state.db); writeAtomic(authFile, state.auth); writeAtomic(auditFile, state.audit);
}

// ---- state: path -> {ent, rows: Map<BigInt id,row>, next: BigInt} ----
const tables = new Map(entities.map((ent) => [ent.path, { ent, rows: new Map(), next: 1n }]));
const accT = ACCOUNT && tables.get(ACCOUNT.entity);
if (ACCOUNT && !accT) throw new Error(`schema: account entity ${ACCOUNT.entity} not found`);
let migrationPending = false;
function load() {
  if (!fs.existsSync(dbFile)) return;
  const bytes = decodeStorage(fs.readFileSync(dbFile));
  const changed = loadState(bytes, tables, enums, ACCOUNT, MIGRATE);
  if (changed) {
    const backup = path.join(dir, "db.before-" + sha(bytes) + ".json");
    if (!fs.existsSync(backup)) fs.writeFileSync(backup, bytes, { flag: "wx", mode: 0o600 });
    migrationPending = true;
  }
}
function databaseText(source = tables, sourceEnums = enums) {
  const rows = [], next = [];
  for (const [p, t] of source) {
    rows.push(JSON.stringify(p) + ":[" + [...t.rows.values()].map((r) => rt.toJSON(t.ent, r, { strInts: true })).join(",") + "]");
    next.push(JSON.stringify(p) + ":" + JSON.stringify(t.next.toString()));
  }
  return `{"version":2,"schema":${JSON.stringify(stateSchema([...source.values()].map(t => t.ent), sourceEnums))},"next":{${next.join(",")}},"rows":{${rows.join(",")}}}\n`;
}
// auth.json v2 adds the issue time to each token digest. Never give an
// undated session a fresh lifetime when restarting or upgrading.
const auth = { pw: new Map(), sess: new Map() };
const SESSION_MS = 8 * 60 * 60 * 1000;
const allowed = (r) => { try { return ACCOUNT.allowed(r) === true; } catch { return false; } };
function activeSession(session, now) {
  return Number.isSafeInteger(session?.issuedAt) && session.issuedAt >= 0 &&
    session.issuedAt <= now && now - session.issuedAt < SESSION_MS;
}
function loadAuth(text) {
  if (text === undefined && !fs.existsSync(authFile)) return;
  const o = JSON.parse(text ?? decodeStorage(fs.readFileSync(authFile)));
  if (o.version !== undefined && o.version !== 1 && o.version !== 2) throw new Error("unsupported auth version");
  for (const [k, v] of Object.entries(o.passwords || {})) auth.pw.set(k, v);
  if (!accT || o.version !== 2) return;
  const now = Date.now();
  for (const [digest, record] of Object.entries(o.sessions || {})) {
    if (!/^[0-9a-f]{64}$/.test(digest) || !activeSession(record, now)) continue;
    const { id, issuedAt } = record;
    if (typeof id !== "string" || !/^[1-9][0-9]{0,18}$/.test(id) || !auth.pw.has(id)) continue;
    const account = accT.rows.get(BigInt(id));
    if (account && allowed(account)) auth.sess.set(digest, { id, issuedAt });
  }
}
function revokeSessions(id, keep = null) {
  const revoked = [];
  for (const [digest, record] of auth.sess) {
    if (record.id !== id || digest === keep) continue;
    revoked.push([digest, record]);
    auth.sess.delete(digest);
  }
  return () => { for (const [digest, record] of revoked) auth.sess.set(digest, record); };
}
const sorted = (m) => Object.fromEntries([...m].sort((a, b) => (a[0] < b[0] ? -1 : 1)));
function authText() {
  const now = Date.now();
  for (const [digest, record] of auth.sess) if (!activeSession(record, now)) auth.sess.delete(digest);
  return JSON.stringify({ version: 2, passwords: sorted(auth.pw), sessions: sorted(auth.sess) }) + "\n";
}
const saveAuth = () => persistState();
// audit.jsonl: ordered audit mirror; state.json binds it to the row/auth publication.
function loadAudit(bytes) {
  if (bytes === undefined && !fs.existsSync(auditFile)) return;
  const text = bytes ?? decodeStorage(fs.readFileSync(auditFile));
  for (const line of text.split("\n")) {
    let o;
    try { o = rt.parseJSON(line); } catch {
      // Keep tolerating a torn suffix, but never silently discard the
      // invalid counter tokens emitted by older poisoned writers.
      const bad = /^\{"seq":([^,]*),/.exec(line);
      if (bad && !/^[1-9]\d*$/.test(bad[1])) throw new Error("invalid audit sequence");
      continue;
    }
    const num = (v) => String(v && v.source !== undefined ? v.source : v);
    // Sequences are canonical positive integer tokens. Check the original
    // spelling too, before a rounded value can advance the shared counter.
    const raw = rt.isJSONNumber(o?.seq) ? num(o.seq) : "", n = Number(raw);
    if (!Number.isSafeInteger(n) || n < 1 || String(n) !== raw)
      throw new Error("invalid audit sequence");
    log.push({ p: o.entity, id: BigInt(num(o.id)), seq: n, line });
    seq = Math.max(seq, n + 1);
  }
  if (bytes === undefined && text && !text.endsWith("\n")) fs.appendFileSync(auditFile, "\n");
}
// Capture an authoritative generation before authorization and after
// every asynchronous request step. No database lock spans a body or KDF.
function refreshShared() {
  const value = store.read();
  if (value.secret !== sharedSecret || value.generation < generation) throw new Error("shared store changed");
  if (value.generation === generation) return;
  const state = JSON.parse(value.text);
  const staged = sharedTables(state, entities, enums, ACCOUNT, databaseText);
  const pool = createTickets({ sharedSecret });
  pool.restore(state.tickets);
  for (const [key, table] of staged) Object.assign(tables.get(key), { rows: table.rows, next: table.next });
  auth.pw.clear(); auth.sess.clear();
  log.length = 0; seq = 1;
  loadAuth(state.auth);
  loadAudit(state.audit);
  tickets = pool;
  generation = value.generation;
}
function currentStore(res) {
  if (!store) return true;
  try { refreshShared(); storageReady = true; return true; }
  catch { storageReady = false; fail(res, 503, "shared storage unavailable"); return false; }
}
if (!SHARED) { load(); loadAuth(); if (!hasSnapshot) loadAudit(); }
else if (!INIT) {
  try { refreshShared(); }
  catch { console.error("invalid shared application state"); process.exit(1); }
}
if (VERIFIED_ONLY && ![...auth.pw.keys()].some((id) => /^[1-9]\d{0,18}$/.test(id) && accT.rows.has(BigInt(id)))) {
  console.error("--verified-routes-only requires an initialized account store; use --init-account first");
  process.exit(2);
}
let setupOpen = !SHARED && SETUP && auth.pw.size === 0;
// Only startup validation or a complete publication establishes readiness.
// A probe itself never reads storage, issues a cookie or refreshes a session.
let storageReady = true;
if (migrationPending) persistState();

// ---- http helpers ----
const TYPES = { ".html": "text/html; charset=utf-8", ".js": "text/javascript; charset=utf-8", ".mjs": "text/javascript; charset=utf-8", ".css": "text/css; charset=utf-8" };
const send = (res, code, body = "", type = "application/json; charset=utf-8", extra = {}) => {
  res.writeHead(code, { "content-type": type, "cache-control": "no-store", "x-content-type-options": "nosniff", ...extra });
  res.end(body);
};
const fail = (res, code, msg) => send(res, code, JSON.stringify({ error: msg }));
const verrs = (res, errors) => send(res, 400, JSON.stringify({ errors }));
const children = (p) => ({ ent: tables.get(p).ent, rows: tables.get(p).rows.values() });
const encode = (t, row) => rt.toJSON(t.ent, row, { computed: true });
const out = (t, row) => sealed(t) ? encode({ ent: PUBLIC.get(t.ent.path) }, project(t, row))
  : encode(t, rt.withRollups(t.ent, row, children));

// ---- projected entities: only {id, ...view(row)} ever leaves the server ----
// A sealed table holds stored rows. A published one is a per-request copy
// holding the rows this caller may read, already reduced to the public view.
const sealed = (t) => t.ent.projected === true && !t.published;
class Unprojectable extends Error {}
// Copy the declared public fields alone and check each type. A view that
// traps has no partial result. Call this only for a row the caller may read.
function project(t, row) {
  const wire = Object.assign(Object.create(null), { id: row.id });
  let view;
  try { view = t.ent.view(row); } catch { throw new Unprojectable(); }
  for (const f of PUBLIC.get(t.ent.path).fields) {
    const [value, error] = rt.decodeValue(f, {}, view?.[f.name]);
    if (error) throw new Unprojectable();
    wire[f.name] = value;
  }
  return wire;
}
// Search, filters, sorting, counts and CSV run on this copy, so they
// cannot test or order by a field that the view leaves out.
function published(t, c) {
  const rows = new Map();
  for (const [id, row] of t.rows) if (canR(c, t, row)) rows.set(id, project(t, row));
  return { ent: PUBLIC.get(t.ent.path), rows, published: true };
}
// The complete generic API of a projected entity. Writes exist only as
// declared actions. History, links and create tickets do not exist here.
function projectedRead(req, res, t, c, parts) {
  if (!c.u) return fail(res, 401, "sign in required");
  const [, key] = parts, detail = parts.length === 2 && /^[1-9]\d{0,18}$/.test(key);
  if (parts.length > 2 || (parts.length === 2 && !detail && key !== "page" && key !== "window"))
    return fail(res, 404, "not found");
  if (req.method !== "GET") return send(res, 405, '{"error":"method not allowed"}', undefined, { allow: "GET" });
  if (detail) {
    const row = t.rows.get(BigInt(key));
    if (!row || !canR(c, t, row)) return fail(res, 404, `${t.ent.name} ${key} not found`);
    return send(res, 200, out(t, row), undefined, { "X-Semaprax-Row": rowTag(t, row) });
  }
  const rows = published(t, c);
  return key === "page" ? page(req, res, rows, c) : key === "window" ? listWindow(req, res, rows, c) : list(req, res, rows, c);
}
function readBody(req, res) {
  return new Promise((resolve) => {
    const chunks = []; let size = 0, done = false;
    const tooBig = () => { if (done) return; done = true; send(res, 413, JSON.stringify({ error: "request body exceeds 1 MiB" }), undefined, { connection: "close" }); res.once("finish", () => req.destroy()); resolve(null); };
    if (Number(req.headers["content-length"]) > LIMIT) return tooBig();
    req.on("data", (c) => { size += c.length; if (size > LIMIT) return tooBig(); chunks.push(c); });
    req.on("end", () => {
      if (done) return;
      done = true;
      // Decode only the complete bounded body. Preserve an initial BOM so
      // the JSON parser still rejects it, and never repair an invalid byte.
      try { resolve(new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(Buffer.concat(chunks))); }
      catch { fail(res, 400, "request body must be valid UTF-8"); resolve(null); }
    });
    req.on("error", () => { if (!done) { done = true; resolve(null); } });
  });
}

// A refused upload may still be arriving. Answer once, then drop the socket.
function refuseUpload(req, res, { status, message }) {
  send(res, status, JSON.stringify({ error: message }), undefined, { connection: "close", ...(status === 503 && { "retry-after": "1" }) });
  res.once("finish", () => req.destroy());
}
function storedUploadBytes(skip) {
  let total = 0;
  for (const { ent, rows } of tables.values()) for (const f of uploadFields(ent))
    for (const row of rows.values()) if (row !== skip) total += row[f.name].size;
  return total;
}
// Client JSON can only repeat the stored descriptor. Contents come from a
// file part of this request or from the row being replaced.
function withUploads(ent, input, old, files) {
  const fields = uploadFields(ent), refused = [];
  if (!fields.length) return { input, refused };
  input = Object.assign(Object.create(null), input);
  for (const f of fields) {
    const supplied = input[f.name], file = files?.get(f.name), kept = old?.[f.name];
    if (supplied !== undefined && (file || !kept || !rt.sameValue(rt.decodeValue(f, enums, supplied)[0], kept)))
      refused.push({ field: f.name, message: "must be sent as a file part" });
    delete input[f.name];
    if (file ?? kept) input[f.name] = file ?? kept;
  }
  return { input, refused };
}

// ---- accounts, sessions, permissions ----

const pass = (p, r, u) => { try { return p.test(r, u) === true; } catch { return false; } };
// The caller: {u: account row} when signed in, {free: true} without accounts or in setup mode, null -> 401.
function who(req) {
  if (!ACCOUNT) return { u: null, free: true };
  const tok = sid(req), digest = tok && sha(tok), record = digest && auth.sess.get(digest);
  if (record) {
    const now = Date.now();
    const u = activeSession(record, now) && accT.rows.get(BigInt(record.id));
    if (u && allowed(u)) return { u, free: false, remaining: SESSION_MS - (now - record.issuedAt) };
    auth.sess.delete(digest);
  }
  if (setupOpen) return { u: null, free: true, setup: true };
  return null;
}
// A request precondition, never a credential. Only the server sees the
// HttpOnly cookie. Only shared stores preserve view pins across restarts.
const sessionSecret = sharedSecret
  ? crypto.createHmac("sha256", Buffer.from(sharedSecret, "hex")).update("semaprax.webapp.shared.v1:session").digest()
  : crypto.randomBytes(32);
const sessionHeader = "x-semaprax-session";
const binding = (req, c) => crypto.createHmac("sha256", sessionSecret)
  .update("semaprax.webapp.session.v1\0")
  .update(c.setup ? "setup" : "sid:" + sid(req)).digest("hex");
function matchesSession(req, c) {
  const value = req.headers[sessionHeader];
  // Authentication, CSRF and session discovery are independent. Require
  // the displayed session for dependent requests, including setup writes.
  if (value === undefined) return !REQUIRE_SESSION_PIN;
  return !!ACCOUNT && typeof value === "string" && /^[0-9a-f]{64}$/.test(value) &&
    crypto.timingSafeEqual(Buffer.from(value, "hex"), Buffer.from(binding(req, c), "hex"));
}
// The caller of a verified route, or undefined after answering. Resolve
// again after every await: keys, claims and accounts can change meanwhile.
// The caller holds only what the local account row and row policies permit.
// Never log or return the token, a claim or a verifier's own error.
const unverified = (res) => void send(res, 401, '{"error":"verified identity required"}', undefined, { "www-authenticate": "Bearer" });
function verifiedCaller(req, res, name) {
  const supplied = req.headersDistinct.authorization;
  const token = supplied?.length === 1 && /^Bearer ([A-Za-z0-9_-]+\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+)$/.exec(supplied[0])?.[1];
  // A browser credential beside the token makes the caller ambiguous.
  if (!token || token.length > 1536 ||
      ["cookie", "x-csrf-token", sessionHeader].some((header) => req.headers[header] !== undefined)) return unverified(res);
  let id = null, login;
  try {
    const identity = resolveIdentity(name, token);
    if (identity instanceof Promise) {
      identity.catch(() => {});
      throw new Error();
    }
    if (identity === null) return unverified(res);
    const { account } = identity;
    ({ login } = identity);
    if (typeof account === "string" && typeof login === "string") id = queryId(account);
    if (id === null) throw new Error();
  } catch { return void fail(res, 503, "identity verification unavailable"); }
  const u = accT.rows.get(id);
  if (!u || u[ACCOUNT.login] !== login || !allowed(u)) return unverified(res);
  return { u, free: false };
}
// An app with verified routes refuses a token anywhere else, so it can
// never accompany a session. Other apps keep ignoring this header.
const strayToken = (req) => VERIFIERS.size > 0 && req.headers.authorization !== undefined;
// Setup authority and a missing policy never open a projected entity.
const member = (c, policy, r) => !!c.u && !c.free && !!policy && pass(policy, r, c.u);
const canR = (c, t, r) => t.published ? true : sealed(t) ? member(c, t.ent.canRead, r)
  : c.free || !t.ent.canRead || pass(t.ent.canRead, r, c.u);
const canW = (c, t, r) => t.ent.projected ? sealed(t) && member(c, t.ent.canWrite, r)
  : c.free || !t.ent.canWrite || pass(t.ent.canWrite, r, c.u);
// A declared deletion policy only narrows write authority. It needs a
// signed-in account, so setup cannot bypass it and a malformed one denies.
const canD = (c, t, r) => canW(c, t, r) &&
  (!Object.hasOwn(t.ent, "canDelete") || member(c, t.ent.canDelete, r));
const canNew = (c, t) => !t.ent.projected && rt.canNew(c, t);
// The audit log stores projected changes for the operator but never returns
// them, nor entries of a former entity whose status is no longer known.
const auditable = (entry) => {
  if (!RESTRICTED) return true;
  const t = tables.get(entry.p);
  return !!t && !t.ent.projected;
};
// GET /api/audit: allowed without accounts, in setup mode, or when canWrite of the account entity passes for (u, u).
const canAudit = (c) => c.free || !accT.ent.canWrite || pass(accT.ent.canWrite, c.u, c.u);
const passwordBusy = res => send(res, 503, '{"error":"password service busy"}', undefined, { "retry-after": "1" });
// Storage exceptions can include absolute paths and host details. Only
// the publication outcome belongs in the response.
const saveFailure = (res, error) => error?.conflict
  ? fail(res, 409, "Application data changed. Reload before trying again.")
  : fail(res, 500, "could not persist");
const sessionSaveFailure = (res, error) => error.committed
  ? fail(res, 503, "session change committed; restart repairs persistence mirrors")
  : saveFailure(res, error);
// A password check can already be in flight when the account ends all
// sessions. Bind it to the last successful revocation on this row object.
// Ordinary account edits replace the object and invalidate it separately.
const lastRevocation = new WeakMap();
// Credentials are distinct from the account row. This operator opt-in
// authorizes only the current password holder, never arbitrary row edits.
const validPassword = pw => typeof pw === "string" && !/[\uD800-\uDFFF]/u.test(pw) && rt.len(pw) >= 8n;
async function changePassword(req, res) {
  if (!SELF_PASSWORD || req.url !== "/api/session/password") return fail(res, 404, "not found");
  if (req.method !== "POST") return send(res, 405, "", undefined, { allow: "POST" });
  const actor = who(req);
  const stale = () => fail(res, 401, "sign in required");
  if (!actor?.u || req.headers[sessionHeader] === undefined || !matchesSession(req, actor)) return stale();
  if (!protection.valid(req)) return fail(res, 403, "invalid CSRF token");
  const user = actor.u, id = String(user.id), stored = auth.pw.get(id);
  const current = () => who(req)?.u === user && matchesSession(req, actor) && auth.pw.get(id) === stored;
  const text = await readBody(req, res);
  if (text === null || !currentStore(res)) return;
  if (!current()) return stale();
  const body = flatObject(text, 2);
  if (!body || !validPassword(body.current_password) || !validPassword(body.new_password) ||
      body.new_password === body.current_password) return fail(res, 400, "invalid password change");
  if (!protection.attempt(req.socket.remoteAddress || "", user[ACCOUNT.login]))
    return send(res, 429, '{"error":"sign-in rate limit"}', undefined, { "retry-after": "60" });
  const verified = await verifyPassword(body.current_password, stored);
  if (!currentStore(res)) return;
  if (!current()) return stale();
  if (verified === null) return passwordBusy(res);
  if (!verified) return fail(res, 403, "invalid current password");
  const prepared = await preparePassword(body.new_password);
  if (!currentStore(res)) return;
  if (!current()) return stale();
  if (prepared === null) return passwordBusy(res);

  // Replace the object even though its public fields are unchanged. This
  // invalidates in-flight sign-ins and administrative password updates.
  const entry = audit(actor, accT, user.id, "update", user, user, true);
  const restore = revokeSessions(id);
  accT.rows.set(user.id, Object.assign(Object.create(null), user));
  auth.pw.set(id, prepared);
  if (!commit(res, () => {
    auth.pw.set(id, stored);
    accT.rows.set(user.id, user);
    restore();
  }, entry)) return;
  // Do not clear a newer cookie in a different tab.
  return send(res, 204);
}

function accountSessions(req, res) {
  const others = req.url === "/api/session/others";
  if (!others && req.url !== "/api/session/all") return fail(res, 404, "not found");
  const c = who(req);
  if (!c?.u || req.headers[sessionHeader] === undefined || !matchesSession(req, c))
    return fail(res, 401, "sign in required");
  if (req.method !== "DELETE" && (others || req.method !== "GET"))
    return send(res, 405, "", undefined, { allow: others ? "DELETE" : "GET, DELETE" });
  if (req.method === "DELETE" && !protection.valid(req)) return fail(res, 403, "invalid CSRF token");
  if (req.headers["transfer-encoding"] !== undefined || (req.headers["content-length"] ?? "0") !== "0")
    return fail(res, 400, "expected no body");
  const id = String(c.u.id);
  if (req.method === "GET") {
    const current = auth.sess.get(sha(sid(req))), now = Date.now();
    if (!activeSession(current, now)) return fail(res, 401, "sign in required");
    let active = 0;
    for (const record of auth.sess.values()) {
      if (record.id === id && activeSession(record, now)) active++;
    }
    const { issuedAt } = current;
    if (SELF_PASSWORD) res.setHeader("X-Semaprax-Password-Change", "1");
    return send(res, 200, JSON.stringify({ active, issuedAt, expiresAt: issuedAt + SESSION_MS }));
  }
  const restore = revokeSessions(id, others ? sha(sid(req)) : null);
  try { saveAuth(); } catch (error) {
    if (!error.committed) { restore(); return saveFailure(res, error); }
    lastRevocation.set(c.u, {});
    if (others) return send(res, 503, '{"error":"other sessions ended; restart repairs persistence mirrors","committed":true}');
    return send(res, 503, '{"error":"sessions ended; restart repairs persistence mirrors","committed":true}');
  }
  lastRevocation.set(c.u, {});
  // Leave the cookie untouched. Another tab may already have replaced it.
  return send(res, 204);
}

async function session(req, res) {
  const m = req.method;
  if (m === "GET") {
    if (CLEAR_ON_HIDE) res.setHeader("X-Semaprax-Clear-On-Hide", "1");
    const c = who(req);
    if (!c) return fail(res, 401, "sign in required");
    const headers = { [sessionHeader]: binding(req, c) };
    if (!c.setup) headers["x-semaprax-session-remaining-ms"] = String(c.remaining);
    if (live) headers["x-semaprax-live"] = live.cursor(liveScope(req, c));
    return send(res, 200, c.setup ? '{"setup":true}' : out(accT, c.u), undefined, headers);
  }
  if (m === "DELETE") {
    const c = who(req);
    if (!c) return fail(res, 401, "sign in required");
    if (!protection.valid(req)) return fail(res, 403, "invalid CSRF token");
    if (!matchesSession(req, c)) return fail(res, 401, "sign in required");
    const tok = sid(req), key = tok && sha(tok), previous = key && auth.sess.get(key);
    if (previous !== undefined && key) {
      auth.sess.delete(key);
      try { saveAuth(); } catch (e) {
        if (!e.committed) auth.sess.set(key, previous);
        return sessionSaveFailure(res, e);
      }
    }
    // A bound sign-out revoked its exact session. Never clear a newer
    // cookie that may have arrived in another tab while this reply waited.
    if (req.headers[sessionHeader] !== undefined) return send(res, 204);
    return send(res, 204, "", undefined, { "set-cookie": sessionCookie("") });
  }
  if (m !== "POST") return fail(res, 405, "method not allowed");
  if (!protection.valid(req)) return fail(res, 403, "invalid CSRF token");
  const text = await readBody(req, res);
  if (text === null || !currentStore(res)) return;
  let b; try { b = JSON.parse(text); } catch { b = null; }
  // `login` is the canonical transport key. The declared account login field
  // is an equivalent spelling, so an email-backed account accepts `email`.
  const login = b && typeof b === "object" ? (b.login ?? b[ACCOUNT.login]) : undefined;
  if (!protection.attempt(req.socket.remoteAddress || "", login)) return send(res, 429, '{"error":"sign-in rate limit"}', undefined, { "retry-after": "60" });
  let row = null;
  if (typeof login === "string") for (const r of accT.rows.values()) if (r[ACCOUNT.login] === login) { row = r; break; }
  const stored = row && auth.pw.get(String(row.id));
  const revision = lastRevocation.get(row);
  const ok = await verifyPassword(b && b.password, stored);
  if (!currentStore(res)) return;
  if (ok === null) return passwordBusy(res);
  // Account writes replace the row object. An edit, even disable followed
  // by re-enable, invalidates a check that started on an earlier revision.
  if (!ok || !row || accT.rows.get(row.id) !== row || lastRevocation.get(row) !== revision ||
      auth.pw.get(String(row.id)) !== stored || !allowed(row))
    return fail(res, 401, "invalid sign-in");
  const tok = crypto.randomBytes(32).toString("hex");
  auth.sess.set(sha(tok), { id: String(row.id), issuedAt: Date.now() });
  try { saveAuth(); } catch (e) {
    if (!e.committed) auth.sess.delete(sha(tok));
    return sessionSaveFailure(res, e);
  }
  send(res, 200, out(accT, row), undefined, { "set-cookie": sessionCookie(tok), "x-csrf-token": protection.issue(req, tok).token });
}

// ---- validation, audit, csv ----
function validate(t, input, old, c, files) {
  if (input === null || typeof input !== "object" || Array.isArray(input)) return { errors: [{ field: "", message: "body must be a JSON object" }] };
  const checked = withUploads(t.ent, input, old, files);
  input = checked.input;
  const { row, errors, bad } = rt.decodeRow(t.ent, enums, input);
  errors.push(...checked.refused);
  const unavailable = [];
  for (const f of t.ent.fields) {
    // The shared decoder deliberately accepts decimal strings for browser
    // form controls. At the HTTP boundary, number fields require JSON number
    // tokens; parseJSON's Raw wrapper preserves exact i64 source lexemes.
    if (["int", "float", "ref"].includes(f.type) && !bad.has(f.name) && !rt.isJSONNumber(input[f.name])) {
      errors.push({ field: f.name, message: f.type === "float" ? "must be a finite JSON number" : "must be a numeric signed 64-bit integer" });
      delete row[f.name]; bad.add(f.name);
    }
    if (f.type === "ref" && !bad.has(f.name)) {
      const target = tables.get(f.ref), linked = target?.rows.get(row[f.name]);
      if (!linked || !canR(c, target, linked))
        unavailable.push({ field: f.name, message: "reference unavailable" });
    }
  }
  errors.push(...rt.evalRules(t.ent, row, bad));
  if (old) row.id = old.id;
  // No key collision or cross-row rule may distinguish a hidden reference
  // from a missing one. A well-formed forbidden proposal still receives 403.
  if (unavailable.length) {
    const forbidden = !errors.length && !canW(c, t, row);
    return { row, errors: errors.concat(unavailable), forbidden };
  }
  errors.push(...rt.keyErrors(rt.keysOf(t.ent, ACCOUNT), row, t.rows, bad));
  errors.push(...rt.stepErrors(t.ent, enums, row, old, bad));
  let pw = null;
  if (t === accT) {
    pw = input.password ?? null;
    if (pw !== null && !validPassword(pw)) errors.push({ field: "password", message: "must be a string of at least 8 bytes" });
    else if (pw === null && !old && !c.setup) errors.push({ field: "password", message: "is required" });
  }
  return { row, errors, pw };
}
function referrer(c, t, id) {
  for (const o of tables.values())
    for (const f of o.ent.fields)
      if (f.type === "ref" && f.ref === t.ent.path)
        for (const r of o.rows.values()) {
          if (r[f.name] !== id || (o === t && r.id === id)) continue;
          if (sealed(o) || !canR(c, o, r)) return "cannot delete: row is referenced";
          return `cannot delete ${t.ent.name} ${id}: referenced by ${o.ent.name} ${r.id} (field ${f.name})`;
        }
  return null;
}
function persistState() {
  // Synchronous publication covers serialization, staging and both flushes.
  // Leave readiness false on either side of the snapshot rename on failure.
  storageReady = false;
  const db = databaseText(), authBytes = authText(), auditBytes = log.map((e) => e.line + "\n").join("");
  if (store) {
    const text = JSON.stringify({ version: 1, db, auth: authBytes, audit: auditBytes, tickets: tickets.snapshot() });
    const next = store.save(generation, text);
    if (next === null) {
      storageReady = true;
      throw Object.assign(new Error("concurrent update"), { conflict: true });
    }
    generation = next;
    storageReady = true;
    return;
  }
  const mirrors = [[dbFile, db], [authFile, authBytes], [auditFile, auditBytes]];
  const stages = storageStages();
  let committed = false;
  try {
    // Check mirror destinations and stage every byte before the publication pivot.
    for (const [file, text] of mirrors) {
      if (fs.existsSync(file) && !fs.statSync(file).isFile()) throw new Error(`not a regular file: ${file}`);
      stages.stage(file, text);
    }
    stages.stage(stateFile, JSON.stringify({ version: 1, db, auth: authBytes, audit: auditBytes }) + "\n");
    stages.publish(stateFile);
    committed = true;
    // The password is authoritative even if a flush or mirror update fails.
    // Deleting the last account must never reopen setup in this process.
    if (auth.pw.size) setupOpen = false;
    syncPublication(stateFile);
    for (const [file] of mirrors) stages.publish(file);
    syncPublication(stateFile);
    storageReady = true;
  } catch (e) { e.committed = committed; throw e; }
  finally {
    stages.discard();
    // Any outcome may have ended a session. Streams check again, later.
    live?.wake();
  }
}
// A failure before publication restores memory. A post-pivot failure is explicit
// committed uncertainty: restart replays the snapshot, with exactly one audit fact.
function commit(res, undo, { old, ...entry }, ticketConflict) {
  // The previous entry can use the last safe integer. Roll back the
  // provisional mutation before publishing anything beyond that point.
  if (!Number.isSafeInteger(seq)) {
    undo();
    fail(res, 503, "audit sequence exhausted");
    return false;
  }
  log.push(entry); seq++;
  try {
    persistState();
    live?.publish(entry.p, entry.id, old);
    return true;
  } catch (e) {
    // Readers already see a committed row, even if its mirrors failed.
    if (e.committed) live?.publish(entry.p, entry.id, old);
    if (!e.committed) {
      log.pop(); seq--; undo();
      if (e.conflict && ticketConflict) ticketConflict();
      else saveFailure(res, e);
      return false;
    }
    send(res, 503, JSON.stringify({ error: "mutation committed; persistence mirror recovery required", committed: true }));
    return false;
  }
}
// History records what was stored, never the contents of an upload.
const auditText = (f, v) => f.type === "upload" ? JSON.stringify(rt.uploadText(v)) : rt.encValue(f, v);
function audit(c, t, id, action, old, now, pwSet) {
  const ch = [];
  for (const f of t.ent.fields) {
    const a = old ? auditText(f, old[f.name]) : "null", b = now ? auditText(f, now[f.name]) : "null";
    if (a !== b) ch.push(`${JSON.stringify(f.name)}:[${a},${b}]`);
  }
  if (pwSet) ch.push('"password":[null,"changed"]');
  const line = `{"seq":${seq},"at":${JSON.stringify(new Date().toISOString())},"by":${c.u ? c.u.id : "null"},"entity":${JSON.stringify(t.ent.path)},"id":${id},"action":"${action}","changes":{${ch.join(",")}}}`;
  return { p: t.ent.path, id, seq, line, old };
}

// ---- row history under a row policy ----
// The inverse of auditText for the current schema, or undefined. Numbers
// must be JSON numbers. An upload label yields a descriptor without bytes.
function auditValue(f, v) {
  if (f.type === "upload") {
    const label = typeof v === "string" && /^(.*) \((0|[1-9]\d{0,6}) bytes, sha256 ([0-9a-f]{64})\)$/s.exec(v);
    if (!label) return undefined;
    v = { name: label[1], size: Number(label[2]), sha256: label[3] };
  } else if (["int", "float", "ref"].includes(f.type) && !rt.isJSONNumber(v)) return undefined;
  return rt.decodeValue(f, enums, v)[0];
}
// Apply one audit entry to the reconstructed row. False means the entry is
// malformed, does not follow from that row, or has another schema's shape.
function replayEntry(t, fields, state, entry, first) {
  const event = rt.parseJSON(entry.line), { at, by, changes } = event;
  const digits = (v) => rt.isJSONNumber(v) ? String(v.source ?? v) : "";
  if (changes === null || typeof changes !== "object" || Array.isArray(changes) || rt.isJSONNumber(changes) ||
      !["seq", "at", "by", "entity", "id", "action", "changes"].every((key) => Object.hasOwn(event, key)) ||
      // Equal counts also rule out duplicate and unknown members.
      jsonMemberCount(entry.line) !== 7 + Object.keys(changes).length ||
      !Number.isSafeInteger(entry.seq) || entry.seq < 1 || digits(event.seq) !== String(entry.seq) ||
      digits(event.id) !== String(entry.id) || event.entity !== entry.p ||
      (by !== null && (!/^[1-9]\d{0,18}$/.test(digits(by)) || BigInt(digits(by)) > 9223372036854775807n)) ||
      typeof at !== "string" || !Number.isFinite(Date.parse(at)) || new Date(at).toISOString() !== at ||
      event.action !== (first ? "create" : "update")) return false;
  for (const [name, pair] of Object.entries(changes)) {
    if (!Array.isArray(pair) || pair.length !== 2) return false;
    if (t === accT && name === "password") {
      // The fixed marker for a password change. It is not row state.
      if (pair[0] !== null || pair[1] !== "changed") return false;
      continue;
    }
    const f = fields.get(name), after = f && auditValue(f, pair[1]);
    if (after === undefined) return false;
    if (first) {
      if (pair[0] !== null) return false;
    } else {
      const before = auditValue(f, pair[0]);
      if (before === undefined) return false;
      const text = auditText(f, before);
      if (text !== auditText(f, state[name]) || text === auditText(f, after)) return false;
    }
    state[name] = after;
  }
  return t.ent.fields.every((f) => Object.hasOwn(state, f.name));
}
// The entries after the last state this caller may not read, in one pass
// over the log. Both sides of an edit must be readable, so a handover stays
// hidden. Return nothing unless the entries rebuild exactly the current row.
function readableHistory(c, t, cur) {
  const fields = new Map(t.ent.fields.map((f) => [f.name, f]));
  const state = Object.assign(Object.create(null), { id: cur.id });
  let shown = [], previous = null, readable = true;
  for (const entry of log) {
    const own = entry.p === t.ent.path && entry.id === cur.id, first = previous === null;
    if (first && !own) continue;
    // Any sequence gap since creation could be a lost handover of this row.
    if (!first && entry.seq !== previous + 1) return [];
    previous = entry.seq;
    if (!own) continue;
    if (!replayEntry(t, fields, state, entry, first)) return [];
    const now = canR(c, t, state);
    if (readable && now) shown.push(entry.line);
    else shown = [];
    readable = now;
  }
  return previous !== null && t.ent.fields.every((f) => auditText(f, state[f.name]) === auditText(f, cur[f.name])) ? shown : [];
}
// Only a policy that reads the row can change its answer between entries.
// Setup, role policies and entities without a policy keep the whole history.
function rowHistory(c, t, cur) {
  if (!c.free && t.ent.canRead && t.ent.canRead.row !== false) return readableHistory(c, t, cur);
  return log.filter((e) => e.p === t.ent.path && e.id === cur.id).map((e) => e.line);
}
// A leading = + - @ tab or CR would run as a spreadsheet formula; prefix it.
const csvCell = (s) => {
  if (/^[=+\-@\t\r]/.test(s) && !/^-?\d+(\.\d+)?([eE][-+]?\d+)?$/.test(s)) s = "'" + s;
  return /[",\r\n]/.test(s) ? '"' + s.replaceAll('"', '""') + '"' : s;
};
const csvText = (f, v) => (f.type === "upload" ? rt.uploadText(v) : v !== null && typeof v === "object" ? "error:" + v.error : f.type === "bool" ? (v ? "true" : "false") : String(v));
function csv(t, rows) {
  const cs = t.ent.computed || [], lines = [["id", ...[...t.ent.fields, ...cs].map((f) => f.name)].map(csvCell).join(",")];
  for (const r of rows) {
    const cv = rt.evalComputed(t.ent, r);
    lines.push([String(r.id), ...t.ent.fields.map((f) => csvText(f, r[f.name])), ...cs.map((f) => csvText(f, cv[f.name]))].map(csvCell).join(","));
  }
  return lines.join("\r\n") + "\r\n";
}
// A full list and its CSV export always select the same readable rows.
function list(req, res, t, c) {
  const query = collectionQuery(req.url, t.ent, "list");
  if (!query) return fail(res, 400, "invalid collection query");
  const selected = [];
  for (const r of t.rows.values()) {
    if (canR(c, t, r) && query.matches(r)) selected.push(r);
  }
  const rows = rt.withCollectionRollups(t.ent, selected, children);
  if (query.csv) return send(res, 200, csv(t, rows), "text/csv; charset=utf-8", { "content-disposition": `attachment; filename="${t.ent.path}.csv"` });
  send(res, 200, "[" + rows.map((r) => encode(t, r)).join(",") + "]");
}

// URLSearchParams repairs malformed escapes and UTF-8. Reject them before
// interpreting any selectors. Node exposes raw request bytes as Latin-1.
function queryPairs(url) {
  const start = url.indexOf("?");
  if (url.includes("#")) return null;
  const decode = (s) => decodeURIComponent(s.replace(/\+/g, " ")
    .replace(/[\x80-\xff]/g, (c) => "%" + c.charCodeAt(0).toString(16)));
  const pairs = [];
  const raw = start < 0 ? "" : url.slice(start + 1);
  for (const pair of raw ? raw.split("&") : []) {
    const eq = pair.indexOf("=");
    if (eq < 1) return null;
    try {
      pairs.push([decode(pair.slice(0, eq)), decode(pair.slice(eq + 1))]);
    } catch { return null; }
  }
  return pairs;
}

function labelPair(t, row) {
  if (sealed(t)) { row = project(t, row); t = { ent: PUBLIC.get(t.ent.path) }; }
  const field = t.ent.label, label = field === "id" ? "#" + row.id : row[field];
  // Only the checked i64 id enters the JSON directly.
  return '{"id":' + row.id + ',"label":' + JSON.stringify(label) + '}';
}

// Validate the complete request before scanning any collection. Selectors
// and actor links need no computed fields, rollups or other stored values.
function labels(req, res, c) {
  const pairs = queryPairs(req.url);
  const selected = new Set();
  const invalid = () => fail(res, 400, "invalid label query");
  if (!pairs?.length) return invalid();
  for (const [key, path] of pairs) {
    if (key !== "entity" || !tables.has(path) || selected.has(path)) return invalid();
    selected.add(path);
  }
  const groups = [];
  for (const path of selected) {
    const t = tables.get(path), rows = [];
    for (const row of t.rows.values()) if (canR(c, t, row)) rows.push(labelPair(t, row));
    groups.push('{"entity":' + JSON.stringify(path) + ',"labels":[' + rows.join(",") + ']}');
  }
  return send(res, 200, "[" + groups.join(",") + "]");
}

// One pass per referencing table, including the parent table itself.
// Keep a group for every field even when no readable child matches.
function reverseLinks(res, parent, id, c, limit) {
  const groups = [];
  for (const [path, t] of tables) {
    if (sealed(t)) continue; // even the field name would be private
    const fields = t.ent.fields.filter((f) => f.type === "ref" && f.ref === parent.ent.path)
      .map((f) => ({ name: f.name, total: 0, labels: [] }));
    if (!fields.length) continue;
    for (const row of t.rows.values()) {
      if (!canR(c, t, row)) continue;
      let pair;
      for (const group of fields) {
        if (row[group.name] !== id) continue;
        group.total++;
        // Counts stay exact after the preview fills. Avoid reading or
        // encoding any further labels, including all of them at limit=0.
        if (limit === undefined || group.total <= limit) group.labels.push(pair ??= labelPair(t, row));
      }
    }
    for (const { name, total, labels } of fields) {
      const count = limit === undefined ? "" : ',"total":' + total;
      groups.push('{"entity":' + JSON.stringify(path) + ',"field":' + JSON.stringify(name) + count + ',"labels":[' + labels.join(",") + ']}');
    }
  }
  return send(res, 200, "[" + groups.join(",") + "]");
}

// Both cursors and stored references use positive signed 64-bit IDs.
// Bound the spelling before conversion and keep all 64 bits for matching.
function queryId(value) {
  if (!/^[1-9]\d{0,18}$/.test(value) || (value.length === 19 && value > "9223372036854775807")) return null;
  return BigInt(value);
}

function collectionQuery(url, ent, mode) {
  const pairs = queryPairs(url);
  if (!pairs) return null;
  const seen = new Set(), filters = new Map();
  let limit, after = 0n, q = "", csv = false, number, sort, computed, direction = 1;
  for (const [key, value] of pairs) {
    if (seen.has(key)) return null;
    seen.add(key);
    if (mode === "window" && key === "page") {
      if (!/^[1-9][0-9]{0,9}$/.test(value) || Number(value) > 2147483647) return null;
      number = Number(value);
    } else if (mode === "window" && key === "labels") {
      if (value !== "page") return null;
    } else if (mode === "window" && key === "sort") {
      computed = ent.computed?.find((f) => f.name === value);
      if (!computed && value !== "id" && !ent.fields.some((f) => f.name === value)) return null;
      sort = value;
    } else if (mode === "window" && key === "dir") {
      if (value !== "asc" && value !== "desc") return null;
      direction = value === "desc" ? -1 : 1;
    } else if (mode === "page" && key === "limit") {
      if (!/^(?:[1-9]\d?|100)$/.test(value)) return null;
      limit = Number(value);
    } else if (mode === "page" && key === "after") {
      after = queryId(value);
      if (after === null) return null;
    } else if (key === "q") {
      q = value.toLowerCase();
    } else if (mode === "list" && key === "format" && value === "csv") {
      csv = true;
    } else {
      // Bare filters have legacy enum semantics only. An explicit filter
      // must name a stored field and carry a canonical value of its type.
      const explicit = key.startsWith("filter.");
      if (mode !== "list" && !explicit) return null;
      const name = explicit ? key.slice(7) : key;
      const field = ent.fields.find((f) => f.name === name);
      if (explicit && field?.type === "ref") {
        const id = queryId(value);
        if (id === null) return null;
        filters.set(name, id);
      } else if (explicit && field?.type === "bool") {
        if (value !== "true" && value !== "false") return null;
        filters.set(name, value === "true");
      } else if (field?.type === "enum") {
        if (filters.has(name) || (explicit && !enums[field.enum].includes(value))) return null;
        filters.set(name, value);
      } else if (explicit) return null;
    }
  }
  if (mode === "page" && limit === undefined) return null;
  if (mode === "window" && (number === undefined || (seen.has("dir") && !sort))) return null;
  const strings = ent.fields.filter((f) => f.type === "string");
  const matches = (row) => {
    if (q && !strings.some((f) => row[f.name].toLowerCase().includes(q))) return false;
    for (const [name, value] of filters) if (value !== "" && row[name] !== value) return false;
    return true;
  };
  return { limit, after, csv, matches, number, sort, computed, direction, pageLabels: seen.has("labels") };
}

// Match the browser's typed column order. All failed computed values tie,
// after successful values ascending and before them descending.
function compareColumn(a, b) {
  const failedA = a !== null && typeof a === "object", failedB = b !== null && typeof b === "object";
  return failedA || failedB ? failedA - failedB : a < b ? -1 : a > b ? 1 : 0;
}

// Only rows in the first page * size positions can reach the requested
// window. Keep the worst retained row at the root of a max-heap. Collection
// order breaks ties even for descending keys and unordered restored IDs.
function sortedPrefix(limit, direction) {
  const heap = [];
  let reverse = true, built = false;
  const order = (a, b) => direction * compareColumn(a.key, b.key) || a.index - b.index;
  function sink(i, entry) {
    for (let child = 2 * i + 1; child < heap.length; child = 2 * i + 1) {
      if (child + 1 < heap.length && order(heap[child], heap[child + 1]) < 0) child++;
      if (order(entry, heap[child]) >= 0) break;
      heap[i] = heap[child];
      i = child;
    }
    heap[i] = entry;
  }
  return {
    add(row, index, key) {
      // Newest-first IDs often arrive in strict reverse order. Then the
      // oldest slot is always worst. Even one tie ends this shortcut.
      if (reverse && index && direction * compareColumn(key, heap[(index - 1) % limit].key) >= 0)
        reverse = false;
      if (index < limit) {
        heap.push({ row, index, key });
        return;
      }
      if (reverse) {
        const oldest = heap[index % limit];
        oldest.row = row;
        oldest.key = key;
        oldest.index = index;
        return;
      }
      // Build only on overflow. A huge page number never sizes an allocation.
      if (!built) {
        for (let i = Math.floor(limit / 2) - 1; i >= 0; i--) sink(i, heap[i]);
        built = true;
      }
      // A new tie always follows the retained row.
      if (direction * compareColumn(key, heap[0].key) >= 0) return;
      const entry = heap[0];
      entry.row = row;
      entry.key = key;
      entry.index = index;
      sink(0, entry);
    },
    window(start) {
      return heap.sort(order).slice(start).map((entry) => entry.row);
    },
  };
}

// Resolve only displayed IDs on the final page. A readable parent does
// not confer read permission on a referenced row, including a self-link.
function windowLabels(ent, rows, c) {
  const targets = rt.windowTargets(entities, rt.windowReferences(ent), rows);
  const groups = targets.map(({ entity, ids }) => {
    const t = tables.get(entity.path), pairs = [];
    for (const id of ids.keys()) {
      const row = t.rows.get(id);
      if (row && canR(c, t, row)) pairs.push(labelPair(t, row));
    }
    return '{"entity":' + JSON.stringify(entity.path) + ',"labels":[' + pairs.join(",") + ']}';
  });
  return ',"labels":[' + groups.join(",") + ']';
}

function listWindow(req, res, t, c) {
  if (req.method !== "GET") return fail(res, 405, "method not allowed");
  const query = collectionQuery(req.url, t.ent, "window");
  if (!query) return fail(res, 400, "invalid window query");
  const { number, sort, computed, direction } = query, size = 25;
  // A rollup sort needs all matching parent IDs before reducing children.
  // Defer those keys, then use the same bounded selector as row-local keys.
  const deferred = computed && t.ent.rollups?.length;
  const prefix = sort && (computed || number * size < t.rows.size) && sortedPrefix(number * size, direction);
  let total = 0, rows = [];
  for (const row of t.rows.values()) {
    if (!canR(c, t, row) || !query.matches(row)) continue;
    if (deferred || (sort && !prefix)) rows.push(row);
    else if (prefix) prefix.add(row, total, computed ? rt.computedValue(computed, row) : row[sort]);
    else if (total < number * size) {
      // Keep only the latest nonempty block up through the requested
      // page. This is also the clamped last page if the request overshot.
      if (total % size === 0) rows.length = 0;
      rows.push(row);
    }
    total++;
  }
  const page = Math.min(number, Math.max(1, Math.ceil(total / size)));
  if (deferred && total) {
    const project = rt.rollupProjector(t.ent, rows, children);
    for (let i = 0; i < total; i++) {
      const row = project(rows[i]);
      prefix.add(row, i, rt.computedValue(computed, row));
    }
  }
  if (prefix) rows = prefix.window((page - 1) * size);
  else if (sort) {
    // All stored keys fit. Reverse the comparison, never the tied rows.
    rows.sort((a, b) => direction * compareColumn(a[sort], b[sort]));
    rows = rows.slice((page - 1) * size, page * size);
  }
  if (!computed) rows = rt.withCollectionRollups(t.ent, rows, children);
  const labels = query.pageLabels ? windowLabels(t.ent, rows, c) : "";
  return send(res, 200, '{"page":' + page + ',"total":' + total + ',"rows":[' + rows.map((r) => encode(t, r)).join(",") + "]" + labels + "}");
}

function page(req, res, t, c) {
  if (req.method !== "GET") return fail(res, 405, "method not allowed");
  const query = collectionQuery(req.url, t.ent, "page");
  if (!query) return fail(res, 400, "invalid page query");
  const { limit, after } = query;
  const selected = [];
  for (const r of t.rows.values()) {
    // A row after our authorized lookahead cannot enter this page, even
    // if later iterations insert lower IDs from an unordered snapshot.
    if (r.id <= after || (selected.length > limit && r.id >= selected[limit].id)) continue;
    if (!canR(c, t, r) || !query.matches(r)) continue;
    // Map order can change on restore or rollback. Keep the smallest
    // limit + 1 matching IDs, evicting before inserting even in reverse order.
    if (selected.length > limit) selected.pop();
    let at = selected.length;
    while (at && selected[at - 1].id > r.id) at--;
    selected.splice(at, 0, r);
  }
  const more = selected.length > limit;
  if (more) selected.pop();
  const next = more ? selected[limit - 1].id.toString() : "null";
  const rows = rt.withCollectionRollups(t.ent, selected, children);
  return send(res, 200, '{"rows":[' + rows.map((r) => encode(t, r)).join(",") + '],"next_after":' + next + "}");
}

// A projected row's digest covers only what its reader received. A digest of
// the stored row would let that reader test guesses about hidden fields.
const rowTag = (t, row) => sha(sealed(t)
  ? rt.rowMatchInput(PUBLIC.get(t.ent.path), project(t, row)) : rt.rowMatchInput(t.ent, row));

// A verified GET exposes only the view. Bind its opaque guard to the
// caller and deployment so hidden values cannot be guessed offline.
const verifiedTag = (t, row, name, actor) => crypto.createHmac("sha256", sessionSecret)
  .update(JSON.stringify(["semaprax.webapp.verified-row.v1", S.projectionDigest, name,
    String(actor), t.ent.path, String(row.id), rowTag(t, row)])).digest("hex");

// This precondition grants no access. Check it only against a
// readable, writable row, after the last await preceding the mutation.
function rowChanged(req, res, t, cur, required = false, verifier = null, actor = null) {
  const match = req.headers["x-semaprax-if-row"];
  if (match === undefined ? !required : match === (verifier
    ? verifiedTag(t, cur, verifier, actor) : rowTag(t, cur))) return false;
  fail(res, 412, "This row changed. Reload to review the latest values before trying again.");
  return true;
}

// Actions and account initialization take a flat object. JSON.parse merges duplicate
// keys, including differently escaped spellings. Count the original member
// separators outside strings as well as checking every decoded name and type.
function flatObject(text, count) {
  if (jsonMemberCount(text) !== count) return null;
  let input;
  try { input = rt.parseJSON(text); } catch { return null; }
  if (!input || typeof input !== "object" || Array.isArray(input) ||
      Object.keys(input).length !== count) return null;
  return input;
}
function actionInputs(fields, text) {
  const input = flatObject(text, fields.length);
  if (!input) return null;
  for (const f of fields) {
    if (!Object.hasOwn(input, f.name)) return null;
    if ((f.type === "int" || f.type === "float") && !rt.isJSONNumber(input[f.name])) return null;
  }
  const { row, errors } = rt.decodeRow({ fields }, enums, input);
  return errors.length ? null : row;
}

// Only declaredRoute supplies `routed`, after matching a checked POST path.
async function api(req, res, parts, c, routed = null) {
  const t = tables.get(parts[0]);
  if (!t) return fail(res, 404, "unknown entity");
  const hidden = sealed(t);
  if (hidden && !routed) return projectedRead(req, res, t, c, parts);
  if (parts.length === 2 && parts[1] === "page") return page(req, res, t, c);
  if (parts.length === 2 && parts[1] === "window") return listWindow(req, res, t, c);
  // The /once path is distinct so an old deployment cannot treat a
  // ticketed client request as a plain collection create.
  const once = parts.length === 2 && parts[1] === "once" && req.url === "/api/" + parts.join("/");
  const m = req.method, hasId = !once && parts.length >= 2, hist = parts[2] === "history";
  const ticket = req.headers[ticketHeader], csrf = req.headers["x-csrf-token"];
  const rejectTicket = () => send(res, 409, '{"createTicketRejected":true}');
  const links = parts.length === 3 && parts[2] === "links";
  // Only a declared verb at the canonical endpoint is a mutation. Never
  // route an unknown action through the ordinary update or delete handlers.
  // A distinct path prevents an older server from accepting a guarded
  // request as an unconditional action if it ignores the row header.
  // Every server with declared routes honors the header on a declared path.
  // Such an application has no automatic action path, guarded or not.
  const guarded = routed ? req.headers["x-semaprax-if-row"] !== undefined : parts.length === 5 && parts[4] === "guarded";
  const action = (parts.length === 4 || guarded) && parts[2] === "actions" && t !== accT &&
    (routed || (!ROUTES.length && req.url === "/api/" + parts.join("/"))) && t.ent.actions?.find((a) => a.name === parts[3]);
  const download = parts.length === 4 && parts[2] === "uploads" && req.url === "/api/" + parts.join("/") &&
    uploadFields(t.ent).find((f) => f.name === parts[3]);
  if ((parts.length > 3 && !action && !download) || (parts.length === 3 && !hist && !links) || (hasId && !/^[1-9]\d{0,18}$/.test(parts[1]))) return fail(res, 404, "not found");
  const id = hasId ? BigInt(parts[1]) : null;
  let linkLimit;
  if (links) {
    const path = "/api/" + parts.join("/");
    if (id > 9223372036854775807n || req.url.split("?", 1)[0] !== path) return fail(res, 404, "not found");
    if (req.url !== path) {
      const match = /^\?limit=([0-9]|1[0-9]|2[0-5])$/.exec(req.url.slice(path.length));
      if (!match) return fail(res, 400, "invalid links query");
      linkLimit = Number(match[1]);
    }
  }
  let cur = hasId ? t.rows.get(id) : null;
  if (cur && !canR(c, t, cur)) cur = undefined; // unreadable rows are absent
  if (!hasId) {
    if (!once && m === "GET") return list(req, res, t, c);
    if (m !== "POST" && m !== "GET") return fail(res, 405, "method not allowed");
    if (!canNew(c, t)) return fail(res, 403, `not allowed to create ${t.ent.name}`);
    if ((once || REQUIRE_CREATE_TICKET) && ticket === undefined) return fail(res, 428, "Supply X-Semaprax-Create-Ticket.");
    if (m === "GET") {
      // Only the canonical /once path reaches this branch. Publication
      // and rollback are synchronous, so no provisional spend is visible.
      const committed = tickets.committed(ticket, t.ent.path, protection.current(req));
      if (committed === null) return rejectTicket();
      return send(res, 200, JSON.stringify({ committed }));
    }
    if (ticket !== undefined && !tickets.valid(ticket, t.ent.path, csrf)) return rejectTicket();
  } else {
    if (action ? m !== "POST" : m !== "GET" && (hist || links || download || (m !== "PUT" && m !== "DELETE"))) return fail(res, 405, "method not allowed");
    if (!cur) return fail(res, 404, `${t.ent.name} ${id} not found`);
    if (links) return reverseLinks(res, t, id, c, linkLimit);
    if (download) {
      // Never render client bytes in this origin or trust a claimed type.
      const { name, bytes } = cur[download.name];
      const encoded = encodeURIComponent(name).replace(/['()*]/g, (ch) => "%" + ch.charCodeAt(0).toString(16).toUpperCase());
      return send(res, 200, bytes, "application/octet-stream", { "content-length": bytes.length,
        "content-security-policy": "sandbox; default-src 'none'", "content-disposition": `attachment; filename*=UTF-8''${encoded}` });
    }
    if (hist) return send(res, 200, "[" + rowHistory(c, t, cur).join(",") + "]");
    if (m === "GET") return send(res, 200, out(t, cur), undefined, { "X-Semaprax-Row": rowTag(t, cur) });
    if (!(m === "DELETE" ? canD : canW)(c, t, cur)) return fail(res, 403, `not allowed to ${m === "DELETE" ? "delete" : "update"} this ${t.ent.name}`);
    // Decide only after read, write and deletion authority. A header cannot turn an
    // ordinary action URL into a guarded one. Keep the final digest check
    // after any asynchronous body read or credential work.
    if (REQUIRE_ROW_GUARDS && !guarded && (action || req.headers["x-semaprax-if-row"] === undefined))
      return fail(res, 428, action && !routed ? "Use the guarded action path with X-Semaprax-If-Row." :
        "Read the current row and supply X-Semaprax-If-Row.");
    if (m === "DELETE") {
      if (rowChanged(req, res, t, cur)) return;
      const constraints = liveConstraintErrors(tables, { path: t.ent.path, id, row: null });
      if (constraints.length) return verrs(res, constraints);
      const why = referrer(c, t, id);
      if (why) return fail(res, 409, why);
      // A delete followed by reinsertion would change iteration order.
      if (!Number.isSafeInteger(seq)) return fail(res, 503, "audit sequence exhausted");
      const key = String(id), pw = t === accT ? auth.pw.get(key) : undefined;
      const restore = t === accT ? revokeSessions(key) : null;
      t.rows.delete(id);
      if (t === accT) auth.pw.delete(key);
      if (!commit(res, () => {
        t.rows.set(id, cur);
        if (pw !== undefined) auth.pw.set(key, pw);
        restore?.();
      }, audit(c, t, id, "delete", cur, null))) return;
      return send(res, 204);
    }
  }
  const actor = c.u?.id;
  // Applications without upload fields never leave the JSON path.
  const declared = action ? [] : uploadFields(t.ent);
  let text, files;
  if (declared.length && isMultipart(req.headers["content-type"])) {
    if (!ALLOW_UPLOADS) return refuseUpload(req, res, { status: 403, message: "uploads require --allow-uploads" });
    // An upload is always one ticketed create or one guarded replacement.
    if (!hasId && ticket === undefined) return refuseUpload(req, res, { status: 428, message: "Supply X-Semaprax-Create-Ticket." });
    if (hasId && req.headers["x-semaprax-if-row"] === undefined) return refuseUpload(req, res, { status: 428, message: "Read the current row and supply X-Semaprax-If-Row." });
    const body = await readUpload(req, new Map(declared.map((f) => [f.name, Number(f.max)])), (error) => refuseUpload(req, res, error));
    if (!body) return;
    ({ text, files } = body);
  } else text = await readBody(req, res);
  if (text === null || !currentStore(res)) return;
  let input;
  if (!action) {
    try { input = rt.parseJSON(text); } catch { return verrs(res, [{ field: "", message: "body is not valid JSON" }]); }
  }
  // Check before spending a password slot and again after any asynchronous
  // work. The last proposal and its publication must stay synchronous.
  // Rule text, field names and even the kind of failure can describe a
  // hidden field. A projected entity gives one answer for all of them.
  const unavailable = () => fail(res, 400, "action unavailable");
  function propose() {
    const verifier = routed && verifierOf(routed);
    const c = verifier ? verifiedCaller(req, res, verifier) : who(req);
    if (verifier) {
      if (!c) return;
      if (actor !== c.u.id) return unverified(res);
    } else if (!c || !matchesSession(req, c) || actor !== c.u?.id) return fail(res, 401, "sign in required");
    const cur = hasId ? t.rows.get(id) : null;
    if (!hasId && !canNew(c, t)) return fail(res, 403, `not allowed to create ${t.ent.name}`);
    if (!hasId && ticket !== undefined && !tickets.valid(ticket, t.ent.path, csrf)) return rejectTicket();
    if (hasId && (!cur || !canR(c, t, cur))) return fail(res, 404, `${t.ent.name} ${id} not found`);
    if (hasId && !canW(c, t, cur)) return fail(res, 403, `not allowed to update this ${t.ent.name}`);
    if ((m === "PUT" || guarded) && rowChanged(req, res, t, cur, guarded, verifier, actor)) return;
    if (action) {
      let args;
      if (action.inputs?.length) {
        args = actionInputs(action.inputs, text);
        if (!args) return fail(res, 400, "invalid action inputs");
      } else if (!/^[ \t\r\n]*\{[ \t\r\n]*\}[ \t\r\n]*$/.test(text)) return fail(res, 400, "action requires an empty object");
      // Run once on the current row. Re-enter the ordinary PUT decoder with
      // exact i64 tokens, keeping the same proposal size and validation rules.
      try {
        const proposed = rt.toJSON(t.ent, action.apply(cur, args));
        if (Buffer.byteLength(proposed) > LIMIT) return hidden ? unavailable() : fail(res, 413, "action result exceeds 1 MiB");
        input = rt.parseJSON(proposed);
      } catch { return unavailable(); }
    }
    const { row, errors, pw, forbidden } = validate(t, input, cur, c, files);
    if (hidden && (forbidden || errors.length)) return unavailable();
    if (forbidden) return fail(res, 403, `not allowed to ${hasId ? "update" : "create"} this ${t.ent.name}`);
    if (errors.length) return verrs(res, errors);
    if (files?.size && storedUploadBytes(cur) + declared.reduce((sum, f) => sum + row[f.name].size, 0) > STORED_LIMIT)
      return fail(res, 507, "stored uploads exceed 16 MiB");
    // Compare decoded scalar values against the live row after reading the
    // body. Only a declared action can supply a replacement for a locked field.
    if (!action) {
      for (const field of t.ent.defaults || []) {
        if (field.locked && row[field.name] !== (cur ? cur[field.name] : field.value))
          errors.push({ field: field.name, message: "must keep the locked value" });
      }
      if (errors.length) return verrs(res, errors);
    }
    if (!hasId && t.next > 9223372036854775807n) return fail(res, 507, "entity id space exhausted");
    row.id = hasId ? id : t.next;
    const constraints = liveConstraintErrors(tables, { path: t.ent.path, id: row.id, row });
    if (hidden) {
      // The reply is the projected result, so settle before committing that
      // this caller may read the new row and that its view evaluates.
      if (constraints.length || !canW(c, t, row) || !canR(c, t, row)) return unavailable();
      try { project(t, row); } catch { return unavailable(); }
    }
    if (constraints.length) return verrs(res, constraints);
    if (!canW(c, t, row)) return fail(res, 403, `not allowed to ${hasId ? "update" : "create"} this ${t.ent.name}`);
    return { c, cur, row, pw };
  }
  let candidate = propose();
  if (!candidate) return;
  let prepared;
  if (candidate.pw !== null) {
    prepared = await preparePassword(candidate.pw);
    if (!currentStore(res)) return;
    if (prepared === null) return passwordBusy(res);
    const previous = candidate;
    candidate = propose();
    if (!candidate) return;
    // The public row tag intentionally excludes password changes.
    if (candidate.cur !== previous.cur) return fail(res, 409, "account changed; reload before saving");
  }
  ({ c, cur } = candidate);
  const { row, pw } = candidate;
  // The last check and publication share a synchronous section. Roll
  // back only if commit also rolls back the authoritative row.
  let undoTicket;
  if (!hasId && ticket !== undefined) {
    undoTicket = tickets.consume(ticket, t.ent.path, csrf);
    if (undoTicket === "rejected") return rejectTicket();
    if (undoTicket === "busy") return fail(res, 503, "Create ticket capacity reached.");
  }
  const key = String(row.id), oldPw = auth.pw.get(key);
  if (pw !== null) auth.pw.set(key, prepared);
  const restore = hasId && t === accT && (pw !== null || !allowed(row)) ? revokeSessions(key) : null;
  const undoPw = () => {
    restore?.();
    if (pw === null) return;
    if (oldPw === undefined) auth.pw.delete(key); else auth.pw.set(key, oldPw);
  };
  if (hasId) {
    t.rows.set(id, row);
    if (!commit(res, () => { t.rows.set(id, cur); undoPw(); }, audit(c, t, id, "update", cur, row, pw !== null))) return;
    return send(res, 200, out(t, row));
  }
  t.next += 1n; t.rows.set(row.id, row);
  if (!commit(res, () => { t.rows.delete(row.id); t.next = row.id; undoPw(); undoTicket?.(); }, audit(c, t, row.id, "create", null, row, pw !== null),
    ticket === undefined ? undefined : rejectTicket)) return;
  send(res, 201, out(t, row), undefined, { location: `/api/${t.ent.path}/${row.id}` });
}
// One read-policy pass per entity, in stored order. In particular a later
// negative value must not cancel an earlier checked sum overflow.
function dashboardTile(t, c) {
  const { dashboard, fields } = sealed(t) ? PUBLIC.get(t.ent.path) : t.ent;
  if (!dashboard) {
    const names = fields.filter((f) => f.type === "enum");
    const counts = Object.fromEntries(names.map((f) =>
      [f.name, Object.fromEntries(enums[f.enum].map((value) => [value, 0n]))]));
    let count = 0n;
    for (const row of t.rows.values()) {
      if (!canR(c, t, row)) continue;
      count = rt.add(count, 1n);
      for (const { name } of names) {
        const key = row[name];
        counts[name][key] = rt.add(counts[name][key], 1n);
      }
    }
    return { count, enums: counts };
  }
  const inputs = Object.fromEntries(dashboard.inputs.map(({ name }) => [name, 0n]));
  try {
    for (const row of t.rows.values()) {
      if (!canR(c, t, row)) continue;
      for (const { name, kind, field, value } of dashboard.inputs) {
        switch (kind) {
          case "bool": if (row[field] === true) inputs[name] = rt.add(inputs[name], 1n); break;
          case "case": if (row[field] === value) inputs[name] = rt.add(inputs[name], 1n); break;
          case "count": inputs[name] = rt.add(inputs[name], 1n); break;
          case "sum": inputs[name] = rt.add(inputs[name], row[field]); break;
          default: throw new Error("invalid dashboard input");
        }
      }
    }
    return { inputs };
  } catch (e) {
    if (e instanceof rt.Trap && e.code === "overflow") return { error: "overflow" };
    throw e;
  }
}

function dashboardJSON(c) {
  const tiles = Object.create(null);
  for (const [path, t] of tables) tiles[path] = dashboardTile(t, c);
  return JSON.stringify(tiles, (_, v) => typeof v === "bigint" ? String(v) : v);
}

// The shared view fixes all element and attribute names. Only the local
// element builder can supply markup. Strings from the app are always text.
function dashboardPage(template, c) {
  const escape = value => String(value).replaceAll("&", "&amp;").replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;").replaceAll('"', "&quot;").replaceAll("\r", "&#13;");
  const markup = new WeakMap();
  const element = (tag, attrs, ...children) => {
    const attributes = Object.entries(attrs).map(([k, v]) => ` ${k}="${escape(v)}"`).join("");
    const body = children.flat(9).filter(v => v != null && v !== false)
      .map(v => markup.get(v) ?? escape(v)).join("");
    const node = {};
    markup.set(node, `<${tag}${attributes}>${body}</${tag}>`);
    return node;
  };
  const payload = dashboardJSON(c);
  const tiles = rt.dashboardData(rt.parseJSON(payload), S);
  const view = rt.dashboardView(element, S, tiles);
  const content = `<main id="main" data-dashboard="${escape(payload)}" data-source="${escape(S.sourceDigest)}" data-projection="${escape(S.projectionDigest)}">${markup.get(view)}</main>`;
  const html = template.toString("utf8").replace("<title>App</title>", () => `<title>${escape(app.title)}</title>`)
    .replace('<main id="main"><p>Loading…</p></main>', () => content);
  return Buffer.from(html);
}

// Permissions depend only on a row and the caller's account row. Binding
// both the session and that account's values makes a role change end a
// stream, and makes its old cursors unusable, before another row is sent.
const liveScope = (req, c) => binding(req, c) + (c.u ? ":" + rowTag(accT, c.u) : ":setup");
function openLive(req, res, c) {
  if (req.url !== "/api/~live" || !entities.some((ent) => ent.live)) return fail(res, 404, "not found");
  if (req.method !== "GET") return send(res, 405, "", undefined, { allow: "GET" });
  if (!live) return fail(res, 403, "live updates require --live-updates");
  // A stream outlives its request, so the displayed session is mandatory.
  if (!c.u || req.headers[sessionHeader] === undefined) return fail(res, 401, "sign in required");
  if (live.open(req, res, { c, scope: liveScope(req, c) }))
    return send(res, 503, '{"error":"too many live streams"}', undefined, { "retry-after": "5" });
}
if (LIVE_UPDATES && !INIT) live = createLive({
  tables, canRead: canR, encode: out,
  access(req) {
    const c = who(req);
    return c?.u && matchesSession(req, c) ? { c, scope: liveScope(req, c) } : null;
  },
});

// Check deployment preconditions before issuing a CSRF seed,
// accepting credentials or dispatching an action. Node joins duplicate
// custom headers with a comma, which cannot match the generated digest.
function currentDeployment(req, res, readiness = false) {
  const source = req.headers["x-semaprax-source"];
  const projection = req.headers["x-semaprax-projection"];
  if ((source === undefined || source === S.sourceDigest) &&
      (projection === undefined ? !REQUIRE_PROJECTION || readiness : projection === S.projectionDigest)) return true;
  send(res, 412, JSON.stringify({ error: "Application changed. Reload this page." }),
    undefined, { "x-semaprax-source-mismatch": "1" });
  return false;
}

async function route(req, res, p) {
  const readiness = p.length === 1 && p[0] === "~ready";
  if (!currentDeployment(req, res, readiness)) return;
  if (REQUIRE_CREATE_TICKET && req.method === "GET") res.setHeader("X-Semaprax-Require-Create-Ticket", "1");
  if (REQUIRE_ROW_GUARDS && req.method === "GET") res.setHeader("X-Semaprax-Require-Row", "1");
  if (readiness) {
    if (req.method !== "GET" && req.method !== "HEAD")
      return send(res, 405, "", undefined, { allow: "GET, HEAD" });
    return send(res, storageReady ? 204 : 503);
  }
  if (!currentStore(res)) return;
  if (p.length === 2 && p[0] === "session" && p[1] === "csrf" && req.method === "GET") {
    const csrf = protection.issue(req);
    const entity = req.headers["x-semaprax-create-for"];
    if (entity !== undefined) {
      if (!tables.has(entity) || tables.get(entity).ent.projected) return fail(res, 400, "Invalid create entity.");
      try { res.setHeader(ticketHeader, tickets.issue(entity, csrf.token)); }
      catch { return fail(res, 503, "create tickets unavailable"); }
    }
    return send(res, 200, JSON.stringify({ token: csrf.token }), undefined, { "set-cookie": csrf.cookie });
  }
  if (req.headers[ticketHeader] !== undefined) {
    const once = p.length === 2 && p[1] === "once";
    const allowed = (req.method === "POST" && (p.length === 1 || once)) ||
      (req.method === "GET" && once);
    if (!allowed || !tables.has(p[0]) || tables.get(p[0]).ent.projected || req.url !== "/api/" + p.join("/"))
      return fail(res, 400, "Create ticket requires a create or its status check.");
  }
  if (ACCOUNT && p.length === 2 && p[0] === "session" && p[1] === "password") return changePassword(req, res);
  if (ACCOUNT && p.length === 2 && p[0] === "session" && (p[1] === "all" || p[1] === "others")) return accountSessions(req, res);
  if (ACCOUNT && p.length === 1 && p[0] === "session") return session(req, res);
  const c = who(req);
  if (!c) return fail(res, 401, "sign in required");
  if (!["GET", "HEAD"].includes(req.method) && !protection.valid(req)) return fail(res, 403, "invalid CSRF token");
  if (!matchesSession(req, c)) return fail(res, 401, "sign in required");
  if (p.length === 1 && p[0] === "~live") return openLive(req, res, c);
  // Every GET below reads synchronously. Following this position cannot
  // miss a change committed after the response was built.
  if (live && req.method === "GET") res.setHeader("X-Semaprax-Live", live.cursor(liveScope(req, c)));
  if (p.length === 1 && p[0] === "~labels") {
    if (req.method !== "GET") return fail(res, 405, "method not allowed");
    return labels(req, res, c);
  }
  if (p.length === 1 && p[0] === "~dashboard") {
    if (req.method !== "GET") return fail(res, 405, "method not allowed");
    return send(res, 200, dashboardJSON(c));
  }
  if (p.length === 1 && p[0] === "audit" && !tables.has("audit")) {
    if (req.method !== "GET") return fail(res, 405, "method not allowed");
    if (!canAudit(c)) return fail(res, 403, "not allowed to read the audit log");
    return send(res, 200, "[" + log.filter(auditable).map((e) => e.line).join(",") + "]");
  }
  return api(req, res, p, c);
}

// One offline operator action under the ordinary writer claim. Never
// project input, validation details or parse errors back into deployment logs.
async function initializeAccount() {
  const chunks = [];
  let size = 0;
  for await (const chunk of process.stdin) {
    size += chunk.length;
    if (size > LIMIT) return false;
    chunks.push(chunk);
  }
  const text = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(Buffer.concat(chunks));
  const input = flatObject(text, accT.ent.fields.length + 1);
  if (!input || !Object.hasOwn(input, "password")) return false;
  const operator = { u: null, free: true };
  const { row, errors, pw } = validate(accT, input, null, operator);
  if (errors.length || pw === null) return false;
  row.id = accT.next;
  if (!allowed(row) || liveConstraintErrors(tables, { path: accT.ent.path, id: row.id, row }).length) return false;

  // The directory was empty. Exit on either outcome, with no live state
  // to roll back. Only the atomic snapshot can make this account durable.
  auth.pw.set(String(row.id), hashPw(pw));
  accT.rows.set(row.id, row);
  accT.next++;
  log.push(audit(operator, accT, row.id, "create", null, row, true));
  await initializeStore();
  return true;
}
async function initializeStore() {
  if (SHARED) {
    await openStore(true);
    tickets = createTickets({ sharedSecret });
  }
  persistState();
}
if (INIT) {
  try {
    if (EMPTY) {
      await initializeStore();
      console.log("shared storage initialized");
      process.exit(0);
    }
    if (await initializeAccount()) {
      console.log("first account created");
      process.exit(0);
    }
    console.error("expected a valid, sign-in eligible first account and password on stdin");
  } catch (error) {
    console.error(error?.committed
      ? "account committed; restart to repair persistence mirrors"
      : "account initialization failed");
  }
  process.exit(1);
}

// A disconnected peer can leave a password derivation in flight. Conversely,
// returning from a handler does not mean its response has left the server.
// Keep the writer claim until both have settled and the listener has closed.
let drainTimer, closed = false, handlers = 0, responses = 0;
function checkDrain() {
  if (!drainTimer) return;
  // Once all sockets are gone even a queued pipelined response whose
  // peer vanished before socket assignment cannot have pending output.
  if (closed && !handlers) process.exit(0);
  if (!closed && !responses) server.closeIdleConnections();
}
function closeListener() {
  server.close(() => { closed = true; checkDrain(); });
  console.error("server draining");
}
function shutdown() {
  if (drainTimer || process.exitCode) return;
  drainTimer = setTimeout(() => {
    console.error("server shutdown timed out");
    process.exit(1);
  }, 10000);
  // Open streams would otherwise hold the listener until the timeout.
  live?.close();
  // A hostname lookup can still be pending. In that case the listening
  // callback closes the server, or listenError reports the startup failure.
  if (server.listening) closeListener();
}
// Only fixed public assets may share a compressed response. Never put
// request data, generated schemas or API responses in the compression path.
const compressible = new Set(["app.js", "runtime.js", "style.css"]);
const gzipBytes = promisify(gzip);
const brotliBytes = promisify(brotliCompress);
const compressed = new Map();
function compressedAsset(name, bytes, encoding) {
  let asset = compressed.get(name);
  if (!asset?.bytes.equals(bytes)) {
    asset = { bytes, variants: new Map() };
    compressed.set(name, asset);
  }
  // One source buffer and at most two encoded results per fixed name.
  // Share in-flight work. An older failure cannot evict a replacement.
  const { variants } = asset;
  if (variants.has(encoding)) return variants.get(encoding);
  const encode = encoding === "br" ? brotliBytes(bytes, {
    params: {
      [zlib.BROTLI_PARAM_MODE]: zlib.BROTLI_MODE_TEXT,
      [zlib.BROTLI_PARAM_QUALITY]: 6,
      [zlib.BROTLI_PARAM_SIZE_HINT]: bytes.length,
    },
  }) : gzipBytes(bytes);
  const result = encode.catch(error => {
    variants.delete(encoding);
    throw error;
  });
  variants.set(encoding, result);
  return result;
}

// RFC 9110 §12.5.3. An explicit coding wins over the wildcard. For
// contradictory duplicates use the lower weight so a refusal always wins.
function staticEncoding(header, available) {
  if (!header) return "identity";
  const weights = new Map();
  for (const part of header.split(",")) {
    const [coding, ...params] = part.trim().toLowerCase().split(";");
    const name = coding.trim();
    if (name !== "gzip" && name !== "br" && name !== "identity" && name !== "*") continue;
    const match = params.length === 1 && /^q=(0(?:\.[0-9]{0,3})?|1(?:\.0{0,3})?)$/.exec(params[0].trim());
    const weight = !params.length ? 1 : match ? Number(match[1]) : 0;
    weights.set(name, Math.min(weight, weights.get(name) ?? 1));
  }
  const wildcard = weights.get("*");
  const identity = weights.get("identity") ?? (wildcard === 0 ? 0 : 1);
  const zipped = available ? weights.get("gzip") ?? wildcard ?? 0 : 0;
  // Keep the existing wildcard behavior for clients that never name br.
  const br = available ? weights.get("br") ?? 0 : 0;
  if (br > 0 && br >= zipped && br >= identity) return "br";
  if (zipped > 0 && zipped >= identity) return "gzip";
  return identity > 0 ? "identity" : null;
}

// RFC 9110 §§8.8.3, 13.1. Commas can occur inside opaque tags. Consume
// the entire field before accepting a match, including after a valid tag.
function matchesAsset(field, tag, weak) {
  if (/^[ \t]*\*[ \t]*$/.test(field)) return true;
  const item = /[ \t]*(?:(W\/)?("[\x21\x23-\x7e\x80-\xff]*")[ \t]*)?(?:,|$)/y;
  let found = false;
  while (item.lastIndex < field.length) {
    const part = item.exec(field);
    if (!part) return false;
    if ((weak || !part[1]) && part[2] === tag) found = true;
  }
  return found;
}

// Checked WebRoute declarations. Literal segments start with a letter and
// an ID with a digit, so one URL can match only one path template.
const ROUTES = entities.flatMap((ent) => (ent.routes || [])
  .filter((route) => !VERIFIED_ONLY || verifierOf(route))
  .map((route) => ({ ent, route, segments: route.path.split("/") })));
// Match the raw request target. A query, trailing slash, encoded spelling or
// noncanonical ID is not an alias of a declared path.
function declaredRoutes(url) {
  const supplied = url.split("/");
  let id = null;
  const matches = ROUTES.filter(({ segments }) => segments.length === supplied.length &&
    segments.every((segment, i) => {
      if (segment !== "{id}") return segment === supplied[i];
      if (!/^[1-9]\d{0,18}$/.test(supplied[i]) || BigInt(supplied[i]) > 9223372036854775807n) return false;
      id = supplied[i];
      return true;
    }));
  return matches.length ? { matches, id } : null;
}
async function declaredRoute(req, res, { matches, id }) {
  if (!currentDeployment(req, res)) return;
  const found = matches.find(({ route }) => route.method === req.method);
  if (!found) return send(res, 405, '{"error":"method not allowed"}', undefined,
    { allow: [...new Set(matches.map(({ route }) => route.method))].sort().join(", ") });
  const { ent, route } = found, read = route.method === "GET", verifier = verifierOf(route);
  if (!verifier && strayToken(req)) return unverified(res);
  if (!currentStore(res)) return;
  if (req.headers[ticketHeader] !== undefined)
    return fail(res, 400, "Create ticket requires a create or its status check.");
  // A public read never consults a session. Its row policy sees no caller,
  // even in setup mode or when the request carries a valid cookie.
  let c = { u: null, free: false };
  if (verifier) {
    c = verifiedCaller(req, res, verifier);
    if (!c) return;
  } else if (!read || route.access !== "public") {
    c = who(req);
    // Setup authority has no account and cannot stand in for a signed-in caller.
    if (!c?.u) return fail(res, 401, "sign in required");
    if (!read && !protection.valid(req)) return fail(res, 403, "invalid CSRF token");
    if (!matchesSession(req, c)) return fail(res, 401, "sign in required");
  }
  if (!read) return api(req, res, [ent.path, id, "actions", route.action], c, route);
  const t = tables.get(ent.path), row = t.rows.get(BigInt(id));
  if (!row || !canR(c, t, row)) return fail(res, 404, `${ent.name} ${id} not found`);
  // The body is only the view. A row digest also covers undisclosed fields.
  let body;
  try {
    if (ent.projected) {
      const { id: _, ...view } = project(t, row);
      body = JSON.stringify(view);
    } else body = JSON.stringify(ent.view(row));
  } catch { return fail(res, 500, "view unavailable"); }
  // A verified caller cannot use the detail GET for its row guard. Give it
  // the digest only where its own action route already returns the full row.
  const guard = verifier && !ent.projected && canW(c, t, row) &&
    ent.routes.some((other) => other.method === "POST" && other.access === route.access);
  return send(res, 200, body, undefined, guard ? { "X-Semaprax-Row": verifiedTag(t, row, verifier, c.u.id) } : {});
}

async function dispatch(req, res) {
  const declared = declaredRoutes(req.url);
  if (declared) return declaredRoute(req, res, declared);
  if (VERIFIED_ONLY) {
    if (req.url === "/api/~ready") return route(req, res, ["~ready"]);
    return fail(res, 404, "not found");
  }
  if (strayToken(req)) return unverified(res);
  if (offline && (req.method === "GET" || req.method === "HEAD") &&
      (req.url === "/offline/" || req.url === "/offline/worker.js")) {
    const page = req.url === "/offline/";
    const data = page ? offline.html : offline.worker;
    return send(res, 200, req.method === "HEAD" ? "" : data,
      TYPES[page ? ".html" : ".js"], { "content-length": data.length });
  }
  let parts;
  try { parts = new URL(req.url, "http://x").pathname.split("/").filter(Boolean).map(decodeURIComponent); } catch { return fail(res, 404, "not found"); }
  if (parts[0] === "api") return route(req, res, parts.slice(1));
  let name = parts.length === 0 ? "index.html" : parts.length === 1 ? parts[0] : "";
  if (pinned && name !== "index.html") {
    if (parts.length !== 3 || parts[0] !== "assets" || parts[1] !== pinned.hex ||
        parts[2] === "index.html") return fail(res, 404, "not found");
    name = parts[2];
  }
  if ((req.method === "GET" || req.method === "HEAD") && STATIC.has(name)) {
    let buf;
    try { buf = pinned ? pinned.files.get(name) : await fs.promises.readFile(path.join(here, name)); }
    catch { return fail(res, 404, "not found"); }
    const headers = {};
    if (RENDER_DASHBOARD && name === "index.html") {
      if (!currentStore(res)) return;
      buf = dashboardPage(buf, who(req));
    }
    if (compressible.has(name)) {
      headers.vary = "Accept-Encoding";
      const encoding = staticEncoding(req.headers["accept-encoding"], buf.length <= 128 * 1024);
      if (!encoding) return send(res, 406, "", undefined, headers);
      if (encoding !== "identity") buf = await compressedAsset(name, buf, encoding);
      if (REVALIDATE_ASSETS || CACHE_PINNED_ASSETS) {
        // Derive a strong validator from the exact representation about
        // to be served, even across a file replacement or encoder update.
        const tag = `"${encoding}-${sha(buf)}"`;
        const match = req.headers["if-match"], none = req.headers["if-none-match"];
        if (match !== undefined && !matchesAsset(match, tag, false)) {
          return send(res, 412, "", undefined, headers);
        }
        headers.etag = tag;
        // Only these three fixed files have fully digest-bound bytes.
        // The schema includes a source comment outside the projection hash.
        headers["cache-control"] = CACHE_PINNED_ASSETS
          ? "private, max-age=86400, immutable"
          : "private, no-cache, must-revalidate";
        if (none !== undefined && matchesAsset(none, tag, true)) {
          res.writeHead(304, headers);
          return res.end();
        }
      }
      if (encoding !== "identity") headers["content-encoding"] = encoding;
    }
    headers["content-length"] = buf.length;
    return send(res, 200, req.method === "HEAD" ? "" : buf, TYPES[path.extname(name)], headers);
  }
  fail(res, 404, "not found");
}

server.on("request", async (req, res) => {
  responses++;
  res.once("close", () => { responses--; checkDrain(); });
  if ((secure || SETUP || SHARED || OFFLINE_SHELL) && (!origin || !acceptOrigin(req, res, origin))) return fail(res, 403, "invalid request origin");
  // An existing connection can pipeline another request after server.close().
  if (drainTimer) {
    res.setHeader("Connection", "close");
    return fail(res, 503, "server shutting down");
  }
  handlers++;
  try { await dispatch(req, res); }
  catch (e) {
    if (e instanceof Unprojectable && !res.headersSent) fail(res, 500, "view unavailable");
    else { console.error(e); if (!res.headersSent) fail(res, 500, "internal error"); }
  }
  finally { handlers--; checkDrain(); }
});
const listenError = (error) => {
  clearTimeout(drainTimer);
  const code = error?.code;
  if (code === "EPERM" || code === "EACCES") {
    console.error(`${code}: listen denied. --self-test-offline is schema-only; full server/browser acceptance still required.`);
  } else {
    console.error(`server listen failed (${code ?? "unknown"}): ${error?.message ?? error}`);
  }
  process.exitCode = 1;
  if (process.connected) process.disconnect();
};
server.once("error", listenError);
server.listen(Number(opt.port), opt.host, () => {
  server.off("error", listenError);
  if (drainTimer) return closeListener();
  if (SETUP || ((SHARED || OFFLINE_SHELL) && !secure)) {
    const { address, port } = server.address();
    const host = address === "::1" ? "[::1]" : address;
    origin = new URL(`http://${host}:${port}`);
  }
  const address = origin?.origin ?? `http://${opt.host}:${server.address().port}`;
  console.log(`${app.title} listening on ${address}/ (data: ${SHARED ? "shared SQLite" : dbFile})`);
  if (ACCOUNT && setupOpen) console.log("setup mode: requests are unrestricted until an account has a password");
});

// ---- --self-test-offline: exercise the generated schema/runtime without IO ----
function offlineSelfTest() {
  const fails = [], short = (v) => { const s = typeof v === "string" ? v : String(v); return s.length > 120 ? s.slice(0, 120) + "..." : s; };
  const check = (ent, what, want, got, ok) => { if (!ok) fails.push(`FAIL ${ent} ${what}: ${want} got ${short(got)}`); return ok; };
  const byPath = new Map(entities.map((e) => [e.path, e]));
  const order = [], seen = new Set();
  const visit = (e, stack) => {
    if (seen.has(e.path)) return;
    if (stack.includes(e.path)) { fails.push(`FAIL ${e.name} synthesize: cyclic or self reference ${e.path}`); return; }
    for (const f of e.fields) if (f.type === "ref" && byPath.has(f.ref)) visit(byPath.get(f.ref), [...stack, e.path]);
    seen.add(e.path); order.push(e);
  };
  entities.forEach((e) => visit(e, []));
  const refs = Object.create(null), made = [], rejectedTypes = new Set();
  const allowRule = ACCOUNT ? { text: "account may sign in", test: (r) => { try { return ACCOUNT.allowed(r) === true; } catch { return false; } } } : null;
  const invalidValue = (type) => ({ string: 7, int: true, ref: true, float: true, bool: 1, char: "", enum: 7 })[type];
  const sameFields = (ent, a, b) => !!b && ent.fields.every((f) => a[f.name] === b[f.name]);
  const alternatives = { string: ["", "a", "ab"], int: [-1n, 0n, 1n, 1000000n], float: [-1, 0, 1e6] };
  let ruleWitnesses = 0, workflowWitnesses = 0, typeChecks = 0, computedChecks = 0, rollupChecks = 0, keyChecks = 0;
  try {
    for (const ent of order) {
      const first = ACCOUNT && ent.path === ACCOUNT.entity
        ? rt.synthesizeRow(ent, enums, refs, 20000, { extra: [allowRule] })
        : null;
      const synthesized = first?.row ? first : rt.synthesizeRow(ent, enums, refs);
      if (!synthesized.row) { fails.push(`FAIL ${ent.name} synthesize: ${short(synthesized.fail)}`); continue; }
      const row = Object.assign(Object.create(null), synthesized.row, { id: 1n });
      const parsed = rt.parseJSON(rt.toJSON(ent, row, { strInts: true }));
      const decoded = rt.decodeRow(ent, enums, parsed);
      check(ent.name, "decode", "synthesized row round-trips", decoded.errors.map((e) => e.message).join(", "), !decoded.errors.length && sameFields(ent, row, decoded.row));
      check(ent.name, "rules", "synthesized row satisfies rules", rt.evalRules(ent, row).map((e) => e.message).join(", "), !rt.evalRules(ent, row).length);
      check(ent.name, "workflow start", "synthesized row starts in initial states", rt.stepErrors(ent, enums, row, null).map((e) => e.message).join(", "), !rt.stepErrors(ent, enums, row, null).length);
      for (const f of ent.fields) {
        const malformed = { ...row, [f.name]: invalidValue(f.type) };
        const result = rt.decodeRow(ent, enums, malformed);
        check(ent.name, `type ${f.type}`, `reject malformed ${f.name}`, result.errors.map((e) => e.message).join(", "), result.bad.has(f.name));
        if (result.bad.has(f.name)) { rejectedTypes.add(f.type); typeChecks++; }
      }
      for (const rule of ent.rules || []) {
        let witnessed = false;
        for (const name of rule.fields || []) {
          const f = ent.fields.find((x) => x.name === name);
          if (!f || !alternatives[f.type] || (ent.steps || []).some((s) => s.field === name)) continue;
          for (const value of alternatives[f.type]) {
            if (value === row[name]) continue;
            if (rt.evalRules(ent, { ...row, [name]: value }).some((e) => e.message === rule.text)) { witnessed = true; break; }
          }
          if (witnessed) break;
        }
        if (witnessed) ruleWitnesses++;
      }
      const keys = rt.keysOf(ent, ACCOUNT);
      if (keys.length) {
        const duplicate = rt.keyErrors(keys, { ...row, id: 2n }, [{ ...row, id: 1n }]);
        check(ent.name, "unique keys", "detect duplicate synthetic row", duplicate.map((e) => e.message).join(", "), duplicate.length === keys.length);
        keyChecks += duplicate.length === keys.length ? 1 : 0;
      }
      for (const step of ent.steps || []) {
        const cases = rt.stepCases(ent, enums, step), from = row[step.field];
        const allowed = cases.find((to) => to !== from && rt.stepOk(step, from, to) && !rt.evalRules(ent, { ...row, [step.field]: to }).length);
        const denied = cases.find((to) => to !== from && !rt.stepOk(step, from, to));
        if (allowed !== undefined) {
          const errors = rt.stepErrors(ent, enums, { ...row, [step.field]: allowed }, row);
          check(ent.name, "workflow allowed", `${step.field} permits ${from} -> ${allowed}`, errors.map((e) => e.message).join(", "), !errors.length);
          if (!errors.length) workflowWitnesses++;
        }
        if (denied !== undefined) {
          const errors = rt.stepErrors(ent, enums, { ...row, [step.field]: denied }, row);
          check(ent.name, "workflow denied", `${step.field} rejects ${from} -> ${denied}`, errors.map((e) => e.message).join(", "), errors.some((e) => e.field === step.field));
          if (errors.some((e) => e.field === step.field)) workflowWitnesses++;
        }
      }
      refs[ent.path] = row.id;
      made.push({ ent, row });
    }
    const kids = (p) => ({ ent: byPath.get(p), rows: made.filter((m) => m.ent.path === p).map((m) => m.row) });
    for (const { ent, row } of made) {
      const local = rt.withRollups(ent, row, kids), computed = rt.evalComputed(ent, local);
      for (const c of ent.computed || []) {
        const value = computed[c.name], ok = Object.hasOwn(computed, c.name) && !(value && typeof value === "object" && Object.hasOwn(value, "error"));
        const [, decodeError] = rt.decodeValue(c, enums, typeof value === "bigint" ? value.toString() : value);
        const typeMatches = c.type === "int" || c.type === "ref" ? typeof value === "bigint"
          : c.type === "float" ? typeof value === "number" && Number.isFinite(value)
            : c.type === "bool" ? typeof value === "boolean"
              : ["string", "char", "enum"].includes(c.type) && typeof value === "string";
        const valid = ok && !decodeError && typeMatches;
        check(ent.name, "computed", `derive ${c.name} with declared type and without runtime error`, value, valid);
        if (valid) computedChecks++;
      }
      for (const u of ent.rollups || []) {
        const child = byPath.get(u.child), childRows = kids(u.child).rows;
        let expected = u.kind === "sum" && u.type === "float" ? 0 : 0n;
        for (const candidate of childRows) {
          if (candidate[u.via] !== row.id) continue;
          let value = true;
          if (u.field) value = child.fields.some((f) => f.name === u.field) ? candidate[u.field] : rt.evalComputed(child, candidate)[u.field];
          if (value !== null && typeof value === "object") throw new Error(`computed child ${u.child}.${u.field} failed`);
          if (u.kind === "count") { if (value === true) expected += 1n; }
          else expected = u.type === "float" ? expected + value : rt.add(expected, value);
        }
        check(ent.name, "rollup", `${u.name} matches direct child reduction`, local[u.name], local[u.name] === expected);
        if (local[u.name] === expected) rollupChecks++;
      }
    }
  } catch (e) { fails.push("FAIL offline self-test: " + short(e.message)); }
  const typeKinds = new Set(entities.flatMap((e) => e.fields.map((f) => f.type)));
  check("schema", "type coverage", "reject one malformed value for every field type", [...typeKinds].join(","), [...typeKinds].every((t) => rejectedTypes.has(t)));
  if (fails.length) { console.log(fails.join("\n") + `\noffline self-test failed: ${fails.length} check(s)`); return 1; }
  const sum = (k) => entities.reduce((n, e) => n + (k === "keys" ? rt.keysOf(e, ACCOUNT).length : (e[k] || []).length), 0);
  console.log(`offline self-test ok: ${entities.length} entities, ${typeKinds.size} types, ${sum("rules")} rules, ${sum("computed")} computed, ${sum("keys")} keys, ${sum("steps")} workflows, ${sum("rollups")} rollups (decode, ${typeChecks} invalid types, ${ruleWitnesses} rule witnesses, ${keyChecks} duplicate-key checks, ${workflowWitnesses} workflow cases, ${computedChecks} computed values, ${rollupChecks} rollup checks)`);
  return 0;
}

// ---- --self-test: run the real server as a child on port 0, drive it from the schema alone ----
async function selfTest() {
  // Setup requests cannot reach a projected entity. Check that refusal, and
  // leave its views and actions to a test with real accounts.
  const entities = M.entities.filter((e) => !e.projected), restricted = M.entities.filter((e) => e.projected);
  const given = optionsSeen.has("data");
  if (given && fs.existsSync(opt.data) && fs.readdirSync(opt.data).length) { console.error(`self-test: refusing non-empty data dir ${opt.data}`); return 1; }
  const dir = given ? path.resolve(opt.data) : fs.mkdtempSync(path.join(os.tmpdir(), "selftest-"));
  const authFile = path.join(dir, "auth.json"), stateFile = path.join(dir, "state.json");
  // Offline fixture setup updates the same authoritative snapshot as the server.
  const fixtureAuth = (text) => {
    const state = JSON.parse(fs.readFileSync(stateFile, "utf8")); state.auth = text;
    fs.writeFileSync(stateFile, JSON.stringify(state));
    fs.writeFileSync(authFile, text);
  };
  const fails = [], warns = [], short = (v) => { const s = typeof v === "string" ? v : String(v); return s.length > 120 ? s.slice(0, 120) + "..." : s; };
  const check = (ent, what, want, got, ok) => { if (!ok) fails.push(`FAIL ${ent} ${what}: ${want} got ${short(got)}`); return ok; };
  let child = null;
  const start = () => new Promise((resolve, reject) => {
    child = spawn(process.execPath, [fileURLToPath(import.meta.url), "--port", "0", "--data", dir, "--setup"], { stdio: ["ignore", "pipe", "pipe", "ipc"] });
    let buf = "";
    const timer = setTimeout(() => reject(new Error("server did not start: " + buf)), 10000);
    child.stderr.on("data", (c) => { buf += c; });
    child.stdout.on("data", (c) => { buf += c; const m = /listening on (http:\/\/\S+?)\/ /.exec(buf); if (m) { clearTimeout(timer); resolve(m[1] + "/api/"); } });
    child.on("exit", () => { clearTimeout(timer); reject(new Error("server exited: " + buf)); });
  });
  const stop = () => new Promise((resolve) => { if (!child || child.exitCode !== null) return resolve(); child.removeAllListeners("exit"); child.on("exit", resolve); child.send("semaprax.webapp.stop.v1"); });
  let base;
  const call = async (method, p, body, cookie) => {
    try {
      const headers = body === undefined ? {} : { "content-type": "application/json" };
      if (cookie) headers.cookie = cookie;
      if (!["GET", "HEAD"].includes(method)) {
        const csrf = await fetch(base + "session/csrf", { headers: cookie ? { cookie } : {} });
        const seed = (csrf.headers.get("set-cookie") || "").split(";")[0];
        headers.cookie = [cookie, seed].filter(Boolean).join("; ");
        headers["x-csrf-token"] = (await csrf.json()).token;
      }
      const r = await fetch(base + p, { method, headers, body });
      return { status: r.status, text: await r.text(), type: r.headers.get("content-type") || "", cookie: r.headers.get("set-cookie") || "" };
    } catch (e) { return { status: 0, text: String(e) }; }
  };
  // body text -> decoded row (with id), or null
  const dec = (ent, text) => { try { const d = rt.decodeRow(ent, enums, rt.parseJSON(text), true); return d.errors.length ? null : d.row; } catch { return null; } };
  const same = (ent, a, b) => !!b && ent.fields.every((f) => a[f.name] === b[f.name]);
  const arr = (text) => { try { const v = JSON.parse(text); return Array.isArray(v) ? v : []; } catch { return []; } };
  const byPath = new Map(entities.map((e) => [e.path, e]));
  const PW = "self-test-password", withPw = (body) => body.slice(0, -1) + `,"password":${JSON.stringify(PW)}}`;
  const pass = (p, r, u) => { try { return p.test(r, u) === true; } catch { return false; } };
  const restrictsDelete = (ent) => Object.hasOwn(ent, "canDelete");
  const allowRule = { text: "account may sign in", test: (r) => pass({ test: ACCOUNT.allowed }, r) };
  // dependency order: refs first
  const order = [], seen = new Set();
  const visit = (e, stack) => {
    if (seen.has(e.path)) return;
    if (stack.includes(e.path)) { fails.push(`FAIL ${e.name} synthesize: cyclic or self reference ${e.path}`); return; }
    for (const f of e.fields) if (f.type === "ref" && byPath.has(f.ref)) visit(byPath.get(f.ref), [...stack, e.path]);
    seen.add(e.path); order.push(e);
  };
  entities.forEach((e) => visit(e, []));
  const isAcc = (ent) => ACCOUNT && ent.path === ACCOUNT.entity;
  let roles = 0, persisted = 0, authNote = [], permEnts = 0;
  const perRole = new Map(); // role -> observed own, foreign, and unowned row actions
  const ownRows = [];
  const ev = new Map(), note = (k, v) => { if (!ev.has(k)) ev.set(k, v); }, cr = {}, trunc = (t, m) => (t.length > m ? t.slice(0, m - 3) + "..." : t);
  try {
    base = await start();
    const refs = {}, made = [];
    for (const ent of restricted) for (const [method, body] of [["GET", undefined], ["POST", "{}"]]) {
      const r = await call(method, ent.path, body);
      check(ent.name, "projected", `401 for ${method} in setup mode`, `${r.status} ${r.text}`, r.status === 401);
    }
    for (const ent of order) {
      const n = ent.name, s0 = isAcc(ent) ? rt.synthesizeRow(ent, enums, refs, 20000, { extra: [allowRule] }) : {};
      const s = s0.row ? s0 : rt.synthesizeRow(ent, enums, refs);
      if (!s.row) { fails.push(`FAIL ${n} synthesize: cannot synthesize a valid ${n}: ${short(s.fail)}`); break; }
      const row = s.row, body = rt.toJSON(ent, row);
      let r = await call("POST", ent.path, body), got = dec(ent, r.text);
      if (!check(n, "create", "201 + echo", `${r.status} ${r.text}`, r.status === 201 && same(ent, row, got))) continue;
      const id = got.id, mk = { ent, row, id }; refs[ent.path] = id; made.push(mk);
      const lead = !cr.path; if (lead) Object.assign(cr, { path: ent.path, id0: id, txt: `POST ${n} 201 #${id}` });
      r = await call("GET", `${ent.path}/${id}`);
      const gb = r.status === 200 ? rt.parseJSON(r.text) : {};
      check(n, "read", "200 + equal", `${r.status} ${r.text}`, r.status === 200 && same(ent, row, dec(ent, r.text)));
      for (const c of ent.computed || []) {
        if (!check(n, "computed", `field ${c.name}`, "missing", Object.hasOwn(gb, c.name))) continue;
        const v = gb[c.name];
        if (v !== null && typeof v === "object" && v.error) warns.push(`warning: ${n}.${c.name} computed error ${v.error}`);
      }
      if (lead) cr.txt += `, GET ${r.status}`;
      r = await call("GET", ent.path);
      if (lead) cr.txt += `, list ${r.status}`;
      check(n, "list", `200 containing id ${id}`, `${r.status} ${r.text}`, r.status === 200 && arr(r.text).some((o) => String(o.id) === String(id)));
      r = await call("PUT", `${ent.path}/${id}`, body);
      if (lead) cr.txt += `, PUT ${r.status}`;
      check(n, "update", "200 + equal", `${r.status} ${r.text}`, r.status === 200 && same(ent, row, dec(ent, r.text)));
      r = await call("POST", ent.path, "{}");
      let errs = []; try { errs = JSON.parse(r.text).errors || []; } catch {}
      if (errs.length) note("validate", `POST {} ${n} ${r.status} [${errs.slice(0, 2).map((e) => `${e.field}: ${e.message}`).join(", ")}${errs.length > 2 ? ", ..." : ""}]`);
      check(n, "validate", `400 with an error per field (${ent.fields.length})`, `${r.status} ${r.text}`, r.status === 400 && ent.fields.every((f) => errs.some((e) => e.field === f.name)));
      r = await call("GET", `${ent.path}/${id + 1000n}`);
      if (lead) cr.txt += `, DELETE @, GET #${id + 1000n} ${r.status}`;
      check(n, "404", "404", `${r.status} ${r.text}`, r.status === 404);
      // rule: mutate one field of the valid row so that one rule fails, and expect the server to reject it
      if ((ent.rules || []).length && !ev.has("rule")) {
        const alt = { string: ["", "a", "ab"], int: [-1n, 0n, 1n, 1000000n], float: [-1, 0, 1e6] };
        find: for (const rl of ent.rules) for (const fn of rl.fields || []) {
          const f = ent.fields.find((x) => x.name === fn);
          if (!f || !alt[f.type] || (ent.steps || []).some((st) => st.field === fn)) continue;
          for (const v of alt[f.type]) {
            const bad = { ...row, [fn]: v };
            if (v === row[fn] || !rt.evalRules(ent, bad).some((e) => e.message === rl.text)) continue;
            const rr = await call("POST", ent.path, rt.toJSON(ent, bad));
            let es = []; try { es = JSON.parse(rr.text).errors || []; } catch {}
            if (check(n, "rule", `400 naming rule ${rl.text}`, `${rr.status} ${rr.text}`, rr.status === 400 && es.some((e) => e.message === rl.text))) note("rule", `${n} ${rr.status} "${trunc(rl.text, 60)}"`);
            break find;
          }
        }
      }
      if (rt.keysOf(ent, ACCOUNT).length) {
        r = await call("POST", ent.path, body);
        check(n, "key", "400 for a duplicate key", `${r.status} ${r.text}`, r.status === 400 && /must be unique/.test(r.text));
        if (r.status === 400) note("key", `duplicate ${n}.${rt.keysOf(ent, ACCOUNT)[0].fields.join("+")} 400`);
      }
      for (const st of ent.steps || []) {
        const cases = rt.stepCases(ent, enums, st), from = mk.row[st.field];
        const other = (ok) => cases.find((to) => to !== from && rt.stepOk(st, from, to) === ok && (!ok || !rt.evalRules(ent, { ...mk.row, [st.field]: to }).length));
        const no = other(false), yes = other(true), wf = [];
        if (no !== undefined) {
          r = await call("PUT", `${ent.path}/${id}`, rt.toJSON(ent, { ...mk.row, [st.field]: no }));
          check(n, "workflow", `400 for ${st.field} ${from} -> ${no}`, `${r.status} ${r.text}`, r.status === 400);
          wf.push(`${from}->${no} ${r.status}`);
        }
        if (yes !== undefined) {
          const next = { ...mk.row, [st.field]: yes };
          r = await call("PUT", `${ent.path}/${id}`, rt.toJSON(ent, next));
          if (check(n, "workflow", `200 for ${st.field} ${from} -> ${yes}`, `${r.status} ${r.text}`, r.status === 200)) mk.row = next;
          wf.push(`${from}->${yes} ${r.status}`);
        }
        if (wf.length) note("workflow", `${n}.${st.field} ${wf.join(", ")}`);
      }
      r = await call("GET", `${ent.path}/${id}/history`);
      check(n, "audit", "200 with >= 2 history entries", `${r.status} ${r.text}`, r.status === 200 && arr(r.text).length >= 2);
      if (r.status === 200) note("audit", `${n} #${id} history ${arr(r.text).length} entries (${[...new Set(arr(r.text).map((h) => h.action))].join(", ")})`);
      r = await call("GET", `${ent.path}?format=csv`);
      const lines = r.status === 200 ? r.text.split("\r\n").filter(Boolean) : [], head = ["id", ...[...ent.fields, ...(ent.computed || [])].map((f) => f.name)].join(",");
      check(n, "csv", `200 text/csv, header ${head} + rows`, `${r.status} ${r.type} ${r.text}`, r.status === 200 && r.type.startsWith("text/csv") && lines[0] === head && lines.length >= 2);
      note("csv", `${n} ${lines.length} lines, header ${trunc(lines[0] || "", 60)}`);
    }
    if (!fails.length) {
      // rollups: computed values served for each parent equal a local evaluation over the rows created here
      const kids = (p) => ({ ent: byPath.get(p), rows: made.filter((m) => m.ent.path === p).map((m) => ({ ...m.row, id: m.id })) });
      for (const { ent, row, id } of made) if ((ent.rollups || []).length) {
        const loc = rt.withRollups(ent, { ...row, id }, kids), want = rt.toJSON(ent, loc, { computed: true }), r = await call("GET", `${ent.path}/${id}`);
        check(ent.name, "rollup", want, `${r.status} ${r.text}`, r.status === 200 && r.text === want);
        if (r.status === 200 && r.text === want) note("rollup", `${ent.name} #${id} ${ent.rollups.map((u) => `${u.name}=${loc[u.name]}`).slice(0, 3).join(", ")}`);
        for (const u of ent.rollups) if (u.kind === "count" && !u.field && made.some((m) => m.ent.path === u.child))
          check(ent.name, "rollup", `${u.name} >= 1`, String(loc[u.name]), loc[u.name] >= 1n);
      }
      const tried = new Set();
      for (const { ent, row } of made) for (const f of ent.fields) if (f.type === "ref") {
        const tg = made.find((m) => m.ent.path === f.ref);
        if (tg && !tried.has(f.ref)) {
          tried.add(f.ref);
          // A deletion policy answers before the reference check.
          const r = await call("DELETE", `${f.ref}/${tg.id}`), guarded = restrictsDelete(tg.ent);
          if (guarded) check(tg.ent.name, "delete policy", "403 in setup mode while referenced", `${r.status} ${r.text}`, r.status === 403);
          else check(tg.ent.name, "409", "409 while referenced", `${r.status} ${r.text}`, r.status === 409);
          if (!guarded) note("reference", `DELETE ${tg.ent.name} #${tg.id} ${r.status} (${ent.name}.${f.name})`);
        }
        const r = await call("POST", ent.path, rt.toJSON(ent, { ...row, [f.name]: 999999n }));
        if (r.status === 400) note("refmiss", `missing ${ent.name}.${f.name} ${r.status}`);
        check(ent.name, "ref", `400 for missing ${f.name}`, `${r.status} ${r.text}`, r.status === 400);
      }
      await stop(); base = await start();
      for (const { ent, row, id } of made) {
        const r = await call("GET", `${ent.path}/${id}`);
        check(ent.name, "persist", "200 + equal after restart", `${r.status} ${r.text}`, r.status === 200 && same(ent, row, dec(ent, r.text)));
        if (r.status === 200 && same(ent, row, dec(ent, r.text))) persisted++;
      }
      const am = ACCOUNT && made.find((m) => isAcc(m.ent)), extra = [];
      if (am) {
        // one account per case of every enum field of the account entity (created in setup mode, without password)
        const ent = am.ent, n = ent.name, keys = rt.keysOf(ent, ACCOUNT), accts = [am];
        for (const f of ent.fields) if (f.type === "enum") {
          const first = (ent.steps || []).some((st) => st.field === f.name);
          for (const cs of (enums[f.enum] || []).slice(0, first ? 1 : undefined)) {
            if (accts.some((a) => a.row[f.name] === cs)) continue;
            const others = accts.map((a) => ({ ...a.row, id: a.id })), uniq = { text: "unique keys", test: (r) => !rt.keyErrors(keys, r, others).length };
            let s = rt.synthesizeRow(ent, enums, refs, 20000, { fixed: { [f.name]: cs }, extra: [uniq, allowRule], vary: true });
            if (!s.row) s = rt.synthesizeRow(ent, enums, refs, 20000, { fixed: { [f.name]: cs }, extra: [uniq], vary: true });
            if (!check(n, "auth", `an account with ${f.name}=${cs}`, s.fail, !!s.row)) continue;
            const r = await call("POST", ent.path, rt.toJSON(ent, s.row)), got = dec(ent, r.text);
            if (check(n, "auth", `201 for an account with ${f.name}=${cs}`, `${r.status} ${r.text}`, r.status === 201 && !!got)) { accts.push({ ent, row: s.row, id: got.id }); extra.push(accts.at(-1)); }
          }
        }
        // Seed policy fixtures while setup is still open; later checks always
        // go through the real sign-in, list, and PUT routes below.
        for (const acct of accts) {
          for (const rowEnt of entities) {
            const ownerFields = rowEnt.fields.filter((f) => f.type === "ref" && f.ref === ACCOUNT.entity);
            if (!ownerFields.length || !(rowEnt.canRead?.row || rowEnt.canWrite?.row)) continue;
            const fixed = Object.fromEntries(ownerFields.map((f) => [f.name, acct.id]));
            const existing = [...made, ...ownRows]
              .filter((m) => m.ent.path === rowEnt.path)
              .map((m) => ({ ...m.row, id: m.id }));
            const unique = { text: "unique keys", test: (r) => !rt.keyErrors(rt.keysOf(rowEnt, ACCOUNT), r, existing).length };
            const s = rt.synthesizeRow(rowEnt, enums, refs, 20000, { fixed, extra: [unique], vary: true });
            if (!check(rowEnt.name, "own-row synthesize", `row for ${ACCOUNT.login}=${acct.row[ACCOUNT.login]}`, s.fail, !!s.row)) continue;
            const r = await call("POST", rowEnt.path, rt.toJSON(rowEnt, s.row)), got = dec(rowEnt, r.text);
            if (check(rowEnt.name, "own-row create", "201 + echo", `${r.status} ${r.text}`, r.status === 201 && same(rowEnt, s.row, got))) {
              ownRows.push({ ent: rowEnt, row: s.row, id: got.id });
            }
          }
        }
        const login = (a, pw = PW) => JSON.stringify({ login: a.row[ACCOUNT.login], password: pw });
        let r = await call("PUT", `${ent.path}/${am.id}`, withPw(rt.toJSON(ent, am.row)));
        check(n, "auth", "200 setting a password", `${r.status} ${r.text}`, r.status === 200 && !r.text.includes(PW));
        r = await call("GET", ent.path);
        check(n, "auth", "401 without a session once a password exists", `${r.status} ${r.text}`, r.status === 401);
        if (r.status === 401) authNote.push("no session 401");
        r = await call("POST", "session", login(am, PW + "x"));
        check(n, "auth", "401 for a wrong password", `${r.status} ${r.text}`, r.status === 401);
        if (r.status === 401) authNote.push("wrong password 401");
        // the other accounts' passwords go straight into the data dir: no account need be allowed to write accounts
        await stop();
        const a = JSON.parse(fs.readFileSync(authFile, "utf8"));
        for (const x of extra) a.passwords[String(x.id)] = hashPw(PW);
        fixtureAuth(JSON.stringify(a));
        base = await start();
        for (const acct of accts) {
          const u = { ...acct.row, id: acct.id }, can = allowRule.test(u), what = `${ACCOUNT.login}=${u[ACCOUNT.login]}`;
          r = await call("POST", "session", login(acct));
          if (!check(n, "auth", `sign-in ${can ? 200 : 401} for ${what}`, `${r.status} ${r.text}`, r.status === (can ? 200 : 401)) || !can) continue;
          if (!authNote.includes("sign-in 200")) authNote.push("sign-in 200");
          check(n, "auth", "HttpOnly SameSite=Strict sid cookie", r.cookie, /HttpOnly/.test(r.cookie) && /SameSite=Strict/.test(r.cookie));
          const ck = "sid=" + ((/sid=([0-9a-f]{64})/.exec(r.cookie) || [])[1] || "");
          roles++; permEnts = made.length;
          r = await call("GET", "session", undefined, ck);
          check(n, "auth", `200 current account for ${what}`, `${r.status} ${r.text}`, r.status === 200 && (dec(ent, r.text) || {}).id === acct.id);
          for (const m of [...made, ...ownRows]) {
            const mr = { ...m.row, id: m.id }, read = !m.ent.canRead || pass(m.ent.canRead, mr, u), write = !m.ent.canWrite || pass(m.ent.canWrite, mr, u);
            r = await call("GET", m.ent.path, undefined, ck);
            const vis = arr(r.text).some((o) => String(o.id) === String(m.id));
            check(m.ent.name, "permissions", `${what}: list ${read ? "shows" : "hides"} row ${m.id}`, `${r.status} ${r.text}`, r.status === 200 && vis === read);
            const role = ent.fields.filter((x) => x.type === "enum").map((x) => u[x.name]).slice(0, 1)[0] ?? what;
            r = await call("PUT", `${m.ent.path}/${m.id}`, rt.toJSON(m.ent, m.row), ck);
            const want = !read ? 404 : write ? 200 : 403;
            check(m.ent.name, "permissions", `${what}: PUT ${want}`, `${r.status} ${r.text}`, r.status === want);
            const tally = perRole.get(role) ?? perRole.set(role, {
              own: { hidden: [], denied: [], writes: [] },
              foreign: { hidden: [], denied: [], writes: [] },
              unowned: { hidden: [], denied: [], writes: [] },
            }).get(role);
            const ownerFields = m.ent.fields.filter((f) => f.type === "ref" && f.ref === ACCOUNT.entity);
            const isOwn = ownerFields.length > 0 && ownerFields.every((f) => String(m.row[f.name]) === String(acct.id));
            const actions = ownerFields.length ? (isOwn ? tally.own : tally.foreign) : tally.unowned;
            if (r.status === want) {
              if (!read) actions.hidden.push(m.ent.name);
              else if (write) actions.writes.push(m.ent.name);
              else actions.denied.push(m.ent.name);
            }
            if (!read) note("permRead", `${role} list ${m.ent.name} hides #${m.id}`);
            else if (!write && r.status === 403) note("permWrite", `${role} PUT ${m.ent.name} #${m.id} 403`);
            // Send only deletions that must be refused. Later accounts and
            // the teardown still need every row.
            if (restrictsDelete(m.ent) && !(read && write && pass(m.ent.canDelete, mr, u))) {
              r = await call("DELETE", `${m.ent.path}/${m.id}`, undefined, ck);
              const refused = read ? 403 : 404;
              check(m.ent.name, "delete policy", `${what}: DELETE ${refused}`, `${r.status} ${r.text}`, r.status === refused);
            }
          }
          r = await call("DELETE", "session", undefined, ck);
          check(n, "auth", "204 sign-out", `${r.status} ${r.text}`, r.status === 204);
          r = await call("GET", "session", undefined, ck);
          check(n, "auth", "401 after sign-out", `${r.status} ${r.text}`, r.status === 401);
          if (r.status === 401 && !authNote.includes("sign-out then 401")) authNote.push("sign-out then 401");
        }
        await stop(); fixtureAuth(JSON.stringify({ version: 1, passwords: {}, sessions: {} })); base = await start(); // back to setup mode for the deletes
      }
      // Setup cannot bypass a deletion policy. Each row it retains also keeps
      // the rows it references, directly or through another retained row.
      const kept = [];
      for (const m of [...[...ownRows].reverse(), ...[...extra].reverse(), ...[...made].reverse()]) {
        const { ent, id } = m, guarded = restrictsDelete(ent);
        const held = kept.some((k) => k.ent.fields.some((f) => f.type === "ref" && f.ref === ent.path && k.row[f.name] === id));
        const want = guarded ? 403 : held ? 409 : 204;
        const saved = async () => {
          const shown = await call("GET", `${ent.path}/${id}`), history = await call("GET", `${ent.path}/${id}/history`);
          return shown.status === 200 && history.status === 200 ? shown.text + "\n" + history.text : null;
        };
        const before = want === 204 ? null : await saved();
        const r = await call("DELETE", `${ent.path}/${id}`);
        check(ent.name, guarded ? "delete policy" : "delete", String(want), `${r.status} ${r.text}`, r.status === want);
        if (want !== 204) {
          kept.push(m);
          const after = await saved();
          check(ent.name, "delete refused", "unchanged row and history", after ?? "missing row or history", before !== null && after === before);
        }
        if (ent.path === cr.path && id === cr.id0) cr.txt = cr.txt.replace("DELETE @", `DELETE ${r.status}`);
      }
    }
  } catch (e) { fails.push("FAIL self-test: " + short(e.message)); }
  finally { await stop(); if (!given) fs.rmSync(dir, { recursive: true, force: true }); }
  // Observed, not assumed: the test server exited and its data is gone.
  const stopped = !child || child.exitCode !== null || child.signalCode !== null;
  const cleaned = given || !fs.existsSync(dir);
  const sum = (k) => entities.reduce((a, e) => a + (k === "keys" ? rt.keysOf(e, ACCOUNT) : e[k] || []).length, 0);
  if (fails.length) { console.log(fails.join("\n") + `\nself-test failed: ${fails.length} check(s)`); return 1; }
  console.log(`self-test ok: ${entities.length} entities, ${sum("rules")} rules, ${sum("computed")} computed, ${sum("keys")} keys, ${sum("steps")} workflows, ${sum("rollups")} rollups` +
    (ACCOUNT ? `, accounts (${roles} roles)` : "") + ` (create, read, list, update, validate, 404, key, workflow, audit, csv, rollup, 409, persist${ACCOUNT ? ", auth, permissions" : ""}, delete)`);
  const lines = [], put = (k, v) => { if (v) lines.push(`${k}: ${v}`); };
  put("crud", cr.txt); put("validate", ev.get("validate")); put("rule", ev.get("rule")); put("key", ev.get("key")); put("workflow", ev.get("workflow"));
  put("rollup", ev.get("rollup")); put("reference", [ev.get("reference"), ev.get("refmiss")].filter(Boolean).join(", ")); put("audit", ev.get("audit"));
  put("csv", ev.get("csv")); put("persist", persisted && `${persisted} rows identical after restart`);
  if (ACCOUNT) {
    put("auth", authNote.join(", "));
    put("permissions", `${roles} roles x ${permEnts} entities plus ${ownRows.length} own-row fixtures agree with schema` + [ev.get("permWrite"), ev.get("permRead")].filter(Boolean).map((x, i) => (i ? ", " : "; e.g. ") + x).join(""));
    const names = (xs) => {
      const selected = new Set(xs);
      return entities.filter((e) => selected.has(e.name)).map((e) => e.name).join(" ") || "none";
    };
    for (const [role, t] of perRole) {
      put(`  ${role} on own-account rows`, `hidden: ${names(t.own.hidden)}; denied writes: ${names(t.own.denied)}; writes: ${names(t.own.writes)}`);
      put(`  ${role} on other-account rows`, `hidden: ${names(t.foreign.hidden)}; denied writes: ${names(t.foreign.denied)}; writes: ${names(t.foreign.writes)}`);
      put(`  ${role} on unowned rows`, `hidden: ${names(t.unowned.hidden)}; denied writes: ${names(t.unowned.denied)}; writes: ${names(t.unowned.writes)}`);
    }
  }
  put("projected", restricted.length && `${restricted.map((e) => e.name).join(" ")} refused setup requests; views and actions not exercised`);
  put("cleanup", `${stopped ? "test server stopped, no process left running" : "test server STILL RUNNING"}, ${given ? "data kept in --data dir" : cleaned ? "temporary data removed" : "temporary data NOT removed"}`);
  if (lines.length) console.log(lines.join("\n"));
  if (warns.length) console.log(warns.join("\n"));
  return 0;
}
