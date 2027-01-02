import * as S from "./schema.js";
import * as rt from "./runtime.js";

const { app, enums, entities } = S, ACC = S.account ?? null;
const ents = Object.fromEntries(entities.map((e) => [e.path, e]));
const PAGE = 25;
const $main = document.getElementById("main");
const $nav = document.getElementById("nav");
const $who = document.getElementById("who");
document.title = app.title;
// This link remains usable when another deployment refuses our module graph.
document.getElementById("spx-reload")?.remove();

// ---- DOM helper: text is always set as text nodes, never as HTML ----
function h(tag, attrs, ...kids) {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs || {})) {
    if (k.startsWith("on")) e.addEventListener(k.slice(2), v);
    else if (k === "class") e.className = v;
    else if (k === "value" || k === "checked" || k === "selected" || k === "disabled") e[k] = v;
    else if (v !== false && v != null) e.setAttribute(k, v === true ? "" : v);
  }
  for (const c of kids.flat(9)) if (c != null && c !== false) e.append(c.nodeType ? c : String(c));
  return e;
}
const link = (href, text, cls) => h("a", { href, class: cls }, text);

// ---- data ----
const sessionHeader = "x-semaprax-session";
const validPin = (pin) => typeof pin === "string" && /^[0-9a-f]{64}$/.test(pin);
function boundHeaders(pin) {
  if (!ACC) return {};
  if (!validPin(pin)) throw new Error("invalid session precondition");
  return { [sessionHeader]: pin };
}
// Both pins apply even before a session exists and before CSRF
// issuance. Report mismatches only at the still-current view's boundary.
class SourceMismatch extends Error {}
// Once advertised, keep guarded actions for this document. A missing
// header on a later response cannot silently relax the requirement.
let requireRowGuards = false;
const LIVE = new Set(entities.filter((e) => e.live).map((e) => e.path));
let viewCursor = null; // opaque position of the current view's first read
const validDigest = value => typeof value === "string" && /^sha256:[0-9a-f]{64}$/.test(value);
async function sourceFetch(url, options = {}) {
  for (const digest of [S.sourceDigest, S.projectionDigest]) {
    if (!validDigest(digest)) throw new SourceMismatch();
  }
  const headers = { ...options.headers, "x-semaprax-source": S.sourceDigest, "x-semaprax-projection": S.projectionDigest };
  // Give each exchange its own deadline. The signal stays attached
  // through body consumption after fetch has returned the headers.
  const response = await fetch(url, { ...options, headers, redirect: "error", signal: options.signal ?? AbortSignal.timeout(30_000) });
  // Follow changes from the oldest read of this view. Later reads can
  // only be newer, and a repeated row is harmless.
  if (LIVE.size) viewCursor ??= response.headers?.get("x-semaprax-live") ?? null;
  if (response.status === 412 && response.headers?.get("x-semaprax-source-mismatch") === "1") {
    // Consume the server's small refusal before discarding the view.
    // The marker remains authoritative even if the body is interrupted.
    await response.text().catch(() => {});
    throw new SourceMismatch();
  }
  if (response.headers?.get("x-semaprax-require-row") === "1") requireRowGuards = true;
  return response;
}
async function api(method, url, pin, body, beginWrite, match, create) {
  // Only session discovery and explicit sign-in start outside a view.
  const unbound = url === "/api/session" && (method === "GET" || method === "POST");
  const headers = unbound ? {} : boundHeaders(pin);
  // The browser supplies the multipart boundary for a form with files.
  if (body && typeof body === "string") headers["content-type"] = "application/json";
  if (!["GET", "HEAD"].includes(method)) {
    const csrf = await sourceFetch("/api/session/csrf", create && !create.ticket
      ? { headers: { "x-semaprax-create-for": create.path } } : {});
    if (csrf.status !== 200) throw new Error("cannot obtain CSRF token");
    headers["x-csrf-token"] = (await csrf.json()).token;
    if (create) {
      if (!create.ticket) {
        const ticket = csrf.headers?.get("x-semaprax-create-ticket");
        if (typeof ticket !== "string" || !/^[0-9a-f]{112}$/.test(ticket)) throw new Error("invalid create ticket");
        create.ticket = ticket;
      }
      headers["x-semaprax-create-ticket"] = create.ticket;
    }
    // A throttled tab may have missed the timer while awaiting CSRF.
    if (pin && pin === PIN && expireIfDue()) return null;
    if (beginWrite && !beginWrite()) return null;
  }
  if (match) headers["x-semaprax-if-row"] = match;
  const changesSession = ACC && (
    (method === "POST" && (url === "/api/session" || url === "/api/session/password")) ||
    (method === "DELETE" && (url === "/api/session" || url === "/api/session/all")));
  let r;
  try { r = await sourceFetch(url, { method, headers, body }); }
  catch (err) {
    // Once dispatched the server may have completed the change even
    // without a readable reply. A marked deployment refusal is definitive.
    if (changesSession && !(err instanceof SourceMismatch)) notifyTabs();
    throw err;
  }
  // A sign-in cookie can take effect before the response body arrives.
  // Notify even if the initiating view is no longer current at that point.
  // A committed sign-out can also return 503 without a structured flag.
  if (changesSession && (r.status === 200 || r.status === 204 ||
      (method === "DELETE" && r.status === 503))) notifyTabs();
  // Session discovery advertises display policy even on the signed-out
  // form. Later responses cannot turn it off for this document.
  if (unbound && method === "GET" && r.headers?.get("x-semaprax-clear-on-hide") === "1")
    clearOnHide = true;
  const text = await r.text();
  let data = null;
  if (text) try { data = rt.parseJSON(text); } catch { /* non-JSON body */ }
  if (changesSession && method === "POST" && r.status === 503 && data?.committed === true) notifyTabs();
  const received = unbound && method === "GET" && r.status === 200 ? r.headers?.get(sessionHeader) : null;
  const passwordChange = method === "GET" && url === "/api/session/all" &&
    r.headers?.get("x-semaprax-password-change") === "1";
  const remaining = received ? r.headers.get("x-semaprax-session-remaining-ms") : null;
  return { status: r.status, data, pin: received, remaining, passwordChange };
}
let D = Object.create(null); // path -> readable rows (with .$c computed values as served)
let I = Object.create(null); // path -> Map(id -> row), or Map(id -> string) for label-only dependencies
let PIN = null; // in-memory precondition for the displayed session only
let ME = null, SETUP = false; // signed-in account row; setup mode
const badNumber = (f, v) => ["int", "ref", "float"].includes(f.type) && !rt.isJSONNumber(v);
function decode(e, o) {
  // A projected row has only its published fields. Never render a wider one.
  if (e.projected && !exactKeys(o, "id", ...e.fields.map((f) => f.name))) throw new Error("invalid row for " + e.path);
  const { row, errors } = rt.decodeRow(e, enums, o, true);
  if (errors.length || !rt.isJSONNumber(o.id) || row.id === undefined || row.id <= 0n ||
      e.fields.some((f) => badNumber(f, o[f.name]))) throw new Error("invalid row for " + e.path);
  row.$c = rt.decodeComputed(e, enums, o);
  for (const c of e.computed || []) {
    const v = o[c.name];
    if (typeof row.$c[c.name] === "object" ? typeof v?.error !== "string" : badNumber(c, v))
      throw new Error("invalid computed value for " + e.path);
  }
  return row;
}
const validId = (id) => /^[1-9]\d{0,18}$/.test(id) && (id.length < 19 || id <= "9223372036854775807");

