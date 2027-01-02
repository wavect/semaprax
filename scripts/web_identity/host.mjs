// Reference operator-side identity host for `verified:<name>` Web routes.
//
// An operator preloads a module of their own with `node --import` before the
// generated server starts. That module imports this file and calls `install`
// with settings it already trusts. The generated server then reads the frozen
// host from `globalThis[Symbol.for("semaprax.web.identity.v1")]`.
//
// The token profile mirrors `src/authentication/identity/verifier.rs`: compact
// Ed25519 JWS, exact header and payload fields, no clock leeway, and a key
// snapshot that refuses everything once its generation is superseded or its
// deadline passes. Signature checks use `node:crypto`; nothing here implements
// a cryptographic primitive.
//
// This module holds no ambient authority. It opens no file, socket, process or
// environment variable and never logs. Keys, time and the current generation
// arrive only through `install`. Errors carry a closed code and, for
// configuration, the path of the refused setting. They never carry a token,
// claim, key byte or account value.
import { createPublicKey, verify } from "node:crypto";

const SLOT = Symbol.for("semaprax.web.identity.v1");

const MAX_TOKEN_BYTES = 1536;
const MAX_SEGMENT_BYTES = 768;
const MAX_KEYS = 16;
const MAX_VERIFIERS = 16;
const MAX_ACCOUNTS = 4096;
const MAX_LABEL_BYTES = 256;
const ALGORITHM = "Ed25519";
const U64_MAX = 0xffff_ffff_ffff_ffffn;
const I64_MAX = 0x7fff_ffff_ffff_ffffn;

const PROJECTION = /^sha256:[0-9a-f]{64}$/;
const VERIFIER_NAME = /^[a-z][a-z0-9_]{0,31}$/;
// Visible ASCII that JSON need not escape: key IDs and token types.
const NAME = /^[\x21\x23-\x5b\x5d-\x7e]{1,64}$/;
// Unicode `Cc`, the set Rust's `char::is_control` refuses.
const CONTROL = /[\u0000-\u001f\u007f-\u009f]/;
const ACCOUNT = /^[1-9][0-9]{0,18}$/;
const BASE64URL = /^[A-Za-z0-9_-]+$/;
const INTEGER = /(?:0|[1-9][0-9]*)/y;

// The y-coordinate encodings of the eight small-order Edwards25519 points and
// their non-canonical aliases, with the sign bit cleared. `ed25519-dalek`
// refuses these as weak keys. OpenSSL would import them, so they are refused
// here by value before a key object is built.
const SMALL_ORDER = new Set([
  "01" + "00".repeat(31),
  "00".repeat(32),
  "ec" + "ff".repeat(30) + "7f",
  "ed" + "ff".repeat(30) + "7f",
  "ee" + "ff".repeat(30) + "7f",
  "26e8958fc2b227b045c3f489f2ef98f0d5dfac05d3c63339b13802886d53fc05",
  "c7176a703d4dd84fba3c0b760d10670f2a2053fa2c39ccc64ec7fd7792ac037a",
]);

const HEADER = new Map([["alg", "string"], ["typ", "string"], ["kid", "string"]]);
const HEADER_REQUIRED = ["alg", "typ", "kid"];
const PAYLOAD = new Map([
  ["iss", "string"], ["sub", "string"], ["aud", "string"],
  ["exp", "bigint"], ["iat", "bigint"], ["nbf", "bigint"],
]);
const PAYLOAD_REQUIRED = ["iss", "sub", "aud", "exp", "iat"];

const utf8 = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });

function failure(code, detail) {
  const error = new Error("semaprax.web.identity: " + code + (detail ? " at " + detail : ""));
  error.code = code;
  return error;
}

function refuse(path) {
  throw failure("configuration", path);
}

