// Focused checks for the reference identity host in `host.mjs`.
//
// Run with `node --test scripts/web_identity/test.mjs`. No server, socket or
// file is opened apart from reading the host's own source text. Tokens are
// signed here with fresh `node:crypto` Ed25519 keys, so the signer is
// independent of the verifier under test.
//
// The host installs once per process. Every refused configuration is therefore
// exercised first, while the slot is still empty, and the one good installation
// happens lazily in `installed()`. Top-level tests run in declaration order.
import assert from "node:assert/strict";
import { generateKeyPairSync, sign } from "node:crypto";
import { readFileSync } from "node:fs";
import { after, beforeEach, test } from "node:test";

import { install } from "./host.mjs";

const SLOT = Symbol.for("semaprax.web.identity.v1");
const PROJECTION = "sha256:" + "5a".repeat(32);
const DESK_ISSUER = "https://issuer.example/desk";
const PARTNER_ISSUER = "https://issuer.example/partner";
const AUDIENCE = "support-desk";
const TOKEN_TYPE = "at+jwt";
const SUBJECT = "integration-7";
const I64_MAX = "9223372036854775807";
const CALLBACK_SECRET = "operator-state-must-not-surface";
const BASE64URL = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

const pair = () => generateKeyPairSync("ed25519");
const current = pair();
const next = pair();
const retired = pair();
const partner = pair();

function raw(keys) {
  return Buffer.from(keys.publicKey.export({ format: "jwk" }).x, "base64url");
}

// Trusted inputs the operator callbacks read on every `resolve`.
const state = { clock: 1000, generations: {}, clockFault: false, asked: [] };

function now() {
  if (state.clockFault) throw new Error(CALLBACK_SECRET);
  return state.clock;
}

function currentGeneration(name) {
  state.asked.push(name);
  const value = state.generations[name];
  if (value instanceof Error) throw value;
  return value;
}

beforeEach(() => {
  state.clock = 1000;
  state.generations = { desk: 3, partner: 1 };
  state.clockFault = false;
  state.asked = [];
});

function desk() {
  return {
    name: "desk",
    issuer: DESK_ISSUER,
    audience: AUDIENCE,
    tokenType: TOKEN_TYPE,
    generation: 3,
    validUntil: 5000,
    keys: [
      { id: "k1", publicKey: raw(current) },
      { id: "k2", publicKey: raw(next) },
    ],
    accounts: [
      { subject: SUBJECT, account: "42", login: "partner-bot" },
      { subject: "integration-9", account: "43", login: "audit-bot" },
    ],
  };
}

function partnerSnapshot() {
  return {
    name: "partner",
    issuer: PARTNER_ISSUER,
    audience: AUDIENCE,
    tokenType: TOKEN_TYPE,
    generation: 1,
    validUntil: 5000,
    keys: [{ id: "k1", publicKey: raw(partner) }],
    // The same subject under another issuer is a different caller.
    accounts: [{ subject: SUBJECT, account: I64_MAX, login: "edge-bot" }],
  };
}

function valid() {
  return {
    projection: PROJECTION,
    verifiers: [desk(), partnerSnapshot()],
    now,
    currentGeneration,
  };
}

// Console output is counted for the whole run; the host must stay silent.
const CONSOLE = ["log", "info", "warn", "error", "debug", "trace", "dir"];
const original = new Map(CONSOLE.map((name) => [name, console[name]]));
let logged = 0;
for (const name of CONSOLE) {
  console[name] = () => {
    logged += 1;
  };
}
after(() => {
  for (const [name, method] of original) console[name] = method;
});

/// Asserts `run` throws the host's closed error and nothing more.
function fails(run, code, detail) {
  assert.throws(run, (error) => {
    assert.ok(error instanceof Error);
    assert.equal(
      error.message,
      "semaprax.web.identity: " + code + (detail ? " at " + detail : ""),
    );
    assert.equal(error.code, code);
    assert.deepEqual(Object.keys(error), ["code"]);
    assert.equal(error.cause, undefined);
    return true;
  });
}

