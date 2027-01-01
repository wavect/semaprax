// Process-local bounded sign-in budget and session-bound synchronizer CSRF tokens.
import crypto from "node:crypto";

const SCRYPT = { N: 16384, r: 8, p: 1 };
const record = (salt, hash) => salt.toString("hex") + ":" + hash.toString("hex");

// Synchronous only for offline account initialization and fixture generation.
export function hashPw(pw, salt = crypto.randomBytes(16)) {
  return record(salt, crypto.scryptSync(pw, salt, 32, SCRYPT));
}

// Sign-ins and password writes share two slots. Never queue another request
// behind these jobs or expose a derivation error to the HTTP caller.
let pending = 0;
async function derive(pw, salt, finish) {
  if (pending >= 2) return null;
  pending++;
  try {
    salt ??= crypto.randomBytes(16);
    const hash = await new Promise((resolve, reject) => {
      crypto.scrypt(pw, salt, 32, SCRYPT, (error, value) => error ? reject(error) : resolve(value));
    });
    return finish(salt, hash);
  } catch {
    return null;
  } finally {
    pending--;
  }
}

export async function preparePassword(pw) {
  return derive(pw, null, record);
}

export async function verifyPassword(pw, stored) {
  const valid = typeof stored === "string" && /^[0-9a-f]{32}:[0-9a-f]{64}$/i.test(stored);
  const salt = valid ? Buffer.from(stored.slice(0, 32), "hex") : Buffer.alloc(16);
  const expected = valid ? Buffer.from(stored.slice(33), "hex") : Buffer.alloc(32);
  // Do not let Node replace an isolated surrogate with U+FFFD. Still
  // derive and compare on malformed credentials, as for unknown logins.
  const wellFormed = typeof pw === "string" && !/[\uD800-\uDFFF]/u.test(pw);
  return derive(wellFormed ? pw : "", salt,
    (_, hash) => crypto.timingSafeEqual(hash, expected) && valid && wellFormed);
}