/// Reads a plain object holding exactly `fields` as data properties.
function record(value, fields, path) {
  if (value === null || typeof value !== "object" || Array.isArray(value)) refuse(path);
  const prototype = Object.getPrototypeOf(value);
  if (prototype !== Object.prototype && prototype !== null) refuse(path);
  if (Reflect.ownKeys(value).length !== fields.length) refuse(path);
  const out = Object.create(null);
  for (const field of fields) {
    const descriptor = Object.getOwnPropertyDescriptor(value, field);
    if (!descriptor || !Object.hasOwn(descriptor, "value")) refuse(path + "." + field);
    out[field] = descriptor.value;
  }
  return out;
}

/// Copies a dense array of `min` to `max` entries.
function list(value, min, max, path) {
  if (!Array.isArray(value) || value.length < min || value.length > max) refuse(path);
  const out = [];
  for (let index = 0; index < value.length; index += 1) {
    if (!Object.hasOwn(value, index)) refuse(path + "[" + index + "]");
    out.push(value[index]);
  }
  return out;
}

/// A bounded issuer, audience, subject or login without control characters.
function isLabel(value) {
  return typeof value === "string" && value.length > 0 && value.isWellFormed() &&
    Buffer.byteLength(value, "utf8") <= MAX_LABEL_BYTES && !CONTROL.test(value);
}

function isName(value) {
  return typeof value === "string" && NAME.test(value);
}

function isPositive(value) {
  return Number.isSafeInteger(value) && value > 0;
}

function trustedKey(bytes, path) {
  const masked = Buffer.from(bytes);
  masked[31] &= 0x7f;
  if (SMALL_ORDER.has(masked.toString("hex"))) refuse(path);
  let key;
  try {
    key = createPublicKey({
      key: { kty: "OKP", crv: "Ed25519", x: bytes.toString("base64url") },
      format: "jwk",
    });
  } catch {
    refuse(path);
  }
  if (key.type !== "public" || key.asymmetricKeyType !== "ed25519") refuse(path);
  return key;
}

function snapshot(input, path) {
  const fields = record(
    input,
    ["name", "issuer", "audience", "tokenType", "generation", "validUntil", "keys", "accounts"],
    path,
  );
  if (typeof fields.name !== "string" || !VERIFIER_NAME.test(fields.name)) refuse(path + ".name");
  if (!isLabel(fields.issuer)) refuse(path + ".issuer");
  if (!isLabel(fields.audience)) refuse(path + ".audience");
  if (!isName(fields.tokenType)) refuse(path + ".tokenType");
  if (!isPositive(fields.generation)) refuse(path + ".generation");
  if (!isPositive(fields.validUntil)) refuse(path + ".validUntil");

  const keys = new Map();
  const encodings = new Set();
  list(fields.keys, 1, MAX_KEYS, path + ".keys").forEach((entry, index) => {
    const at = path + ".keys[" + index + "]";
    const key = record(entry, ["id", "publicKey"], at);
    if (!isName(key.id) || keys.has(key.id)) refuse(at + ".id");
    if (!(key.publicKey instanceof Uint8Array) || key.publicKey.byteLength !== 32) {
      refuse(at + ".publicKey");
    }
    // Copy first: the operator's buffer may change after install.
    const bytes = Buffer.from(key.publicKey);
    const encoding = bytes.toString("hex");
    if (encodings.has(encoding)) refuse(at + ".publicKey");
    encodings.add(encoding);
    keys.set(key.id, trustedKey(bytes, at + ".publicKey"));
  });

  const accounts = new Map();
  const local = new Set();
  list(fields.accounts, 1, MAX_ACCOUNTS, path + ".accounts").forEach((entry, index) => {
    const at = path + ".accounts[" + index + "]";
    const account = record(entry, ["subject", "account", "login"], at);
    if (!isLabel(account.subject) || accounts.has(account.subject)) refuse(at + ".subject");
    if (typeof account.account !== "string" || !ACCOUNT.test(account.account) ||
        BigInt(account.account) > I64_MAX || local.has(account.account)) {
      refuse(at + ".account");
    }
    if (!isLabel(account.login)) refuse(at + ".login");
    local.add(account.account);
    accounts.set(account.subject, Object.freeze({ account: account.account, login: account.login }));
  });

  return {
    name: fields.name,
    issuer: fields.issuer,
    audience: fields.audience,
    tokenType: fields.tokenType,
    generation: fields.generation,
    validUntil: fields.validUntil,
    keys,
    accounts,
  };
}

