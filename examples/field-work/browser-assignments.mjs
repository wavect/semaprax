// Test host only, loaded in the page by browser.mjs; not a shipped client.
// It supplies localStorage, a fault switch and plain values for the driver.
// The generated fieldwork.snapshot.* rules, called through test-assignments.mjs,
// make every admission, identity, hold and capture decision.
import { openAssignments } from "./test-assignments.mjs";
import { fetchAssignments } from "./browser-fetch.mjs";

const KEY = "assignments", MAX_BYTES = 65536;
const utf8 = new TextEncoder();

function bounded(text) {
  // UTF-8 is never shorter than the string, so check length before encoding.
  if (text.length > MAX_BYTES || utf8.encode(text).length > MAX_BYTES) throw new Error("assignment record too large");
  return text;
}

// functions are the generated Wasm bindings, queue is an open test device and
// identity is { member, team, device }, all bigint.
export function openBrowserAssignments(functions, queue, identity) {
  let interrupted = false;
  // Use the outbox lock for publication and capture. A refresh holds it
  // only while claiming an order or committing. Even two consecutive holds
  // can have identical stored bytes, so each request has its own ticket.
  const key = "assignment-refresh";
  const locked = run => navigator.locks.request("fieldwork.outbox", { mode: "exclusive" }, run);
  const storage = {
    beginRefresh(current) {
      return locked(() => {
        if (!current()) return null;
        const ticket = crypto.randomUUID();
        localStorage.setItem(key, ticket);
        return ticket;
      });
    },
    finishRefresh(ticket, apply) {
      return locked(() => localStorage.getItem(key) === ticket ? apply() : "stale");
    },
    read() {
      const text = localStorage.getItem(KEY);
      return text === null ? null : bounded(text);
    },
    write(text) {
      if (interrupted) {
        interrupted = false;
        throw new Error("interrupted write");
      }
      localStorage.setItem(KEY, bounded(text));
    },
  };
  const snapshot = openAssignments(functions, storage, identity);

  return {
    refresh: () => snapshot.refresh(() => fetchAssignments(identity.device)),
    list: () => snapshot.list().map(row => [Number(row.assignment), row.title]),
    capture: (id, reading) => snapshot.capture(queue, { assignment: BigInt(id), reading: BigInt(reading), condition: 1n }),
    // Reopens the stored record as another worker. The identity error reaches
    // the caller; returning normally means the record was wrongly accepted.
    mismatch: () => { openAssignments(functions, storage, { ...identity, member: identity.member + 1n }); },
    // Fails the next storage write only, before any stored byte changes.
    interrupt: () => { interrupted = true; },
  };
}