// The same destination controls both reads and rendering. Only a schema
// path and a canonical positive signed i64 can enter a row request.
function destination(hash) {
  const [path, id, action, extra] = hash.replace(/^#\/?/, "").split("/", 4);
  if (extra !== undefined || (action !== undefined && action !== "edit")) return {};
  if (!path && id === undefined) return { kind: "dashboard" };
  if (path === "~audit" && id === undefined) return { kind: "audit", path };
  if (ACC && path === "~sessions" && id === undefined) return { kind: "sessions", path };
  if (!Object.hasOwn(ents, path)) return {};
  const e = ents[path];
  // No form exists for a server-only entity, even through a typed address.
  if (e.projected && (id === "new" || action)) return {};
  if (!id && !action) return { kind: "list", path, e };
  if (id === "new" && !action) return { kind: "new", path, e };
  if (!validId(id)) return { kind: "missing", path, e, id };
  return { kind: action || "detail", path, e, id, key: BigInt(id) };
}

function collections({ kind, e }, me, setup) {
  const full = new Set(), labels = new Set();
  const references = (fields) => {
    for (const f of fields) if (f.type === "ref") labels.add(f.ref);
  };
  if (kind === "audit") {
    if (!canAudit(me, setup)) return { needed: [], lookup: [] };
    for (const entity of entities) references(entity.fields); // changes can span all entities
  } else if (kind === "detail" || kind === "new" || kind === "edit") {
    if ((kind === "new" || kind === "edit") && rt.keysOf(e, ACC).length) full.add(e.path);
    references(e.fields);
  }
  // Detail and form views still index their destination by row.
  // A projected detail has no history, so it needs no actor labels.
  if (ACC && (kind === "audit" || (kind === "detail" && !e.projected))) labels.add(ACC.entity);
  if (e && labels.has(e.path)) full.add(e.path);
  return {
    needed: entities.filter(({ path }) => full.has(path)),
    lookup: entities.filter(({ path }) => labels.has(path) && !full.has(path)),
  };
}

const exactKeys = (o, ...names) => o && typeof o === "object" && !Array.isArray(o) &&
  Object.keys(o).length === names.length && names.every((name) => Object.hasOwn(o, name));

function labelMap(entity, items, require) {
  require(Array.isArray(items));
  const labels = new Map();
  for (const item of items) {
    require(exactKeys(item, "id", "label") && rt.isJSONNumber(item.id));
    const [id] = rt.decodeValue({ type: "int" }, enums, item.id);
    const [label] = rt.decodeValue({ type: "string" }, enums, item.label);
    require(id > 0n && !labels.has(id) && label !== undefined);
    if (entity.label === "id") require(label === `#${id}`);
    labels.set(id, label);
  }
  return labels;
}

function decodeLabels(lookup, { status, data }, index) {
  const require = (ok) => { if (!ok) throw new Error("invalid labels (" + status + ")"); };
  require(status === 200 && Array.isArray(data) && data.length === lookup.length);
  lookup.forEach((entity, i) => {
    const group = data[i];
    require(exactKeys(group, "entity", "labels") && group.entity === entity.path);
    index[entity.path] = labelMap(entity, group.labels, require);
  });
}

function decodeCount(value, require) {
  require(rt.isJSONNumber(value));
  const n = Number(rt.decodeValue({ type: "int" }, enums, value)[0]);
  require(Number.isSafeInteger(n) && n >= 0);
  return n;
}

const LINK_LIMIT = 5;

// Backlinks are per field. A subset of rows cannot stand in for all actor
// or outgoing reference labels, even if they refer to the same entity.
function decodeLinks(incoming, { status, data }) {
  const require = (ok) => { if (!ok) throw new Error("invalid links (" + status + ")"); };
  require(status === 200 && Array.isArray(data) && data.length === incoming.length);
  return incoming.map(({ entity, field }, i) => {
    const group = data[i];
    require(exactKeys(group, "entity", "field", "total", "labels") &&
      group.entity === entity.path && group.field === field.name);
    const total = decodeCount(group.total, require);
    require(Array.isArray(group.labels) && group.labels.length === Math.min(total, LINK_LIMIT));
    return { entity, field, total, labels: labelMap(entity, group.labels, require) };
  });
}

const sameSession = (me, setup, pin) => PIN === pin && ME?.id === me?.id && SETUP === setup;

function singleRow(e, key, status, data) {
  if (status !== 200 || !data || Array.isArray(data)) throw new Error("invalid row for " + e.path + " (" + status + ")");
  const row = decode(e, data);
  if (row.id !== key) throw new Error("wrong row id for " + e.path);
  return row;
}

// Consume the public server snapshot on the first route only. A hash
// is invisible to the server, so a deep link must discard its dashboard.
function takeDashboard(target) {
  const { dashboard, source, projection } = $main.dataset;
  if (dashboard === undefined && source === undefined && projection === undefined) return null;
  delete $main.dataset.dashboard;
  delete $main.dataset.source;
  delete $main.dataset.projection;
  if (ACC || target.kind !== "dashboard") {
    $main.replaceChildren();
    return null;
  }
  if (source !== S.sourceDigest || projection !== S.projectionDigest ||
      !validDigest(source) || !validDigest(projection)) throw new SourceMismatch();
  let data;
  try { data = rt.parseJSON(dashboard); } catch { throw new Error("invalid dashboard"); }
  return rt.dashboardData(data, S);
}

async function loadRoute(target, me, setup, pin, current, initial, retryState) {
  const { kind, e, key } = target;
  const rows = Object.create(null), index = Object.create(null);
  if (kind === "dashboard") {
    if (initial) return { rows, index, tiles: initial };
    const { status, data } = await api("GET", "/api/~dashboard", pin);
    if (!current() || (ACC && status === 401)) return null;
    if (status !== 200) throw new Error("invalid dashboard (" + status + ")");
    return { rows, index, tiles: rt.dashboardData(data, S) };
  }
  if (kind === "sessions") {
    if (!me) return { rows, index }; // Setup is not a signed-in session.
    const { status, data, passwordChange } = await api("GET", "/api/session/all", pin);
    if (!current() || status === 401) return null;
    const require = ok => { if (!ok) throw new Error("invalid session summary (" + status + ")"); };
    require(status === 200 && exactKeys(data, "active", "issuedAt", "expiresAt"));
    const active = decodeCount(data.active, require);
    const issuedAt = decodeCount(data.issuedAt, require), expiresAt = decodeCount(data.expiresAt, require);
    require(active > 0 && issuedAt < expiresAt && expiresAt <= 8_640_000_000_000_000);
    return { rows, index, sessions: { active, issuedAt, expiresAt, passwordChange } };
  }
  if (kind === "list") {
    // Reuse search terms only for the same session. Labels belong to this
    // window, never a previous filter, page or navigation.
    const state = (sameSession(me, setup, pin) && LS[e.path]) || retryState || newListState(e);
    const response = await readWindow(e, state, pin);
    if (!current() || (ACC && response.status === 401)) return null;
    const result = decodeWindow(e, state, response);
    return { rows, index: result.index, listing: { state, result } };
  }
  const { needed, lookup } = collections(target, me, setup);
  // Skip the single read when keys, self-references or actors already need all rows.
  if ((kind === "detail" || kind === "edit") && !needed.includes(e)) {
    const { status, data } = await api("GET", "/api/" + e.path + "/" + key, pin);
    if (!current() || (ACC && status === 401)) return null;
    if (status === 404) return { rows, index };
    const row = singleRow(e, key, status, data);
    rows[e.path] = [row];
    index[e.path] = new Map([[key, row]]);
  }
  const reads = needed.map((entity) => api("GET", "/api/" + entity.path, pin));
  // Keep large audit views below the server's request-header limit.
  // Never split an encoded path, and validate every batch before publishing.
  const batches = [];
  let query = "", batch = [];
  for (const entity of lookup) {
    const pair = "entity=" + encodeURIComponent(entity.path);
    if (query && query.length + 1 + pair.length > 4096) {
      batches.push(batch);
      reads.push(api("GET", "/api/~labels?" + query, pin));
      query = ""; batch = [];
    }
    query += (query ? "&" : "") + pair;
    batch.push(entity);
  }
  if (query) {
    batches.push(batch);
    reads.push(api("GET", "/api/~labels?" + query, pin));
  }
  const incoming = [];
  if (kind === "detail") {
    for (const entity of entities) for (const field of entity.fields)
      if (field.type === "ref" && field.ref === e.path) incoming.push({ entity, field });
    if (incoming.length) reads.push(api("GET", `/api/${e.path}/${key}/links?limit=${LINK_LIMIT}`, pin));
  }
  const res = await Promise.all(reads);
  if (!current() || (ACC && res.some((r) => r.status === 401))) return null;
  const linked = incoming.length ? res.pop() : null;
  // The parent may have disappeared or become unreadable since its first read.
  if (linked?.status === 404) return { rows: Object.create(null), index: Object.create(null) };
  const links = linked ? decodeLinks(incoming, linked) : [];
  batches.forEach((group, i) => decodeLabels(group, res[needed.length + i], index));
  needed.forEach((entity, i) => {
    const { status, data } = res[i];
    const path = entity.path;
    if (status !== 200 || !Array.isArray(data)) throw new Error("invalid collection for " + path + " (" + status + ")");
    rows[path] = data.map((o) => decode(entity, o));
    index[path] = new Map(rows[path].map((r) => [r.id, r]));
    if (index[path].size !== data.length) throw new Error("duplicate id for " + path);
  });
  return { rows, index, links };
}
// ---- permissions (the server stays authoritative) ----
const free = () => !ACC || SETUP;
const pass = (p, r, u) => { try { return p.test(r, u) === true; } catch { return false; } };
// Projected entities ship no policy and accept no generic write, even in setup.
const canW = (e, r) => !e.projected && (free() || !e.canWrite || pass(e.canWrite, r, ME));
// A deletion policy only narrows write access, and setup does not waive it.
const canD = (e, r) => canW(e, r) &&
  (!Object.hasOwn(e, "canDelete") || (!free() && !!ME && pass(e.canDelete, r, ME)));
const canNew = (e) => !e.projected && rt.canNew({ free: free(), u: ME }, e);
const canAudit = (me = ME, setup = SETUP) => !ACC || setup || !ents[ACC.entity].canWrite || pass(ents[ACC.entity].canWrite, me, me);

const colsOf = (e) => [{ name: "id", type: "int", id: true }, ...e.fields, ...(e.computed || []).map((c) => ({ ...c, computed: true }))];
// Table metadata changes only presentation. Keep the original column name,
// type and computed marker for window sorting and cell lookup.
function tableColumns(e) {
  const cols = colsOf(e);
  if (!e.table) return cols;
  const byName = new Map(cols.map((c) => [c.name, c]));
  return [cols[0], ...e.table.map(({ name, label }) => ({ ...byName.get(name), heading: label }))];
}
const valOf = (row, c) => (c.computed ? row.$c[c.name] : row[c.name]);
const isErr = (v) => v !== null && typeof v === "object";
const rowLabel = (e, r) => e.label === "id" ? "#" + r.id : String(r[e.label]);
function labelOf(path, id) {
  const e = ents[path], r = I[path] && I[path].get(id);
  if (typeof r === "string") return r;
  if (!r) return `#${id}` + (ACC ? "" : " (missing)");
  return rowLabel(e, r);
}
function cell(c, v) {
  if (c.type === "upload") return `${v.name} (${v.size} bytes)`;
  if (isErr(v)) return h("span", { class: "warn" }, "⚠ " + v.error);
  if (c.type === "ref") return I[c.ref] && I[c.ref].has(v) ? link(`#/${c.ref}/${v}`, labelOf(c.ref, v)) : h("span", { class: ACC ? "mut" : "warn" }, labelOf(c.ref, v));
  if (c.id) return String(v);
  if (c.type === "bool") return v ? "yes" : "no";
  return String(v);
}
const numeric = (c) => c.type === "int" || c.type === "float";
const cmp = (a, b) => (isErr(a) || isErr(b) ? isErr(a) - isErr(b) : a < b ? -1 : a > b ? 1 : 0);
const flash = (msg) => { const old = document.getElementById("flash"); if (old) old.remove(); if (msg) $main.prepend(h("div", { class: "flash", id: "flash", role: "alert" }, msg)); };

// ---- views ----
// A view has only the current readable row. Its results can fill text slots
// and select a predefined emphasis, never supply markup, links or CSS.
function customView(e, row, href) {
  const fallback = row.id === undefined ? "Draft" : `#${row.id}`;
  const title = (text) => href ? link(href, text, "view-title") : h("h2", { class: "view-title" }, text);
  try {
    const v = e.view(row);
    return h("div", { class: "custom-view" + (v.highlight ? " is-highlighted" : "") },
      h("div", { class: "view-line" }, title(v.title || fallback),
        v.badge && h("span", { class: "view-badge" }, v.badge)),
      v.subtitle && h("p", { class: "view-subtitle" }, v.subtitle));
  } catch {
    // A checked presentation trap is local to this row and grants no action.
    return h("div", { class: "custom-view view-failed" }, title(fallback),
      h("p", { role: "status" }, "View unavailable"));
  }
}

// The board is a second projection of the same visible page. Never synthesize
// a transition here. The edit form intersects workflow edges and row policy.
function workflowBoard(e, field, rows) {
  const lanes = new Map(enums[field.enum].map((name) => [name, []]));
  for (const row of rows) lanes.get(row[field.name]).push(row);
  const tags = rt.boardTags(e, field);
  const card = (r) => {
    const href = `#/${e.path}/${r.id}`;
    return h("li", { class: "ticket" },
      h("div", { class: "ticket-top" }, h("span", {}, `#${r.id}`),
        canW(e, r) && link(href + "/edit", "Edit")),
      e.view ? customView(e, r, href) : link(href, rowLabel(e, r) || `#${r.id}`, "ticket-title"),
      tags.map((f) => h("div", { class: "ticket-meta" },
        h("span", {}, f.name), h("span", {}, cell(f, r[f.name])))));
  };
  return h("div", { class: "board", role: "region", "aria-label": "Workflow by " + field.name, tabindex: "0" },
    [...lanes].map(([name, group]) => h("section", { class: "lane", "aria-label": name },
      h("div", { class: "lane-head" }, h("h2", {}, name), h("span", {}, group.length)),
      group.length ? h("ul", {}, group.map(card)) : h("p", { class: "empty" }, "No rows on this page"))));
}

// A plain navigation cannot send source or session preconditions. Fetch the exact
// bytes for this view and keep the download URL local and short lived.
async function exportCsv(url, filename, current, what = "CSV") {
  const pin = PIN;
  if (!current()) return;
  try {
    const res = await sourceFetch(url, { headers: boundHeaders(pin) });
    if (!current()) return;
    if (ACC && res.status === 401) return signIn();
    if (res.status !== 200) throw new Error(what + " unavailable");
    const file = await res.blob();
    if (!current()) return;
    const href = URL.createObjectURL(file);
    try { h("a", { href, download: filename }).click(); }
    finally { setTimeout(() => URL.revokeObjectURL(href), 0); }
  } catch (err) {
    if (!current()) return;
    if (err instanceof SourceMismatch) return requireReload();
    flash(what + " download failed.");
  }
}

const LS = Object.create(null); // per-entity list state
function newListState(e) {
  return { q: "", sort: null, dir: 1, filters: Object.create(null), page: 1, board: e.view ? ":cards" : "" };
}
const filterable = (f) => f.type === "enum" || f.type === "bool" || f.type === "ref";
function addFilters(params, e, state) {
  if (state.q) params.set("q", state.q);
  for (const f of e.fields) {
    const value = state.filters[f.name];
    if (!filterable(f) || !value) continue; // "false" is a selection, "" means all.
    const bare = params.has("format") && f.type === "enum" && f.name !== "q" && f.name !== "format";
    params.set(bare ? f.name : "filter." + f.name, value);
  }
}
function readWindow(e, state, pin) {
  const params = new URLSearchParams({ page: String(state.page) });
  addFilters(params, e, state);
  if (state.sort) {
    params.set("sort", state.sort);
    params.set("dir", state.dir > 0 ? "asc" : "desc");
  }
  if (rt.windowReferences(e).length) params.set("labels", "page");
  return api("GET", "/api/" + e.path + "/window?" + params, pin);
}

function decodeWindow(e, state, { status, data }) {
  // A gateway failure is an outage. Repeating any other bad answer's query
  // could fail forever, so Retry then starts with fresh controls.
  const invalid = () => Object.assign(new Error("invalid window (" + status + ")"), { answered: status < 502 });
  const require = (ok) => { if (!ok) throw invalid(); };
  const refs = rt.windowReferences(e);
  require(status === 200 && exactKeys(data, "page", "total", "rows", ...(refs.length ? ["labels"] : [])) && Array.isArray(data.rows));
  const page = decodeCount(data.page, require), total = decodeCount(data.total, require), pages = Math.max(1, Math.ceil(total / PAGE));
  require(pages <= 2147483647 && page === Math.min(state.page, pages));
  require(data.rows.length === Math.min(PAGE, total - (page - 1) * PAGE));
  const cols = colsOf(e), sort = cols.find((c) => c.name === state.sort);
  const keys = cols.map((c) => c.name), ids = new Set(), rows = [];
  for (const item of data.rows) {
    require(exactKeys(item, ...keys));
    let row;
    try { row = decode(e, item); } catch { throw invalid(); }
    require(!ids.has(row.id));
    ids.add(row.id);
    for (const c of e.computed || []) {
      if (isErr(row.$c[c.name])) require(exactKeys(item[c.name], "error"));
    }
    if (sort && rows.length) require(state.dir * cmp(valOf(rows.at(-1), sort), valOf(row, sort)) <= 0);
    rows.push(row);
  }
  const index = Object.create(null);
  if (refs.length) {
    const targets = rt.windowTargets(entities, refs, rows);
    decodeLabels(targets.map((t) => t.entity), { status, data: data.labels }, index);
    for (const { entity, ids } of targets) {
      let previous = -1;
      for (const id of index[entity.path].keys()) {
        const rank = ids.get(id);
        require(rank !== undefined && rank > previous);
        previous = rank;
      }
    }
  }
  return { page, pages, total, rows, index };
}

function listView(e, listing, current) {
  const S = listing.state, pin = PIN;
  LS[e.path] = S;
  let result = listing.result, serial = 0, searchTimer = null, composing = false;
  const cols = tableColumns(e), strs = e.fields.filter((f) => f.type === "string");
  const workflows = rt.workflowFields(e);
  const box = h("div", { class: "wrap" }), csv = h("a", { class: "btn", download: e.path + ".csv" }, "Export CSV");
  const buttons = [];
  const invalidRefs = new Set();
  const active = () => current() && box.isConnected;
  // Preserve the filter controls and caret, but remove every action on the
  // old page immediately. Only the newest request on this route may settle.
  function refresh(focusSelector, defer = false) {
    clearTimeout(searchTimer);
    searchTimer = null;
    const mine = ++serial;
    const live = () => mine === serial && active();
    const restore = focusSelector && box.contains(document.activeElement);
    result = null;
    box.replaceChildren(h("p", { role: "status" }, "Loading…"));
    csv.removeAttribute("href");
    csv.onclick = null;
    if (invalidRefs.size) {
      box.replaceChildren(h("p", { role: "alert" },
        "Enter a whole ID from 1 to 9223372036854775807 without leading zeros, or clear the filter for " +
        [...invalidRefs].join(", ") + "."));
      return;
    }
    if (composing) return;
    if (defer) {
      searchTimer = setTimeout(() => {
        if (!live()) return;
        searchTimer = null;
        void loadWindow(live);
      }, 200);
    } else {
      void loadWindow(live, restore && focusSelector);
    }
  }
  async function loadWindow(live, restoreSelector) {
    try {
      const response = await readWindow(e, S, pin);
      if (!live()) return;
      if (ACC && response.status === 401) return signIn();
      result = decodeWindow(e, S, response);
      I = result.index;
      draw();
      if (restoreSelector && document.activeElement === document.body) {
        const target = box.querySelector(restoreSelector);
        (target?.disabled ? box.querySelector(".pager button:enabled") : target)?.focus();
      }
    } catch (err) {
      if (live()) unavailable(err);
    }
  }
  const table = (page) => {
    function sort(c) {
      S.dir = S.sort === c.name ? -S.dir : 1;
      S.sort = c.name;
      void refresh("th:nth-child(" + (cols.indexOf(c) + 1) + ") button");
    }
    return h("table", {},
      h("thead", {}, h("tr", {}, cols.map((c) => h("th", { scope: "col",
        "aria-sort": S.sort === c.name ? (S.dir > 0 ? "ascending" : "descending") : null },
        h("button", { class: "sort", onclick: (ev) => active() && ev.currentTarget.isConnected && sort(c) },
          c.heading ?? c.name, S.sort === c.name && h("span", { "aria-hidden": "true" }, S.dir > 0 ? " ▲" : " ▼")))),
        h("th", { scope: "col" }, "Actions"))),
      h("tbody", {}, page.map((r) => h("tr", {},
        cols.map((c) => h("td", { class: numeric(c) ? "num" : "" }, cell(c, valOf(r, c)))),
        h("td", {}, link(`#/${e.path}/${r.id}`, "view"), canW(e, r) && [" ", link(`#/${e.path}/${r.id}/edit`, "edit")],
          canD(e, r) && [" ", h("button", { class: "del", onclick: (ev) => active() && ev.currentTarget.isConnected && del(e, r) }, "delete")])))));
  };
  const draw = () => {
    for (const [name, button] of buttons) button.setAttribute("aria-pressed", String(name === S.board));
    if (!result) return;
    const { rows: page, pages, total } = result;
    S.page = result.page;
    const go = (d) => (ev) => {
      if (!active() || !ev.currentTarget.isConnected) return;
      S.page += d;
      void refresh(d < 0 ? ".pager button:first-child" : ".pager button:last-child");
    };
    const shown = serial;
    const fresh = () => active() && shown === serial;
    const qs = new URLSearchParams({ format: "csv" });
    addFilters(qs, e, S);
    const url = `/api/${e.path}?${qs}`;
    csv.href = url;
    csv.onclick = (event) => {
      event.preventDefault();
      if (fresh()) void exportCsv(url, csv.download, fresh);
    };
    const field = workflows.find((f) => f.name === S.board);
    box.replaceChildren(
      field ? workflowBoard(e, field, page) :
        S.board === ":cards" ? h("ul", { class: "view-grid" }, page.map((r) =>
          h("li", {}, customView(e, r, `#/${e.path}/${r.id}`)))) :
        h("div", { class: "table-scroll" }, table(page)),
      ...(total ? [] : [h("p", { class: "mut" }, "No rows.")]),
      h("div", { class: "bar pager" }, h("button", { disabled: S.page === 1, onclick: go(-1) }, "‹ Prev"),
        h("span", { role: "status" }, `Page ${S.page} of ${pages} · ${total} rows`),
        h("button", { disabled: S.page >= pages, onclick: go(1) }, "Next ›")));
  };
  const reset = () => { S.page = 1; void refresh(); };
  const view = (name, title) => {
    const button = h("button", { onclick: () => { if (active()) { S.board = name; draw(); } } }, title);
    buttons.push([name, button]);
    return button;
  };
  const switcher = (e.view || workflows.length > 0) && h("div", { role: "group", "aria-label": "View", class: "views" },
    e.view && view(":cards", "Cards"), view("", "List"), workflows.map((f) => view(f.name, workflows.length === 1 ? "Board" : "Board by " + f.name)));
  function filterControl(f) {
    const attrs = { "aria-label": "filter " + f.name };
    if (f.type === "ref") {
      // Keep invalid drafts local to this view. Neither a different control
      // nor a late response can restore actions for a previous selection.
      return h("label", {}, f.name, h("input", { ...attrs, type: "text", inputmode: "numeric",
        placeholder: "All IDs", value: S.filters[f.name] || "", oninput: (ev) => {
          if (!active()) return;
          const input = ev.target, invalid = input.value !== "" && !validId(input.value);
          input.setAttribute("aria-invalid", String(invalid));
          if (invalid) invalidRefs.add(f.name);
          else {
            invalidRefs.delete(f.name);
            S.filters[f.name] = input.value;
          }
          reset();
        } }));
    }
    const choices = f.type === "bool" ? ["true", "false"] : enums[f.enum];
    return h("select", { ...attrs, onchange: (ev) => { if (active()) { S.filters[f.name] = ev.target.value; reset(); } } },
      h("option", { value: "" }, `${f.name}: all`),
      choices.map((c) => h("option", { value: c, selected: S.filters[f.name] === c }, c)));
  }
  function searchChanged(event) {
    if (!active()) return;
    // Keep an unfinished input method draft out of both requests and LS.
    // Invalidate existing rows immediately, even before the first input.
    if (event.type === "compositionstart" || event.isComposing) {
      if (!composing) {
        composing = true;
        refresh();
      }
      return;
    }
    const committed = event.type === "compositionend";
    if (composing && !committed) return;
    composing = false;
    const value = event.target.value;
    if (!committed && value === S.q) return; // final input after compositionend
    S.q = value;
    S.page = 1;
    refresh(null, value !== "");
  }
  const bar = h("div", { class: "bar filters" }, switcher,
    strs.length > 0 && h("input", {
      type: "search", placeholder: "Search " + strs.map((f) => f.name).join(", "), value: S.q, "aria-label": "search",
      oninput: searchChanged, oncompositionstart: searchChanged, oncompositionend: searchChanged,
      onkeydown: (event) => {
        if (event.key === "Enter" && !event.isComposing && !composing && active() && searchTimer !== null) reset();
      },
    }),
    e.fields.filter(filterable).map(filterControl),
    h("span", { class: "grow" }), csv, canNew(e) && link("#/" + e.path + "/new", "+ New " + e.name, "btn pri"));
  // A live change rereads this window in place. Keep the old rows until the
  // new ones are checked, and never move focus onto a different row's button.
  async function refreshLive() {
    if (!active() || composing || invalidRefs.size || searchTimer !== null) return; // a fresh read follows
    if (!result) return markLive(); // the read in flight may predate the change
    const shown = serial;
    const fresh = () => active() && shown === serial;
    try {
      const response = await readWindow(e, S, pin);
      if (!fresh()) return;
      if (ACC && response.status === 401) return signIn();
      const next = decodeWindow(e, S, response);
      const focus = box.contains(document.activeElement) && document.activeElement;
      const href = focus && focus.getAttribute("href"), heading = focus && focus.closest("th");
      const left = box.querySelector(".table-scroll")?.scrollLeft;
      result = next;
      I = next.index;
      draw();
      if (left) box.querySelector(".table-scroll").scrollLeft = left;
      if (href) [...box.querySelectorAll("a")].find((a) => a.getAttribute("href") === href)?.focus();
      else if (heading) box.querySelector(`th:nth-child(${heading.cellIndex + 1}) button`)?.focus();
    } catch (err) {
      if (!fresh()) return;
      if (err instanceof SourceMismatch) return requireReload();
      markLive(5000);
    }
  }
  draw();
  const root = h("div", {}, h("h1", {}, e.name + " list"), bar, box);
  root.refreshLive = refreshLive;
  return root;
}

// One audit entry as a list item: time, actor, action, then field: old -> new.
function entryView(en, withRow) {
  const e = ents[en.entity], id = rt.decodeValue({ type: "int" }, enums, en.id)[0];
  const byId = en.by === null ? null : rt.decodeValue({ type: "int" }, enums, en.by)[0];
  const by = byId === null ? (ACC ? "setup" : "anonymous") : ACC ? labelOf(ACC.entity, byId) : `#${byId}`;
  const disp = (f, v) => { if (v === null) return "—"; if (!f) return String(v); const [d] = rt.decodeValue(f, enums, v); return d === undefined ? "?" : cell(f, d); };
  return h("li", {}, h("span", { class: "mut" }, `${en.at} · ${by} · `), en.action,
    withRow && [" ", e ? link(`#/${e.path}/${id}`, `${e.name} ${id}`) : `${en.entity} ${id}`],
    h("ul", {}, Object.entries(en.changes || {}).map(([k, [a, b]]) => {
      const f = e && e.fields.find((x) => x.name === k);
      return h("li", {}, k + ": ", disp(f, a), " → ", disp(f, b));
    })));
}
function historyBox(url, withRow) {
  const box = h("div", {}, h("p", { class: "mut" }, "Loading…"));
  const my = seq, hash = location.hash;
  const current = () => my === seq && hash === location.hash && !expireIfDue();
  api("GET", url, PIN).then((res) => {
    if (!current()) return;
    if (ACC && res.status === 401) return signIn();
    box.replaceChildren(Array.isArray(res.data) && res.data.length
      ? h("ul", { class: "hist" }, [...res.data].reverse().map((en) => entryView(en, withRow)))
      : h("p", { class: "mut" }, Array.isArray(res.data) ? "No history." : (res.data && res.data.error) || "history unavailable"));
  }).catch((err) => {
    if (!current()) return;
    if (err instanceof SourceMismatch) return requireReload();
    box.textContent = "history unavailable";
  });
  return box;
}

function actionControl(field) {
  if (field.type === "enum") return h("select", {}, enums[field.enum].map((c) => h("option", { value: c }, c)));
  if (field.type === "bool") return h("input", { type: "checkbox" });
  if (field.type === "string" || field.type === "char") return h("textarea", { rows: 2 });
  // Keep the decimal spelling intact until decodeRow checks the exact range.
  return h("input", { type: "text", inputmode: field.type === "int" ? "numeric" : "decimal" });
}

// One choice for this page, including detail redraws after a successful action.
// Never persist the preference or an opened row across document loads.
let guardActions = false;

// Announce an action only on the refreshed row it started, in the same
// session. Any newer route, notice or sign-in owns the page and its focus.
let confirmation = null; // { node, hash, pin } for the displayed row
async function confirmAction(e, row, label) {
  const view = visible, pin = PIN, refreshed = route(), mine = seq;
  await refreshed;
  if (mine !== seq || visible === view || !visible.current() || pin !== PIN || !I[e.path]?.has(row.id)) return;
  const node = h("p", { class: "banner", id: "flash", role: "status", tabindex: "-1" },
    `${label} completed for ${e.name} #${row.id}.`);
  flash(null);
  confirmation = { node, hash: location.hash, pin };
  $main.prepend(node);
  // The redraw removed the used control. Leave any other focus alone.
  if (document.activeElement === document.body) node.focus();
}

// Check a local proposal for availability only. Send the declared arguments,
// never the previewed row. The server applies them to its own current data.
function rowActions(e, row) {
  // The browser cannot evaluate a projected entity's write policy or action
  // body. Offer its actions to any reader and let the server decide.
  if (!e.actions?.length || (!e.projected && !canW(e, row)) || ACC?.entity === e.path) return null;
  // Declared actions require a signed-in account, which setup mode lacks.
  if (SETUP && e.routes?.length) return null;
  // A browser session can never satisfy a verified route, so do not offer it.
  const offered = e.actions.filter((action) =>
    !e.routes?.some((r) => r.action === action.name && r.access.startsWith("verified:")));
  if (!offered.length) return null;
  const guard = h("input", { type: "checkbox", checked: requireRowGuards || guardActions, disabled: requireRowGuards, autocomplete: "off" });
  guard.addEventListener("change", () => {
    if (!requireRowGuards && guard.isConnected && visible.current()) guardActions = guard.checked;
  });
  const buttons = offered.map((action) => {
    const label = action.name[0].toUpperCase() + action.name.slice(1).replaceAll("_", " ");
    const check = (args) => {
      if (e.projected) return "";
      try {
        const proposed = action.apply(row, args);
        proposed.id = row.id;
        if (!canW(e, proposed)) return "This action is not permitted.";
        if (rt.stepErrors(e, enums, proposed, row).length || rt.evalRules(e, proposed).length)
          return "This change would violate a workflow or validation rule.";
        return "";
      } catch (error) {
        if (error instanceof rt.Trap && error.code === "overflow") return "This change would overflow.";
        return "Action requirements are not met.";
      }
    };
    // A declared path is the only path for its action. It takes the row guard
    // from the header alone, without a separate guarded path.
    const declared = e.routes?.find((r) => r.action === action.name);
    const endpoint = declared ? declared.path.replace("{id}", String(row.id)) : `/api/${e.path}/${row.id}/actions/${action.name}`;
    const send = async (body) => {
      const original = requireRowGuards || guard.checked ? { entity: e, row } : null;
      guard.disabled = true;
      try {
        await mutate("POST", original && !declared ? endpoint + "/guarded" : endpoint, body, (res) => {
          if (res.status === 200) return confirmAction(e, row, label);
          if (original && res.status === 412) {
            return flash(h("div", {}, "This row changed. Review the latest values before trying again.",
              compareChanges(e, row, visible.current)));
          }
          flash(res.status === 403 ? "This action is not permitted." : "Action unavailable. Refresh to see the current row.");
        }, original);
      } finally {
        if (requireRowGuards) guard.checked = true;
        guard.disabled = requireRowGuards;
      }
    };
    if (action.inputs?.length) return actionForm(action, label, check, send);
    const allowed = !check();
    const button = h("button", { type: "button", disabled: !allowed }, label);
    button.addEventListener("click", async () => {
      if (!button.isConnected || !allowed || visible.busy || !visible.current()) return;
      button.disabled = true;
      await send("{}");
      if (button.isConnected && visible.current()) button.disabled = false;
    });
    return button;
  });
  return h("div", { class: "bar row-actions", role: "group", "aria-label": e.name + " actions" },
    h("label", {}, guard, "Require unchanged row"), buttons);
}

function actionForm(action, label, check, send) {
  const shape = { fields: action.inputs }, controls = Object.create(null);
  const feedback = h("div", { id: "action-error-" + action.name, class: "err", role: "status" });
  const caption = (name) => {
    const suffix = name.slice("input_".length).replaceAll("_", " ");
    return suffix[0].toUpperCase() + suffix.slice(1);
  };
  const labels = action.inputs.map((f) => {
    const control = controls[f.name] = actionControl(f);
    control.setAttribute("aria-describedby", feedback.id);
    return h("label", {}, caption(f.name), control);
  });
  const submit = h("button", { type: "submit" }, label);
  const form = h("form", { "aria-label": label, novalidate: true }, labels, feedback, submit);
  const refresh = () => {
    const raw = Object.create(null);
    for (const f of action.inputs) {
      const control = controls[f.name];
      raw[f.name] = f.type === "bool" ? control.checked : control.value;
    }
    const { row, errors } = rt.decodeRow(shape, enums, raw);
    const error = errors[0];
    const message = error ? caption(error.field) + " " + error.message : check(row);
    feedback.textContent = message;
    submit.disabled = !!message;
    return message ? null : row;
  };
  form.addEventListener("input", refresh);
  form.addEventListener("change", refresh);
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    if (!form.isConnected || visible.busy || !visible.current()) return;
    const inputs = refresh();
    if (!inputs) return;
    submit.disabled = true;
    for (const control of Object.values(controls)) control.disabled = true;
    await send(rt.toJSON(shape, inputs));
    if (form.isConnected && visible.current()) {
      for (const control of Object.values(controls)) control.disabled = false;
      refresh();
    }
  });
  refresh();
  return form;
}

