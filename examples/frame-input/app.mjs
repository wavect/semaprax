import { instantiate } from "./generated/semaprax.bindings.js";
import { CANCEL, FrameSession, MAX_DELTA_US, PAUSE, RUN } from "./session.mjs";

const MAX_RECORDED_FRAMES = 10000;
const runtime = await instantiate(new URL("./generated/app.wasm", import.meta.url));
const session = new FrameSession(runtime);
const marker = document.querySelector("#marker");
const status = document.querySelector("#status");
const pause = document.querySelector("#pause");
const cancel = document.querySelector("#cancel");
const trace = [];
let baselineUs = null;
let request = 0;
let running = true;

function stop(message) {
  cancelAnimationFrame(request);
  pause.disabled = true;
  cancel.disabled = true;
  status.textContent = message;
  document.querySelector("#trace").value = trace.join("\n") + "\n";
}

function step(deltaUs, mode) {
  // Reserve the last slot for cancellation, including when a long gap
  // would otherwise add a pause and resume in the same animation callback.
  const full = trace.length === MAX_RECORDED_FRAMES - 1 && mode !== CANCEL;
  const frame = full ? session.next(0n, CANCEL) : session.next(deltaUs, mode);
  const result = session.submit(frame);
  if (!result.ok) throw new Error("The frame was refused.");
  trace.push(`0 ${frame.sequence} ${frame.elapsedUs} ${frame.deltaUs} ${frame.mode}`);
  const position = runtime.functions["frame.position"](session.world);
  if (!position.ok) throw new Error("The state was refused.");
  marker.value = Number(position.value);
  if (full) stop("Recording is full");
  return !full;
}

// The browser supplies the time. The checked update only sees the frame.
function tick(nowMs) {
  try {
    const nowUs = BigInt(Math.round(nowMs * 1000));
    let deltaUs = baselineUs === null ? 0n : nowUs - baselineUs;
    if (deltaUs > MAX_DELTA_US) {
      // Pause across a suspended tab.
      if (!step(0n, PAUSE)) return;
      deltaUs = 0n;
    }
    if (!step(deltaUs, RUN)) return;
    baselineUs = nowUs;
    request = requestAnimationFrame(tick);
  } catch (error) {
    stop(error.message);
  }
}

pause.addEventListener("click", () => {
  running = !running;
  if (running) {
    pause.textContent = "Pause";
    status.textContent = "Running";
    request = requestAnimationFrame(tick);
    return;
  }
  cancelAnimationFrame(request);
  if (!step(0n, PAUSE)) return;
  baselineUs = null;
  pause.textContent = "Resume";
  status.textContent = "Paused";
});

cancel.addEventListener("click", () => {
  step(0n, CANCEL);
  stop("Cancelled");
});

step(0n, RUN);
status.textContent = "Running";
pause.disabled = false;
cancel.disabled = false;
request = requestAnimationFrame(tick);
