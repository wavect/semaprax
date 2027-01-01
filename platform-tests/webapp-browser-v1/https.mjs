// node https.mjs /path/to/generated-workboard cert.pem key.pem (IP SAN 127.0.0.1)
import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { generateKeyPairSync, X509Certificate } from "node:crypto";
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { request } from "node:https";
import { tmpdir } from "node:os";
import { basename, join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { start, stop } from "./tests/fixture.mjs";

const options = (origin, cert, key) => ["--https-origin", origin, "--tls-cert", cert, "--tls-key", key];
const session = "/api/session";

function startupFailures(root, cert, key) {
  const dir = mkdtempSync(join(tmpdir(), "workboard-tls-"));
  const data = join(dir, "absent"), origin = "https://127.0.0.1:18443";
  const args = options(origin, cert, key);
  function reject(flags) {
    const result = spawnSync(process.execPath, [join(root, "server.mjs"), "--data", data, ...flags],
      { timeout: 5000, encoding: "utf8" });
    assert.ifError(result.error);
    assert.equal(result.status, 2, JSON.stringify(flags) + " " + result.stderr);
    assert.doesNotMatch(result.stdout, /listening on/);
    assert.equal(existsSync(data), false, JSON.stringify(flags));
  }
  try {
    for (const i of [0, 2, 4]) {
      const remaining = args.toSpliced(i, 2);
      reject(remaining);
      reject([...remaining, args[i]]);
    }
    for (const bad of [origin.replace("https:", "http:"), origin + "/", origin + "?x", "https://user@localhost", "https://localhost:0"])
      reject(options(bad, cert, key));
    reject([...args, "--setup"]);
    reject([...args, "--port", "0"]);
    reject(options(origin, cert, cert)); // readable PEM, wrong kind
  } finally { rmSync(dir, { recursive: true, force: true }); }
}

// Keep the real server on this exact origin throughout the offline checks.
// Any attempt to start a second listener must fail or time out.
function checkHttps(root, cert, key, baseURL) {
  const { origin } = new URL(baseURL);
  const dir = mkdtempSync(join(tmpdir(), "workboard-check-https-"));
  const wrongKeys = ["ec.pem", "rsa.pem"].map(name => join(dir, name));
  try {
    // The documented fixture uses a P-256 leaf. Exercise both an unrelated
    // key of that type and a completely different key algorithm.
    const keys = [generateKeyPairSync("ec", { namedCurve: "prime256v1" }), generateKeyPairSync("rsa", { modulusLength: 2048 })];
    keys.forEach(({ privateKey }, i) => writeFileSync(wrongKeys[i],
      privateKey.export({ type: "pkcs8", format: "pem" }), { flag: "wx", mode: 0o600 }));
    const expires = new Date(new X509Certificate(readFileSync(cert)).validTo).toISOString();
    const flags = options(origin, cert, key);
    const sensitive = [dir, root, cert, key, ...wrongKeys.map(file => basename(file)), "missing.pem", ...[cert, key, ...wrongKeys].flatMap(file =>
      readFileSync(file, "utf8").split(/\r?\n/).filter(line => line.length >= 24))];
    function check(args, status = 2, mode = ["--check-https"]) {
      const result = spawnSync(process.execPath, [join(root, "server.mjs"), ...mode, ...args], {
        cwd: dir, env: { ...process.env, TMPDIR: dir, TEMP: dir, TMP: dir },
        timeout: 5000, encoding: "utf8",
      });
      assert.ifError(result.error);
      const output = result.stdout + result.stderr;
      assert.ok(!sensitive.some(value => output.includes(value)), "HTTPS check disclosed a path or PEM data");
      assert.equal(result.status, status);
      assert.equal(result.stdout, status === 0 ? `HTTPS configuration valid, leaf expires ${expires}\n` : "");
      if (status === 0) assert.equal(result.stderr, "");
      assert.deepEqual(readdirSync(dir).sort(), ["ec.pem", "rsa.pem"], "HTTPS check changed its working directory");
    }
    check(flags, 0);
    check([]);
    for (const i of [0, 2, 4]) {
      const remaining = flags.toSpliced(i, 2);
      check(remaining);
      check([...remaining, flags[i]]);
      check([...flags, ...flags.slice(i, i + 2)]);
    }
    for (const extra of [
      ["--check-https"], ["--data", join(dir, "forbidden")], ["--host", "127.0.0.1"],
      ["--port", "0"], ["--setup"], ["--migrate"], ["--init-account"], ["--backup-to", join(dir, "copy")],
      ["--self-test"], ["--self-test-offline"], ["--unknown"], ["extra"],
    ]) check([...flags, ...extra]);
    check(options(origin + "/", cert, key));
    check(options(origin.replace("127.0.0.1", "other.invalid"), cert, key));
    for (const wrong of wrongKeys) {
      check(options(origin, cert, wrong));
      check(options(origin, cert, wrong), 2, ["--data", join(dir, "absent")]);
    }
    check(options(origin, key, key));
    check(options(origin, cert, cert));
    check(options(origin, cert, join(dir, "missing.pem")));
  } finally { rmSync(dir, { recursive: true, force: true }); }
}

export async function startHttps(root, cert, key) {
  const setup = await start(root);
  const { dataDir } = setup, email = "owner@example.test", password = "workboard-passphrase";
  const baseURL = setup.baseURL.replace("http:", "https:");
  let server = setup.server;
  const close = () => stop({ server, dataDir });
  try {
    const csrf = await fetch(new URL(session + "/csrf", setup.baseURL), { redirect: "error" });
    assert.equal(csrf.status, 200);
    const cookie = csrf.headers.get("set-cookie").split(";")[0];
    assert.match(cookie, /^csrfSeed=[0-9a-f]{64}$/);
    const member = await fetch(new URL("/api/member", setup.baseURL), {
      method: "POST", redirect: "error",
      headers: { cookie, "content-type": "application/json", "x-csrf-token": (await csrf.json()).token },
      body: JSON.stringify({ email, password, active: true, viewer: false }),
    });
    assert.equal(member.status, 201, await member.text());
    await stop({ server }); // retain the account and reuse the assigned port
    server = spawn(process.execPath, [join(root, "server.mjs"), "--data", dataDir,
      ...options(new URL(baseURL).origin, cert, key)], { stdio: ["ignore", "pipe", "inherit"] });
    await new Promise((resolve, reject) => {
      let output = "";
      const timer = setTimeout(() => reject(new Error("HTTPS startup timeout " + output)), 10000);
      server.once("error", reject);
      server.once("exit", code => { clearTimeout(timer); reject(new Error("HTTPS exit " + code)); });
      server.stdout.on("data", chunk => {
        output += chunk;
        if (output.includes("listening on " + baseURL + " (data: ")) { clearTimeout(timer); resolve(); }
      });
    });
    return { baseURL, stop: close, email, password };
  } catch (error) { await close(); throw error; }
}

function hostCookie(response, name, clear = false) {
  const [line] = response.headers["set-cookie"];
  const [cookie, ...attrs] = line.split(/;\s*/);
  for (const attr of ["HttpOnly", "SameSite=Strict", "Secure", "Path=/"]) assert.ok(attrs.includes(attr), attr);
  assert.doesNotMatch(line, /;\s*Domain=/i);
  if (clear) assert.ok(attrs.includes("Max-Age=0"));
  assert.match(cookie, new RegExp("^__Host-" + name + "=" + (clear ? "" : "[a-f0-9]{64}") + "$"));
  return cookie;
}

async function exercise({ baseURL, email, password }, ca) {
  const { origin } = new URL(baseURL);
  async function call(status, path, headers = {}, method = "GET", body) {
    const res = await new Promise((resolve, reject) => {
      // Keep TLS identity tied to the URL even when testing a hostile HTTP Host.
      request(new URL(path, baseURL), { ca, rejectUnauthorized: true, servername: "", agent: false,
        method, headers, signal: AbortSignal.timeout(10000) }, resolve).on("error", reject).end(body);
    });
    let text = "";
    for await (const chunk of res) text += chunk;
    assert.equal(res.statusCode, status, method + " " + path + " " + text);
    return { headers: res.headers, text };
  }
  const page = await call(200, "/");
  assert.match(page.text, /<html/i);
  const csp = page.headers["content-security-policy"];
  assert.match(csp, /(?:default|script)-src 'self'(?:;|$)/);
  assert.match(csp, /frame-ancestors 'none'/);
  assert.doesNotMatch(csp, /unsafe-eval|unsafe-inline/);
  assert.match(page.headers["strict-transport-security"], /^max-age=[1-9]\d*/);
  assert.equal(page.headers["referrer-policy"], "no-referrer");
  const foreign = "https://other.invalid";
  await call(403, "/", { host: "other.invalid", "x-forwarded-host": new URL(baseURL).host });
  await call(403, session + "/csrf", { host: "127.0.0.1" });
  await call(403, session + "/csrf", { origin: foreign });
  await call(403, "/", { origin: origin.replace("https:", "http:") });
  const csrf = await call(200, session + "/csrf", { origin });
  const seed = hostCookie(csrf, "csrfSeed"), token = JSON.parse(csrf.text).token;
  const login = { origin, cookie: seed, "content-type": "application/json", "x-csrf-token": token };
  const body = JSON.stringify({ login: email, password });
  await call(403, session, { ...login, origin: foreign }, "POST", body);
  await call(403, session, { ...login, "x-csrf-token": "" }, "POST", body);
  await call(403, session, { ...login, cookie: seed.replace("__Host-", "") }, "POST", body);
  const signed = await call(200, session, login, "POST", body);
  const sid = hostCookie(signed, "sid"), cookie = sid + "; " + seed;
  await call(401, session, { cookie: sid.replace("__Host-", "") });
  assert.equal(JSON.parse((await call(200, session, { cookie })).text).email, email);
  await call(200, "/api/task", { cookie });
  await call(403, session, { cookie, "x-csrf-token": token }, "DELETE");
  const logout = await call(204, session, { cookie, "x-csrf-token": signed.headers["x-csrf-token"] }, "DELETE");
  hostCookie(logout, "sid", true);
  await call(401, session, { cookie });
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [root, cert, key] = process.argv.slice(2);
  startupFailures(root, cert, key);
  const fixture = await startHttps(root, cert, key);
  try {
    checkHttps(resolve(root), resolve(cert), resolve(key), fixture.baseURL);
    await exercise(fixture, readFileSync(cert));
  } finally { await fixture.stop(); }
  console.log("Workboard verified HTTPS passed");
}
