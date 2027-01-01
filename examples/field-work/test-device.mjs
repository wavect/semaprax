// Synthetic workload scaffolding only; not a shipped or authenticated client.
// This harness stores test words and forwards scripted replies. The checked
// domain predicates and state transitions come from src/domain.spx.
const FORMAT = 2n, SLOTS = 8;
const ACTIONS = ["acknowledged", "lookup", "sign-in", "review", "retry"];

export class DomainRefusal extends Error {
  constructor(id, status) {
    super(id + " refused: " + status.domain_id + " " + status.code);
    this.status = status;
  }
}

function word(value) {
  if (typeof value !== "string" || !/^(0|[1-9][0-9]{0,18})$/.test(value)) throw new Error("malformed outbox record");
  return BigInt(value);
}

// storage.read() returns text or null. storage.write(text) must replace the
// whole record atomically and return only once it is stored.
// identity is { device, member, team }, all bigint.
export function openDevice(functions, storage, identity) {
  const call = (name, ...args) => {
    const id = "fieldwork." + name, result = functions[id](...args);
    if (!result.ok) throw new DomainRefusal(id, result.status);
    return result.value;
  };
  const seal = (format, state, device, slots) =>
    [format, state, device, ...slots].reduce((sum, item) => call("seal.step", sum, item), 1n);

  let state = 0n, slots = Array(SLOTS).fill(0n);

  // Publish in memory only after the complete record is stored.
  function commit(nextState, nextSlots) {
    storage.write(JSON.stringify({
      format: String(FORMAT), state: String(nextState), device: String(identity.device),
      slots: nextSlots.map(String), seal: String(seal(FORMAT, nextState, identity.device, nextSlots)),
    }) + "\n");
    state = nextState;
    slots = nextSlots;
  }

  const pendingSequences = (from) => {
    const first = call("outbox.acknowledged", from), count = call("outbox.pending", from);
    return Array.from({ length: Number(count) }, (_, index) => first + BigInt(index));
  };

  // Any refusal below leaves the stored bytes alone for recovery.
  const text = storage.read();
  if (text !== null) {
    const saved = JSON.parse(text);
    if (!Array.isArray(saved?.slots) || saved.slots.length !== SLOTS) throw new Error("malformed outbox record");
    const format = word(saved.format), savedState = word(saved.state), device = word(saved.device);
    let savedSlots = saved.slots.map(word);
    if (format !== 1n && format !== FORMAT) throw new Error("unsupported outbox format " + format);
    if (word(saved.seal) !== seal(format, savedState, device, savedSlots)) throw new Error("outbox seal mismatch");
    if (device !== identity.device) throw new Error("outbox belongs to another device");
    if (!call("outbox.valid", savedState)) throw new Error("invalid outbox state");
    if (format === 1n) savedSlots = savedSlots.map(item => call("entry.upgrade", item));
    for (const sequence of pendingSequences(savedState)) {
      if (!call("entry.valid", savedSlots[Number(call("outbox.slot", sequence))])) throw new Error("invalid pending entry");
    }
    if (format === FORMAT) { state = savedState; slots = savedSlots; }
    else commit(savedState, savedSlots);
  }

  const entry = sequence => {
    const item = slots[Number(call("outbox.slot", sequence))];
    return {
      sequence, word: item, assignment: call("entry.assignment", item),
      reading: call("entry.reading", item), condition: call("entry.condition", item),
    };
  };

  function acknowledge(sequence) {
    const next = call("outbox.acknowledge", state, sequence);
    if (next === state) return;
    const cleared = slots.slice();
    cleared[Number(call("outbox.slot", sequence))] = 0n;
    commit(next, cleared);
  }

  return {
    pending: () => pendingSequences(state).map(entry),
    acknowledge,
    // Returns "stored", "full" or "not-allowed". Nothing is ever evicted.
    capture({ assignment, team, reading, condition }) {
      if (!call("team_allows", team, identity.team)) return "not-allowed";
      if (!call("outbox.can_capture", state)) return "full";
      const sequence = call("outbox.next", state), next = slots.slice();
      next[Number(call("outbox.slot", sequence))] = call("entry.pack", assignment, reading, condition);
      commit(call("outbox.capture", state), next);
      return "stored";
    },
    // transport.submit(entry) resolves to an HTTP status, or 0 without a reply.
    // transport.lookup(sequence) resolves to { status, row }, where row is null
    // or { assignment, reading, condition } as bigint.
    async sync(transport) {
      while (call("outbox.pending", state) > 0n) {
        const item = entry(call("outbox.acknowledged", state));
        let action = ACTIONS[Number(call("sync.reply", BigInt(await transport.submit(item))))];
        if (action === "lookup") {
          const { status, row } = await transport.lookup(item.sequence);
          if (status === 200) {
            const same = row !== null && call("entry.matches", item.word, row.assignment, row.reading, row.condition);
            action = ACTIONS[Number(call("sync.lookup", row !== null, same))];
          } else action = ACTIONS[Number(call("sync.reply", BigInt(status)))];
        }
        // A refused lookup stays queued. It never counts as an acknowledgement.
        if (action !== "acknowledged") return action === "lookup" ? "review" : action;
        acknowledge(item.sequence);
      }
      return "synced";
    },
  };
}
