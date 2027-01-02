// Synthetic workload scaffolding only; not a shipped or authenticated client.
// This harness stores test words and forwards scripted replies. The checked
// domain predicates and state transitions come from src/domain.spx.
const FORMAT = 3n, SLOTS = 8;
const ACTIONS = ["acknowledged", "lookup", "sign-in", "review", "retry", "conflict", "refused"];

export class DomainRefusal extends Error {
  constructor(id, status) {
    super(id + " refused: " + status.domain_id + " " + status.code);
    this.status = status;
  }
}

function word(value) {
  if (typeof value !== "string" || !/^(0|[1-9][0-9]{0,18})$/.test(value)) throw new Error("malformed outbox record");
  const result = BigInt(value);
  if (result > 9223372036854775807n) throw new Error("malformed outbox record");
  return result;
}

// storage.read() returns text or null. storage.write(text) must replace the
// whole record atomically and return only once it is stored.
// identity is { device, member, team }, all bigint.
// Cooperating browser callers hold an exclusive Web Lock during mutations.
// A recovery operator may supply the independently known pre-v3 owner.
export function openDevice(functions, storage, identity, legacyOwner = null) {
  const plausible = id => typeof id === "bigint" && id > 0n && id <= 9223372036854775807n;
  if (![identity.device, identity.member, identity.team].every(plausible)) throw new Error("invalid identity");
  identity = Object.freeze({ device: identity.device, member: identity.member, team: identity.team });
  const call = (name, ...args) => {
    const id = "fieldwork." + name, result = functions[id](...args);
    if (!result.ok) throw new DomainRefusal(id, result.status);
    return result.value;
  };
  const seal = words => words.reduce((sum, item) => call("seal.step", sum, item), 1n);
  const admit = (format, revision, device, member, team) => {
    const decision = call("outbox.admit", format, revision, device, member, team,
      identity.device, identity.member, identity.team);
    if (decision === 0n || decision === 1n) return decision;
    throw new Error(["", "", "unsupported outbox format, revision or identity", "outbox belongs to another device",
      "outbox belongs to another worker or team", "trusted legacy owner required"][Number(decision)]);
  };

  let state = 0n, slots = Array(SLOTS).fill(0n), revision = 0n, text = storage.read();
  const current = () => {
    if (storage.read() !== text) throw new Error("stale outbox, reopen before retrying");
  };

  // The host serializes writers. Check the original bytes inside that
  // critical section even when an operation has waited for a transport.
  function commit(nextState, nextSlots) {
    const unchanged = storage.read() === text;
    const next = call("outbox.advance", revision, unchanged);
    if (next < 0n) throw new Error(unchanged ? "outbox revision exhausted" : "stale outbox, reopen before retrying");
    const { device, member, team } = identity;
    const checksum = seal([FORMAT, nextState, device, member, team, next, ...nextSlots]);
    const replacement = JSON.stringify({
      format: String(FORMAT), state: String(nextState), device: String(device),
      member: String(member), team: String(team), revision: String(next),
      slots: nextSlots.map(String), seal: String(checksum),
    }) + "\n";
    storage.write(replacement);
    text = replacement;
    revision = next;
    state = nextState;
    slots = nextSlots;
  }

  const pendingSequences = (from) => {
    const first = call("outbox.acknowledged", from), count = call("outbox.pending", from);
    return Array.from({ length: Number(count) }, (_, index) => first + BigInt(index));
  };

  // Any refusal below leaves the stored bytes alone for recovery.
  if (text === null) {
    // Refuse malformed identities even before the first capture.
    admit(FORMAT, 1n, identity.device, identity.member, identity.team);
  } else {
    const saved = JSON.parse(text);
    if (!Array.isArray(saved?.slots) || saved.slots.length !== SLOTS) throw new Error("malformed outbox record");
    const format = word(saved.format), savedState = word(saved.state), device = word(saved.device);
    let savedSlots = saved.slots.map(word);
    const legacy = format === 1n || format === 2n;
    // Zero is outside both ID domains. For ownerless formats a pair of
    // zeros tells the checked admission rule there is no recovery record.
    const trusted = legacyOwner?.device === device && plausible(legacyOwner.member) && plausible(legacyOwner.team);
    const member = legacy ? (trusted ? legacyOwner.member : 0n) : word(saved.member);
    const team = legacy ? (trusted ? legacyOwner.team : 0n) : word(saved.team);
    revision = legacy ? 0n : word(saved.revision);
    const fields = legacy ? [] : [member, team, revision];
    if (word(saved.seal) !== seal([format, savedState, device, ...fields, ...savedSlots])) throw new Error("outbox seal mismatch");
    const decision = admit(format, revision, device, member, team);
    if (!call("outbox.valid", savedState)) throw new Error("invalid outbox state");
    if (format === 1n) savedSlots = savedSlots.map(item => call("entry.upgrade", item));
    for (const sequence of pendingSequences(savedState)) {
      if (!call("entry.valid", savedSlots[Number(call("outbox.slot", sequence))])) throw new Error("invalid pending entry");
    }
    if (decision === 0n) { state = savedState; slots = savedSlots; }
    else commit(savedState, savedSlots);
  }

  const entry = sequence => {
    const item = slots[Number(call("outbox.slot", sequence))];
    return {
      sequence, word: item, assignment: call("entry.field", item, 0n),
      reading: call("entry.field", item, 1n), condition: call("entry.field", item, 2n),
    };
  };
  const oldest = sequence => pendingSequences(state).includes(sequence) && sequence === call("outbox.acknowledged", state);
  // The last submission status seen by this handle. It is not stored, so after
  // a restart an entry must be submitted again before it can be recovered.
  let submitted = null;

  function acknowledge(sequence) {
    const next = call("outbox.acknowledge", state, sequence);
    if (next === state) return;
    const cleared = slots.slice();
    cleared[Number(call("outbox.slot", sequence))] = 0n;
    commit(next, cleared);
  }

  // Returns the domain's reply code for the server row under this sequence.
  // With a submission status, a refused entry without a row is told apart.
  async function lookup(item, transport, submission = null) {
    let reply;
    try { reply = await transport.lookup(item.sequence); } catch { reply = { status: 0 }; }
    const { status, row } = reply;
    const found = status === 200 && row != null;
    const same = found && call("entry.matches", item.word, row.assignment, row.reading, row.condition);
    return submission === null ? call("sync.reconcile", BigInt(status), found, same)
      : call("sync.recover", submission, BigInt(status), found, same);
  }

  // Moves the oldest entry behind the others under a new number, in one write.
  function moveToBack(item, code, done) {
    const target = call("outbox.next", state);
    if (target >= 1073741824n) return "exhausted";
    const next = call("outbox.requeue", state, item.sequence, code);
    if (next === state) return "stale";
    const moved = slots.slice();
    moved[Number(call("outbox.slot", item.sequence))] = 0n;
    moved[Number(call("outbox.slot", target))] = item.word;
    commit(next, moved);
    return done;
  }

  // Reads the server again and calls change(item, code) only when the domain
  // confirms that the oldest entry was refused and has no row there.
  async function recover(sequence, transport, change) {
    current();
    if (!oldest(sequence)) return "stale";
    const item = entry(sequence);
    const known = submitted?.sequence === sequence && submitted.word === item.word ? submitted.status : 0n;
    const code = await lookup(item, transport, known), action = ACTIONS[Number(code)];
    // A concurrent choice may have moved or changed the entry meanwhile.
    if (!oldest(sequence) || entry(sequence).word !== item.word) return "stale";
    if (action === "acknowledged") { acknowledge(sequence); return action; }
    return action === "refused" ? change(item, code) : action;
  }

  return {
    matchesIdentity: other => other?.device === identity.device && other?.member === identity.member && other?.team === identity.team,
    pending: () => pendingSequences(state).map(entry),
    acknowledge,
    // Keeps both versions of a conflicting entry: the server row stays as it is
    // and the local entry moves to a new sequence in one write. The server is
    // read again first, so an outdated choice changes nothing.
    // Returns "kept", "stale", "exhausted", or the sync action that applies instead.
    async keepBoth(sequence, transport) {
      current();
      if (!oldest(sequence)) return "stale";
      const item = entry(sequence), code = await lookup(item, transport), action = ACTIONS[Number(code)];
      // A concurrent choice may have acknowledged or changed it meanwhile.
      if (!oldest(sequence) || entry(sequence).word !== item.word) return "stale";
      if (action === "acknowledged") { acknowledge(sequence); return action; }
      return action === "conflict" ? moveToBack(item, code, "kept") : action;
    },
    // Lets the entries behind a refused one through. Nothing is dropped.
    // Returns "deferred", "only" when nothing waits behind it, "stale",
    // "exhausted", or the sync action that applies instead.
    defer: (sequence, transport) => recover(sequence, transport, (item, code) =>
      call("outbox.pending", state) > 1n ? moveToBack(item, code, "deferred") : "only"),
    // Points a refused entry at another assignment under the same number, so a
    // late copy of the first submission still shows up as a conflict. choose()
    // returns the admitted { assignment, team } or null. It runs again after
    // the lookup, because access can be held while the reply is under way.
    // Returns "reassigned", "not-assigned", "stale" or the sync action.
    async reassign(sequence, choose, transport) {
      const admitted = () => {
        const row = choose();
        return row && call("team_allows", row.team, identity.team) ? row : null;
      };
      if (!admitted()) return "not-assigned";
      return recover(sequence, transport, (item, code) => {
        const row = admitted();
        if (!row) return "not-assigned";
        const word = call("entry.reassign", item.word, row.assignment, code);
        // The same assignment was just refused. Keep the entry for review.
        if (word === item.word) return "review";
        const next = slots.slice();
        next[Number(call("outbox.slot", sequence))] = word;
        commit(state, next);
        return "reassigned";
      });
    },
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
        current();
        let status;
        try { status = await transport.submit(item); } catch { status = 0; }
        submitted = { sequence: item.sequence, word: item.word, status: BigInt(status) };
        let action = ACTIONS[Number(call("sync.reply", BigInt(status)))];
        if (action === "lookup") action = ACTIONS[Number(await lookup(item, transport))];
        // A refused lookup stays queued. It never counts as an acknowledgement.
        if (action !== "acknowledged") return action;
        // The entry was reassigned during the request. This reply confirms
        // only its earlier content, so the changed entry stays queued.
        if (oldest(item.sequence) && entry(item.sequence).word !== item.word) return "stale";
        acknowledge(item.sequence);
      }
      return "synced";
    },
  };
}
