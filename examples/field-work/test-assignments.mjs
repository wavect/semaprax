// Synthetic workload scaffolding only; not a shipped or authenticated client.
// This host parses, orders and stores assignment rows. Every admission,
// identity, staleness and capture decision comes from src/domain.spx.
import { DomainRefusal } from "./test-device.mjs";

const FORMAT = 1n;
const RESULTS = ["updated", "held", "retry", "stale", "refused"];
const ACCESS = ["never", "ready", "held"];
const utf8 = new TextEncoder();

function word(value) {
  if (typeof value !== "string" || !/^(0|[1-9][0-9]{0,18})$/.test(value)) throw new Error("malformed assignment record");
  return BigInt(value);
}

// storage has the same contract as in test-device.mjs and must not share the
// outbox record. identity is { device, member, team }, all bigint.
export function openAssignments(functions, storage, identity) {
  const { member, team, device } = identity;
  identity = Object.freeze({ member, team, device });
  const call = (name, ...args) => {
    const id = "fieldwork." + name, result = functions[id](...args);
    if (!result.ok) throw new DomainRefusal(id, result.status);
    return result.value;
  };
  const size = title => {
    if (typeof title !== "string" || title.length > 120 || !title.isWellFormed()) return -1n;
    return BigInt(utf8.encode(title).length);
  };
  const seal = (format, owner, state, rows) => [
    format, state, owner.member, owner.team, owner.device, BigInt(rows.length),
    ...rows.flatMap(row => [row.assignment, row.team, size(row.title), ...Array.from(utf8.encode(row.title), BigInt)]),
  ].reduce((sum, item) => call("seal.step", sum, item), 1n);
  const admitted = rows => {
    let previous = 0n;
    for (const row of rows) {
      if (!call("snapshot.row", row.assignment, row.team, team, previous, size(row.title))) return false;
      previous = row.assignment;
    }
    return true;
  };

  let state = 0n, rows = [];

  let text = storage.read();
  const current = () => storage.read() === text;
  const write = (nextState, nextRows) => {
    const replacement = JSON.stringify({
      format: String(FORMAT), state: String(nextState), member: String(member), team: String(team), device: String(device),
      rows: nextRows.map(row => ({ assignment: String(row.assignment), team: String(row.team), title: row.title })),
      seal: String(seal(FORMAT, identity, nextState, nextRows)),
    }) + "\n";
    storage.write(replacement);
    text = replacement;
  };

  // Any refusal below leaves the stored bytes alone for recovery.
  if (text !== null) {
    if (typeof text !== "string" || text.length > 65536) throw new Error("assignment record too large");
    const saved = JSON.parse(text);
    if (!Array.isArray(saved?.rows)) throw new Error("malformed assignment record");
    const format = word(saved.format), savedState = word(saved.state);
    const owner = { member: word(saved.member), team: word(saved.team), device: word(saved.device) };
    if (format !== FORMAT) throw new Error("unsupported assignment format " + format);
    if (!call("snapshot.valid", savedState, BigInt(saved.rows.length))) throw new Error("invalid assignment state");
    const savedRows = saved.rows.map(row => {
      if (size(row?.title) < 1n) throw new Error("malformed assignment record");
      return { assignment: word(row.assignment), team: word(row.team), title: row.title };
    });
    if (word(saved.seal) !== seal(format, owner, savedState, savedRows)) throw new Error("assignment seal mismatch");
    if (call("snapshot.identity", owner.member, owner.team, owner.device, owner.member, owner.team, member, team, device) !== 0n) {
      throw new Error("assignments belong to another worker or device");
    }
    if (!admitted(savedRows)) throw new Error("invalid assignment row");
    state = savedState;
    rows = savedRows;
  }

  const access = () => !current() ? "held" : ACCESS[Number(call("snapshot.access", state))];
  let refreshOrder = 0n;
  // The stored row a capture or reassignment may use, or null.
  const admit = (outbox, assignment) => {
    if (!current() || typeof outbox?.matchesIdentity !== "function" || !outbox.matchesIdentity(identity)) return null;
    return rows.find(item => call("snapshot.may_capture", state, item.assignment, assignment, item.team, team)) ?? null;
  };

  return {
    access,
    // Labels are shown only while the domain would admit a capture of the row.
    list: () => !current() ? [] : rows.filter(row => call("snapshot.may_capture", state, row.assignment, row.assignment, row.team, team))
      .map(row => ({ ...row })),
    // fetchReply() resolves to { status, session, device, rows }. session is
    // { member, team }, device is { id, member, team } or null when the server
    // no longer shows it, and rows are { assignment, team, title }.
    // Returns "updated", "held", "retry", "stale" or "refused". Only "updated"
    // replaces the rows, and only after the complete record is stored.
    async refresh(fetchReply) {
      const started = state, order = ++refreshOrder;
      if (!current()) return "stale";
      const ticket = storage.beginRefresh ? await storage.beginRefresh(current) : null;
      if (storage.beginRefresh && ticket === null) return "stale";
      let reply;
      try { reply = await fetchReply(); } catch { reply = { status: 0 }; }
      const apply = () => {
        if (order !== refreshOrder || !current()) return "stale";
        if (!reply || !Number.isInteger(reply.status) || reply.status < 0 || reply.status > 599) return "refused";
        let code = call("snapshot.refresh", state, started, BigInt(reply.status));
        if (code === 0n) {
          const { session, device: row } = reply;
          code = call("snapshot.identity", session.member, session.team, row?.id ?? 0n, row?.member ?? 0n, row?.team ?? 0n, member, team, device);
        }
        if (code === 1n) {
          // Stop captures in this process even if storing the hold fails.
          state = call("snapshot.hold", state);
          write(state, rows);
        }
        if (code !== 0n) return RESULTS[Number(code)];
        if (!Array.isArray(reply.rows)) return "refused";
        const count = BigInt(reply.rows.length);
        if (!call("snapshot.can_publish", state, count)) return "refused";
        // The domain requires strictly ascending IDs, which also rules out duplicates.
        if (reply.rows.some(row => typeof row?.assignment !== "bigint" || typeof row?.team !== "bigint" || size(row.title) < 1n)) return "refused";
        const next = reply.rows.map(({ assignment, team: rowTeam, title }) => ({ assignment, team: rowTeam, title }))
          .sort((a, b) => a.assignment < b.assignment ? -1 : a.assignment > b.assignment ? 1 : 0);
        if (!admitted(next)) return "refused";
        const published = call("snapshot.publish", state, count);
        write(published, next);
        state = published;
        rows = next;
        return "updated";
      };
      return storage.finishRefresh ? storage.finishRefresh(ticket, apply) : apply();
    },
    // Queues a reading in the separate outbox. Returns "not-assigned" or the
    // result of the outbox capture.
    capture(outbox, { assignment, reading, condition }) {
      const row = admit(outbox, assignment);
      return row ? outbox.capture({ assignment: row.assignment, team: row.team, reading, condition }) : "not-assigned";
    },
    // Moves a refused reading to an assignment that could be captured now.
    async reassign(outbox, sequence, assignment, transport) {
      return admit(outbox, assignment) ? outbox.reassign(sequence, () => admit(outbox, assignment), transport) : "not-assigned";
    },
  };
}