function refused(settings, path) {
  fails(() => install(settings), "configuration", path);
  assert.equal(Object.hasOwn(globalThis, SLOT), false);
}

const q = JSON.stringify;

function segment(value) {
  return Buffer.from(typeof value === "string" ? value : q(value), "utf8").toString("base64url");
}

/// Signs a compact token. A string header or payload is used byte for byte.
function mint(keys, header, payload) {
  const signed = segment(header) + "." + segment(payload);
  const signature = sign(null, Buffer.from(signed, "latin1"), keys.privateKey);
  return signed + "." + signature.toString("base64url");
}

function head(overrides) {
  return { alg: "Ed25519", typ: TOKEN_TYPE, kid: "k1", ...overrides };
}

function claims(overrides) {
  return {
    iss: DESK_ISSUER,
    sub: SUBJECT,
    aud: AUDIENCE,
    exp: state.clock + 60,
    iat: state.clock - 10,
    ...overrides,
  };
}

function token(overrides) {
  return mint(current, head(), claims(overrides));
}

/// Raw JSON object text from `[nameText, valueText]` pairs, kept verbatim.
function text(entries) {
  return "{" + entries.map(([name, value]) => name + ":" + value).join(",") + "}";
}

function headEntries() {
  return [[q("alg"), q("Ed25519")], [q("typ"), q(TOKEN_TYPE)], [q("kid"), q("k1")]];
}

function claimEntries() {
  return [
    [q("iss"), q(DESK_ISSUER)],
    [q("sub"), q(SUBJECT)],
    [q("aud"), q(AUDIENCE)],
    [q("exp"), String(state.clock + 60)],
    [q("iat"), String(state.clock - 10)],
  ];
}

function withValue(entries, name, value) {
  return entries.map((entry) => (entry[0] === q(name) ? [entry[0], value] : entry));
}

let host;
let operatorSettings;

/// Installs the one good host, then disturbs every object the operator passed.
function installed() {
  if (host !== undefined) return host;
  operatorSettings = valid();
  const mine = operatorSettings;
  host = install(mine);
  for (const verifier of mine.verifiers) {
    for (const key of verifier.keys) key.publicKey.fill(0);
    verifier.accounts[0].account = "1";
    verifier.accounts[0].login = "replaced";
    verifier.issuer = "https://attacker.example";
    verifier.generation = 99;
    verifier.validUntil = 1;
  }
  mine.verifiers.length = 0;
  mine.projection = "sha256:" + "00".repeat(32);
  return host;
}

const DESK_ACCOUNT = { account: "42", login: "partner-bot" };

test("the slot is empty until an operator installs a host", () => {
  assert.equal(Object.hasOwn(globalThis, SLOT), false);
  assert.equal(globalThis[SLOT], undefined);
});

test("settings that are not one exact plain record are refused", () => {
  for (const settings of [undefined, null, "settings", 7, [], () => {}]) {
    refused(settings, "settings");
  }
  refused(Object.assign(new (class Settings {})(), valid()), "settings");
  for (const field of ["projection", "verifiers", "now", "currentGeneration"]) {
    const settings = valid();
    delete settings[field];
    refused(settings, "settings");
  }
  refused({ ...valid(), secret: "x" }, "settings");
  refused({ ...valid(), [Symbol("extra")]: 1 }, "settings");
  const accessor = valid();
  Object.defineProperty(accessor, "projection", { get: () => PROJECTION, enumerable: true });
  refused(accessor, "settings.projection");
});

test("an invalid projection or trusted callback is refused", () => {
  const projections = [
    "", "5a".repeat(32), "sha256:" + "5A".repeat(32), "sha256:" + "5a".repeat(31),
    "sha256:" + "5a".repeat(33), "sha512:" + "5a".repeat(32), PROJECTION + "\n", 5, null,
  ];
  for (const projection of projections) refused({ ...valid(), projection }, "projection");
  for (const callback of [undefined, null, 1000, "now", {}]) {
    refused({ ...valid(), now: callback }, "now");
    refused({ ...valid(), currentGeneration: callback }, "currentGeneration");
  }
});

