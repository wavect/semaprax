// The compiler has a thread of its own, so a long run leaves the page alive.

import { ask, describeTrap } from "./compiler.js";

const compiled = WebAssembly.compileStreaming(fetch("semaprax_playground.wasm"));
let instance;

compiled.then(
  () => postMessage({ ready: true }),
  (error) => postMessage({ unavailable: error.message }),
);

onmessage = async ({ data }) => {
  try {
    // Without imports: there is nothing outside that the module can call.
    instance ??= await WebAssembly.instantiate(await compiled, {});
    postMessage({ id: data.id, answer: ask(instance.exports, data.request) });
  } catch (error) {
    const trap = instance ? describeTrap(error, instance.exports) : error.message;
    instance = undefined;
    postMessage({ id: data.id, answer: { refused: trap } });
  }
};
