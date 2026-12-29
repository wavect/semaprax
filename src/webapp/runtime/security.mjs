// Process-local bounded sign-in budget and session-bound synchronizer CSRF tokens.
import crypto from "node:crypto";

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

export function security({ now = Date.now, random = crypto.randomBytes, secure = false } = {}) {
  const secret = random(32), buckets = new Map();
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
  function valid(req) {
    const seed = seedOf(req), sid = sidOf(req), supplied = req.headers["x-csrf-token"];
    if (!seed || sid === null || typeof supplied !== "string" || !/^[0-9a-f]{64}$/.test(supplied)) return false;
    return crypto.timingSafeEqual(Buffer.from(supplied, "hex"), Buffer.from(token(seed, sid), "hex"));
  }
  function attempt(address, login) {
    const time = now(), keys = [["ip:" + address, 20], ["login:" + crypto.createHash("sha256").update(String(login)).digest("hex"), 5]];
    for (const [key, value] of buckets) if (value.until <= time) buckets.delete(key);
    if (buckets.size + keys.filter(([key]) => !buckets.has(key)).length > 4096) return false;
    if (keys.some(([key, limit]) => (buckets.get(key)?.count || 0) >= limit)) return false;
    for (const [key] of keys) { const value = buckets.get(key) || { count: 0, until: time + 60000 }; value.count++; buckets.set(key, value); }
    return true;
  }
  return { sid: sidOf, sessionCookie, issue, valid, attempt };
}