test("a missing, oversized, sparse, duplicate or ambiguous verifier list is refused", () => {
  refused({ ...valid(), verifiers: [] }, "verifiers");
  refused({ ...valid(), verifiers: undefined }, "verifiers");
  refused({ ...valid(), verifiers: { 0: desk(), length: 1 } }, "verifiers");
  refused({ ...valid(), verifiers: Array.from({ length: 17 }, desk) }, "verifiers");
  const sparse = valid();
  sparse.verifiers.length = 3;
  refused(sparse, "verifiers[2]");
  refused({ ...valid(), verifiers: [desk(), null] }, "verifiers[1]");

  const renamed = valid();
  renamed.verifiers[1].name = "desk";
  refused(renamed, "verifiers[1].name");
  // Two names accepting the same tokens could map one caller twice.
  const ambiguous = valid();
  ambiguous.verifiers[1].issuer = DESK_ISSUER;
  refused(ambiguous, "verifiers[1]");
});

test("a malformed verifier snapshot is refused at the offending field", () => {
  const cases = [
    ["name", ["", "Desk", "1desk", "desk-a", "desk a", "a".repeat(33), 7, null]],
    ["issuer", ["", "a\nb", "a\u0085b", "\ud800", "a".repeat(257), 7, undefined]],
    ["audience", ["", "a\u0000b", "a\u007fb", "é".repeat(129), ["support-desk"], null]],
    ["tokenType", ["", "at jwt", "at\"jwt", "at\\jwt", "a".repeat(65), "jwté", 7]],
    ["generation", [0, -1, 1.5, "3", 3n, NaN, 2 ** 53, null]],
    ["validUntil", [0, -1, 1.5, "5000", Infinity, undefined]],
  ];
  for (const [field, values] of cases) {
    for (const value of values) {
      const settings = valid();
      settings.verifiers[0][field] = value;
      refused(settings, "verifiers[0]." + field);
    }
  }
  const missing = valid();
  delete missing.verifiers[0].audience;
  refused(missing, "verifiers[0]");
  const extra = valid();
  extra.verifiers[0].secret = "shared";
  refused(extra, "verifiers[0]");
});

test("missing, duplicate, malformed and weak keys are refused", () => {
  const edit = (change) => {
    const settings = valid();
    change(settings.verifiers[0]);
    return settings;
  };
  refused(edit((v) => { v.keys = []; }), "verifiers[0].keys");
  refused(edit((v) => { v.keys = undefined; }), "verifiers[0].keys");
  refused(
    edit((v) => { v.keys = Array.from({ length: 17 }, (_, i) => ({ id: "k" + i, publicKey: raw(pair()) })); }),
    "verifiers[0].keys",
  );
  refused(edit((v) => { v.keys[1].id = "k1"; }), "verifiers[0].keys[1].id");
  refused(edit((v) => { v.keys[0].id = "k 1"; }), "verifiers[0].keys[0].id");
  refused(edit((v) => { v.keys[0].id = ""; }), "verifiers[0].keys[0].id");
  refused(edit((v) => { v.keys[1].publicKey = raw(current); }), "verifiers[0].keys[1].publicKey");
  refused(edit((v) => { v.keys[0].privateKey = "x"; }), "verifiers[0].keys[0]");
  refused(edit((v) => { delete v.keys[0].publicKey; }), "verifiers[0].keys[0]");

  const identity = new Uint8Array(32);
  identity[0] = 1;
  const identityAlias = Uint8Array.from(identity);
  identityAlias[31] = 0x80;
  const shapes = [
    raw(current).subarray(0, 31),
    Buffer.concat([raw(current), Buffer.alloc(1)]),
    raw(current).toString("base64url"),
    [...raw(current)],
    new Uint8Array(32),
    identity,
    identityAlias,
    Buffer.from("ec" + "ff".repeat(30) + "7f", "hex"),
  ];
  for (const publicKey of shapes) {
    refused(edit((v) => { v.keys[0].publicKey = publicKey; }), "verifiers[0].keys[0].publicKey");
  }
});

