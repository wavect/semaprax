import { spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";

export async function start(root, database, { preload } = {}) {
  const dataDir = mkdtempSync(join(tmpdir(), "semaprax-webapp-browser-"));
  if (database) writeFileSync(join(dataDir, "db.json"), JSON.stringify(database));
  const options = preload ? ["--import", preload.href] : [];
  const server = spawn(process.execPath, [...options, join(root, "server.mjs"), "--port", "0", "--host", "127.0.0.1", "--data", dataDir, "--setup"], {
    stdio: ["ignore", "pipe", "pipe"],
  });
  let output = "";
  const ready = new Promise((resolveReady, reject) => {
    const timeout = setTimeout(() => reject(new Error(`server did not start: ${output}`)), 10_000);
    const consume = (chunk) => {
      output += chunk.toString();
      const match = /listening on (http:\/\/127\.0\.0\.1:\d+\/)/.exec(output);
      if (match) { clearTimeout(timeout); resolveReady(match[1]); }
    };
    server.stdout.on("data", consume);
    server.stderr.on("data", consume);
    server.once("exit", (code) => { clearTimeout(timeout); reject(new Error(`server exited ${code}: ${output}`)); });
  });
  try { return { server, dataDir, baseURL: await ready }; }
  catch (error) { await stop({ server, dataDir }); throw error; }
}

export async function stop({ server, dataDir } = {}) {
  if (server && server.exitCode === null) {
    server.kill("SIGTERM");
    for (let attempt = 0; attempt < 30 && server.exitCode === null; attempt++) await delay(100);
    if (server.exitCode === null) server.kill("SIGKILL");
  }
  if (dataDir) rmSync(dataDir, { recursive: true, force: true });
}
