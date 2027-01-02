// Test driver support. Starts a generated site and speaks its HTTP contract.
// It holds no desk rule: every decision under test comes from the .spx source.
import assert from "node:assert/strict";
import path from "node:path";
import { spawn, spawnSync } from "node:child_process";

export const GUARDS = ["--require-row-guards", "--require-create-ticket", "--require-session-pin"];
export const SERVE = [...GUARDS, "--live-updates", "--allow-uploads"];
export const BOUNDARY = "support-desk-check";

export const password = (email) => "passphrase " + email;
export const member = (email, tenant, role, active = true) => ({ email, tenant, role, active });

/** Run one offline server command. */
export function offline(app, args, input) {
  return spawnSync(process.execPath, [path.join(app, "server.mjs"), ...args], { input, encoding: "utf8", timeout: 30_000 });
}
export function succeed(app, args, input) {
  const run = offline(app, args, input);
  assert.equal(run.status, 0, `${args[0]}: ${run.stdout}${run.stderr}`);
  return run.stdout;
}

export function start(app, data, flags) {
  return new Promise((resolve, reject) => {
    const child = spawn(process.execPath, [path.join(app, "server.mjs"), "--host", "127.0.0.1", "--port", "0", "--data", data, ...flags],
      { stdio: ["ignore", "pipe", "pipe", "ipc"] });
    let output = "";
    const timer = setTimeout(() => { child.kill(); reject(new Error("startup timeout: " + output)); }, 15_000);
    const read = (text) => {
      output += text;
      const match = /listening on (http:\/\/127\.0\.0\.1:\d+)/.exec(output);
      if (match) { clearTimeout(timer); resolve(new Desk(child, match[1])); }
    };
    child.stdout.on("data", read);
    child.stderr.on("data", read);
    child.once("close", (code) => { clearTimeout(timer); reject(new Error(`exit ${code}: ${output}`)); });
  });
}

export class Desk {
  constructor(child, url) { this.child = child; this.url = url; this.requests = 0; }

  stop() {
    return new Promise((resolve) => {
      if (this.child.exitCode !== null || this.child.signalCode !== null) return resolve();
      const timer = setTimeout(() => this.child.kill("SIGKILL"), 15_000);
      this.child.once("exit", () => { clearTimeout(timer); resolve(); });
      if (this.child.connected) {
        this.child.send("semaprax.webapp.stop.v1", (error) => { if (error) this.child.kill(); });
      } else {
        this.child.kill();
      }
    });
  }

  async fetch(route, options) {
    this.requests++;
    const response = await fetch(this.url + route, options);
    const bytes = Buffer.from(await response.arrayBuffer());
    const text = bytes.toString("utf8");
    let value = null;
    try { value = JSON.parse(text); } catch { /* not every reply is JSON */ }
    return { status: response.status, headers: response.headers, bytes, text, value };
  }

  identity(user) {
    return { ...(user?.sid && { cookie: user.sid }), ...(user?.pin && { "x-semaprax-session": user.pin }) };
  }
  get(user, route) { return this.fetch(route, { headers: this.identity(user) }); }

  /** Mutation headers with a fresh CSRF token and, for an entity, a create ticket. */
  async prepare(user, entity) {
    const reply = await this.fetch("/api/session/csrf", { headers: {
      ...(user?.sid && { cookie: user.sid }), ...(entity && { "x-semaprax-create-for": entity }),
    } });
    assert.equal(reply.status, 200, reply.text);
    const seed = reply.headers.get("set-cookie").split(";")[0];
    return {
      ...this.identity(user), cookie: [user?.sid, seed].filter(Boolean).join("; "), "x-csrf-token": reply.value.token,
      ...(entity && { "x-semaprax-create-ticket": reply.headers.get("x-semaprax-create-ticket") }),
    };
  }
  send(method, route, headers, value, type = "application/json") {
    return this.fetch(route, { method, headers: { ...headers, ...(value !== undefined && { "content-type": type }) },
      body: value === undefined || Buffer.isBuffer(value) ? value : JSON.stringify(value) });
  }