test("missing, duplicate and non-canonical account mappings are refused", () => {
  const edit = (change) => {
    const settings = valid();
    change(settings.verifiers[0].accounts, settings.verifiers[0]);
    return settings;
  };
  refused(edit((_, v) => { v.accounts = []; }), "verifiers[0].accounts");
  refused(edit((_, v) => { v.accounts = undefined; }), "verifiers[0].accounts");
  refused(edit((a) => { a[1].subject = SUBJECT; }), "verifiers[0].accounts[1].subject");
  refused(edit((a) => { a[1].account = "42"; }), "verifiers[0].accounts[1].account");
  refused(edit((a) => { a[0].subject = ""; }), "verifiers[0].accounts[0].subject");
  refused(edit((a) => { a[0].subject = "a\tb"; }), "verifiers[0].accounts[0].subject");
  refused(edit((a) => { a[0].permissions = ["admin"]; }), "verifiers[0].accounts[0]");
  refused(edit((a) => { delete a[0].login; }), "verifiers[0].accounts[0]");
  const accounts = [
    "0", "042", "-1", "+42", "4.2", "42 ", "", "0x2a", "9223372036854775808",
    "1".repeat(20), 42, 42n, null,
  ];
  for (const account of accounts) {
    refused(edit((a) => { a[0].account = account; }), "verifiers[0].accounts[0].account");
  }
  for (const login of ["", "a\rb", "a".repeat(257), 7, undefined]) {
    refused(edit((a) => { a[0].login = login; }), "verifiers[0].accounts[0].login");
  }
});

test("install publishes one frozen host in a fixed slot", () => {
  const published = installed();
  assert.equal(globalThis[SLOT], published);
  assert.deepEqual(Object.getOwnPropertyDescriptor(globalThis, SLOT), {
    value: published, writable: false, enumerable: false, configurable: false,
  });
  assert.deepEqual(Reflect.ownKeys(published), ["projection", "names", "resolve"]);
  assert.equal(published.projection, PROJECTION);
  assert.deepEqual(published.names, ["desk", "partner"]);
  assert.equal(typeof published.resolve, "function");
  assert.ok(Object.isFrozen(published));
  assert.ok(Object.isFrozen(published.names));
  assert.ok(Object.isFrozen(published.resolve));
  assert.equal(Reflect.set(published, "projection", "sha256:" + "00".repeat(32)), false);
  assert.equal(Reflect.deleteProperty(globalThis, SLOT), false);
  assert.equal(Reflect.set(globalThis, SLOT, {}), false);
  assert.equal(globalThis[SLOT], published);
});

test("a second install is refused and leaves the first host in place", () => {
  const published = installed();
  fails(() => install(valid()), "configuration", "install");
  fails(() => install(null), "configuration", "install");
  assert.equal(globalThis[SLOT], published);
});

test("an independently signed token resolves to its mapped local account", () => {
  const { resolve } = installed();
  const account = resolve("desk", token());
  assert.deepEqual(account, DESK_ACCOUNT);
  assert.deepEqual(Object.keys(account), ["account", "login"]);
  assert.ok(Object.isFrozen(account));
  assert.deepEqual(state.asked, ["desk"]);
  assert.deepEqual(resolve("desk", token({ sub: "integration-9" })), {
    account: "43", login: "audit-bot",
  });
  // Both keys of the current snapshot verify; the key ID selects one.
  assert.deepEqual(resolve("desk", mint(next, head({ kid: "k2" }), claims())), DESK_ACCOUNT);
  // Raw member text, any member order and JSON whitespace are equivalent.
  assert.deepEqual(resolve("desk", mint(current, text(headEntries()), text(claimEntries()))), DESK_ACCOUNT);
  const spaced = " {\n" + claimEntries().reverse().map(([n, v]) => n + " :\t" + v).join(" ,\r\n") + " } ";
  assert.deepEqual(resolve("desk", mint(current, text(headEntries().reverse()), spaced)), DESK_ACCOUNT);
});

