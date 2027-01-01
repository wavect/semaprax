// node live.mjs SITE OPENAPI_JSON SCRATCH   (Node.js 22+)
//
// Exercise a generated Workboard over loopback HTTP as an independent client.
// The OpenAPI document is the only contract: nothing is imported from SITE.
// SITE and OPENAPI_JSON must come from the same source, title and compiler.
// SCRATCH is an existing empty directory for the server's private data.
import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import { readdirSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { start, stop } from "../../platform-tests/webapp-browser-v1/tests/fixture.mjs";

assert.equal(process.argv.length, 5, "usage: node live.mjs SITE OPENAPI_JSON SCRATCH");
assert.equal(typeof JSON.rawJSON, "function", "Node.js 22 or later is required");
const [site, documentPath, scratch] = process.argv.slice(2).map((path) => resolve(path));
assert.deepEqual(readdirSync(scratch), [], "SCRATCH must be empty");

// ---- exact JSON: integer tokens are BigInt in both directions ----

const decode = (text) => JSON.parse(text, (_, value, context) =>
  typeof value === "number" && /^-?\d+$/.test(context.source) ? BigInt(context.source) : value);
const encode = (value) => JSON.stringify(value, (_, item) =>
  typeof item === "bigint" ? JSON.rawJSON(String(item)) : item);

// ---- the published contract ----

const doc = decode(readFileSync(documentPath, "utf8"));
assert.match(doc.openapi, /^3\.1\.\d+$/);
const pins = { "X-Semaprax-Source": doc["x-semaprax-source"], "X-Semaprax-Projection": doc["x-semaprax-projection"] };
for (const digest of Object.values(pins)) assert.match(digest, /^sha256:[0-9a-f]{64}$/);

function pointer(ref) {
  assert.ok(ref.startsWith("#/"), "only local references are supported: " + ref);
  return ref.slice(2).split("/").reduce((node, part) => {
    const key = decodeURIComponent(part).replaceAll("~1", "/").replaceAll("~0", "~");
    assert.ok(node && Object.hasOwn(node, key), "unresolved reference " + ref);
    return node[key];
  }, doc);
}
const deref = (node) => node?.$ref ? deref(pointer(node.$ref)) : node;

const isType = {
  null: (v) => v === null,
  boolean: (v) => typeof v === "boolean",
  string: (v) => typeof v === "string",
  integer: (v) => typeof v === "bigint" || Number.isInteger(v),
  number: (v) => typeof v === "bigint" || typeof v === "number",
  array: Array.isArray,
  object: (v) => v !== null && typeof v === "object" && !Array.isArray(v),
};
const annotations = new Set(["title", "description", "format", "default", "examples", "example", "deprecated",
  "readOnly", "writeOnly", "contentEncoding", "contentMediaType", "$comment"]);

// Return the first violation or null. An unknown assertion fails loudly
// instead of silently weakening the comparison.
function violation(schema, value, at = "$") {
  if (typeof schema === "boolean") return schema ? null : at + ": not allowed";
  const isObject = isType.object(value), isArray = Array.isArray(value), isString = typeof value === "string";
  const numeric = isType.number(value);
  const matches = (items) => items.filter((item) => violation(item, value, at) === null).length;
  const first = (pairs) => { for (const [s, v, path] of pairs) { const e = violation(s, v, path); if (e) return e; } return null; };
  for (const [key, rule] of Object.entries(schema)) {
    if (annotations.has(key) || key.startsWith("x-")) continue;
    let ok = true, nested = null;
    switch (key) {
      case "$ref": nested = violation(pointer(rule), value, at); break;
      case "type": ok = [rule].flat().some((name) => isType[name](value)); break;
      case "const": ok = encode(value) === encode(rule); break;
      case "enum": ok = rule.some((item) => encode(item) === encode(value)); break;
      case "minimum": ok = !numeric || value >= rule; break;
      case "maximum": ok = !numeric || value <= rule; break;
      case "exclusiveMinimum": ok = !numeric || value > rule; break;
      case "exclusiveMaximum": ok = !numeric || value < rule; break;
      case "minLength": ok = !isString || [...value].length >= rule; break;
      case "maxLength": ok = !isString || [...value].length <= rule; break;
      case "pattern": ok = !isString || new RegExp(rule, "u").test(value); break;
      case "minItems": ok = !isArray || value.length >= rule; break;
      case "maxItems": ok = !isArray || value.length <= rule; break;
      case "uniqueItems": ok = !rule || !isArray || new Set(value.map(encode)).size === value.length; break;
      case "minProperties": ok = !isObject || Object.keys(value).length >= rule; break;
      case "maxProperties": ok = !isObject || Object.keys(value).length <= rule; break;
      case "required": ok = !isObject || rule.every((name) => Object.hasOwn(value, name)); break;
      case "items": if (isArray) nested = first(value.map((item, i) => [rule, item, `${at}[${i}]`])); break;
      case "properties":
        if (isObject) nested = first(Object.keys(rule).filter((name) => Object.hasOwn(value, name))
          .map((name) => [rule[name], value[name], `${at}.${name}`]));
        break;
      case "additionalProperties":
        if (isObject) nested = first(Object.keys(value).filter((name) => !Object.hasOwn(schema.properties ?? {}, name))
          .map((name) => [rule, value[name], `${at}.${name}`]));
        break;
      case "allOf": nested = first(rule.map((item) => [item, value, at])); break;
      case "anyOf": ok = matches(rule) > 0; break;
      case "oneOf": ok = matches(rule) === 1; break;
      case "not": ok = violation(rule, value, at) !== null; break;
      default: throw new Error(`unsupported schema keyword ${key} at ${at}`);
    }
    if (nested) return nested;
    if (!ok) return `${at}: violates ${key}`;
  }
  return null;
}

// Resolve a concrete request to its most literal documented template.
function operation(method, pathname) {
  const actual = pathname.split("/");
  const found = Object.keys(doc.paths).filter((template) => {
    const parts = template.split("/");
    return parts.length === actual.length && parts.every((part, i) => part === actual[i] || /^\{[^{}]+\}$/.test(part));
  }).sort((a, b) => a.split("{").length - b.split("{").length)[0];
  const item = found && deref(doc.paths[found]), op = item?.[method.toLowerCase()];
  return op ? { template: found, op, parameters: [...(item.parameters ?? []), ...(op.parameters ?? [])].map(deref) } : null;
}
// Custom credentials may be published as parameters or as apiKey schemes.
function declaresHeader({ op, parameters }, name) {
  const schemes = (op.security ?? doc.security ?? []).flatMap(Object.keys)
    .map((scheme) => deref(doc.components.securitySchemes[scheme]));
  return [...parameters, ...schemes].some((p) => p.in === "header" && p.name.toLowerCase() === name.toLowerCase());
}

// ---- transport: one cookie jar per caller, loopback only ----

const observed = new Set();
let baseURL;
const actor = () => ({ jar: new Map(), pin: undefined });

async function send(who, method, path, headers, body) {
  const url = new URL(path, baseURL);
  assert.equal(url.origin, new URL(baseURL).origin);
  const cookie = [...who.jar].map(([name, value]) => `${name}=${value}`).join("; ");
  const response = await fetch(url, {
    method, body, redirect: "error", signal: AbortSignal.timeout(10_000),
    headers: { ...headers, ...(cookie && { cookie }), ...(body !== undefined && { "content-type": "application/json" }) },
  });
  for (const line of response.headers.getSetCookie()) {
    const pair = line.split(";", 1)[0], at = pair.indexOf("=");
    who.jar.set(pair.slice(0, at), pair.slice(at + 1));
  }
  return { status: response.status, headers: response.headers, text: await response.text() };
}
async function csrf(who) {
  return (await call(who, "GET", "/api/session/csrf", 200)).body.token;
}

// Send one documented request and hold the reply to its published response.
async function call(who, method, path, expected, { body, headers = {}, deployment = pins, schemaRejects = false } = {}) {
  const url = new URL(path, baseURL), label = `${method} ${path}`;
  const entry = operation(method, url.pathname);
  assert.ok(entry, label + " is undocumented");
  const { op, template, parameters } = entry;
  assert.ok(op["x-semaprax-route"], label + " lacks x-semaprax-route");
  for (const name of url.searchParams.keys())
    assert.ok(parameters.some((p) => p.in === "query" && p.name === name), `${label}: undocumented query ${name}`);

  const sent = { ...deployment, ...headers };
  if (method !== "GET" && method !== "HEAD") sent["X-CSRF-Token"] = await csrf(who);
  if (who.pin && declaresHeader(entry, "X-Semaprax-Session")) sent["X-Semaprax-Session"] = who.pin;
  for (const name of Object.keys(sent)) assert.ok(declaresHeader(entry, name), `${label}: undocumented header ${name}`);

  const requestBody = deref(op.requestBody);
  if (body !== undefined) {
    const schema = requestBody?.content?.["application/json"]?.schema;
    assert.ok(schema !== undefined, label + " documents no JSON body");
    const error = violation(schema, body);
    if (schemaRejects) assert.notEqual(error, null, label + ": schema admits a body the server must refuse");
    else if (expected < 400) assert.equal(error, null, label + " request");
  } else if (expected < 400) assert.ok(!requestBody?.required, label + " documents a required body");
  if (expected < 400) for (const p of parameters.filter((p) => p.required && p.in === "header"))
    assert.ok(Object.keys(sent).some((name) => name.toLowerCase() === p.name.toLowerCase()), `${label}: required ${p.name}`);

  const reply = await send(who, method, path, sent, body === undefined ? undefined : encode(body));
  assert.equal(reply.status, expected, `${label} returned ${reply.status}`);
  observed.add(`${method} ${template}`);
  const published = deref(op.responses[String(expected)]);
  assert.ok(published, `${label}: undocumented status ${expected}`);
  const publishedHeaders = new Map(Object.entries(published.headers ?? {}).map(([name, h]) => [name.toLowerCase(), deref(h)]));
  for (const name of reply.headers.keys())
    if (name.startsWith("x-semaprax-")) assert.ok(publishedHeaders.has(name), `${label} ${expected}: undocumented header ${name}`);
  for (const [name, h] of publishedHeaders)
    if (h.required) assert.ok(reply.headers.has(name), `${label} ${expected}: missing header ${name}`);
  if (reply.text === "") {
    assert.equal(published.content, undefined, `${label} ${expected}: documented content is absent`);
    return { ...reply, body: undefined };
  }
  const media = reply.headers.get("content-type").split(";", 1)[0].trim();
  const content = Object.entries(published.content ?? {}).find(([name]) => name.split(";", 1)[0].trim() === media)?.[1];
  assert.ok(content?.schema !== undefined, `${label} ${expected}: undocumented ${media} content`);
  const parsed = media === "application/json" ? decode(reply.text) : reply.text;
  assert.equal(violation(content.schema, parsed), null, `${label} ${expected} response`);
  return { ...reply, body: parsed };
}

// ---- Workboard scenario ----

const tasks = "/api/task", ROW = "x-semaprax-row", GUARD = "X-Semaprax-If-Row", MISMATCH = "x-semaprax-source-mismatch";
const big = 9_007_199_254_740_993n;
assert.notEqual(BigInt(Number(big)), big, "the sample must be inexact as a JavaScript number");
const task = (title, points) => ({ title, points, stage: "Open", review: "Open" });

async function account(creator, email, viewer) {
  const password = randomBytes(16).toString("hex");
  const { body: row } = await call(creator, "POST", "/api/member", 201, { body: { email, active: true, viewer, password } });
  const who = actor();
  await call(who, "POST", "/api/session", 200, { body: { login: email, password } });
  const session = await call(who, "GET", "/api/session", 200);
  assert.deepEqual([session.body.id, session.body.email], [row.id, email]);
  who.pin = session.headers.get("x-semaprax-session");
  assert.match(who.pin, /^[0-9a-f]{64}$/);
  return who;
}

async function scenario() {
  // The first password ends the loopback setup mode.
  const owner = await account(actor(), "owner@example.test", false);
  const viewer = await account(owner, "viewer@example.test", true);
  const anonymous = actor();

  // An integer beyond 2^53 survives create, detail and list exactly.
  const large = (await call(owner, "POST", tasks, 201, { body: task("Large", big) })).body;
  const small = (await call(owner, "POST", tasks, 201, { body: task("Small", 2n) })).body;
  assert.equal(large.points, big);
  const largePath = `${tasks}/${large.id}`, smallPath = `${tasks}/${small.id}`;
  const detail = (path) => call(owner, "GET", path, 200);
  const unchanged = async (path, run) => {
    const before = await detail(path);
    const result = await run();
    const after = await detail(path);
    assert.equal(after.text, before.text);
    assert.equal(after.headers.get(ROW), before.headers.get(ROW));
    return result;
  };
  assert.equal((await detail(largePath)).body.points, big);
  assert.deepEqual((await call(owner, "GET", tasks, 200)).body.map((row) => row.points), [big, 2n]);

  // Sign-in is required for reads and writes.
  const addSmall = smallPath + "/actions/add_points";
  await call(anonymous, "GET", tasks, 401);
  await call(anonymous, "GET", "/api/session", 401);
  await unchanged(smallPath, () => call(anonymous, "POST", addSmall, 401, { body: { input_amount: 1n } }));

  // A viewer cannot read tasks above eight points. Hidden equals missing.
  await call(viewer, "GET", largePath, 404);
  await call(viewer, "GET", `${tasks}/999999`, 404);
  await unchanged(largePath, () => call(viewer, "DELETE", largePath, 404));
  assert.deepEqual((await call(viewer, "GET", tasks, 200)).body.map((row) => row.id), [small.id]);
  assert.deepEqual((await call(viewer, "GET", tasks + "/page?limit=1", 200)).body.rows.map((row) => row.id), [small.id]);
  await unchanged(smallPath, () => call(viewer, "POST", addSmall, 403, { body: { input_amount: 1n } }));

  // Typed refusals: the schema rejects what the server rejects by type,
  // while a source rule can be known only to the server.
  for (const points of ["3", 9_223_372_036_854_775_808n])
    await call(owner, "POST", tasks, 400, { body: task("Invalid", points), schemaRejects: true });
  const ruled = await call(owner, "POST", tasks, 400, { body: task("", 1n) });
  assert.ok(ruled.body.errors.length > 0);
  await unchanged(smallPath, () => call(owner, "POST", addSmall, 400, { body: {}, schemaRejects: true }));

  // A declared action with an exact input. The result becomes hidden too.
  await call(viewer, "GET", smallPath, 200);
  assert.equal((await call(owner, "POST", addSmall, 200, { body: { input_amount: big } })).body.points, big + 2n);
  await call(viewer, "GET", smallPath, 404);
  const complete = smallPath + "/actions/complete";
  assert.equal((await call(owner, "POST", complete, 200, { body: {} })).body.stage, "Done");
  await unchanged(smallPath, () => call(owner, "POST", complete, 400, { body: {} }));

  // The digest from an earlier read refuses every stale mutation.
  const guardedAdd = largePath + "/actions/add_points/guarded";
  const stale = { [GUARD]: (await detail(largePath)).headers.get(ROW) };
  await call(owner, "PUT", largePath, 200, { body: task("Renamed", big), headers: stale });
  for (const [method, path, body] of [
    ["PUT", largePath, task("Lost", 1n)], ["DELETE", largePath, undefined], ["POST", guardedAdd, { input_amount: 1n }],
  ]) {
    const refused = await unchanged(largePath, () => call(owner, method, path, 412, { body, headers: stale }));
    assert.equal(refused.headers.get(MISMATCH), null);
  }
  const fresh = await detail(largePath);
  assert.equal(fresh.body.title, "Renamed");
  const added = await call(owner, "POST", guardedAdd, 200,
    { body: { input_amount: 1n }, headers: { [GUARD]: fresh.headers.get(ROW) } });
  assert.equal(added.body.points, big + 1n);

  // A document from another source or projection is refused before a write.
  for (const [name, digest] of Object.entries(pins)) {
    const changed = { ...pins, [name]: digest.slice(0, -1) + (digest.endsWith("0") ? "1" : "0") };
    for (const [method, path, body] of [["GET", tasks, undefined], ["POST", largePath + "/actions/add_points", { input_amount: 1n }]]) {
      const refused = await unchanged(largePath, () => call(owner, method, path, 412, { body, deployment: changed }));
      assert.equal(refused.headers.get(MISMATCH), "1");
    }
  }

  // Helpers, policies and presentation records are neither served nor published.
  for (const [method, path] of [
    ["GET", "/api/task_view"], ["GET", "/api/task_summary"], ["GET", "/api/task_changes"],
    ["POST", largePath + "/actions/can_read"], ["POST", largePath + "/actions/stage_step"],
  ]) {
    assert.equal(operation(method, path), null, `${method} ${path} must not be published`);
    const headers = { ...pins, "X-Semaprax-Session": owner.pin };
    if (method !== "GET") headers["X-CSRF-Token"] = await csrf(owner);
    const reply = await send(owner, method, path, headers, method === "GET" ? undefined : "{}");
    assert.equal(reply.status, 404, `${method} ${path}`);
  }

  // Exercise the remaining Workboard inventory. Use explicit refusals for
  // ticketless creates and status reads, and the disabled password route.
  await call(owner, "GET", "/api/~ready", 204);
  await call(owner, "HEAD", "/api/~ready", 204);
  await call(owner, "GET", "/api/~dashboard", 200);
  await call(owner, "GET", "/api/~labels?entity=task", 200);
  await call(owner, "GET", "/api/audit", 200);
  await call(owner, "GET", "/api/member", 200);
  await call(owner, "GET", "/api/member/page?limit=1", 200);
  for (const entity of ["member", "task"]) {
    const base = "/api/" + entity;
    await call(owner, "GET", base + "/window?page=1", 200);
    await call(owner, "GET", base + "/1/history", 200);
    await call(owner, "GET", base + "/1/links", 200);
    await call(owner, "GET", base + "/once", 428);
    await call(owner, "POST", base + "/once", 428, { body: {} });
  }
  await call(owner, "POST", largePath + "/actions/add_point", 200, { body: {} });
  for (const action of ["add_point", "complete"]) {
    const tag = (await detail(largePath)).headers.get(ROW);
    await call(owner, "POST", largePath + "/actions/" + action + "/guarded", 200,
      { body: {}, headers: { [GUARD]: tag } });
  }
  await call(owner, "GET", "/api/session/all", 200);
  await call(owner, "POST", "/api/session/password", 404, { body: {} });
  await call(owner, "DELETE", "/api/session/others", 204);
  await call(viewer, "DELETE", "/api/session/all", 204);
  const viewerRow = await detail("/api/member/2");
  await call(owner, "PUT", "/api/member/2", 200, {
    body: { email: "viewer@example.test", active: false, viewer: true },
    headers: { [GUARD]: viewerRow.headers.get(ROW) },
  });
  await call(owner, "DELETE", "/api/member/2", 204);

  await call(owner, "DELETE", largePath, 204, { headers: { [GUARD]: (await detail(largePath)).headers.get(ROW) } });
  await call(owner, "GET", largePath, 404);
  await call(owner, "DELETE", "/api/session", 204);
  await call(owner, "GET", "/api/session", 401);
}

// The shared fixture creates its private data under the temporary directory
// and removes it on stop. Keep that inside SCRATCH.
for (const name of ["TMPDIR", "TEMP", "TMP"]) process.env[name] = scratch;
const starting = start(site);
for (const signal of ["SIGINT", "SIGTERM"])
  process.once(signal, () => starting.then(stop, () => {}).finally(() => process.exit(1)));
const fixture = await starting;
try {
  baseURL = fixture.baseURL;
  await scenario();
  const published = Object.entries(doc.paths).flatMap(([path, item]) =>
    Object.keys(item).map(method => method.toUpperCase() + " " + path));
  assert.deepEqual([...observed].sort(), published.sort());
} finally {
  await stop(fixture);
}
console.log(JSON.stringify({ result: "ok", observed: [...observed].sort() }));
