// Test infrastructure: serve a generated UI apart from its generated backend.
// A loopback reverse proxy owns the browser origin. It reads five files from
// its own static root and forwards an exact list of API routes. No desk rule.
import fs from "node:fs";
import http from "node:http";
import path from "node:path";

const UI = ["index.html", "app.js", "style.css"], SHARED = ["schema.js", "runtime.js"];
const TYPES = { ".html": "text/html; charset=utf-8", ".js": "text/javascript; charset=utf-8", ".css": "text/css; charset=utf-8" };
const ENTITY = "(?:member|contact|ticket|reply|note|attachment)", ID = "[1-9][0-9]{0,18}";
const ROUTES = [
  ["GET POST DELETE", "session"], ["GET", "session/csrf"], ["GET DELETE", "session/all"], ["DELETE", "session/others"],
  ["POST", "session/password"], ["GET", "~(?:dashboard|labels|live)"],
  ["GET POST", ENTITY], ["GET", `${ENTITY}/window`], ["GET POST", `${ENTITY}/once`],
  ["GET PUT DELETE", `${ENTITY}/${ID}`], ["GET", `${ENTITY}/${ID}/(?:history|links)`],
  ["POST", `ticket/${ID}/actions/(?:assign|release|resolve|reopen)/guarded`], ["GET", `attachment/${ID}/uploads/file`],
].map(([methods, route]) => [methods.split(" "), new RegExp(`^/api/${route}$`)]);
const HOP = ["connection", "keep-alive", "proxy-authenticate", "proxy-authorization", "te", "trailer", "transfer-encoding", "upgrade"];

/** Copy a site into two roots. The backend copy has no browser UI to fall back on. */
export function splitSite(site, root) {
  const frontend = path.join(root, "frontend"), backend = path.join(root, "backend");
  fs.mkdirSync(frontend);
  for (const name of [...UI, ...SHARED]) fs.copyFileSync(path.join(site, name), path.join(frontend, name));
  fs.cpSync(site, backend, { recursive: true });
  for (const name of UI) fs.unlinkSync(path.join(backend, name));
  return { frontend, backend };
}

function endToEnd(headers) {
  const named = String(headers.connection ?? "").toLowerCase().split(",").map((name) => name.trim());
  return Object.fromEntries(Object.entries(headers).filter(([name]) => !HOP.includes(name) && !named.includes(name)));
}

export async function startProxy(frontend, backendUrl) {
  const backend = new URL(backendUrl);
  if (backend.protocol !== "http:" || backend.hostname !== "127.0.0.1") throw new Error("the backend must be on loopback");
  const files = new Map([...UI, ...SHARED].map((name) => ["/" + name, fs.readFileSync(path.join(frontend, name))]));
  files.set("/", files.get("/index.html"));
  let origin;
  const refuse = (res, status, message) => {
    res.writeHead(status, { "content-type": "text/plain; charset=utf-8", "cache-control": "no-store", connection: "close" });
    res.end(message);
  };
  const server = http.createServer((req, res) => {
    const { host, origin: supplied, "sec-fetch-site": site } = req.headersDistinct;
    if (host?.length !== 1 || host[0] !== origin.host) return refuse(res, 403, "unknown host");
    if (supplied && (supplied.length !== 1 || supplied[0] !== origin.origin)) return refuse(res, 403, "foreign origin");
    if (site && (site.length !== 1 || !["same-origin", "none"].includes(site[0]))) return refuse(res, 403, "foreign site");

    // Match the raw path. Encoded or dotted spellings never reach a parser.
    const pathname = req.url.split("?", 1)[0];
    const file = files.get(pathname);
    if (file) {
      if (req.method !== "GET" && req.method !== "HEAD") return refuse(res, 405, "method not allowed");
      res.writeHead(200, {
        "content-type": TYPES[path.extname(pathname) || ".html"], "content-length": file.length, "cache-control": "no-store",
        "content-security-policy": "default-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'",
        "x-content-type-options": "nosniff", "referrer-policy": "no-referrer",
      });
      return res.end(req.method === "HEAD" ? undefined : file);
    }
    const route = ROUTES.find(([, pattern]) => pattern.test(pathname));
    if (!route) return refuse(res, 404, "no such route");
    if (!route[0].includes(req.method)) return refuse(res, 405, "method not allowed");

    // The browser origin was checked above, so the backend sees its own.
    const headers = { ...endToEnd(req.headers), host: backend.host, ...(supplied && { origin: backend.origin }) };
    const upstream = http.request({ host: backend.hostname, port: backend.port, method: req.method, path: req.url, headers, agent: false });
    upstream.on("response", (reply) => {
      res.writeHead(reply.statusCode, endToEnd(reply.headers));
      res.flushHeaders();
      reply.on("error", () => res.destroy());
      reply.pipe(res);
    });
    upstream.on("error", () => { if (res.headersSent) res.destroy(); else refuse(res, 502, "backend unavailable"); });
    res.on("close", () => upstream.destroy());
    req.pipe(upstream);
  });
  await new Promise((resolve, reject) => { server.once("error", reject); server.listen(0, "127.0.0.1", resolve); });
  origin = new URL(`http://127.0.0.1:${server.address().port}`);
  return {
    url: origin.origin,
    stop: () => new Promise((resolve) => { server.close(resolve); server.closeAllConnections(); }),
  };
}
