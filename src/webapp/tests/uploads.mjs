// Real server witnesses for bounded uploads in examples/webapp/documents.spx.
import assert from "node:assert/strict";
import fs from "node:fs";
import net from "node:net";
import os from "node:os";
import path from "node:path";
import { spawn } from "node:child_process";
import { pathToFileURL } from "node:url";

const app = path.resolve(process.argv[2]);
const { multipart } = await import(pathToFileURL(path.join(app, "uploads.mjs")));

// ---- parser: every split of one body gives the same result ----
const BOUNDARY = "spx-test", TYPE = "multipart/form-data; boundary=" + BOUNDARY;
const png = (width, size = 64) => {
  const bytes = Buffer.alloc(size, 0xff); // never valid UTF-8
  Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]).copy(bytes);
  bytes.writeUInt32BE(width, 16);
  return bytes;
};
const part = (name, bytes, filename, extra = "") => Buffer.concat([
  Buffer.from(`--${BOUNDARY}\r\nContent-Disposition: form-data; name="${name}"${filename === undefined ? "" : `; filename="${filename}"`}\r\n${extra}\r\n`),
  Buffer.from(bytes), Buffer.from("\r\n"),
]);
const close = Buffer.from(`--${BOUNDARY}--\r\n`);
const body = (...parts) => Buffer.concat([...parts, close]);
const parse = (bytes, step = bytes.length, max = 128) => {
  const parser = multipart(TYPE, new Map([["scan", max]]));
  for (let i = 0; i < bytes.length; i += step) parser.push(bytes.subarray(i, i + step));
  return parser.finish();
};
const tricky = Buffer.concat([png(7), Buffer.from(`\r\n--spx-tes\r\n--\r`)]);
const sample = body(part("~row", "{}"), part("scan", tricky, "a.png"));
for (let step = 1; step <= sample.length; step++) {
  const { text, files } = parse(sample, step);
  assert.equal(text, "{}");
  assert.deepEqual(Buffer.from(files.get("scan").bytes), tricky);
}
assert.equal(parse(body(part("~row", "{}"), part("scan", "", "empty"))).files.get("scan").size, 0);
assert.equal(parse(body(part("~row", "{}"), part("scan", Buffer.alloc(128), "a")), 7).files.get("scan").size, 128);
const status = (bytes, expected) => {
  for (const step of [1, bytes.length]) assert.throws(() => parse(bytes, step), { status: expected });
};
status(body(part("~row", "{}"), part("scan", Buffer.alloc(129), "a")), 413);
status(body(part("~row", "{}"), part("scan", "x", "a", "Content-Type: " + "x".repeat(5000) + "\r\n")), 413);
status(body(part("~row", "{}"), part("scan", "x", "a"), part("scan", "y", "b")), 400);
status(body(part("~row", "{}"), part("~row", "{}")), 400);
status(body(part("~row", "{}"), part("other", "x", "a")), 400);
status(body(part("~row", "{}"), part("scan", "x")), 400);
status(body(part("~row", "{}"), part("scan", "x", "a\0b")), 400);
status(body(part("~row", "{}"), part("scan", "x", "n".repeat(256))), 400);
status(body(part("~row", "{}"), part("scan", "x", "a", "X-Path: /etc\r\n")), 400);
status(body(part("scan", "x", "a")), 400);
status(sample.subarray(0, sample.length - 6), 400);
status(Buffer.concat([Buffer.from("preamble\r\n"), sample]), 400);
status(Buffer.concat([sample, Buffer.from("tail")]), 400);

