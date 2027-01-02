// node api-policies.mjs SPX WORKBOARD_SOURCE NO_ACCOUNTS_SOURCE
// Static inventory only. The require-*.mjs and https.mjs scripts exercise servers.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash, randomBytes } from "node:crypto";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";

if (process.argv.length !== 5) {
  console.error("usage: node api-policies.mjs SPX WORKBOARD_SOURCE NO_ACCOUNTS_SOURCE");
  process.exit(2);
}
const [spx, workboard, publicApp] = process.argv.slice(2).map(path => resolve(path));
const canary = `canary-${randomBytes(16).toString("hex")}`;

function inventory(source, digest, scope = []) {
  const args = ["webapp", source, "--api", "--json", ...scope.flatMap(path => ["--entity", path])];
  const result = spawnSync(spx, args, { encoding: "utf8", timeout: 120000, maxBuffer: 16 << 20,
    env: { ...process.env, API_POLICIES_CANARY: canary } });
  assert.ifError(result.error);
  assert.equal(result.status, 0, result.stderr);
  const text = result.stdout;
  // The source digest is the only digest-sized value the compiler may emit.
  // A projection digest, session pin, CSRF token, seed or ticket would add one.
  assert.deepEqual(text.match(/[0-9a-f]{64,}/gi), [digest], "unexpected digest or secret");
  assert.ok(!text.includes(canary), "environment value in inventory");
  assert.ok(!text.includes(source), "local path in inventory");
  assert.doesNotMatch(text, /(?:sid|csrfSeed)=/, "cookie value in inventory");
  return JSON.parse(text);
}

// Check agreed members while permitting further accurate metadata.
function includes(actual, expected, at) {
  assert.ok(actual !== null && typeof actual === "object", `${at} is missing`);
  for (const [key, value] of Object.entries(expected)) {
    if (value !== null && typeof value === "object" && !Array.isArray(value))
      includes(actual[key], value, `${at}.${key}`);
    else assert.deepEqual(actual[key], value, `${at}.${key}`);
  }
}

function policies(api, accounts) {
  assert.equal(api.serving.active_settings, "not_recorded");
  assert.deepEqual(api.serving.tls.flags, ["--https-origin", "--tls-cert", "--tls-key"]);
  const pre = api.preconditions;
  includes(pre, {
    source: { header: "X-Semaprax-Source", required: false, from: "source_digest",
      applies_to: "all_api_requests", mismatch: 412, mismatch_header: "X-Semaprax-Source-Mismatch" },
    projection: { header: "X-Semaprax-Projection", mismatch: 412,
      mismatch_header: "X-Semaprax-Source-Mismatch",
      serving_policy: { flag: "--require-projection", except: ["readiness"] } },
    csrf: { header: "X-CSRF-Token", cookie: "csrfSeed", tls_cookie: "__Host-csrfSeed",
      from: "csrf", required_on: ["POST", "PUT", "DELETE"], mismatch: 403 },
    create_ticket: { header: "X-Semaprax-Create-Ticket", missing: 428, rejected: 409,
      serving_policy: { flag: "--require-create-ticket", default: false,
        additional_required_on: ["create"], get_header: "X-Semaprax-Require-Create-Ticket", value: "1" } },
    row_match: { header: "X-Semaprax-If-Row", required: false, detail_header: "X-Semaprax-Row",
      applies_to: ["update", "delete", "guarded_action"], required_on: ["guarded_action"], mismatch: 412,
      serving_policy: { flag: "--require-row-guards", missing: 428, get_header: "X-Semaprax-Require-Row" } },
  }, "preconditions");
  // A source digest is not a deployable projection digest.
  assert.equal(pre.projection.from, "deployed_schema.projectionDigest");
  assert.equal(pre.projection.serving_policy.missing, 412);
  assert.equal(pre.projection.serving_policy.get_header, null);
  assert.deepEqual(pre.row_match.serving_policy.unguarded_action,
    { status: 428, even_with_header: true, use: "guarded_path" });

  if (accounts) {
    assert.notEqual(api.account, null);
    assert.deepEqual(pre.session.serving_policy.except, pre.session.except);
    assert.equal(pre.session.serving_policy.get_header, null);
    includes(pre.session, { header: "X-Semaprax-Session", required: false, from: "session",
      except: ["csrf", "login", "session", "readiness"], mismatch: 401,
      required_on: ["sessions", "logout_all", "logout_others", "change_password"],
      cookie: "sid", tls_cookie: "__Host-sid",
      serving_policy: { flag: "--require-session-pin" } }, "preconditions.session");
  } else {
    assert.equal(api.account, null);
    assert.equal(pre.session, null);
    // The server refuses this switch without accounts.
    assert.ok(!JSON.stringify(api).includes("--require-session-pin"));
    assert.ok(!JSON.stringify(api).includes("__Host-sid"));
  }

  // The compiler can name a switch and its default, never a process's setting.
  for (const [name, entry] of Object.entries(pre)) {
    const policy = entry?.serving_policy;
    if (!policy) continue;
    if (Object.hasOwn(policy, "default")) assert.equal(policy.default, false, name);
    for (const key of ["active", "enabled", "current"])
      assert.ok(!Object.hasOwn(policy, key), `${name} claims a live setting: ${key}`);
  }
}

for (const [source, accounts] of [[workboard, true], [publicApp, false]]) {
  const digest = createHash("sha256").update(readFileSync(source)).digest("hex");
  const full = inventory(source, digest);
  assert.equal(full.schema, "semaprax.webapp-api.v1");
  assert.equal(full.source_digest, `sha256:${digest}`);
  assert.ok(!Object.hasOwn(full, "selection"));
  policies(full, accounts);
  assert.ok(full.entities.length > 0);
  for (const { path } of full.entities) {
    const scoped = inventory(source, digest, [path]);
    assert.deepEqual(scoped.selection, [path]);
    assert.deepEqual(scoped.entities.map(entity => entity.path), [path]);
    // Selection narrows entities, not what the server requires.
    for (const key of ["schema", "source_digest", "module", "account", "routes", "preconditions", "serving", "authority"])
      assert.deepEqual(scoped[key], full[key], `${path}: ${key}`);
  }
}
console.log("API policy metadata passed for scoped and unscoped inventories");