/// Decodes one canonical unpadded base64url segment, or returns null.
function decode(segment) {
  if (segment.length === 0 || segment.length > MAX_SEGMENT_BYTES ||
      segment.length % 4 === 1 || !BASE64URL.test(segment)) {
    return null;
  }
  const bytes = Buffer.from(segment, "base64url");
  // Re-encoding refuses nonzero trailing bits, which alias another encoding.
  return bytes.toString("base64url") === segment ? bytes : null;
}

/// Parses one flat JSON object whose values are strings or unsigned integers.
///
/// `JSON.parse` keeps the last of a repeated member, so members are scanned
/// here instead. Each name is compared after its escapes are decoded, which
/// makes an escaped alias a repeat. Any other value kind returns null; the
/// profile admits none, so no nested value is ever interpreted.
function members(bytes) {
  let text;
  try {
    text = utf8.decode(bytes);
  } catch {
    return null;
  }
  let at = 0;
  const skip = () => {
    while (at < text.length && " \t\n\r".includes(text[at])) at += 1;
  };
  const string = () => {
    if (text[at] !== '"') return null;
    let end = at + 1;
    while (end < text.length && text[end] !== '"') end += text[end] === "\\" ? 2 : 1;
    if (end >= text.length) return null;
    let value;
    try {
      // The standard parser checks escapes and raw control characters.
      value = JSON.parse(text.slice(at, end + 1));
    } catch {
      return null;
    }
    if (typeof value !== "string" || !value.isWellFormed()) return null;
    at = end + 1;
    return value;
  };
  const integer = () => {
    INTEGER.lastIndex = at;
    const match = INTEGER.exec(text);
    if (match === null || match[0].length > 20) return null;
    const value = BigInt(match[0]);
    if (value > U64_MAX) return null;
    at += match[0].length;
    return value;
  };

  skip();
  if (text[at] !== "{") return null;
  at += 1;
  skip();
  const out = new Map();
  if (text[at] === "}") {
    at += 1;
  } else {
    for (;;) {
      const name = string();
      if (name === null || out.has(name)) return null;
      skip();
      if (text[at] !== ":") return null;
      at += 1;
      skip();
      const value = text[at] === '"' ? string() : integer();
      if (value === null) return null;
      out.set(name, value);
      skip();
      if (text[at] === "}") {
        at += 1;
        break;
      }
      // A fraction, exponent, leading zero or trailing comma fails here or at
      // the next member name.
      if (text[at] !== ",") return null;
      at += 1;
      skip();
    }
  }
  skip();
  return at === text.length ? out : null;
}

/// Admits exactly the fields of `shape`, each of its declared kind.
function exact(bytes, shape, required) {
  const found = members(bytes);
  if (found === null) return null;
  for (const [name, value] of found) {
    if (shape.get(name) !== typeof value) return null;
  }
  return required.every((name) => found.has(name)) ? found : null;
}