test("settings are copied at install and later operator edits change nothing", () => {
  const published = installed();
  assert.equal(operatorSettings.verifiers.length, 0);
  assert.equal(published.projection, PROJECTION);
  assert.deepEqual(published.names, ["desk", "partner"]);
  assert.deepEqual(published.resolve("desk", token()), DESK_ACCOUNT);
});

test("each verifier maps only its own issuer's subjects", () => {
  const { resolve } = installed();
  const deskToken = token();
  const partnerToken = mint(partner, head(), claims({ iss: PARTNER_ISSUER }));
  assert.deepEqual(resolve("partner", partnerToken), { account: I64_MAX, login: "edge-bot" });
  // Substituted credentials: a token valid for one verifier fails the other.
  assert.equal(resolve("desk", partnerToken), null);
  assert.equal(resolve("partner", deskToken), null);
  // Mixed credentials: one verifier's key over the other's issuer.
  assert.equal(resolve("desk", mint(current, head(), claims({ iss: PARTNER_ISSUER }))), null);
  assert.equal(resolve("partner", mint(partner, head(), claims())), null);
  assert.equal(resolve("desk", mint(partner, head(), claims())), null);
});

test("a token that is not three canonical segments resolves to null", () => {
  const { resolve } = installed();
  const good = token();
  const [header, payload, signature] = good.split(".");
  const noncanonical = signature.slice(0, -1) + BASE64URL[BASE64URL.indexOf(signature.at(-1)) + 1];
  assert.deepEqual(Buffer.from(noncanonical, "base64url"), Buffer.from(signature, "base64url"));
  const tokens = [
    undefined, null, 7, {}, [good], Buffer.from(good),
    "", ".", "..", "a".repeat(2000),
    header + "." + payload,
    good + "." + signature,
    good + ".",
    "." + payload + "." + signature,
    header + ".." + signature,
    header + "." + payload + ".",
    good + "=",
    header + "=." + payload + "." + signature,
    " " + good, good + "\n", "Bearer " + good,
    good.replaceAll("-", "+").replaceAll("_", "/") + "+",
    header + "." + payload + "." + noncanonical,
    header + "." + payload + "." + signature.slice(0, -2),
    header + "." + payload + "." + signature + "AA",
  ];
  for (const candidate of tokens) assert.equal(resolve("desk", candidate), null);
  assert.deepEqual(resolve("desk", good), DESK_ACCOUNT);
});

test("a wrong, retired, unknown or mismatched signing key resolves to null", () => {
  const { resolve } = installed();
  // Rotation: the snapshot lists current keys only, so a retired key fails
  // under its old ID and under a current one.
  assert.equal(resolve("desk", mint(retired, head({ kid: "k0" }), claims())), null);
  assert.equal(resolve("desk", mint(retired, head(), claims())), null);
  assert.equal(resolve("desk", mint(next, head(), claims())), null);
  assert.equal(resolve("desk", mint(current, head({ kid: "k2" }), claims())), null);
  // A signature over other bytes does not carry to edited claims.
  const [header, , signature] = token().split(".");
  const edited = segment(claims({ sub: "integration-9" }));
  assert.equal(resolve("desk", header + "." + edited + "." + signature), null);
  const [, payload] = token().split(".");
  const otherHeader = segment(head({ kid: "k2" }));
  assert.equal(resolve("desk", otherHeader + "." + payload + "." + signature), null);
});