// Direct HTTPS pins the configured origin. Setup pins the bound loopback URL.
export function acceptOrigin(req, res, origin) {
  if (origin.protocol === "https:") res.setHeader("Strict-Transport-Security", "max-age=31536000");
  res.setHeader("Content-Security-Policy", "default-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'");
  res.setHeader("X-Frame-Options", "DENY");
  res.setHeader("Referrer-Policy", "no-referrer");

  // Node's merged headers can hide a duplicate Host. Reject network-path
  // references and backslashes before the router applies URL normalization.
  const { host, origin: supplied } = req.headersDistinct;
  return host?.length === 1 && host[0] === origin.host &&
    (supplied === undefined || (supplied.length === 1 && supplied[0] === origin.origin)) &&
    req.url.startsWith("/") && !req.url.startsWith("//") && !/[\\#\x00-\x20\x7f]/.test(req.url);
}

// An absent cookie is anonymous. A repeated name is ambiguous even if
// only one value looks like a token. Never bind a write to that request.
function readCookie(req, name) {
  let value;
  for (const pair of (req.headers.cookie || "").split(";")) {
    const eq = pair.indexOf("=");
    if (eq < 0 || pair.slice(0, eq).trim() !== name) continue;
    if (value !== undefined) return null;
    value = pair.slice(eq + 1);
  }
  return value && /^[0-9a-f]{64}$/.test(value) ? value : "";
}

function sharedKey(secret, purpose) {
  if (typeof secret !== "string" || !/^[0-9a-fA-F]{64}$/.test(secret)) throw new Error("invalid shared secret");
  return crypto.createHmac("sha256", Buffer.from(secret, "hex"))
    .update("semaprax.webapp.shared.v1:" + purpose).digest();
}

export function security({ now = Date.now, random = crypto.randomBytes, secure = false, sharedSecret, sharedAttempt } = {}) {
  const secret = sharedSecret === undefined ? random(32) : sharedKey(sharedSecret, "csrf"), buckets = new Map();
  const sidName = secure ? "__Host-sid" : "sid";
  const seedName = secure ? "__Host-csrfSeed" : "csrfSeed";
  const attributes = "; HttpOnly; SameSite=Strict; Path=/" + (secure ? "; Secure" : "");
  const sessionCookie = (value) => sidName + "=" + value + (value === "" ? "; Max-Age=0" : "") + attributes;
  const seedOf = (req) => readCookie(req, seedName);
  const sidOf = (req) => readCookie(req, sidName);
  const token = (seed, sid) => crypto.createHmac("sha256", secret).update(seed + ":" + sid).digest("hex");
  function issue(req, sid = sidOf(req)) {
    const seed = seedOf(req) || random(32).toString("hex");
    return { token: token(seed, sid), cookie: seedName + "=" + seed + attributes };
  }
  // Recover the existing binding for a read without issuing a new seed.
  function current(req) {
    const seed = seedOf(req), sid = sidOf(req);
    return seed && sid !== null ? token(seed, sid) : null;
  }
  function valid(req) {
    const supplied = req.headers["x-csrf-token"];
    if (typeof supplied !== "string" || !/^[0-9a-f]{64}$/.test(supplied)) return false;
    const expected = current(req);
    return expected !== null && crypto.timingSafeEqual(Buffer.from(supplied, "hex"), Buffer.from(expected, "hex"));
  }
  const budgetKey = sharedSecret === undefined ? null : sharedKey(sharedSecret, "rate");
  const bucket = (kind, value) => crypto.createHmac("sha256", budgetKey)
    .update(kind).update(String(value)).digest("hex");
  function attempt(address, login) {
    if (budgetKey) {
      // Only server-derived values enter this store. Treat an unavailable
      // or locked store as a denial, never as a new process-local window.
      try { return sharedAttempt(bucket("ip:", address), bucket("login:", login), now()) === true; }
      catch { return false; }
    }
    const time = now(), keys = [["ip:" + address, 20], ["login:" + crypto.createHash("sha256").update(String(login)).digest("hex"), 5]];
    for (const [key, value] of buckets) if (value.until <= time) buckets.delete(key);
    if (buckets.size + keys.filter(([key]) => !buckets.has(key)).length > 4096) return false;
    if (keys.some(([key, limit]) => (buckets.get(key)?.count || 0) >= limit)) return false;
    for (const [key] of keys) { const value = buckets.get(key) || { count: 0, until: time + 60000 }; value.count++; buckets.set(key, value); }
    return true;
  }
  return { sid: sidOf, sessionCookie, issue, current, valid, attempt };
}

// A ticket is a precondition, never authorization. Bind the random nonce
// to the process or shared store, the entity and the validated CSRF token
// (which already binds the seed and session cookies). No issuance storage.
export function createTickets({ clock, capacity = 65536, sharedSecret } = {}) {
  const shared = sharedSecret !== undefined;
  clock ??= shared ? Date.now : () => performance.now();
  const key = shared ? sharedKey(sharedSecret, "create-ticket") : crypto.randomBytes(32);
  const spent = new Map(), lifetime = 900000;
  let watermark = 0;
  if (shared && (!Number.isSafeInteger(capacity) || capacity < 1 || capacity > 65536)) throw new Error("invalid ticket capacity");
  function time() {
    const reading = clock();
    if (!shared) return reading;
    if (typeof reading !== "number") return null;
    const now = Math.floor(reading);
    if (!Number.isSafeInteger(now) || now < watermark || now > Number.MAX_SAFE_INTEGER - lifetime) return null;
    watermark = now;
    return now;
  }
  const tag = (entity, csrf, prefix) => crypto.createHmac("sha256", key)
    .update(JSON.stringify(["semaprax.webapp.create.v1", entity, csrf, prefix])).digest();
  const issue = (entity, csrf) => {
    const now = time();
    if (now === null) throw new Error("ticket clock rollback");
    const prefix = Math.floor(now).toString(16).padStart(16, "0") + crypto.randomBytes(16).toString("hex");
    return prefix + tag(entity, csrf, prefix).toString("hex");
  };
  // null means unknown. A missing map entry is meaningful only after
  // checking the entire original binding and issuance interval.
  function committed(ticket, entity, csrf) {
    if (!csrf || typeof ticket !== "string" || !/^[0-9a-f]{112}$/.test(ticket)) return null;
    const prefix = ticket.slice(0, 48);
    if (!crypto.timingSafeEqual(Buffer.from(ticket.slice(48), "hex"), tag(entity, csrf, prefix))) return null;
    const now = time();
    if (now === null) return null;
    const age = now - parseInt(prefix.slice(0, 16), 16);
    return age >= 0 && age < lifetime ? spent.has(ticket) : null;
  }
  const valid = (ticket, entity, csrf) => committed(ticket, entity, csrf) === false;
  function consume(ticket, entity, csrf) {
    if (!valid(ticket, entity, csrf)) return "rejected";
    const now = time();
    if (now === null) return "rejected";
    // Commit order is monotonic. Keep entries for the full lifetime
    // after commit, even if a later commit used an older ticket.
    for (const [id, until] of spent) {
      if (until > now) break;
      spent.delete(id);
    }
    if (spent.size >= capacity) return "busy";
    spent.set(ticket, now + lifetime);
    return () => spent.delete(ticket);
  }
  if (!shared) return { issue, valid, consume, committed };
  function snapshot() {
    if (time() === null) throw new Error("ticket clock rollback");
    return { schema: "semaprax.webapp.spent-tickets.v1", watermark, spent: [...spent] };
  }
  function restore(data) {
    if (spent.size || watermark !== 0 || !data || typeof data !== "object" || Array.isArray(data) ||
        Object.keys(data).sort().join(",") !== "schema,spent,watermark" ||
        data.schema !== "semaprax.webapp.spent-tickets.v1" || !Number.isSafeInteger(data.watermark) ||
        data.watermark < 0 || data.watermark > Number.MAX_SAFE_INTEGER - lifetime ||
        !Array.isArray(data.spent) || data.spent.length > capacity) throw new Error("invalid ticket snapshot");
    const entries = new Map();
    let last = 0;
    for (const row of data.spent) {
      if (!Array.isArray(row) || row.length !== 2 || typeof row[0] !== "string" ||
          !/^[0-9a-f]{112}$/.test(row[0]) || !Number.isSafeInteger(row[1]) ||
          row[1] < last || row[1] > data.watermark + lifetime ||
          !Number.isSafeInteger(parseInt(row[0].slice(0, 16), 16)) ||
          parseInt(row[0].slice(0, 16), 16) > data.watermark ||
          row[1] < parseInt(row[0].slice(0, 16), 16) + lifetime || entries.has(row[0])) throw new Error("invalid ticket snapshot");
      entries.set(row[0], row[1]);
      last = row[1];
    }
    watermark = data.watermark;
    for (const [id, until] of entries) spent.set(id, until);
  }
  return { issue, valid, consume, committed, snapshot, restore };
}