function detailView(e, row, links, current) {
  const back = links.map(({ entity, field, total, labels }) => h("div", {},
    h("h2", {}, `${entity.name} (via ${field.name}) · ${total}`),
    total > labels.size && h("p", { class: "mut" }, `Showing the first ${labels.size} of ${total}.`),
    labels.size > 0 && h("button", { onclick: (event) => {
      if (!current() || !event.currentTarget.isConnected) return;
      const state = newListState(entity);
      state.filters[field.name] = String(row.id);
      LS[entity.path] = state;
      location.hash = "#/" + entity.path;
    } }, `View all ${entity.name} rows via ${field.name}`),
    labels.size ? h("ul", {}, Array.from(labels, ([id, label]) => h("li", {}, link(`#/${entity.path}/${id}`, label))))
      : h("p", { class: "mut" }, "None.")));
  return h("div", {}, h("h1", {}, `${e.name} ${labelOf(e.path, row.id)}`),
    h("div", { class: "bar" }, canW(e, row) && link(`#/${e.path}/${row.id}/edit`, "Edit", "btn"), canD(e, row) && h("button", { class: "del", onclick: () => del(e, row) }, "Delete"), link("#/" + e.path, "Back to list")),
    e.view && customView(e, row),
    rowActions(e, row),
    h("dl", {}, colsOf(e).map((c) => [h("dt", {}, c.name), h("dd", {}, cell(c, valOf(row, c)), c.type === "upload" && [" ", h("button", { type: "button",
      onclick: () => exportCsv(`/api/${e.path}/${row.id}/uploads/${c.name}`, row[c.name].name, current, "File") }, "Download " + c.name)])])), back,
    !e.projected && [h("h2", {}, "History"), historyBox(`/api/${e.path}/${row.id}/history`, false)]);
}

