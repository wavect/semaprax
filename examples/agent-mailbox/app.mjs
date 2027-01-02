import { instantiate } from "./generated/semaprax.bindings.js";
import { Mailbox } from "./broker.mjs";
import { exchange } from "./exchange.mjs";

const output = document.querySelector("pre");
const button = document.querySelector("button");
const origin = location.origin;
const worker = new Worker("./worker.mjs", { type: "module" });
const control = new MessageChannel();
const inbox = new MessageChannel();
worker.postMessage(null, [control.port2, inbox.port2]);
addEventListener("pagehide", () => worker.terminate(), { once: true });

if (window.opener && /^#[0-9a-f-]{36}$/.test(location.hash)) {
  const nonce = location.hash.slice(1);
  history.replaceState(null, "", location.pathname);
  window.opener.postMessage(nonce, origin, [control.port1, inbox.port1]);
  output.textContent = "The second agent is running. This tab will close after sign-out.";
} else {
  const runtime = await instantiate(new URL("./generated/app.wasm", import.meta.url));
  output.textContent = "Ready";
  button.disabled = false;
  button.onclick = async () => {
    button.disabled = true;
    output.textContent = "Exchanging tickets…";
    const nonce = crypto.randomUUID();
    const broker = new Mailbox(runtime);
    const ports = [control.port1];
    const session = new AbortController();
    let peer;
    function cleanup() {
      session.abort();
      broker.signOut();
      for (const port of ports) port.close();
      worker.terminate();
      peer?.close();
    }
    addEventListener("pagehide", cleanup, { signal: session.signal });
    const timer = setTimeout(() => {
      cleanup();
      output.textContent = "Timed out";
    }, 15000);
    try {
      const [remote, mailbox] = await new Promise((resolve, reject) => {
        function rendezvous(event) {
          if (event.origin !== origin || event.source !== peer ||
              event.data !== nonce || event.ports.length !== 2) return;
          removeEventListener("message", rendezvous);
          resolve(event.ports);
        }
        addEventListener("message", rendezvous, { signal: session.signal });
        peer = window.open("./index.html#" + nonce, "_blank");
        if (!peer) reject(new Error("Popup blocked"));
      });
      ports.push(remote);
      broker.attach(inbox.port1, 1, 2, 2);
      broker.attach(mailbox, 2, 1, 2);
      const report = await exchange(broker, ...ports);
      output.textContent = JSON.stringify(report, null, 2);
    } catch {
      output.textContent = "Exchange failed";
    } finally {
      clearTimeout(timer);
      cleanup();
    }
  };
}
