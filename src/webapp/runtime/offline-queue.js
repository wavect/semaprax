
// Included only for a checked offline_queue. The schema supplies the field
// names, UI, predicates and transitions. The host owns transport and one
// encrypted compare-and-replace record, with no background submission.
export function mountOfflineQueue(root, h, sourceFetch, currentUser) {
  const c = queueConfig, r = queueRules;
  const network = n => queueNetwork((url, options) => {
    active(n);
    return sourceFetch(url, options);
  }, c, r);
  const target = entities.find(e => e.path === c.queue);
  const owner = c.account + "_id", device = c.devices + "_id", choice = c.choices + "_id";
  const automatic = new Set([owner, device, c.sequence, c.group, ...target.steps.map(s => s.field)]);
  const fields = target.form.filter(f => !automatic.has(f.name)).map(f =>
    ({ ...target.fields.find(t => t.name === f.name), label: f.label }));
  const labels = Object.fromEntries(["title","device","prepare","recovery","confirm","key","unlock","refresh","lock","sync","capture","local","remote","keep","pending","empty","ready","saved","sent","held","review","retry","conflict","stale","error","full","invalid","locked","copied","warning"].map(k => [k, r.text(k)]));
  const render = queueView(root, h, labels, fields, enums, act);
  const scope = id => app.module + ":" + c.queue + ":" + id;
  const positive = n => Number.isSafeInteger(n) && n > 0;
  const word = s => {
    if (typeof s !== "string" || !/^(?:0|[1-9][0-9]{0,18})$/.test(s)) throw Error();
    return BigInt(s);
  };
  const require = ok => { if (!ok) throw Error(); };
  const status = code => code === 1n ? "held" : code === 2n ? "retry" : "review";
  const authorized = id => {
    const user = currentUser();
    return !user || (user.id === BigInt(id.member) && user[c.group] === BigInt(id.group));
  };
  let epoch = 0, busy = false, saved, data, confirming, conflict;
  const active = n => { require(epoch === n); };
  function draw(message = "") {
    const held = !!data && r.access(word(data.snapshot)) !== 1n;
    render({ phase: data ? "active" : confirming ? "confirm" : "locked",
      busy, reset: message === "locked", message: labels[message] || "", key: confirming?.key,
      choices: data && !held ? data.choices : [], pending: data?.pending || [],
      held, full: !!data && !r.can_capture(word(data.state)), conflict });
  }
  function lock(message = "locked") {
    ++epoch;
    busy = false;
    saved = data = confirming = conflict = null;
    draw(message);
  }
  // Reject malformed local documents before rendering, overwriting or
  // sending them. Even a holder of the local key cannot grant server rights.
  function validRow(row, id, seq) {
    if (row[owner] !== id.member || row[device] !== id.device || row[c.group] !== id.group ||
        row[c.sequence] !== seq || !positive(row[choice])) return false;
    const parsed = rt.decodeRow(target, enums, row);
    return !parsed.errors.length && !rt.evalRules(target, parsed.row, parsed.bad).length &&
      target.fields.every(f => f.type === "enum" || Number.isSafeInteger(row[f.name]));
  }
  function validate(doc, id) {
    const { identity, pending, choices } = doc;
    require(identity.device === id && [id, identity.member, identity.group].every(positive));
    const legacy = doc.format === 1 && !Object.hasOwn(doc, "revision");
    require((legacy || doc.format === 2 && positive(doc.revision)) &&
      r.revision(BigInt(doc.format), legacy ? 0n : BigInt(doc.revision)));
    const state = word(doc.state), snapshot = word(doc.snapshot);
    require(Array.isArray(choices) && Array.isArray(pending) && r.valid(state) &&
      r.snapshot_valid(snapshot, BigInt(choices.length)) && BigInt(pending.length) === r.next(state) - r.first(state));
    let previous = 0n;
    for (const row of choices) {
      require(positive(row.id) && row.group === identity.group && typeof row.title === "string" &&
        r.row(BigInt(row.id), BigInt(row.group), BigInt(identity.group), previous, rt.len(row.title)));
      previous = BigInt(row.id);
    }
    for (const [index, row] of pending.entries()) {
      require(validRow(row, identity, Number(r.first(state)) + index) &&
        Object.keys(row).length === target.fields.length && target.steps.every(s =>
          row[s.field] === enums[target.fields.find(f => f.name === s.field).enum][0]));
    }
    return doc;
  }
  async function commit(n, next) {
    active(n);
    const id = data.identity.device;
    next = { ...next, revision: Number(r.advance(BigInt(data.revision))) };
    const text = JSON.stringify(validate(next, id));
    try {
      const updated = await saved.replace(text);
      active(n);
      saved = updated;
      data = next;
      conflict = null;
    } catch (error) {
      // A stale tab must never advance its own visible state on a refusal.
      if (epoch === n) lock("stale");
      throw error;
    }
  }
  function refreshed(doc, reply) {
    const id = doc.identity;
    require(reply.status === 200 && r.identity(BigInt(reply.member), BigInt(reply.group), BigInt(reply.device),
      BigInt(reply.owner), BigInt(reply.deviceGroup), BigInt(id.member), BigInt(id.group), BigInt(id.device)) === 0n);
    const choices = reply.rows;
    const snapshot = String(r.publish(word(doc.snapshot), BigInt(choices.length)));
    return validate({ ...doc, snapshot, choices }, id.device);
  }
  async function hold(n) {
    await commit(n, { ...data, snapshot: String(r.hold(word(data.snapshot))), choices: [] });
    return "held";
  }
  async function refresh(n) {
    const before = word(data.snapshot), reply = await network(n).refresh(data.identity.device);
    active(n);
    const result = r.refresh(word(data.snapshot), before, BigInt(reply.status));
    if (result === 1n) return hold(n);
    if (result !== 0n) return status(result);
    if (reply.member !== data.identity.member || reply.group !== data.identity.group) return hold(n);
    await commit(n, refreshed(data, reply));
    return "ready";
  }
  async function capture(n, inputs) {
    const state = word(data.state), id = data.identity;
    const item = data.choices.find(row => String(row.id) === inputs[choice]);
    if (!r.can_capture(state)) return "full";
    if (!item || !r.may_capture(word(data.snapshot), BigInt(item.id), BigInt(inputs[choice]),
      BigInt(item.group), BigInt(id.group))) return "invalid";
    const row = { [device]: id.device, [owner]: id.member, [c.group]: id.group, [c.sequence]: Number(r.next(state)) };
    for (const f of fields) {
      const text = inputs[f.name];
      if (f.type !== "enum" && !/^-?\d{1,17}$/.test(text)) return "invalid";
      row[f.name] = f.type === "enum" ? text : Number(text);
    }
    for (const s of target.steps) row[s.field] = enums[target.fields.find(f => f.name === s.field).enum][0];
    if (!validRow(row, id, row[c.sequence])) return "invalid";
    await commit(n, { ...data, state: String(r.capture(state)), pending: [...data.pending, row] });
    return "saved";
  }
  async function sync(n, keep) {
    if (r.access(word(data.snapshot)) !== 1n) return "held";
    if (keep && !conflict) return "review";
    const net = network(n);
    while (data.pending.length) {
      const id = data.identity, state = word(data.state), [row, ...tail] = data.pending;
      const seq = row[c.sequence];
      let action = 1n;
      if (!keep) {
        const code = await net.submit(id, row);
        active(n);
        if (code === 403) return hold(n);
        action = r.reply(BigInt(code));
        if (action === 0n && code !== 201) return "review";
      }
      if (action === 1n) {
        const reply = await net.lookup(id, seq);
        active(n);
        if (reply.status === 403) return hold(n);
        const remote = reply.row;
        if (remote && !validRow(remote, id, seq)) return "review";
        const same = remote && fields.every(f => row[f.name] === remote[f.name]);
        action = r.reconcile(BigInt(reply.status), !!remote, !!same);
        if (action === 0n && (reply.status !== 200 || !same)) return "review";
        if (action === 5n && reply.status === 200 && remote && !same) {
          if (!keep || fields.some(f => remote[f.name] !== conflict[f.name])) {
            conflict = remote;
            return "conflict";
          }
          const next = r.requeue(state, BigInt(seq), action);
          await commit(n, { ...data, state: String(next), pending: [...tail, { ...row, [c.sequence]: Number(r.next(state)) }] });
          return "copied";
        }
      }
      if (action === 2n) return hold(n);
      if (action !== 0n) return action === 4n ? "retry" : "review";
      await commit(n, { ...data, state: String(r.acknowledge(state, BigInt(seq))), pending: tail });
      if (keep) return "ready";
    }
    return "sent";
  }
  async function perform(n, verb, input) {
    if (verb === "prepare" || verb === "unlock") {
      const id = Number(input.device);
      require(positive(id) && /^[1-9][0-9]*$/.test(input.device));
      if (verb === "prepare") {
        const reply = await network(n).refresh(id);
        active(n);
        if (reply.status !== 200) return status(r.refresh(0n, 0n, BigInt(reply.status)));
        const identity = { device: id, member: reply.member, group: reply.group };
        require(authorized(identity));
        const doc = refreshed({ format: 2, revision: Number(r.advance(0n)), identity, state: "0", snapshot: "0", pending: [] }, reply);
        confirming = { key: rt.newDeviceKey(), doc };
        return "";
      }
      const opened = await rt.openDeviceRecord(scope(id), input.key);
      active(n);
      const doc = validate(JSON.parse(opened.text), id);
      require(authorized(doc.identity));
      // Upgrade only after validating identity, state, choices and every
      // row. No visible view or changed document on an interrupted write.
      if (doc.format === 1) {
        const upgraded = validate({ ...doc, format: 2, revision: Number(r.advance(0n)) }, id);
        const replacement = await opened.replace(JSON.stringify(upgraded));
        active(n);
        saved = replacement;
        data = upgraded;
      } else {
        saved = opened;
        data = doc;
      }
      return r.access(word(data.snapshot)) === 1n ? "ready" : "held";
    }
    if (verb === "confirm") {
      const { doc, key } = confirming;
      require(authorized(doc.identity));
      const created = await rt.createDeviceRecord(scope(doc.identity.device), key, JSON.stringify(doc));
      active(n);
      saved = created;
      data = doc;
      confirming = null;
      return "ready";
    }
    require(data && authorized(data.identity));
    // Keep an older tab from issuing a write after another tab held or
    // changed this queue. Never wait for the network inside IndexedDB.
    return navigator.locks.request("spx-device:" + scope(data.identity.device), async () => {
      active(n);
      const current = await saved.isCurrent();
      active(n);
      if (!current) return lock("stale");
      if (verb === "refresh") return refresh(n);
      if (verb === "capture") return capture(n, input);
      if (verb === "sync" || verb === "keep") return sync(n, verb === "keep");
      return "review";
    });
  }
  async function act(verb, input) {
    if (busy) return;
    if (verb === "lock") return lock();
    const n = ++epoch;
    busy = true;
    draw();
    let message;
    try { message = await perform(n, verb, input); }
    catch { message = "error"; }
    if (epoch === n) {
      busy = false;
      draw(message);
    }
  }
  window.addEventListener("pagehide", () => lock());
  draw();
  return () => lock();
}