/// Returns the verified subject of `token`, or null for any token fault.
function subject(trusted, token, now) {
  if (typeof token !== "string" || token.length > MAX_TOKEN_BYTES) return null;
  const segments = token.split(".");
  if (segments.length !== 3) return null;
  const headerBytes = decode(segments[0]);
  if (headerBytes === null) return null;
  const header = exact(headerBytes, HEADER, HEADER_REQUIRED);
  if (header === null || header.get("alg") !== ALGORITHM ||
      header.get("typ") !== trusted.tokenType) {
    return null;
  }
  const key = trusted.keys.get(header.get("kid"));
  if (key === undefined) return null;
  const signature = decode(segments[2]);
  if (signature === null || signature.length !== 64) return null;
  // Every segment is ASCII here, so these are the exact signed bytes.
  const signed = Buffer.from(segments[0] + "." + segments[1], "latin1");
  let authentic = false;
  try {
    authentic = verify(null, signed, key, signature) === true;
  } catch {
    return null;
  }
  if (!authentic) return null;

  // The payload stays undecoded until its signature is verified.
  const payloadBytes = decode(segments[1]);
  if (payloadBytes === null) return null;
  const payload = exact(payloadBytes, PAYLOAD, PAYLOAD_REQUIRED);
  if (payload === null) return null;
  const tick = BigInt(now);
  const notBefore = payload.get("nbf");
  if (payload.get("iss") !== trusted.issuer || payload.get("aud") !== trusted.audience ||
      !isLabel(payload.get("sub")) || payload.get("iat") > tick || payload.get("exp") <= tick ||
      (notBefore !== undefined && notBefore > tick)) {
    return null;
  }
  return payload.get("sub");
}

/// Installs the process-wide identity host from trusted operator settings.
///
/// `verifiers` lists 1 to 16 snapshots with distinct names and distinct
/// issuer, audience and token type. `now()` returns trusted Unix seconds and
/// `currentGeneration(name)` the active generation of one snapshot; both run
/// synchronously on every `resolve`.
///
/// `resolve(name, token)` returns `{ account, login }` for a token that
/// verifies and whose subject is mapped, and null for every token fault or
/// unmapped subject, without saying which. It throws with `code` `"stale"`
/// when the snapshot is superseded or past its deadline and `"unavailable"`
/// when a trusted input cannot be read or `name` is not configured. Both are
/// decided before the token is read.
///
/// Throws with `code` `"configuration"` for any missing, extra, malformed,
/// duplicate or ambiguous setting, and when a host is already installed.
export function install(settings) {
  if (Object.hasOwn(globalThis, SLOT)) refuse("install");
  const fields = record(settings, ["projection", "verifiers", "now", "currentGeneration"], "settings");
  if (typeof fields.projection !== "string" || !PROJECTION.test(fields.projection)) {
    refuse("projection");
  }
  if (typeof fields.now !== "function") refuse("now");
  if (typeof fields.currentGeneration !== "function") refuse("currentGeneration");
  const { now, currentGeneration } = fields;

  const byName = new Map();
  const profiles = new Set();
  list(fields.verifiers, 1, MAX_VERIFIERS, "verifiers").forEach((entry, index) => {
    const path = "verifiers[" + index + "]";
    const trusted = snapshot(entry, path);
    if (byName.has(trusted.name)) refuse(path + ".name");
    // Two snapshots accepting the same tokens could map one caller twice.
    const profile = JSON.stringify([trusted.issuer, trusted.audience, trusted.tokenType]);
    if (profiles.has(profile)) refuse(path);
    profiles.add(profile);
    byName.set(trusted.name, trusted);
  });

  const resolve = (name, token) => {
    const trusted = typeof name === "string" ? byName.get(name) : undefined;
    if (trusted === undefined) throw failure("unavailable");
    let generation;
    let tick;
    try {
      generation = currentGeneration(trusted.name);
      tick = now();
    } catch {
      // The callback's own error may describe operator state; drop it.
      throw failure("unavailable");
    }
    if (!isPositive(generation) || !Number.isSafeInteger(tick) || tick < 0) {
      throw failure("unavailable");
    }
    if (generation !== trusted.generation || tick >= trusted.validUntil) throw failure("stale");
    const verified = subject(trusted, token, tick);
    if (verified === null) return null;
    // Issuer and subject bind together: the map belongs to this issuer only.
    return trusted.accounts.get(verified) ?? null;
  };

  const host = Object.freeze({
    projection: fields.projection,
    names: Object.freeze([...byName.keys()].sort()),
    resolve: Object.freeze(resolve),
  });
  Object.defineProperty(globalThis, SLOT, {
    value: host, writable: false, enumerable: false, configurable: false,
  });
  return host;
}