// ---- the generated server ----
const root = fs.mkdtempSync(path.join(os.tmpdir(), "semaprax-uploads-"));
const data = path.join(root, "data");
let server;
const start = (...flags) => new Promise((resolve, reject) => {
  const child = spawn(process.execPath, [path.join(app, "server.mjs"), "--port", "0", "--data", data, ...flags], { stdio: ["ignore", "pipe", "pipe", "ipc"] });
  let output = "";
  const timer = setTimeout(() => { child.kill(); reject(new Error("startup timeout: " + output)); }, 10000);
  const read = (text) => {
    output += text;
    const match = /listening on (http:\/\/127\.0\.0\.1:(\d+))/.exec(output);
    if (match) { clearTimeout(timer); server = { child, url: match[1], port: Number(match[2]) }; resolve(); }
  };
  child.stdout.on("data", read);
  child.stderr.on("data", read);
  // Wait for close, so a startup failure includes all of its output.
  child.once("close", (code) => { clearTimeout(timer); reject(new Error(`exit ${code}: ${output}`)); });
});
const stop = () => new Promise((resolve) => {
  if (!server || server.child.exitCode !== null) return resolve();
  server.child.once("exit", resolve);
  server.child.send("semaprax.webapp.stop.v1");
});
// Fresh CSRF and, for an entity, a create ticket bound to that session.
const prepare = async (sid, entity) => {
  const response = await fetch(server.url + "/api/session/csrf", { headers: { ...(sid && { cookie: sid }), ...(entity && { "x-semaprax-create-for": entity }) } });
  const seed = response.headers.get("set-cookie").split(";")[0];
  const headers = { cookie: [sid, seed].filter(Boolean).join("; "), "x-csrf-token": (await response.json()).token };
  if (entity) headers["x-semaprax-create-ticket"] = response.headers.get("x-semaprax-create-ticket");
  return headers;
};
const send = async (method, route, headers, payload, type) => {
  const response = await fetch(server.url + route, { method, headers: { ...headers, ...(type && { "content-type": type }) }, body: payload });
  const text = await response.text();
  return { status: response.status, value: text ? JSON.parse(text) : null, headers: response.headers };
};
const json = async (method, route, sid, value) => send(method, route, await prepare(sid), JSON.stringify(value), "application/json");
const upload = (headers, bytes, method = "POST", route = "/api/document/once") => send(method, route, headers, bytes, TYPE);
const row = (title, member_id = 1) => part("~row", JSON.stringify({ member_id, title }));
const get = (route, sid) => fetch(server.url + route, { headers: { cookie: sid } });
const inventory = () => fs.readdirSync(data, { recursive: true }).map(String).sort();
const stored = () => JSON.parse(JSON.parse(fs.readFileSync(path.join(data, "state.json"), "utf8")).db).rows.document;

