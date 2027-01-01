import { instantiate } from "./generated/semaprax.bindings.js";

const loading = instantiate(new URL("./generated/app.wasm", import.meta.url));

// The controller has a private control port. Only the broker can supply work.
self.onmessage = async ({ ports: [control, inbox] }) => {
  self.onmessage = null;
  const runtime = await loading;
  let busy = false;
  control.onmessage = ({ data }) => {
    if (busy) return;
    let request = data;
    if (data.op === "ticket") {
      const result = runtime.functions["mailbox.compose"](BigInt(data.ticket), BigInt(data.priority));
      if (!result.ok || result.value < 0n) {
        control.postMessage({ status: "invalid" });
        return;
      }
      request = { op: "send", to: data.to, seq: data.seq, value: Number(result.value) };
    }
    busy = true;
    inbox.postMessage(request);
  };
  inbox.onmessage = ({ data }) => {
    if (!busy) return;
    busy = false;
    if (data.status === "delivered") {
      const result = runtime.functions["mailbox.receive"](
        BigInt(data.from), BigInt(data.seq), BigInt(data.value),
      );
      if (!result.ok || result.value < 0n) {
        control.postMessage({ status: "failed" });
        return;
      }
    }
    control.postMessage(data);
  };
  control.postMessage({ status: "ready" });
};