// Review uses the ordinary route loader and its current session. A create
// might not have returned an ID, and a deleted row can no longer be loaded.
function reviewMutation(method, committed, rejected = false, create = null, pin = PIN) {
  const hash = location.hash;
  const { kind, path, id } = destination(hash);
  const target = method === "DELETE" || kind === "new" ? `#/${path}` : `#/${path}/${id}`;
  const accountEdit = method === "PUT" && ACC && ACC.entity === path;
  // A lost response can follow a credential change and session revocation.
  if (kind === "new" || accountEdit)
    for (const password of $main.querySelectorAll('input[type="password"]')) password.value = "";
  let draft;
  if (rejected && kind === "new") {
    $main.replaceChildren();
  } else if (!committed && kind === "new") {
    // Don't leave a non-idempotent submit under the user's pointer. Let
    // them recover their input before leaving, without holding passwords.
    draft = Array.from($main.childNodes);
    $main.replaceChildren();
  } else if (committed || method === "POST" || accountEdit) {
    // A confirmed change or an uncertain action invalidates the old row.
    // A saved account change can also revoke the session that sent it.
    ++seq;
    clearSession();
  }
  const mine = seq;
  const active = button => mine === seq && hash === location.hash && button.isConnected;
  const review = h("button", { type: "button", onclick: () => {
    if (!active(review)) return;
    if (kind === "new") delete LS[path];
    if (target === hash) void route();
    else location.hash = target;
  } }, "Review current data");
  const resume = draft && h("button", { type: "button", onclick: () => {
    if (!active(resume)) return;
    $main.replaceChildren(...draft);
    flash(h("div", {}, "Your change may have been saved. Check the current data before submitting again. ", review));
    review.focus();
  } }, "Return to draft");
  const canCheck = method === "POST" && kind === "new" && !committed && create?.path === path &&
    typeof create.ticket === "string" && /^[0-9a-f]{112}$/.test(create.ticket);
  const status = canCheck && h("p", { role: "status" });
  const checkActive = () => active(check) && pin === PIN && !expireIfDue();
  const check = canCheck && h("button", { type: "button", onclick: checkSubmission }, "Check submission");
  async function checkSubmission() {
    if (!checkActive() || check.disabled) return;
    check.disabled = true;
    status.textContent = "Checking submission…";
    const unknown = "Cannot confirm submission. Review current data before trying again.";
    try {
      const response = await sourceFetch(`/api/${path}/once`, {
        method: "GET", headers: { ...boundHeaders(pin), "x-semaprax-create-ticket": create.ticket },
      });
      if (!checkActive()) return;
      if (ACC && response.status === 401) return signIn();
      const text = await response.text();
      if (!checkActive()) return;
      // The response has just one boolean. Reject duplicate names too.
      const result = response.status === 200 && /^[ \t\r\n]*\{[ \t\r\n]*"committed"[ \t\r\n]*:[ \t\r\n]*(true|false)[ \t\r\n]*\}[ \t\r\n]*$/.exec(text);
      if (!result) {
        status.textContent = unknown;
      } else if (result[1] === "true") {
        draft = null;
        flash(h("div", {}, "Submission saved. Do not submit it again. ", review));
        review.focus();
      } else {
        status.textContent = "No commit confirmed. An earlier submission may still be in flight. Review current data before trying again.";
      }
    } catch (err) {
      if (!checkActive()) return;
      if (err instanceof SourceMismatch) return requireReload();
      status.textContent = unknown;
    } finally {
      if (checkActive()) check.disabled = false;
    }
  }
  const message = rejected ? "Review current data before starting a new change."
    : committed
    ? "Change saved. Do not submit it again. Ask the operator to restart the server to repair its data files."
    : method === "PUT" && !accountEdit
    ? "Request failed. Your change may have been saved. Compare changes to keep your draft. Reviewing leaves this page."
    : "Request failed. Your change may have been saved. Check the current data before trying again. Reviewing leaves this page.";
  flash(h("div", {}, message, " ", review, " ", resume, " ", check, status));
  review.focus();
}

// A pending mutation belongs to the view that started it, even while the next
// route is loading. Do not retry if the server may already have committed.
let visible;
async function mutate(method, url, body, finish, original, create) {
  const view = visible, pin = PIN;
  if (!view.current() || view.busy) return;
  view.busy = true;
  let dispatched = false;
  const beginWrite = () => {
    if (!view.current()) return false;
    dispatched = true;
    return true;
  };
  flash(null);
  try {
    let match;
    if (method === "PUT" || method === "DELETE" || original) {
      // Replacements, deletions and guarded actions bind the displayed row.
      // Never downgrade to an unconditional write if hashing fails.
      if (!globalThis.crypto?.subtle) {
        flash("Cannot check for newer edits. Open the app on localhost or HTTPS.");
        return;
      }
      const bytes = new TextEncoder().encode(rt.rowMatchInput(original.entity, original.row));
      const digest = await crypto.subtle.digest("SHA-256", bytes);
      if (!view.current()) return;
      match = Array.from(new Uint8Array(digest), (b) => b.toString(16).padStart(2, "0")).join("");
    }
    const res = await api(method, url, pin, body, beginWrite, match, create);
    if (!res || !view.current()) return;
    if (ACC && sessionRejected(res)) return signIn();
    if (res.status === 401) return void route();
    if (res.status === 503 && res.data?.committed === true) return reviewMutation(method, true, false, create, pin);
    if (create && res.status === 409 && res.data?.createTicketRejected === true) return reviewMutation(method, false, true, create, pin);
    await finish(res);
  } catch (err) {
    if (!view.current()) return;
    if (err instanceof SourceMismatch) return requireReload();
    if (!dispatched) return flash("Request failed. No change was sent. Check the connection and try again.");
    reviewMutation(method, false, false, create, pin);
    if (view.current()) original?.interrupted?.();
  } finally { view.busy = false; }
}