try {
  await start("--setup", "--allow-uploads");
  for (const email of ["a@example", "b@example"])
    assert.equal((await json("POST", "/api/member", "", { email, active: true, admin: email[0] === "a", password: null })).status, 201);
  // The first password ends setup. Member 1 then sets the second one.
  assert.equal((await json("PUT", "/api/member/1", "", { email: "a@example", active: true, admin: true, password: "password-a" })).status, 200);
  const signIn = async (login, password) => {
    const response = await json("POST", "/api/session", "", { login, password });
    assert.equal(response.status, 200);
    return response.headers.get("set-cookie").split(";")[0];
  };
  let alice = await signIn("a@example", "password-a");
  assert.equal((await json("PUT", "/api/member/2", alice, { email: "b@example", active: true, admin: false, password: "password-b" })).status, 200);
  const bob = await signIn("b@example", "password-b");

  // Every refusal leaves the row set, the ticket and the directory alone.
  const before = inventory();
  const good = body(row("scan"), part("scan", png(640), "scan.png", "Content-Type: image/png\r\n"));
  const draft = await prepare(alice, "document");
  const refuse = async (expected, headers, bytes, ...route) => {
    const response = await upload(headers, bytes, ...route);
    assert.equal(response.status, expected, JSON.stringify(response.value));
    assert.deepEqual(stored(), []);
    assert.deepEqual(inventory(), before);
    return response;
  };
  await refuse(400, draft, body(row("x"), part("scan", png(1), "a"), part("scan", png(2), "b")));
  await refuse(400, draft, good.subarray(0, good.length - 8));
  await refuse(413, draft, body(row("x"), part("scan", png(1, 65537), "a")));
  const handler = await refuse(400, draft, body(row("x"), part("scan", "plain text, not an image", "a.png")));
  assert.deepEqual(handler.value.errors, [{ field: "scan", message: "png_header(scan)" }]);
  await refuse(400, draft, body(row("x")));
  await refuse(400, draft, body(part("~row", JSON.stringify({ member_id: 1, title: "x", scan: { name: "a", size: 1, sha256: "0".repeat(64), data: "AA==" } })), part("scan", png(1), "a")));
  await refuse(403, draft, body(row("x", 2), part("scan", png(1), "a")));
  await refuse(403, { ...draft, "x-csrf-token": "0".repeat(64) }, good);
  await refuse(401, { ...draft, cookie: draft.cookie.replace(alice + "; ", "") }, good);
  const { "x-semaprax-create-ticket": ticket, ...plain } = draft;
  await refuse(428, plain, good, "POST", "/api/document");
  // A ticket from one session is useless in another.
  await refuse(409, { ...(await prepare(bob)), "x-semaprax-create-ticket": ticket }, good);
  assert.equal((await json("POST", "/api/document", alice, { member_id: 1, title: "x", scan: "/etc/passwd" })).status, 400);

  // Disconnect after the file part has started.
  await new Promise((resolve, reject) => {
    const socket = net.connect(server.port, "127.0.0.1", () => {
      const headers = Object.entries({ host: `127.0.0.1:${server.port}`, "content-type": TYPE, "content-length": good.length, ...draft });
      socket.write(`POST /api/document/once HTTP/1.1\r\n${headers.map(([k, v]) => `${k}: ${v}`).join("\r\n")}\r\n\r\n`);
      socket.write(good.subarray(0, good.length - 40), () => setTimeout(() => { socket.destroy(); resolve(); }, 50));
    });
    socket.on("error", reject);
  });
  assert.deepEqual(stored(), []);
  assert.deepEqual(inventory(), before);

  // The same draft and ticket then succeed exactly once. The name is data.
  const hostile = "../../etc/passwd";
  const valid = body(row("scan"), part("scan", png(640), hostile));
  const created = await upload(draft, valid);
  assert.equal(created.status, 201, JSON.stringify(created.value));
  assert.equal(created.value.width, 640, "the checked handler read the binary contents");
  assert.deepEqual(Object.keys(created.value.scan), ["name", "size", "sha256"]);
  assert.equal(created.value.scan.name, hostile);
  assert.equal((await upload(draft, valid)).status, 409, "replay");
  assert.equal(stored().length, 1);
  assert.deepEqual(inventory(), before, "no file is named or staged by an upload");

  const route = "/api/document/1", file = route + "/uploads/scan";
  const download = async (width) => {
    const response = await get(file, alice);
    assert.equal(response.status, 200);
    assert.equal(response.headers.get("content-type"), "application/octet-stream");
    assert.equal(response.headers.get("x-content-type-options"), "nosniff");
    assert.match(response.headers.get("content-disposition"), /^attachment; filename\*=UTF-8''/);
    assert.deepEqual(Buffer.from(await response.arrayBuffer()), png(width));
  };
  await download(640);
  assert.equal((await get(file, bob)).status, 404);
  assert.equal((await get(route + "/uploads/title", alice)).status, 404);

  // Replacement needs the current row and can retain or change the file.
  const tag = (await get(route, alice)).headers.get("x-semaprax-row");
  const edit = await prepare(alice), guarded = { ...edit, "x-semaprax-if-row": tag };
  assert.equal((await upload(edit, good, "PUT", route)).status, 428);
  const renamed = await json("PUT", route, alice, { member_id: 1, title: "renamed", scan: created.value.scan });
  assert.equal(renamed.status, 200);
  assert.deepEqual(renamed.value.scan, created.value.scan);
  assert.equal((await upload(guarded, good, "PUT", route)).status, 412);
  await download(640);
  const latest = { ...edit, "x-semaprax-if-row": (await get(route, alice)).headers.get("x-semaprax-row") };
  const replaced = await upload(latest, body(row("replaced"), part("scan", png(320), "b.png")), "PUT", route);
  assert.equal(replaced.status, 200);
  assert.equal(replaced.value.width, 320);
  const history = await (await get(route + "/history", alice)).text();
  assert.ok(history.includes("sha256") && !history.includes(png(320).toString("base64")));

  // Restart without storage authority. Stored rows remain readable.
  await stop();
  await start();
  await download(320);
  const denied = await prepare(alice, "document");
  assert.equal((await upload(denied, good)).status, 403);
  assert.equal(stored().length, 1);
  await stop();

  // Damaged contents never load.
  const state = path.join(data, "state.json"), text = fs.readFileSync(state, "utf8");
  const damaged = Buffer.from(png(320));
  damaged[40] = 0;
  fs.writeFileSync(state, text.replace(png(320).toString("base64"), damaged.toString("base64")));
  await assert.rejects(start(), /stored upload is damaged/);
} finally {
  await stop();
  fs.rmSync(root, { recursive: true, force: true });
}