test("a header outside the exact profile resolves to null", () => {
  const { resolve } = installed();
  const headers = [
    head({ alg: "EdDSA" }), head({ alg: "none" }), head({ alg: "HS256" }), head({ alg: "ed25519" }),
    head({ typ: "JWT" }), head({ typ: "AT+JWT" }), head({ kid: "" }), head({ kid: 1 }),
    head({ alg: undefined }), head({ typ: undefined }), head({ kid: undefined }),
    head({ jwk: "x" }), head({ crit: "exp" }), head({ x5u: "https://attacker.example" }),
    head({ kid: ["k1"] }), head({ kid: null }), head({ alg: { name: "Ed25519" } }),
    [head()], "null", q(q(head())), "{", text(headEntries()) + "x", "{}",
  ];
  for (const header of headers) {
    assert.equal(resolve("desk", mint(current, header, claims())), null);
  }
  // An unsigned token with the `none` algorithm has no admissible signature.
  const unsigned = segment(head({ alg: "none" })) + "." + segment(claims()) + ".";
  assert.equal(resolve("desk", unsigned), null);
});

test("malformed, missing and extra claims resolve to null", () => {
  const { resolve } = installed();
  const objects = [
    claims({ iss: undefined }), claims({ sub: undefined }), claims({ aud: undefined }),
    claims({ exp: undefined }), claims({ iat: undefined }),
    claims({ iss: "https://issuer.example/other" }), claims({ iss: DESK_ISSUER + "/" }),
    claims({ aud: "other-desk" }), claims({ aud: "" }), claims({ aud: [AUDIENCE] }),
    claims({ sub: "" }), claims({ sub: "integration-8" }), claims({ sub: SUBJECT + "\u0000" }),
    claims({ sub: SUBJECT + " " }), claims({ sub: 7 }), claims({ sub: null }),
    claims({ sub: { id: SUBJECT } }), claims({ sub: "a".repeat(600) }),
    // Spoofed caller fields: the local account comes only from the operator map.
    claims({ account: "42" }), claims({ login: "partner-bot" }), claims({ scope: "admin" }),
    claims({ jti: "1" }), claims({ roles: ["admin"] }),
    [claims()], "null", q(q(claims())), "{}", "{",
  ];
  for (const payload of objects) {
    assert.equal(resolve("desk", mint(current, head(), payload)), null);
  }
  const numbers = [
    q("1060"), "1060.0", "1060.5", "1e9", "-1", "+1060", "01060", "18446744073709551616",
    "1".repeat(21), "true", "null", "{}", "[1060]", "0x424", "",
  ];
  for (const name of ["exp", "iat"]) {
    for (const value of numbers) {
      const payload = text(withValue(claimEntries(), name, value));
      assert.equal(resolve("desk", mint(current, head(), payload)), null);
    }
  }
  const shapes = [
    text(claimEntries()) + ",",
    text(claimEntries()) + "{}",
    text(claimEntries()).slice(0, -1) + ",}",
    text(claimEntries()).replaceAll('"', "'"),
    text(withValue(claimEntries(), "sub", '"integration-7\u0001"')),
    text(withValue(claimEntries(), "sub", '"integration-\\x37"')),
    text(withValue(claimEntries(), "sub", '"\\ud800"')),
  ];
  for (const payload of shapes) {
    assert.equal(resolve("desk", mint(current, head(), payload)), null);
  }
  // Invalid UTF-8 under a valid signature.
  const bytes = Buffer.from(text(withValue(claimEntries(), "sub", q("integration-X"))), "utf8");
  bytes[bytes.indexOf("X")] = 0xff;
  const signed = segment(head()) + "." + bytes.toString("base64url");
  const signature = sign(null, Buffer.from(signed, "latin1"), current.privateKey);
  assert.equal(resolve("desk", signed + "." + signature.toString("base64url")), null);
});