// Comparison alone never changes the draft or its guard. Only an edit
// form can explicitly accept the reviewed row as a new baseline.
function compareChanges(e, opened, current, reapply, submitted) {
  const result = h("div", {});
  const active = () => current() && button.isConnected;
  const compare = async () => {
    if (!active() || button.disabled) return;
    button.disabled = true;
    result.replaceChildren("Checking for changes…");
    try {
      const { status, data } = await api("GET", `/api/${e.path}/${opened.id}`, PIN);
      if (!active()) return;
      if (ACC && status === 401) return signIn();
      if (!exactKeys(data, ...colsOf(e).map((c) => c.name))) throw new Error("invalid comparison row");
      const latest = singleRow(e, opened.id, status, data);
      const fields = new Map(e.fields.map((f) => [f.name, f]));
      const changes = [];
      for (const { name, label } of e.form || e.fields) {
        if (rt.sameValue(opened[name], latest[name])) continue;
        const field = fields.get(name);
        changes.push(h("h3", {}, label || name), h("dl", {},
          h("dt", {}, "When opened"), h("dd", {}, rt.encValue(field, opened[name])),
          h("dt", {}, "Latest"), h("dd", {}, rt.encValue(field, latest[name]))));
      }
      result.replaceChildren(...(changes.length ? changes : ["Stored values match again."]));
      const matches = submitted && rt.rowMatchInput(e, latest) === rt.rowMatchInput(e, submitted);
      if (submitted) result.prepend(h("p", { role: "status" }, matches
        ? "Stored values match your submission." : "Stored values differ from your submission."));
      if (reapply && changes.length) result.append(reapply(latest, fields, active, matches));
    } catch (err) {
      if (!active()) return;
      if (err instanceof SourceMismatch) return requireReload();
      result.replaceChildren("Could not compare changes.");
    } finally { button.disabled = false; }
  };
  const button = h("button", { type: "button", onclick: compare }, "Compare changes");
  return h("section", { class: "changes", "aria-label": "Stored changes" }, button, result);
}

// Keep typed values separate from the displayed text. Only a choice
// between these exact values can resolve this field in this comparison.
function conflictChoice(field, label, opened, value, latest) {
  const name = "resolve-" + field.name;
  const radio = side => h("input", { type: "radio", name, autocomplete: "off", "aria-describedby": name + side });
  const mine = radio("-mine"), stored = radio("-stored");
  const text = h("dd", { id: name + "-mine" });
  const group = h("fieldset", {}, h("legend", {}, label),
    h("dl", {}, h("dt", {}, "My draft"), text, h("dt", {}, "Latest"),
      h("dd", { id: name + "-stored" }, rt.encValue(field, latest))),
    h("label", {}, mine, "Keep mine"), h("label", {}, stored, "Use latest"));
  const reset = next => {
    value = next;
    mine.checked = stored.checked = false;
    group.hidden = rt.sameValue(next, opened) || rt.sameValue(next, latest);
    mine.disabled = stored.disabled = group.hidden || next === undefined;
    text.textContent = next === undefined ? "Check your draft." : rt.encValue(field, next);
  };
  reset(value);
  return {
    field, group, reset,
    resolve(next) {
      if (!Object.is(value, next)) reset(next);
      return mine.checked ? value : stored.checked ? latest : undefined;
    },
  };
}

function formView(e, row, current, proposal) {
  // A reapplied proposal initializes controls only. All policy, transition
  // and request guards still use row, the exact version the user reviewed.
  const initial = proposal ?? row;
  const create = row ? null : { path: e.path, ticket: null };
  const ctl = Object.create(null), errBox = Object.create(null), isAcc = ACC && ACC.entity === e.path;
  // A denial against the old values of other movable workflow fields
  // is not a proof about the full proposal. Compute legal edges once.
  const choices = new Map(), movable = new Set();
  for (const step of e.steps || []) {
    const f = e.fields.find((field) => field.name === step.field);
    const cases = enums[f.enum];
    const allowed = row ? cases.filter((c) => c === row[f.name] || rt.stepOk(step, row[f.name], c)) : cases.slice(0, 1);
    choices.set(f.name, allowed);
    if (allowed.length > 1 && e.canWrite?.fields?.includes(f.name)) movable.add(f.name);
  }
  // Initialize once. Validation, preview and submission always reread
  // the controls, including deliberate clears, zero and unchecked boxes.
  const defaults = !row && !isAcc && e.defaults
    ? new Map(e.defaults.map(({ name, value }) => [name, value])) : null;
  const modes = new Map(isAcc ? [] : e.controls?.map(({ name, mode }) => [name, mode]));
  const hints = new Map(isAcc ? [] : e.hints?.map(({ name, text }) => [name, text]));
  const messages = new Map(isAcc ? [] : e.ruleMessages?.map(({ name, text }) => [name, text]));
  const normalized = new Map();
  // Chosen files by field, or the reason a choice cannot be submitted yet.
  const chosen = new Map(), refused = new Map();
  const chooseFile = async (f) => {
    const input = ctl[f.name], file = input.files[0];
    chosen.delete(f.name);
    refused.delete(f.name);
    if (file) {
      refused.set(f.name, "is still being read");
      let problem = "could not be read";
      try {
        if (file.size > Number(f.max)) problem = `must be at most ${f.max} bytes`;
        else if (!rt.uploadName(file.name)) problem = "has an unsupported file name";
        else if (!globalThis.crypto?.subtle) problem = "needs localhost or HTTPS";
        else {
          const bytes = new Uint8Array(await file.arrayBuffer());
          const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
          if (input.files[0] !== file) return;
          const hex = Array.from(digest, (b) => b.toString(16).padStart(2, "0")).join("");
          chosen.set(f.name, new rt.Upload(file.name, bytes.length, hex, bytes));
          problem = null;
        }
      } catch { /* report the fixed message, never a host path */ }
      if (input.files[0] !== file) return;
      if (problem) refused.set(f.name, problem);
      else refused.delete(f.name);
    }
    // Refresh the preview and any open comparison with the final choice.
    input.dispatchEvent(new Event("input", { bubbles: true }));
  };
  const inputFor = (f) => {
    const v = initial ? initial[f.name] : defaults?.get(f.name);
    if (f.type === "upload") return h("input", { type: "file", onchange: () => void chooseFile(f) });
    if (f.type === "bool") return h("input", { type: "checkbox", checked: !!v });
    if (f.type === "enum") {
      const cases = choices.get(f.name) || enums[f.enum];
      const joint = movable.size > 1 && movable.has(f.name);
      const permitted = joint || !choices.has(f.name) || !row ? cases : cases.filter((c) => canW(e, { ...row, [f.name]: c }));
      return h("select", {}, permitted.map((c) => h("option", { value: c, selected: v === c }, c)));
    }
    if (f.type === "ref") return h("select", {}, h("option", { value: "" }, "— select —"), Array.from(I[f.ref].keys(), (id) => h("option", { value: String(id), selected: v === id }, labelOf(f.ref, id))));
    if (f.type === "int" || f.type === "float") return h("input", { type: "number", step: f.type === "int" ? "1" : "any", value: v === undefined ? "" : String(v) });
    // A text input strips line breaks. A textarea keeps them but presents
    // CR and CRLF as LF. Remember only lossy initial values for this form.
    if (row && (f.type === "string" || f.type === "char") && /[\r\n]/.test(v)) {
      const area = h("textarea", { rows: 4, value: v });
      if (area.value !== v) normalized.set(f.name, area.value);
      return area;
    }
    if (f.type === "string") {
      const mode = modes.get(f.name);
      if (mode === "multiline" || (!mode && /body|details|description|text|note/.test(f.name)))
        return h("textarea", { rows: 4, value: v ?? "" });
      // Keep strings exact. An email or URL input can trim whitespace
      // before validation, whereas inputmode only suggests a keyboard.
      if (mode) return h("input", { type: "text", inputmode: mode, value: v ?? "" });
    }
    return h("input", { type: "text", value: v ?? "" });
  };
  // Only arrange the controls here. Decoding, checks and wire order
  // continue to use the stored fields, never the presentation labels.
  for (const f of e.fields) {
    ctl[f.name] = inputFor(f); errBox[f.name] = h("div", { class: "err" });
  }
  for (const field of e.defaults || []) {
    if (field.locked) ctl[field.name].disabled = true;
  }
  const fields = !isAcc && (e.form || hints.size || messages.size)
    ? (e.form || e.fields).map(({ name, label }, i) => {
      const error = "form-error-" + i, hint = "form-hint-" + i;
      const help = hints.has(name) && h("div", { id: hint, class: "field-hint" }, hints.get(name));
      errBox[name].id = error;
      ctl[name].setAttribute("aria-describedby", help ? hint + " " + error : error);
      return h("div", {}, h("label", {}, label ?? name, ctl[name]), help, errBox[name]);
    })
    : e.fields.map(({ name }) => h("label", {}, name, ctl[name], errBox[name]));
  const pw = isAcc && h("input", { type: "password", autocomplete: "new-password", placeholder: row ? "leave empty to keep" : "" });
  if (pw) { errBox.password = h("div", { class: "err" }); fields.push(h("label", {}, "password", pw, errBox.password)); }
  const general = h("div", { class: "err", "aria-live": "polite" });
  const conflicts = new Map();
  const show = (errors) => {
    conflicts.clear();
    general.replaceChildren(); Object.values(errBox).forEach((b) => b.replaceChildren());
    for (const control of Object.values(ctl)) control.removeAttribute("aria-invalid");
    for (const er of errors) {
      const box = errBox[er.field];
      if (ctl[er.field]) ctl[er.field].setAttribute("aria-invalid", "true");
      if (box) box.append(h("div", {}, er.message)); else general.append(h("div", {}, (er.field ? er.field + ": " : "") + er.message));
    }
    if (hints.size || messages.size) form.querySelector('[aria-invalid="true"]')?.focus();
  };
  const controlValue = ({ name, type }) => {
    // Without a new choice an edit keeps the stored file.
    if (type === "upload") return refused.has(name) ? null : chosen.get(name) ?? initial?.[name] ?? null;
    const value = type === "bool" ? ctl[name].checked : ctl[name].value;
    return normalized.has(name) && normalized.get(name) === value ? initial[name] : value;
  };
  const draft = () => {
    const raw = Object.create(null);
    for (const f of e.fields) raw[f.name] = controlValue(f);
    const { row: r, errors, bad } = rt.decodeRow(e, enums, raw);
    for (const error of errors) if (refused.has(error.field)) error.message = refused.get(error.field);
    for (const f of e.fields) if (f.type === "ref" && !bad.has(f.name) && !I[f.ref].has(r[f.name])) errors.push({ field: f.name, message: `${f.name} must reference an existing ${f.ref} row` });
    // Only local row rules have authored explanations. Preserve all
    // other diagnostics, even if they refer to the same field.
    const rules = rt.evalRules(e, r, bad);
    if (!messages.size) errors.push(...rules);
    else {
      const shown = new Set();
      for (const error of rules) {
        const { field } = error;
        if (!messages.has(field)) errors.push(error);
        else if (!shown.has(field)) {
          errors.push({ field, message: messages.get(field) });
          shown.add(field);
        }
      }
    }
    if (row) r.id = row.id;
    errors.push(...rt.keyErrors(rt.keysOf(e, ACC), r, D[e.path], bad), ...rt.stepErrors(e, enums, r, row, bad));
    if (pw && pw.value && rt.len(pw.value) < 8n) errors.push({ field: "password", message: "must be at least 8 bytes" });
    if (pw && !pw.value && !row && !SETUP) errors.push({ field: "password", message: "is required" });
    if (!errors.length && !canW(e, r)) errors.push({ field: "", message: `you are not allowed to save this ${e.name}` });
    return { r, errors };
  };
  const reapply = (latest, byName, active, matches) => {
    conflicts.clear();
    const groups = h("div", {}), note = h("div", { class: "err" });
    const apply = h("button", { type: "button", onclick: () => {
      if (!active() || !apply.isConnected || visible.busy) return;
      // After an exact match, preserve even edits back to the original value.
      const error = merge(latest, byName, groups, matches ? latest : row);
      if (error) note.textContent = error;
    } }, matches ? "Continue editing" : "Reapply my edits");
    return h("div", {}, note, groups, apply);
  };
  const merge = (latest, byName, groups, baseline) => {
    if (!canW(e, latest)) return "You cannot edit the reviewed row.";
    // The user can keep typing while the comparison is visible.
    const { r, errors } = draft();
    if (errors.length) return "Check your draft before reapplying edits.";
    const merged = Object.create(null), pending = [], ordered = [];
    for (const { name, label } of e.form || e.fields) {
      const edited = !rt.sameValue(r[name], baseline[name]);
      if (edited && !rt.sameValue(latest[name], baseline[name]) && !rt.sameValue(r[name], latest[name])) {
        if (!conflicts.has(name))
          conflicts.set(name, conflictChoice(byName.get(name), label || name, baseline[name], r[name], latest[name]));
        const choice = conflicts.get(name);
        ordered.push(choice.group);
        merged[name] = choice.resolve(r[name]);
        if (merged[name] === undefined) pending.push("Both edits changed " + (label || name) + ".");
      } else {
        conflicts.delete(name);
        merged[name] = edited ? r[name] : latest[name];
      }
    }
    groups.replaceChildren(...ordered);
    if (pending.length) return pending.join(" ") + " Choose which values to keep, then reapply your edits.";
    const replacement = formView(e, latest, current, merged);
    if (!replacement) return "Cannot reapply these edits to the reviewed row. Your draft is unchanged.";
    editor.replaceWith(replacement);
    flash(null);
    replacement.querySelector('[role="status"]').focus();
  };
  const preview = e.view && !isAcc && h("section", { "aria-label": "Draft preview", hidden: true });
  const clearPreview = () => {
    if (!preview) return;
    preview.hidden = true;
    preview.replaceChildren();
  };
  const refresh = () => {
    clearPreview();
    if (!current()) return;
    const { r, errors } = draft();
    // A proposed write may make the row unreadable. Keep this extra
    // restriction local to the preview, separate from submission.
    if (errors.length || (!free() && e.canRead && !pass(e.canRead, r, ME))) return;
    preview.append(h("h2", {}, "Draft preview"), customView(e, r));
    preview.hidden = false;
  };
  // Keep the progress message outside the busy subtree. Snapshot only
  // controls changed here, including passwords, never the field values.
  const progress = h("div", { role: "status", hidden: true });
  const lockDraft = () => {
    const controls = Array.from(form.elements).filter(control => !control.disabled);
    form.setAttribute("aria-busy", "true");
    for (const control of controls) control.disabled = true;
    progress.hidden = false;
    progress.textContent = "Saving…";
    return () => {
      // An uncertain create can detach this form for Return to draft.
      // Release that same form, never a replacement editor or its values.
      if (!current() || progress.hidden) return;
      for (const control of controls) control.disabled = false;
      form.removeAttribute("aria-busy");
      progress.textContent = "";
      progress.hidden = true;
    };
  };
  const submit = (ev) => {
    ev.preventDefault();
    if (!ev.currentTarget.isConnected || !visible.current() || visible.busy) return;
    const { r, errors } = draft();
    clearPreview();
    show(errors);
    if (errors.length) return;
    // Only a file held in this tab has bytes. Each one becomes its own part.
    const files = e.fields.filter((f) => f.type === "upload" && r[f.name].bytes);
    let body = rt.toJSON(files.length ? { ...e, fields: e.fields.filter((f) => !files.includes(f)) } : e, { ...r, id: undefined });
    if (pw && pw.value) body = body.slice(0, -1) + ',"password":' + JSON.stringify(pw.value) + "}";
    if (files.length) {
      const form = new FormData();
      form.append("~row", body);
      for (const f of files) form.append(f.name, new Blob([r[f.name].bytes]), r[f.name].name);
      body = form;
    }
    const unlock = lockDraft();
    mutate(row ? "PUT" : "POST", `/api/${e.path}${row ? "/" + row.id : ""}`, body, (res) => {
      if (res.status === 200 || res.status === 201) {
        location.hash = `#/${e.path}/${row ? row.id : decode(e, res.data).id}`;
        return;
      }
      unlock(); // Server errors may focus an invalid field immediately.
      if (row && !isAcc && res.status === 412) {
        show([{ field: "", message: res.data?.error || "This row changed." }]);
        general.append(compareChanges(e, row, current, reapply));
      } else if (res.data?.errors) show(res.data.errors);
      else show([{ field: "", message: res.data?.error || "request failed (" + res.status + ")" }]);
    }, row && {
      entity: e, row,
      interrupted: isAcc ? null : () => general.append(compareChanges(e, row, current, reapply, r)),
    }, create).finally(unlock);
  };
  const form = h("form", { onsubmit: submit, novalidate: true }, fields, general,
    h("div", { class: "bar" }, h("button", { class: "pri", type: "submit" }, row ? "Save" : "Create"), link(row ? `#/${e.path}/${row.id}` : "#/" + e.path, "Cancel")), preview);
  // Even an edit followed by a return to the same value needs a new
  // decision. An unrelated edit must not erase the other reviewed choices.
  if (row && !isAcc) {
    const changed = event => {
      for (const [name, choice] of conflicts) {
        if (event.target !== ctl[name]) continue;
        choice.reset(rt.decodeValue(choice.field, enums, controlValue(choice.field))[0]);
        break;
      }
    };
    form.addEventListener("input", changed);
    form.addEventListener("change", changed);
  }
  if (proposal) {
    // A changed workflow or missing reference can make a select silently
    // pick a different option. Verify the detached form before swapping it in.
    const { r, errors } = draft();
    if (errors.length || e.fields.some(f => !rt.sameValue(r[f.name], proposal[f.name]))) return null;
  }
  if (preview) {
    form.addEventListener("input", refresh);
    form.addEventListener("change", refresh);
    refresh();
  }
  const editor = h("div", {}, h("h1", {}, row ? `Edit ${e.name} ${rowLabel(e, row)}` : "New " + e.name),
    proposal && h("p", { role: "status", tabindex: "-1" }, "Edits reapplied. Review the draft and choose Save to submit it."), form, progress);
  return editor;
}