  async create(user, entity, row) { return this.send("POST", `/api/${entity}/once`, await this.prepare(user, entity), row); }
  async tag(user, route) {
    const reply = await this.get(user, route);
    assert.equal(reply.status, 200, reply.text);
    return reply.headers.get("x-semaprax-row");
  }
  async put(user, route, row, tag) {
    return this.send("PUT", route, { ...(await this.prepare(user)), "x-semaprax-if-row": tag ?? await this.tag(user, route) }, row);
  }
  async act(user, id, verb, input = {}, tag) {
    const route = `/api/ticket/${id}`;
    return this.send("POST", `${route}/actions/${verb}/guarded`,
      { ...(await this.prepare(user)), "x-semaprax-if-row": tag ?? await this.tag(user, route) }, input);
  }

  async signIn(email) {
    const reply = await this.send("POST", "/api/session", await this.prepare(null), { login: email, password: password(email) });
    assert.equal(reply.status, 200, reply.text);
    return this.pin({ sid: reply.headers.get("set-cookie").split(";")[0], id: reply.value.id });
  }
  /** Session pins belong to one server process. Read a new one after a restart. */
  async pin(user) {
    const reply = await this.fetch("/api/session", { headers: { cookie: user.sid } });
    assert.equal(reply.status, 200, reply.text);
    return { ...user, pin: reply.headers.get("x-semaprax-session") };
  }

  /** Follow committed changes from a position taken by an ordinary read. */
  async follow(user, cursor) {
    cursor ??= (await this.get(user, "/api/ticket/window?page=1")).headers.get("x-semaprax-live");
    const abort = new AbortController();
    const response = await fetch(this.url + "/api/~live", { signal: abort.signal, headers: { ...this.identity(user), "last-event-id": cursor } });
    assert.equal(response.status, 200);
    const reader = response.body.getReader(), decoder = new TextDecoder();
    let text = "";
    const stream = {
      cursor,
      close: () => abort.abort(),
      async next() {
        for (;;) {
          const end = text.indexOf("\n\n");
          if (end >= 0) {
            const lines = text.slice(0, end).split("\n");
            text = text.slice(end + 2);
            const field = (name) => lines.find((line) => line.startsWith(name + ": "))?.slice(name.length + 2);
            stream.cursor = field("id") ?? stream.cursor;
            if (field("event")) return { event: field("event"), data: JSON.parse(field("data") ?? "{}") };
            continue;
          }
          let timer;
          const late = new Promise((_, reject) => { timer = setTimeout(() => reject(new Error("no live event")), 5000); });
          const { done, value } = await Promise.race([reader.read(), late]).finally(() => clearTimeout(timer));
          if (done) return null;
          text += decoder.decode(value, { stream: true });
        }
      },
      /** The first change that satisfies the test. Repeated states are allowed. */
      async until(test) {
        for (;;) {
          const block = await stream.next();
          assert.equal(block?.event, "change");
          if (test(block.data)) return block.data;
        }
      },
    };
    assert.equal((await stream.next())?.event, "ready");
    return stream;
  }
}

/** A multipart body with one JSON row and one file. */
export function upload(row, name, bytes) {
  return Buffer.concat([
    Buffer.from(`--${BOUNDARY}\r\nContent-Disposition: form-data; name="~row"\r\n\r\n${JSON.stringify(row)}\r\n`),
    Buffer.from(`--${BOUNDARY}\r\nContent-Disposition: form-data; name="file"; filename="${name}"\r\n\r\n`),
    bytes, Buffer.from(`\r\n--${BOUNDARY}--\r\n`),
  ]);
}
export const MULTIPART = "multipart/form-data; boundary=" + BOUNDARY;