test("a repeated member resolves to null whichever copy would win", () => {
  const { resolve } = installed();
  const unmapped = q("integration-8");
  const payloads = [
    [...claimEntries(), [q("sub"), q(SUBJECT)]],
    [...claimEntries(), [q("sub"), unmapped]],
    [[q("sub"), unmapped], ...claimEntries()],
    [...claimEntries(), [q("aud"), q("other-desk")]],
    [[q("iss"), q(PARTNER_ISSUER)], ...claimEntries()],
    [...claimEntries(), [q("exp"), "1"]],
    [[q("iat"), "999999"], ...claimEntries()],
    [...claimEntries(), [q("nbf"), "1"], [q("nbf"), "2"]],
    // An escaped name is the same member once decoded.
    [...claimEntries(), ['"\\u0073ub"', q(SUBJECT)]],
    [['"s\\u0075b"', unmapped], ...claimEntries()],
  ];
  for (const entries of payloads) {
    assert.equal(resolve("desk", mint(current, head(), text(entries))), null);
  }
  const headers = [
    [...headEntries(), [q("kid"), q("k1")]],
    [[q("kid"), q("k2")], ...headEntries()],
    [...headEntries(), [q("alg"), q("none")]],
    [[q("typ"), q("JWT")], ...headEntries()],
    [...headEntries(), ['"\\u006bid"', q("k1")]],
    [...headEntries(), ['"al\\u0067"', q("Ed25519")]],
  ];
  for (const entries of headers) {
    assert.equal(resolve("desk", mint(current, text(entries), claims())), null);
  }
  // A lone escaped name is admitted, so the refusals above are about repeats.
  const escaped = claimEntries().map(([name, value]) =>
    (name === q("sub") ? ['"\\u0073ub"', value] : [name, value]));
  assert.deepEqual(resolve("desk", mint(current, head(), text(escaped))), DESK_ACCOUNT);
});

test("token times are exact against trusted time, with no leeway", () => {
  const { resolve } = installed();
  const at = state.clock;
  assert.equal(resolve("desk", token({ exp: at })), null);
  assert.equal(resolve("desk", token({ exp: at - 1 })), null);
  assert.equal(resolve("desk", token({ exp: 0 })), null);
  assert.deepEqual(resolve("desk", token({ exp: at + 1 })), DESK_ACCOUNT);
  assert.equal(resolve("desk", token({ iat: at + 1 })), null);
  assert.deepEqual(resolve("desk", token({ iat: at })), DESK_ACCOUNT);
  assert.equal(resolve("desk", token({ nbf: at + 1 })), null);
  assert.deepEqual(resolve("desk", token({ nbf: at })), DESK_ACCOUNT);
  assert.equal(resolve("desk", token({ nbf: String(at) })), null);

  // The decision follows trusted time, not the time the token was minted.
  const issued = token();
  state.clock = at + 59;
  assert.deepEqual(resolve("desk", issued), DESK_ACCOUNT);
  state.clock = at + 60;
  assert.equal(resolve("desk", issued), null);
  state.clock = at - 11;
  assert.equal(resolve("desk", issued), null);
});

test("a superseded or expired key snapshot throws stale before reading the token", () => {
  const { resolve } = installed();
  const good = token();
  for (const generation of [1, 2, 4, 99]) {
    state.generations.desk = generation;
    fails(() => resolve("desk", good), "stale");
    fails(() => resolve("desk", "not-a-token"), "stale");
    fails(() => resolve("desk", undefined), "stale");
  }
  // Each snapshot follows its own generation.
  assert.deepEqual(
    resolve("partner", mint(partner, head(), claims({ iss: PARTNER_ISSUER }))),
    { account: I64_MAX, login: "edge-bot" },
  );
  state.generations.desk = 3;
  assert.deepEqual(resolve("desk", good), DESK_ACCOUNT);

  state.clock = 4999;
  assert.deepEqual(resolve("desk", token()), DESK_ACCOUNT);
  for (const late of [5000, 5001, 2 ** 40]) {
    state.clock = late;
    fails(() => resolve("desk", token()), "stale");
    fails(() => resolve("desk", ""), "stale");
  }
});