function del(e, row) {
  if (!visible.current() || visible.busy || !confirm(`Delete ${e.name} ${rowLabel(e, row)}?`)) return;
  mutate("DELETE", `/api/${e.path}/${row.id}`, undefined, (res) => {
    if (res.status !== 204) return flash(res.data?.error || "delete failed (" + res.status + ")");
    if (location.hash === "#/" + e.path) void route();
    else location.hash = "#/" + e.path;
  }, { entity: e, row });
}

// ---- accounts ----
// Only the sequence that started a session change may release its lock.
// A suspended page can resume before an old request has unwound.
let changingSession = 0;
let clearOnHide = false, reviewHiddenView = false, hideCount = 0;
function discardHiddenView() {
  if (suspended || reloadRequired) return;
  reviewHiddenView = true;
  changingSession = 0;
  sessionNotice("This tab was hidden. Unsaved drafts were cleared. Check your account and any pending changes before continuing.");
}
// A switch between CSRF issuance and dispatch may fail CSRF first.
const sessionRejected = (res) => res.status === 401 ||
  (res.status === 403 && res.data?.error === "invalid CSRF token");
// This deadline can only discard a view. It never authenticates, renews
// or revokes the cookie. Start before discovery to include network delay.
let lifetime = null;
function cancelLifetime() {
  if (lifetime) clearTimeout(lifetime.timer);
  lifetime = null;
}
function expireIfDue() {
  if (!lifetime || lifetime.left() > 0) return false;
  changingSession = 0;
  sessionNotice("This session may have expired. Check your account and any pending changes before continuing.");
  return true;
}
function watchLifetime(text, wall, monotonic) {
  if (typeof text !== "string" || !/^[1-9][0-9]{0,7}$/.test(text) || Number(text) > 28_800_000)
    throw new Error("invalid session lifetime");
  // A wall clock can jump backwards. A monotonic clock can pause in sleep.
  const duration = Number(text);
  cancelLifetime();
  const view = lifetime = {
    left: () => duration - Math.max(Date.now() - wall, performance.now() - monotonic),
  };
  const check = () => {
    if (view !== lifetime || expireIfDue()) return;
    view.timer = setTimeout(check, Math.max(1, Math.ceil(view.left())));
  };
  check();
}
function clearSession() {
  lockOfflineQueue?.();
  confirmation = null;
  cancelLifetime();
  stopLive();
  liveDirty = false; liveCursor = null;
  for (const password of $main.querySelectorAll('input[type="password"]')) password.value = "";
  for (const key of Object.keys(LS)) delete LS[key];
  D = Object.create(null); I = Object.create(null);
  PIN = null; ME = null; SETUP = false;
  $nav.replaceChildren(); $who.replaceChildren(); $main.replaceChildren();
}
function signIn() {
  ++seq; // invalidate all work belonging to the discarded view
  clearSession();
  const login = h("input", { type: "text", autocomplete: "username" }), pw = h("input", { type: "password", autocomplete: "current-password" }), err = h("div", { class: "err", role: "alert" });
  const submit = async (ev) => {
    ev.preventDefault();
    if (changingSession || !login.isConnected) return;
    const mine = ++seq;
    changingSession = mine;
    let dispatched = false;
    try {
      const res = await api("POST", "/api/session", null,
        JSON.stringify({ login: login.value, password: pw.value }), () => {
          if (mine !== seq || !login.isConnected) return false;
          dispatched = true;
          return true;
        });
      if (!res || mine !== seq) return;
      if (res.status !== 200) {
        err.textContent = res.data?.error || "sign-in failed (" + res.status + ")";
        return;
      }
    } catch (error) {
      if (mine !== seq) return;
      if (error instanceof SourceMismatch) return requireReload();
      if (dispatched) {
        // The browser may have received a session cookie before the
        // response body failed. Never invite an automatic resubmission.
        login.value = pw.value = "";
        return sessionNotice("Sign-in not confirmed. You may already be signed in.");
      }
      err.textContent = "Cannot reach the server. No sign-in request was sent.";
      return;
    } finally { if (changingSession === mine) changingSession = 0; }
    clearSession();
    await route();
  };
  $main.replaceChildren(h("div", { class: "card signin" }, h("h1", {}, "Sign in to " + app.title),
    h("form", { onsubmit: submit, novalidate: true }, h("label", {}, ACC.login, login), h("label", {}, "password", pw), err,
      h("div", { class: "bar" }, h("button", { class: "pri", type: "submit" }, "Sign in")))));
  login.focus();
}
// Discover the current account only on request. Never replay a session change.
function sessionNotice(message) {
  const mine = ++seq, hash = location.hash;
  clearSession();
  const check = h("button", { type: "button", onclick: () => {
    if (mine !== seq || !check.isConnected || suspended || reloadRequired) return;
    if (reviewHiddenView) {
      // Navigation while hidden may have changed the hash. Only this
      // explicit check can start a fresh read of the current destination.
      if (document.hidden) return;
      reviewHiddenView = false;
    } else if (hash !== location.hash) return;
    void route();
  } }, "Check session");
  $main.replaceChildren(h("div", { class: "flash", role: "alert" },
    message, " ", check));
  check.focus();
}
function passwordForm(current) {
  const pin = PIN;
  const password = autocomplete => h("input", { type: "password", required: true, autocomplete });
  const old = password("current-password"), next = password("new-password"), confirm = password("new-password");
  const button = h("button", { type: "submit", class: "pri" }, "Change password");
  const error = h("div", { class: "err", role: "alert" });
  const active = () => current() && pin === PIN && button.isConnected;
  const reset = () => { old.value = next.value = confirm.value = ""; };
  const unconfirmed = () => sessionNotice("Password change not confirmed. Check your session before trying to sign in again.");
  async function submit(event) {
    event.preventDefault();
    if (!active() || button.disabled) return;
    error.textContent = !old.value ? "Enter your current password."
      : rt.len(next.value) < 8n ? "New password must be at least 8 bytes."
      : old.value === next.value ? "New password must be different from the current password."
      : next.value !== confirm.value ? "New passwords do not match." : "";
    if (error.textContent) {
      reset();
      old.focus();
      return;
    }
    const body = JSON.stringify({ current_password: old.value, new_password: next.value });
    reset();
    for (const control of [old, next, confirm, button]) control.disabled = true;
    let dispatched = false;
    try {
      const res = await api("POST", "/api/session/password", pin, body, () => {
        if (!active()) return false;
        dispatched = true;
        return true;
      });
      if (!res || !active()) return;
      if (res.status === 204 || sessionRejected(res)) return signIn();
      if (res.status === 503 && res.data?.committed === true)
        return sessionNotice("Password changed and all sessions ended. The change was committed. Ask the operator to restart the server to repair persistence mirrors.");
      if (res.status === 400) error.textContent = "Password change rejected. Check your passwords.";
      else if (res.status === 403 && res.data?.error === "invalid current password")
        error.textContent = "Current password is incorrect.";
      else if (res.status === 429 || (res.status === 503 && res.data?.error === "password service busy"))
        error.textContent = "Password service busy. Try again later.";
      else return unconfirmed();
    } catch (err) {
      if (!active()) return;
      if (err instanceof SourceMismatch) return requireReload();
      if (dispatched) return unconfirmed();
      error.textContent = "Cannot reach the server. No password change was sent.";
    } finally {
      if (active()) {
        reset();
        for (const control of [old, next, confirm, button]) control.disabled = false;
      }
    }
  }
  return h("form", { onsubmit: submit, novalidate: true },
    h("h2", {}, "Change password"),
    h("p", {}, "Changing your password signs you out on every device, including this one."),
    h("label", {}, "Current password", old), h("label", {}, "New password", next),
    h("label", {}, "Confirm new password", confirm), error, button);
}
function sessionReview({ active, issuedAt, expiresAt, passwordChange }, current) {
  const time = ms => {
    const date = new Date(ms);
    return h("time", { datetime: date.toISOString() }, date.toLocaleString(undefined, { dateStyle: "medium", timeStyle: "long" }));
  };
  return h("div", {}, h("h1", {}, "Active sessions"),
    h("p", {}, "Active sessions: " + active),
    h("p", {}, "This session started ", time(issuedAt), " and expires ", time(expiresAt), "."),
    h("p", {}, "Use Sign out to end only this session. Ending all sessions signs you out of this account on every device, including this one."),
    h("button", { type: "button", class: "del", onclick: event => {
      if (current()) void endOtherSessions(event, current);
    } }, "End other sessions"),
    h("button", { type: "button", class: "del", onclick: event => {
      if (current()) void signOut(event, true);
    } }, "End all sessions"),
    passwordChange && passwordForm(current));
}

