// A bounded feed of committed row changes. It reads the live tables and
// writes only to subscribed responses. It never changes rows or sessions.
import crypto from "node:crypto";

export const LIVE_BOUNDS = {
  streams: 64, // per process
  perAccount: 8,
  historyBytes: 4 << 20, // earlier rows retained for withdrawal checks
  frameBytes: 256 << 10,
  stallMs: 10_000,
  beatMs: 15_000,
};
const RESET = "event: reset\ndata: {}\n\n";

// tables:  path -> {ent, rows}
// access:  (req) -> {c, scope} for a currently valid session, else null
// canRead: (c, table, row) -> bool
// encode:  (table, row) -> JSON text with exact integers
export function createLive({ tables, access, canRead, encode, bounds = {} }) {
  const limit = { ...LIVE_BOUNDS, ...bounds };
  const feeds = new Set([...tables].filter(([, t]) => t.ent.live).map(([path]) => path));
  const capacity = [...feeds].reduce((sum, path) => sum + tables.get(path).ent.live, 0);
  // history[i] is change base + i + 1. A position is the last change examined.
  const history = [], latest = new Map(), streams = new Set();
  let base = 0, head = 0, bytes = 0, queued = false, closed = false;

  // Positions count changes the reader may not see. Encrypt them, and bind
  // each to one session, account revision and process.
  const key = crypto.randomBytes(32);
  function cursor(scope, position = head) {
    const iv = crypto.randomBytes(12), box = crypto.createCipheriv("aes-256-gcm", key, iv);
    box.setAAD(Buffer.from(scope));
    const plain = Buffer.alloc(8);
    plain.writeBigUInt64BE(BigInt(position));
    return Buffer.concat([iv, box.update(plain), box.final(), box.getAuthTag()]).toString("base64url");
  }
  function position(scope, text) {
    if (!/^[A-Za-z0-9_-]{48}$/.test(text)) return null;
    const raw = Buffer.from(text, "base64url");
    try {
      const box = crypto.createDecipheriv("aes-256-gcm", key, raw.subarray(0, 12), { authTagLength: 16 });
      box.setAAD(Buffer.from(scope));
      box.setAuthTag(raw.subarray(20));
      return Number(Buffer.concat([box.update(raw.subarray(12, 20)), box.final()]).readBigUInt64BE());
    } catch { return null; }
  }

  const name = (path, id) => path + "/" + id;
  function record(path, id, old) {
    let kept = null, size = 128;
    if (old) {
      // Read policies cannot use uploads. Never retain their contents here.
      kept = Object.assign(Object.create(null), { id: old.id });
      for (const f of tables.get(path).ent.fields) {
        if (f.type === "upload") continue;
        const value = kept[f.name] = old[f.name];
        size += 32 + (typeof value === "string" ? 2 * value.length : 0);
      }
    }
    history.push({ path, id, old: kept, size });
    latest.set(name(path, id), ++head);
    bytes += size;
    while (history.length > capacity || bytes > limit.historyBytes) {
      const gone = history.shift(), at = name(gone.path, gone.id);
      bytes -= gone.size;
      base++;
      if (latest.get(at) === base) latest.delete(at);
    }
  }
  // Call synchronously after a commit, with the row it replaced or null.
  function publish(path, id, old) {
    if (feeds.has(path)) record(path, id, old);
    // A child also changes the rollups shown on its old and new parents.
    const rows = [old, tables.get(path).rows.get(id)];
    for (const parent of feeds) {
      const t = tables.get(parent), ids = new Set();
      for (const u of t.ent.rollups || [])
        if (u.child === path) for (const row of rows) if (row) ids.add(row[u.via]);
      for (const at of ids) if (t.rows.has(at)) record(parent, at, null);
    }
    wake();
  }
  // Coalesce. Also called after a session change, to end revoked streams.
  function wake() {
    if (queued || closed || !streams.size) return;
    queued = true;
    setImmediate(() => {
      queued = false;
      for (const s of [...streams]) pump(s);
    });
  }

  function finish(s) {
    if (s.done) return;
    s.done = true;
    clearTimeout(s.timer);
    // Drop anything still queued for a reader that has not kept up.
    if (s.blocked) return s.res.destroy();
    s.res.end(RESET);
    s.timer = setTimeout(() => s.res.destroy(), limit.stallMs);
    s.timer.unref?.();
  }
  // At most one frame is queued beyond the socket's own buffer.
  function write(s, text) {
    if (s.res.write(text)) return true;
    s.blocked = true;
    s.timer = setTimeout(() => finish(s), limit.stallMs);
    s.timer.unref?.();
    s.res.once("drain", () => {
      if (s.done) return;
      clearTimeout(s.timer);
      s.blocked = false;
      pump(s);
    });
    return false;
  }
  // Decide from the current row and this session's current authority.
  function frame(s, c, { path, id, old }, at) {
    const t = tables.get(path), row = t.rows.get(id);
    let text;
    if (row && canRead(c, t, row)) {
      // A later change to this row is still ahead and will carry it.
      if (latest.get(name(path, id)) !== at) return null;
      text = encode(t, row);
    } else if (old && canRead(c, t, old)) text = "null";
    else return null; // never readable here: send nothing at all
    return `id: ${cursor(s.scope, at)}\nevent: change\ndata: {"entity":${JSON.stringify(path)},"id":${id},"row":${text}}\n\n`;
  }
  // Recheck before every batch. Returns the caller, or ends the stream.
  function authorize(s) {
    const now = access(s.req);
    if (now && now.scope === s.scope) return now.c;
    finish(s);
    return null;
  }
  function pump(s) {
    if (s.done) return;
    const c = authorize(s);
    if (!c || s.blocked) return;
    if (s.at < base) return finish(s);
    while (s.at < head) {
      const change = history[s.at - base], text = frame(s, c, change, ++s.at);
      if (text === null) continue;
      if (Buffer.byteLength(text) > limit.frameBytes) return finish(s);
      if (!write(s, text)) return;
    }
  }
  // Fixed timing, so a fresh position reveals nothing about hidden changes.
  const beat = setInterval(() => {
    for (const s of [...streams]) {
      pump(s);
      if (!s.done && !s.blocked) write(s, `: keep-alive\nid: ${cursor(s.scope, s.at)}\n\n`);
    }
  }, limit.beatMs);
  beat.unref?.();

  // Returns an error for the caller to send, or null once streaming.
  function open(req, res, { c, scope }) {
    const account = c.u ? String(c.u.id) : null;
    let mine = 0;
    for (const s of streams) if (account !== null && s.account === account) mine++;
    if (closed || streams.size >= limit.streams || mine >= limit.perAccount) return "busy";
    const last = req.headers["last-event-id"];
    const at = last === undefined ? head : position(scope, last);
    res.writeHead(200, {
      "content-type": "text/event-stream; charset=utf-8", "cache-control": "no-store, no-transform",
      "x-content-type-options": "nosniff", "x-accel-buffering": "no",
    });
    const s = { req, res, scope, account, at, blocked: false, done: false, timer: null };
    streams.add(s);
    res.on("error", () => {});
    res.once("close", () => {
      s.done = true;
      clearTimeout(s.timer);
      streams.delete(s);
    });
    if (at === null || at < base) finish(s);
    else if (write(s, `id: ${cursor(scope, at)}\nevent: ready\ndata: {}\n\n`)) pump(s);
    return null;
  }
  function close() {
    closed = true;
    clearInterval(beat);
    for (const s of [...streams]) finish(s);
  }
  return { open, cursor, publish, wake, close };
}
