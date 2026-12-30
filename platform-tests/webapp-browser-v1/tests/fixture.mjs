import { spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";

export async function start(root, database, { preload, restartable = false, selfServicePassword = false, requireRowGuards = false, requireCreateTicket = false, renderDashboard = false, revalidateAssets = false, requireSessionPin = false, clearOnHide = false, requireProjection = false, pinAssets = false, cachePinnedAssets = false } = {}) {
  const dataDir = mkdtempSync(join(tmpdir(), "semaprax-webapp-browser-"));
  if (database) writeFileSync(join(dataDir, "db.json"), JSON.stringify(database));
  const flags = [];
  if (selfServicePassword) flags.push("--self-service-password");
  if (renderDashboard) flags.push("--render-dashboard");
  if (revalidateAssets) flags.push("--revalidate-assets");
  if (requireCreateTicket) flags.push("--require-create-ticket");
  if (requireRowGuards) flags.push("--require-row-guards");
  if (requireSessionPin) flags.push("--require-session-pin");
  if (clearOnHide) flags.push("--clear-on-hide");
  if (requireProjection) flags.push("--require-projection");
  if (pinAssets) flags.push("--pin-assets");
  if (cachePinnedAssets) flags.push("--cache-pinned-assets");
  return launch(root, dataDir, preload, restartable, "0", flags);
}

async function launch(root, dataDir, preload, restartable, port, flags) {
  const options = preload ? ["--import", preload.href] : [];
  const server = spawn(process.execPath, [...options, join(root, "server.mjs"), "--port", port, "--host", "127.0.0.1", "--data", dataDir, "--setup", ...flags], {
    stdio: restartable ? ["ignore", "pipe", "pipe", "ipc"] : ["ignore", "pipe", "pipe"],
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
  try {
    const baseURL = await ready;
    const fixture = { server, dataDir, baseURL };
    if (restartable) fixture.restart = async (nextRoot = root) => {
      // Preserve the writer's directory and browser origin across a real process change.
      await stop({ server });
      if (server.exitCode !== 0) throw new Error("server did not stop cleanly");
      return launch(nextRoot, dataDir, preload, restartable, new URL(baseURL).port, flags);
    };
    return fixture;
  }
  catch (error) { await stop({ server, dataDir }); throw error; }
}

export async function stop({ server, dataDir } = {}) {
  if (server && server.exitCode === null) {
    if (server.connected) server.send("semaprax.webapp.stop.v1");
    else server.kill("SIGTERM");
    for (let attempt = 0; attempt < 30 && server.exitCode === null; attempt++) await delay(100);
    if (server.exitCode === null) server.kill("SIGKILL");
  }
  if (dataDir) rmSync(dataDir, { recursive: true, force: true });
}