async function endOtherSessions(event, current) {
  const button = event.currentTarget, pin = PIN, hash = location.hash;
  const active = () => current() && pin === PIN && hash === location.hash && button.isConnected;
  if (changingSession || !ME || !active() || button.disabled ||
      !confirm("End all other sessions? This session stays signed in.")) return;
  if (!active()) return;
  const mine = seq;
  changingSession = mine;
  button.disabled = true;
  let dispatched = false;
  const unconfirmed = () => sessionNotice("Ending other sessions not confirmed. Check your session before trying again.");
  try {
    const res = await api("DELETE", "/api/session/others", pin, undefined, () => {
      if (!active() || mine !== seq) return false;
      dispatched = true;
      return true;
    });
    if (!active() || mine !== seq || !res) return;
    if (res.status === 503 && res.data?.committed === true)
      return sessionNotice("Other sessions ended. The change was committed. Ask the operator to restart the server to repair persistence mirrors.");
    if (sessionRejected(res)) return signIn();
    if (res.status !== 204) return unconfirmed();
  } catch (err) {
    if (!active() || mine !== seq) return;
    if (err instanceof SourceMismatch) return requireReload();
    if (dispatched) return unconfirmed();
    return sessionNotice("Cannot reach the server. No request to end other sessions was sent.");
  } finally {
    if (changingSession === mine) changingSession = 0;
    if (active() && mine === seq) button.disabled = false;
  }
  if (active() && mine === seq) await route();
}

async function signOut(event, all = false) {
  if (changingSession || !ME || !event.currentTarget.isConnected) return;
  const unconfirmedSignOut = () => sessionNotice(all
    ? "Ending all sessions not confirmed. You may still be signed in."
    : "Sign-out not confirmed. You may still be signed in.");
  const pin = PIN, hash = location.hash;
  const mine = ++seq;
  changingSession = mine;
  clearSession();
  try {
    const res = await api("DELETE", all ? "/api/session/all" : "/api/session", pin, undefined,
      () => mine === seq && (!all || hash === location.hash));
    if (mine !== seq) return;
    if (all && res?.status === 503 && res.data?.committed === true)
      return sessionNotice("All sessions ended. The change was committed. Ask the operator to restart the server to repair persistence mirrors.");
    if (res?.status !== 204) return unconfirmedSignOut();
  } catch (err) {
    if (mine !== seq) return;
    if (err instanceof SourceMismatch) return requireReload();
    return unconfirmedSignOut();
  } finally { if (changingSession === mine) changingSession = 0; }
  if (location.hash !== "#/") location.hash = "#/";
  else await route();
}

// ---- router ----
function drawNav(cur) {
  $nav.replaceChildren(link("#/", "Dashboard", cur === "" ? "on" : ""), ...entities.map((e) => link("#/" + e.path, e.name, cur === e.path ? "on" : "")),
    ...(canAudit() ? [link("#/~audit", "Audit", cur === "~audit" ? "on" : "")] : []),
    ...(ME ? [link("#/~sessions", "Sessions", cur === "~sessions" ? "on" : "")] : []));
  $who.replaceChildren(...(ME ? [h("span", {}, ents[ACC.entity].label === "id" ? `#${ME.id}` : String(ME[ents[ACC.entity].label])), h("button", { onclick: signOut }, "Sign out")] : []), ...($live ? [$live] : []));
}

// ---- live updates ----
// One stream per visible tab, for the displayed session only. An event says
// what changed. The ordinary, checked reads decide what to show.
let feed = null; // { abort, pin, timer, open }
let liveCursor = null; // last position applied or queued, null if unknown
let liveDirty = false; // a received change is not on screen yet
let liveTimer = null, liveFailures = 0, livePaused = false, liveDenied = false;
const $live = LIVE.size ? h("span", { class: "live" }, h("span", { role: "status" }), " ",
  h("button", { type: "button", onclick: () => {
    livePaused = !livePaused;
    if (livePaused) stopLive(); else startLive();
    showLive();
  } })) : null;
