import { EXAMPLES } from "./examples.js";
import { decode, encode } from "./link.js";

const at = (id) => document.getElementById(id);
const source = at("source");
const COMMANDS = ["run", "check", "format"];
let worker;
let pending = null;
let requests = 0;

function say(text, wrong = false) {
  at("status").textContent = text;
  at("status").classList.toggle("wrong", wrong);
}

function busy(isBusy) {
  for (const id of COMMANDS) at(id).disabled = isBusy;
  at("stop").hidden = !isBusy || pending === null;
}

function start() {
  worker = new Worker("worker.js", { type: "module" });
  worker.onmessage = ({ data }) => {
    if (data.ready) {
      if (pending === null) busy(false);
      if (at("status").textContent.startsWith("Loading")) say("Ready.");
    } else if (data.unavailable) {
      pending = null;
      busy(true);
      say(`The compiler did not load: ${data.unavailable}`, true);
    } else if (pending?.id === data.id) {
      const { show } = pending;
      pending = null;
      busy(false);
      show(data.answer);
    }
  };
  worker.onerror = (event) => {
    pending = null;
    busy(true);
    say(`The compiler did not start: ${event.message ?? "reload the page"}`, true);
  };
}

function send(request, show) {
  pending = { id: ++requests, show };
  busy(true);
  at("diagnostics").replaceChildren();
  at("output").textContent = "";
  worker.postMessage({ id: pending.id, request });
}

function listDiagnostics(rows = []) {
  const items = rows.map((row) => {
    const button = document.createElement("button");
    button.className = row.severity === "error" ? "error" : "warning";
    button.textContent = row.text;
    button.onclick = () => select(row.line, row.column);
    const item = document.createElement("li");
    item.append(button);
    return item;
  });
  at("diagnostics").replaceChildren(...items);
}

/** Columns count characters, as the compiler does. */
function select(line, column) {
  if (!line) return;
  const lines = source.value.split("\n");
  const before = lines.slice(0, line - 1).reduce((sum, text) => sum + text.length + 1, 0);
  const inLine = [...(lines[line - 1] ?? "")].slice(0, column - 1).join("").length;
  source.focus();
  source.setSelectionRange(before + inLine, before + inLine);
  const height = parseFloat(getComputedStyle(source).lineHeight);
  source.scrollTop = Math.max(0, (line - 4) * height);
}

function refused(answer) {
  if (answer.refused) say(answer.refused, true);
  return Boolean(answer.refused);
}

function count(rows) {
  const errors = rows.filter((row) => row.severity === "error").length;
  return errors === 1 ? "1 error." : `${errors} errors.`;
}

function check() {
  say("Checking.");
  send({ command: "check", source: source.value }, (answer) => {
    if (refused(answer)) return;
    listDiagnostics(answer.diagnostics);
    say(answer.ok ? "Verified." : count(answer.diagnostics), !answer.ok);
  });
}

function format() {
  say("Formatting.");
  send({ command: "fmt", source: source.value }, (answer) => {
    if (refused(answer)) return;
    listDiagnostics(answer.diagnostics);
    if (answer.ok) source.value = answer.source;
    say(answer.ok ? "Formatted." : count(answer.diagnostics), !answer.ok);
  });
}

function run() {
  say("Running.");
  const { arguments: list, stdin } = state();
  const request = { command: "run", source: source.value, arguments: list, stdin, clock_ms: Date.now() };
  send(request, (answer) => {
    if (refused(answer)) return;
    listDiagnostics(answer.diagnostics);
    if (!("steps" in answer)) {
      say(count(answer.diagnostics), true);
      return;
    }
    const lines = [answer.stdout, answer.stderr, answer.failure, answer.value];
    at("output").textContent = lines.filter(Boolean).map((text) => text.replace(/\n?$/, "\n")).join("");
    const steps = answer.steps === null ? "" : ` ${answer.steps.toLocaleString("en")} steps.`;
    const exit = answer.exit === null ? "" : ` Exit status ${answer.exit}.`;
    say(`${answer.ok ? "Finished." : "Failed."}${exit}${steps}`, !answer.ok);
  });
}

function state() {
  const text = at("arguments").value.replace(/\n$/, "");
  return {
    source: source.value,
    arguments: text === "" ? [] : text.split("\n"),
    stdin: at("stdin").value,
  };
}

function open(program) {
  source.value = program.source;
  at("arguments").value = (program.arguments ?? []).join("\n");
  at("stdin").value = program.stdin ?? "";
  at("input").open = Boolean(at("arguments").value || at("stdin").value);
}

async function openExample(file) {
  const example = EXAMPLES.find((item) => item.file === file);
  const response = await fetch(`examples/${example.file}.spx`);
  if (!response.ok) throw new Error(`the example did not load (${response.status})`);
  open({ ...example, source: await response.text() });
}

async function share() {
  try {
    history.replaceState(null, "", `#${await encode(state())}`);
  } catch (error) {
    say(`Cannot share this program: ${error.message}`, true);
    return;
  }
  try {
    await navigator.clipboard.writeText(location.href);
    say("Link copied.");
  } catch {
    say("The address bar holds the link.");
  }
}

/** A link shows its program. It runs only when the reader starts it. */
async function openFragment() {
  try {
    const program = await decode(location.hash);
    if (program) open(program);
    else if (source.value === "") await openExample(EXAMPLES[0].file);
  } catch (error) {
    say(`This link cannot be opened: ${error.message}`, true);
  }
}

at("run").onclick = run;
at("check").onclick = check;
at("format").onclick = format;
at("share").onclick = share;
at("stop").onclick = () => {
  worker.terminate();
  pending = null;
  busy(true);
  start();
  say("Stopped.");
};
at("examples").append(...EXAMPLES.map((item) => new Option(item.title, item.file)));
at("examples").onchange = async ({ target }) => {
  if (target.value === "") return;
  try {
    await openExample(target.value);
    history.replaceState(null, "", location.pathname + location.search);
  } catch (error) {
    say(error.message, true);
  }
};
source.onkeydown = (event) => {
  if (event.key === "Enter" && (event.ctrlKey || event.metaKey) && !at("run").disabled) {
    event.preventDefault();
    run();
  }
};
addEventListener("hashchange", openFragment);

start();
openFragment();
