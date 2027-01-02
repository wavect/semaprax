// Test operator only. The parent writes a public snapshot and controls freshness
// independently of the HTTP client. Private keys never enter this process.
import { readFileSync } from "node:fs";
import { install } from "../../scripts/web_identity/host.mjs";

const read = file => JSON.parse(readFileSync(new URL(file, new URL(import.meta.url).searchParams.get("dir")), "utf8"));
const config = read("snapshot.json");
for (const verifier of config.verifiers) {
  for (const key of verifier.keys) key.publicKey = Buffer.from(key.publicKey, "base64url");
}
let reads = 0;
install({
  ...config,
  now: () => read("clock.json").now,
  currentGeneration(name) {
    const { generation, outageAfterRead } = read("clock.json");
    if (outageAfterRead && ++reads === 2) throw Error("private-outage-marker");
    if (name !== "desk" || generation === null) throw Error("private-outage-marker");
    return generation;
  },
});