function showLive() {
  if (!$live) return;
  $live.hidden = liveDenied;
  $live.firstChild.textContent = livePaused ? "Live updates paused" : feed?.open ? "Live" : "Connecting…";
  $live.lastChild.textContent = livePaused ? "Resume" : "Pause";
}
function stopLive() {
  clearTimeout(liveTimer);
  liveTimer = null;
  if (!feed) return;
  clearTimeout(feed.timer);
  feed.abort.abort();
  feed = null;
}
function startLive() {
  if (!LIVE.size) return;
  if (!feed && !livePaused && !liveDenied && !document.hidden && !suspended && !reloadRequired) {
    feed = { abort: null, pin: PIN, timer: null, open: false };
    void readLive(feed);
    if (liveDirty) markLive();
  }
  showLive();
}
const liveDelay = () => Math.min(30_000, 500 * 2 ** Math.min(liveFailures++, 6)) * (0.5 + Math.random() / 2);
async function readLive(mine) {
  const live = () => feed === mine;
  const abort = mine.abort = new AbortController();
  // The server speaks at least every 15 seconds. Silence is a lost link.
  const heard = () => {
    clearTimeout(mine.timer);
    mine.timer = setTimeout(() => abort.abort(), 45_000);
  };
  // Without a position, changes since the displayed read are unknown.
  const gap = liveCursor === null;
  try {
    heard();
    const headers = boundHeaders(mine.pin);
    if (!gap) headers["last-event-id"] = liveCursor;
    const response = await sourceFetch("/api/~live", { headers, signal: abort.signal });
    if (!live()) return;
    if (response.status === 401) return resetLive();
    if (response.status === 403 || response.status === 404) {
      liveDenied = true; // the operator did not enable it
      stopLive();
      return showLive();
    }
    if (response.status !== 200) throw new Error("live updates unavailable");
    const reader = response.body.getReader(), decoder = new TextDecoder("utf-8", { fatal: true });
    let text = "";
    for (;;) {
      const { done, value } = await reader.read();
      if (!live()) return;
      if (done) throw new Error("live updates interrupted");
      heard();
      text += decoder.decode(value, { stream: true });
      for (let end; (end = text.indexOf("\n\n")) >= 0;) {
        const { id, event, data } = rt.liveBlock(text.slice(0, end));
        text = text.slice(end + 2);
        if (event === "reset") return resetLive();
        if (event === "ready") {
          mine.open = true;
          showLive();
          // An empty form can open without reading any rows.
          if (gap && !(visible?.current() && visible.target.kind === "new")) markLive();
        } else {
          liveFailures = 0;
          if (event === "change" && affectsView(rt.parseJSON(data))) markLive();
        }
        // Advance only after noting the change, so a retry cannot skip it.
        if (id) liveCursor = id;
      }
      if (text.length > 1 << 20) throw new Error("live event too large");
    }
  } catch (err) {
    if (!live()) return;
    if (err instanceof SourceMismatch) return requireReload();
    clearTimeout(mine.timer);
    abort.abort();
    mine.open = false;
    showLive();
    mine.timer = setTimeout(() => { if (live()) void readLive(mine); }, liveDelay());
  }
}
function affectsView(change) {
  const entity = Object.hasOwn(ents, change?.entity) && LIVE.has(change.entity) && ents[change.entity];
  if (!entity || !exactKeys(change, "entity", "id", "row") || !rt.isJSONNumber(change.id)) throw new Error("invalid live event");
  const [id] = rt.decodeValue({ type: "int" }, enums, change.id);
  if (change.row !== null && decode(entity, change.row).id !== id) throw new Error("invalid live event");
  // The next view may already have been read before this change.
  if (!visible?.current()) return true;
  const { kind, e, key } = visible.target;
  if (kind === "dashboard") return true;
  if (!e) return false;
  if (e === entity && (kind === "list" || id === key)) return true;
  return (kind === "list" || kind === "detail") &&
    (e.fields.some((f) => f.ref === entity.path) || entity.fields.some((f) => f.ref === e.path));
}
function markLive(delay = 200) {
  liveDirty = true;
  if (feed) liveTimer ??= setTimeout(applyLive, delay);
}
const editing = () => {
  const { kind } = visible.target;
  return kind === "new" || kind === "edit" || [...$main.querySelectorAll("input,textarea,select")].some((c) =>
    kind !== "list" && (c === document.activeElement || (c.tagName !== "SELECT" && c.type !== "checkbox" && c.value !== c.defaultValue)));
};
function liveNotice(message) {
  const view = visible;
  flash(h("div", {}, message, " ", h("button", { type: "button", onclick: () => {
    if (view === visible && view.current() && !view.busy) void route();
  } }, "Discard and load latest")));
}
function applyLive() {
  liveTimer = null;
  if (!liveDirty || !feed) return;
  // Wait for a navigation or write in progress. Never interrupt it.
  if (!visible?.current() || visible.busy) return markLive();
  liveDirty = false;
  if (editing()) return liveNotice("Newer data is available. Your input is kept.");
  if (visible.refreshLive) void visible.refreshLive();
  else void route();
}
// The session, role or position is no longer good. Discard the view after a
// fresh check, but keep a draft if the same session is still signed in.
function resetLive() {
  const delay = liveFailures ? liveDelay() : (liveFailures++, 0);
  stopLive();
  liveCursor = null;
  showLive();
  const my = seq;
  const check = async () => {
    if (my !== seq || feed) return;
    if (!visible?.current() || visible.busy) return void setTimeout(check, 250);
    if (!editing()) return route();
    try {
      if (ACC) {
        const { status, pin } = await api("GET", "/api/session");
        if (my !== seq) return;
        if (status === 401) return signIn();
        if (status === 200 && pin !== PIN)
          return sessionNotice("The session changed. Check the current account before continuing.");
      }
    } catch (err) {
      if (my !== seq) return;
      if (err instanceof SourceMismatch) return requireReload();
    }
    startLive(); // without a position, so it reports newer data once open
  };
  setTimeout(check, delay);
}
if (LIVE.size) {
  // Browsers allow few connections per site. A hidden tab holds none and
  // continues from its last position when shown again.
  document.addEventListener("visibilitychange", () => {
    if (document.hidden) stopLive();
    else if (visible?.current()) startLive();
  });
  window.addEventListener("pagehide", stopLive);
  window.addEventListener("pageshow", (event) => { if (event.persisted && !ACC) void route(); });
}
let seq = 0, reloadRequired = false, suspended = false;
function requireReload() {
  ++seq;
  reloadRequired = true;
  clearSession();
  $main.replaceChildren(h("div", { class: "flash", role: "alert" }, "Application changed. Reload this page.",
    " ", h("button", { onclick: () => location.reload() }, "Reload page")));
}
function unavailable(err, previous) {
  if (err instanceof SourceMismatch) return requireReload();
  const mine = ++seq, hash = location.hash, { kind, path } = destination(hash);
  // Only this button can retry the failed controls. Hold no rows or labels.
  // A second outage during session discovery may keep the same controls.
  const retry = kind !== "list" || err.answered ? null :
    LS[path] ? { hash, state: LS[path], pin: PIN, id: ME?.id, setup: SETUP } : previous;
  clearSession();
  const button = h("button", { onclick: () => {
    if (mine === seq && hash === location.hash && button.isConnected) void route(retry);
  } }, "Retry");
  $main.replaceChildren(h("div", { class: "flash", role: "alert" }, "Cannot reach the server: " + err.message,
    " ", button));
}
async function route(retry) {
  if (suspended || changingSession || reloadRequired || reviewHiddenView || expireIfDue()) return;
  if (clearOnHide && document.hidden) return discardHiddenView();
  // Check on every continuation, including before dependent label reads.
  // A background timer can run later than a pending network response.
  const my = ++seq, hash = location.hash;
  const current = () => my === seq && hash === location.hash && !expireIfDue();
  const target = destination(hash);
  if (confirmation?.hash !== hash) confirmation = null;
  if (retry?.hash !== hash) retry = null;
  viewCursor = null;
  let tiles, links, listing, sessions, initial;
  try {
    if (my === 1) initial = takeDashboard(target);
    let setup = false, me = null, pin = null;
    if (ACC) {
      const wall = Date.now(), monotonic = performance.now();
      // The first response may teach us this policy after a hide/show
      // cycle has already finished. Never publish that older discovery.
      const hidden = document.hidden, started = hideCount;
      const s = await api("GET", "/api/session");
      if (!current()) return;
      if (clearOnHide && (hidden || document.hidden || started !== hideCount))
        return discardHiddenView();
      if (s.status === 401) return signIn();
      if (s.status !== 200) throw new Error("invalid session (" + s.status + ")");
      if (!validPin(s.pin)) throw new Error("invalid session precondition");
      pin = s.pin;
      setup = s.data?.setup === true && Object.keys(s.data).length === 1;
      if (!setup) me = decode(ents[ACC.entity], s.data);
      // Do not leave an old account visible under the new account's timer.
      if (!sameSession(me, setup, pin)) clearSession();
      if (retry && (retry.pin !== pin || retry.id !== me?.id || retry.setup !== setup)) retry = null;
      if (!setup) watchLifetime(s.remaining, wall, monotonic);
      if (!current()) return;
    }
    const data = await loadRoute(target, me, setup, pin, current, initial, retry?.state);
    if (!current()) return;
    if (!data) return signIn();
    PIN = pin; ME = me; SETUP = setup;
    D = data.rows; I = data.index; tiles = data.tiles; links = data.links; listing = data.listing; sessions = data.sessions;
  } catch (err) {
    if (current()) unavailable(err, retry);
    return;
  }
  const { kind, path, id, key, e } = target;
  drawNav(path || "");
  let view;
  if (kind === "dashboard") view = rt.dashboardView(h, S, tiles);
  else if (kind === "sessions" && ME) view = sessionReview(sessions, current);
  else if (kind === "audit" && canAudit()) view = h("div", {}, h("h1", {}, "Audit log"), historyBox("/api/audit", true));
  else if (!e) view = h("p", {}, "Page not found. ", link("#/", "Dashboard"));
  else if (kind === "list") view = listView(e, listing, current);
  else if (kind === "new") view = canNew(e) ? formView(e, undefined, current) : h("p", {}, `You may not create ${e.name} rows. `, link("#/" + e.path, "Back to list"));
  else if (!I[e.path]?.has(key)) view = h("p", {}, `${e.name} ${id} not found. `, link("#/" + e.path, "Back to list"));
  else {
    const row = I[e.path].get(key);
    view = kind === "detail" ? detailView(e, row, links, current) : canW(e, row) ? formView(e, row, current) : h("p", {}, `You may not edit this ${e.name}. `, link(`#/${e.path}/${id}`, "Back"));
  }
  if (!current()) return;
  visible = { current, busy: false, target, refreshLive: view.refreshLive };
  // A running stream is already at or past this read. Otherwise start there.
  if (!feed) liveCursor = viewCursor;
  startLive();
  // Keep the already visible public dashboard only on an exact DOM match.
  if (initial && $main.childNodes.length === 1 && view.isEqualNode($main.firstChild)) return;
  const content = [...(SETUP ? [h("div", { class: "banner", role: "status" }, "Setup mode: no account has a password yet. Create the first " + ents[ACC.entity].name + " with a password, then sign in.")] : []), view];
  // A live refresh of the same row keeps its confirmation in place. Moving
  // the node would drop its focus and could announce it again.
  const kept = kind === "detail" && confirmation?.node.isConnected && confirmation.pin === PIN && I[e.path]?.has(key) && confirmation.node;
  if (!kept) return $main.replaceChildren(...content);
  for (const node of [...$main.childNodes]) if (node !== kept) node.remove();
  $main.append(...content);
}
// A same-origin message is only a reason to discard a view. Never send
// identities, pins or credentials, or perform a request on the sender's say-so.
let tabs = null;
function watchTabs() {
  if (tabs) return;
  try {
    const channel = new BroadcastChannel("semaprax.webapp.session.v1");
    channel.onmessage = event => {
      if (channel !== tabs || suspended || reloadRequired || event.data !== "changed") return;
      changingSession = 0;
      sessionNotice("The session may have changed in another tab. Check the current account before continuing.");
    };
    tabs = channel;
  } catch { /* Session pins still protect requests without a channel. */ }
}
function notifyTabs() {
  try { tabs?.postMessage("changed"); } catch { /* Delivery is best effort. */ }
}
// History traversal can restore an entire document, even though API
// responses are no-store. Never thaw an old account's rows or controls.
if (ACC) {
  watchTabs();
  window.addEventListener("focus", expireIfDue);
  document.addEventListener("visibilitychange", () => {
    if (document.hidden) {
      ++hideCount;
      if (clearOnHide) return discardHiddenView();
    }
    expireIfDue();
  });
  const suspend = () => {
    suspended = true;
    ++seq;
    changingSession = 0;
    clearSession();
  };
  window.addEventListener("pagehide", event => {
    if (event.persisted) suspend();
    tabs?.close();
    tabs = null;
  });
  window.addEventListener("pageshow", event => {
    if (!event.persisted) return;
    if (!suspended) suspend();
    suspended = false;
    watchTabs();
    if (reloadRequired) requireReload();
    else if (clearOnHide) discardHiddenView();
    else void route();
  });
}
// ---- offline copy ----
// Only /offline/ on an opted-in server has this element. The worker saves
// public application files. Nothing here reads a session, row or draft.
function offlineCopy() {
  if (globalThis.location?.pathname !== "/offline/") return;
  const root = document.getElementById("spx-offline");
  if (!root) return;
  const READY = "Offline copy ready";
  const status = h("p", { role: "status" }), note = h("p", { class: "mut" }), actions = h("div", { class: "bar" });
  root.replaceChildren(h("div", { class: "card" }, h("h2", {}, "Offline copy"),
    h("p", {}, "Saves only this app's public files in this browser profile. Account data and records are not saved. Anyone using this profile can open the copy until it is removed."),
    status, note, actions));
  const workers = globalThis.navigator?.serviceWorker, store = globalThis.caches;
  if (!workers || !store || !globalThis.isSecureContext) {
    status.textContent = "Offline copies are not supported in this browser";
    return;
  }
  const scope = new URL("/offline/", location.origin).href, script = new URL("/offline/worker.js", location.origin).href;
  const watched = new WeakSet();
  let busy = false, checks = 0, updateFailed = false, message = "";
  const button = (text, cls, run) => h("button", { type: "button", class: cls, onclick: run }, text);
  const saveButton = button("Save offline copy", "pri", () => void perform(save, "Saving offline copy…", "Could not save offline copy"));
  const updateButton = button("Retry update", "", () => void perform(save, "Updating offline copy…", "Could not save offline copy"));
  const removeButton = button("Remove offline copy", "del", () => void perform(remove, "Removing offline copy…", "Could not remove offline copy"));

  // Another worker at this scope is not ours to replace or remove.
  async function find() {
    const registration = await workers.getRegistration(scope);
    if (!registration || registration.scope !== scope) return null;
    const found = [registration.installing, registration.waiting, registration.active].filter(Boolean);
    if (found.some((worker) => worker.scriptURL !== script)) throw new Error("unexpected service worker");
    return found.length ? registration : null;
  }
  const copyNames = async () => (await store.keys()).filter((name) => /^semaprax-offline-v1-[0-9a-f]{64}$/.test(name));
  // Storage can be cleared separately from the worker. Report a copy as
  // ready only if one deployment still has all five of its files.
  async function hasCompleteCopy(names) {
    for (const name of names) {
      const urls = new Set((await (await store.open(name)).keys()).map((request) => request.url));
      if (!urls.has(scope)) continue;
      for (const url of urls) {
        const prefix = url.startsWith(location.origin + "/assets/") && /^(.*\/assets\/[0-9a-f]{64}\/)app\.js$/.exec(url)?.[1];
        if (prefix && ["style.css", "runtime.js", "schema.js"].every((file) => urls.has(prefix + file))) return true;
      }
    }
    return false;
  }
  function track(worker) {
    if (!worker || watched.has(worker)) return;
    watched.add(worker);
    let installed = worker.state !== "installing";
    worker.addEventListener("statechange", () => {
      if (worker.state === "installed") { installed = true; updateFailed = false; }
      // A replaced worker also becomes redundant, but it had installed.
      if (worker.state === "redundant" && !installed) updateFailed = true;
      void refresh();
    });
  }
  function watch(registration) {
    for (const worker of [registration.installing, registration.waiting, registration.active]) track(worker);
    if (watched.has(registration)) return;
    watched.add(registration);
    registration.addEventListener("updatefound", () => { track(registration.installing); void refresh(); });
  }
  function show(buttons) {
    for (const control of [saveButton, updateButton, removeButton]) control.setAttribute("aria-disabled", String(busy));
    if (status.textContent !== message) status.textContent = message;
    if (!buttons || (buttons.length === actions.childNodes.length && buttons.every((control, i) => control === actions.childNodes[i]))) return;
    const focused = actions.contains(document.activeElement);
    actions.replaceChildren(...buttons);
    if (focused) buttons[0].focus();
  }
  // Without a new message, keep the last result unless the state disproves it.
  async function refresh(next) {
    if (busy) return false;
    const mine = ++checks;
    try {
      const registration = await find();
      if (registration) watch(registration);
      const names = await copyNames(), complete = await hasCompleteCopy(names);
      if (mine !== checks) return false;
      const ready = complete && registration?.active?.state === "activated";
      if (next) message = next;
      else if (ready) message = READY;
      else if (message === READY) message = "Offline copy is no longer available";
      note.textContent = !ready ? ""
        : registration.waiting ? "An update is saved. Close every tab showing this page to use it offline."
        : updateFailed ? "The latest update could not be saved. The earlier copy is still available." : "";
      show(ready ? [...(updateFailed && !registration.waiting ? [updateButton] : []), removeButton]
        : [saveButton, ...(registration || names.length ? [removeButton] : [])]);
      return ready;
    } catch {
      if (mine !== checks) return false;
      message = next || "Could not check offline copy";
      note.textContent = "";
      // Keep removal available because the saved state is unknown.
      show([saveButton, removeButton]);
      return false;
    }
  }
  // An update may wait for open tabs. A first copy must become active.
  const settled = (registration, worker) => new Promise((resolve, reject) => {
    const check = () => {
      const waiting = worker.state === "installed" && registration.active && registration.active !== worker;
      if (worker.state === "redundant") reject(new Error("offline installation failed"));
      else if (worker.state !== "activated" && !waiting) return;
      else resolve();
      worker.removeEventListener("statechange", check);
    };
    worker.addEventListener("statechange", check);
    check();
  });
  async function save() {
    updateFailed = false;
    let registration = await find();
    // Registering the same script again would not restore missing files.
    if (registration?.active && !await hasCompleteCopy(await copyNames())) {
      if (!await registration.unregister()) throw new Error("cannot replace incomplete offline copy");
      registration = null;
    }
    if (registration?.active) {
      watch(registration);
      await registration.update();
    } else {
      registration = await workers.register("/offline/worker.js", { scope: "/offline/", updateViaCache: "none" });
      watch(registration);
    }
    const worker = registration.installing ?? registration.waiting ?? registration.active;
    if (!worker) throw new Error("offline installation failed");
    await settled(registration, worker);
  }
  async function remove() {
    const registration = await find();
    if (registration && !await registration.unregister()) throw new Error("cannot remove offline worker");
    for (const name of await copyNames()) await store.delete(name);
    if ((await copyNames()).length) throw new Error("cannot remove offline files");
  }
  async function perform(action, progress, failure) {
    if (busy) return;
    busy = true;
    ++checks; // an older check must not replace this operation's result
    message = progress;
    show();
    let failed = false;
    try { await action(); } catch { failed = true; }
    busy = false;
    // Record the result first, in case a worker event starts a newer check.
    // That check replaces it if a usable copy remains.
    message = action === remove && !failed ? "Offline copy removed" : failure;
    if (action === remove) {
      if (!failed) updateFailed = false;
      await refresh(message);
    } else {
      if (failed) updateFailed = true;
      await refresh();
    }
  }
  document.addEventListener("visibilitychange", () => { if (!document.hidden) void refresh(); });
  void refresh();
}
offlineCopy();
let lockOfflineQueue;
if (globalThis.location?.pathname === "/offline/" && S.mountOfflineQueue) {
  const panel = document.getElementById("spx-offline");
  if (panel) {
    const root = h("div", {});
    panel.after(root);
    lockOfflineQueue = S.mountOfflineQueue(root, h, sourceFetch, () => ME);
  }
}
window.addEventListener("hashchange", () => void route());
route();