test("an unreadable trusted input throws unavailable and hides the cause", () => {
  const { resolve } = installed();
  const good = token();
  for (const clock of [NaN, Infinity, -1, 1.5, "1000", 1000n, null, undefined, 2 ** 53, {}]) {
    state.clock = clock;
    fails(() => resolve("desk", good), "unavailable");
  }
  state.clock = 1000;
  state.clockFault = true;
  fails(() => resolve("desk", good), "unavailable");
  state.clockFault = false;

  for (const generation of [0, -3, 3.5, "3", 3n, null, undefined, NaN, {}, new Error(CALLBACK_SECRET)]) {
    state.generations.desk = generation;
    fails(() => resolve("desk", good), "unavailable");
    fails(() => resolve("desk", "not-a-token"), "unavailable");
  }
  state.generations.desk = 3;
  assert.deepEqual(resolve("desk", good), DESK_ACCOUNT);
});

test("a verifier name that was not configured throws unavailable untouched", () => {
  const { resolve } = installed();
  const good = token();
  const names = [
    "other", "", "Desk", "desk ", "desk\u0000", "__proto__", "constructor", "toString",
    undefined, null, 0, ["desk"], { toString: () => "desk" }, Symbol.for("desk"),
  ];
  for (const name of names) fails(() => resolve(name, good), "unavailable");
  fails(() => resolve(), "unavailable");
  // No trusted callback runs for a name outside the installed set.
  assert.deepEqual(state.asked, []);
});

test("failures expose no token, claim, key or account value", () => {
  const { resolve } = installed();
  const good = token();
  const caught = [];
  const capture = (run) => {
    try {
      run();
    } catch (error) {
      caught.push(error);
    }
  };
  capture(() => resolve("missing", good));
  state.generations.desk = 4;
  capture(() => resolve("desk", good));
  state.generations.desk = new Error(CALLBACK_SECRET);
  capture(() => resolve("desk", good));
  state.generations.desk = 3;
  state.clockFault = true;
  capture(() => resolve("desk", good));
  state.clockFault = false;
  capture(() => install(valid()));
  assert.equal(caught.length, 5);

  const secrets = [
    good, ...good.split("."), SUBJECT, DESK_ISSUER, AUDIENCE, "partner-bot", CALLBACK_SECRET,
    raw(current).toString("hex"), raw(current).toString("base64url"), raw(current).toString("base64"),
  ];
  for (const error of caught) {
    const rendered = [error.message, error.stack, String(error), q(error), q(Object.entries(error))].join("\n");
    for (const secret of secrets) assert.equal(rendered.includes(secret), false);
    assert.doesNotMatch(error.message, /[0-9]/u);
    assert.equal(error.cause, undefined);
    assert.deepEqual(Object.keys(error), ["code"]);
  }
  // A refused token yields only null: no reason distinguishes one fault.
  assert.equal(resolve("desk", token({ exp: 1 })), null);
  assert.equal(resolve("desk", token({ aud: "other-desk" })), null);
  assert.equal(resolve("desk", token({ sub: "integration-8" })), null);
  // The published host carries names and a digest, never keys or accounts.
  const surface = q(installed()) + installed().resolve.toString();
  for (const secret of secrets) assert.equal(surface.includes(secret), false);
});

test("the host source holds no ambient authority and never logs", () => {
  const source = readFileSync(new URL("./host.mjs", import.meta.url), "utf8");
  const code = source.split("\n").filter((line) => !line.trimStart().startsWith("//")).join("\n");
  const imports = [...code.matchAll(/\bfrom\s+"([^"]+)"/gu)].map((match) => match[1]);
  assert.deepEqual(imports, ["node:crypto"]);
  for (const banned of [
    /\bimport\s*\(/u, /\brequire\s*\(/u, /\bconsole\b/u, /\bprocess\s*\./u, /\bfetch\s*\(/u,
    /\beval\s*\(/u, /\bFunction\s*\(/u, /\bDate\b/u, /\bMath\.random\b/u, /\bsetTimeout\b/u,
  ]) {
    assert.doesNotMatch(code, banned);
  }
});

test("nothing was written to the console", () => {
  installed();
  assert.equal(logged, 0);
});
