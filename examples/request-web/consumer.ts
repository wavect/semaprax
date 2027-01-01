import { instantiate, type ScalarResult } from "./generated/semaprax.bindings.js";

const runtime = await instantiate(new URL("./generated/app.wasm", import.meta.url));
const ticket = document.querySelector<HTMLInputElement>("#ticket")!;
const stateView = document.querySelector<HTMLElement>("#state")!;
const error = document.querySelector<HTMLElement>("#error")!;
let state = 0n;

function render(): void {
  const phase = state & 3n;
  const current = state >> 2n;
  stateView.textContent = phase === 0n ? "Idle"
    : phase === 1n ? `Waiting(${current})`
    : phase === 2n ? `Visible(${current})` : "Invalid state";
}

function submit(event: bigint): void {
  const text = ticket.value.trim();
  if (!/^[0-9]{1,19}$/.test(text)) {
    error.textContent = "Enter a valid ticket number.";
    return;
  }
  const value = BigInt(text);
  if (value < 1n || value > (1n << 61n) - 1n) {
    error.textContent = "Ticket must be between 1 and 2305843009213693951.";
    return;
  }
  const result: ScalarResult<bigint> = runtime.functions["requests.step"](state, event, value);
  if (!result.ok) {
    error.textContent = "The request could not be updated.";
    return;
  }
  state = result.value;
  error.textContent = "";
  render();
}

document.querySelector<HTMLButtonElement>("#start")!.addEventListener("click", () => submit(0n));
document.querySelector<HTMLButtonElement>("#cancel")!.addEventListener("click", () => submit(1n));
document.querySelector<HTMLButtonElement>("#finish")!.addEventListener("click", () => submit(2n));
render();
