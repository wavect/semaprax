// Network adapter for a generated offline queue. Each operation discovers and
// pins its own session; no identity or credential survives the operation.
function queueNetwork(sourceFetch, config, rules) {
  const limit = 262144;
  const positive = n => Number.isSafeInteger(n) && n > 0;
  const object = value => value !== null && typeof value === "object" && !Array.isArray(value);
  const flat = value => object(value) && Object.values(value).every(v =>
    v === null || typeof v === "string" || typeof v === "boolean" || Number.isSafeInteger(v));
  const validConfig = object(config) && [config.devices, config.choices, config.queue, config.group,
    config.label, config.sequence, config.account].every(v => typeof v === "string" && /^[a-z][a-z0-9_]*$/.test(v));
  class InvalidReply extends Error {}
  const invalid = () => { throw new InvalidReply("invalid network reply"); };
  const id = value => positive(value) ? value : invalid();
  const validIdentity = value => object(value) && positive(value.member) && positive(value.group) && positive(value.device);
  async function request(path, headers = {}, options = {}) {
    const response = await sourceFetch("/api/" + path, { ...options, headers, signal: AbortSignal.timeout(10000),
      cache: "no-store", credentials: "same-origin", mode: "same-origin", redirect: "error" });
    if (!Number.isInteger(response.status) || response.status < 100 || response.status > 599) invalid();
    if (response.status !== 200 && response.status !== 201) {
      await response.body?.cancel();
      return { status: response.status };
    }
    if (response.headers.get("content-type")?.split(";")[0].trim().toLowerCase() !== "application/json" || !response.body) invalid();
    const reader = response.body.getReader(), decoder = new TextDecoder("utf-8", { fatal: true });
    let size = 0, text = "";
    for (;;) {
      const part = await reader.read();
      if (part.done) break;
      size += part.value.length;
      if (size > limit) { await reader.cancel(); invalid(); }
      try { text += decoder.decode(part.value, { stream: true }); } catch { invalid(); }
    }
    try { text += decoder.decode(); } catch { invalid(); }
    let value;
    try { value = JSON.parse(text); } catch { invalid(); }
    return { status: response.status, value, headers: response.headers };
  }
  async function discover(device, expected) {
    const session = await request("session");
    if (session.status !== 200) return { status: session.status === 201 ? 422 : session.status };
    const pin = session.headers.get("x-semaprax-session");
    if (!/^[0-9a-f]{64}$/.test(pin || "") || !object(session.value)) invalid();
    const member = id(session.value.id), group = id(session.value[config.group]);
    const own = await request(config.devices + "/" + device, { "x-semaprax-session": pin });
    if (own.status === 404) return { status: 403 };
    if (own.status !== 200) return { status: own.status === 201 ? 422 : own.status };
    if (!object(own.value)) invalid();
    const actualDevice = id(own.value.id), owner = id(own.value[config.account + "_id"]), deviceGroup = id(own.value[config.group]);
    const target = expected || { member, group, device };
    if (actualDevice !== device || typeof rules?.identity !== "function" ||
        rules.identity(BigInt(member), BigInt(group), BigInt(actualDevice), BigInt(owner), BigInt(deviceGroup),
          BigInt(target.member), BigInt(target.group), BigInt(target.device)) !== 0n) return { status: 403 };
    return { status: 200, member, group, device: actualDevice, owner, deviceGroup, pin };
  }
  const errorStatus = error => error instanceof InvalidReply ? 422 : 0;
  async function refresh(device) {
    if (!validConfig || !positive(device)) return { status: 422 };
    try {
      const state = await discover(device);
      if (state.status !== 200) return { status: state.status };
      const list = await request(config.choices, { "x-semaprax-session": state.pin });
      if (list.status !== 200) return { status: list.status === 201 ? 422 : list.status };
      if (!Array.isArray(list.value) || list.value.length > 32) invalid();
      const seen = new Set();
      const rows = list.value.map(row => {
        if (!object(row) || typeof row[config.label] !== "string") invalid();
        const result = { id: id(row.id), title: row[config.label], group: id(row[config.group]) };
        if (result.group !== state.group || seen.has(result.id)) invalid();
        seen.add(result.id);
        return result;
      });
      const { member, group, owner, deviceGroup } = state;
      return { status: 200, member, group, device, owner, deviceGroup, rows };
    } catch (error) { return { status: errorStatus(error) }; }
  }
  async function submit(identity, row) {
    if (!validConfig || !validIdentity(identity) || !flat(row) || row[config.devices + "_id"] !== identity.device ||
        row[config.account + "_id"] !== identity.member || row[config.group] !== identity.group) return 422;
    try {
      const state = await discover(identity.device, identity);
      if (state.status !== 200) return state.status;
      const headers = { "x-semaprax-session": state.pin };
      const csrf = await request("session/csrf", { ...headers, "x-semaprax-create-for": config.queue });
      if (typeof rules?.preflight !== "function") return 422;
      const gate = rules.preflight(BigInt(csrf.status));
      if (typeof gate !== "bigint" || gate < 0n || gate > 599n) return 422;
      if (gate !== 200n) return gate === 201n || gate === 400n ? 422 : Number(gate);
      if (csrf.status !== 200 || !object(csrf.value) || typeof csrf.value.token !== "string" ||
          !/^[0-9a-f]{64}$/.test(csrf.value.token)) return 422;
      const ticket = csrf.headers.get("x-semaprax-create-ticket");
      if (!/^[0-9a-f]{112}$/.test(ticket || "")) return 422;
      const reply = await request(config.queue + "/once", { ...headers, "x-csrf-token": csrf.value.token,
        "x-semaprax-create-ticket": ticket, "content-type": "application/json" },
        { method: "POST", body: JSON.stringify(row) });
      if (reply.status === 201 && (!flat(reply.value) || !positive(reply.value.id) ||
          Object.keys(row).some(key => reply.value[key] !== row[key]))) return 422;
      return reply.status === 200 ? 422 : reply.status;
    } catch (error) { return errorStatus(error); }
  }
  async function lookup(identity, sequence) {
    if (!validConfig || !validIdentity(identity) || !Number.isSafeInteger(sequence) || sequence < 0) return { status: 422, row: null };
    try {
      const state = await discover(identity.device, identity);
      if (state.status !== 200) return { status: state.status, row: null };
      const reply = await request(config.queue + "?filter." + config.devices + "_id=" + identity.device,
        { "x-semaprax-session": state.pin });
      if (reply.status !== 200) return { status: reply.status === 201 ? 422 : reply.status, row: null };
      if (!Array.isArray(reply.value)) invalid();
      let found = null;
      const seen = new Set();
      for (const row of reply.value) {
        if (!flat(row) || !positive(row.id) || row[config.devices + "_id"] !== identity.device ||
            row[config.account + "_id"] !== identity.member || row[config.group] !== identity.group ||
            !Number.isSafeInteger(row[config.sequence]) || row[config.sequence] < 0 || seen.has(row[config.sequence])) invalid();
        seen.add(row[config.sequence]);
        if (row[config.sequence] === sequence) found = row;
      }
      return { status: 200, row: found };
    } catch (error) { return { status: errorStatus(error), row: null }; }
  }
  return { refresh, submit, lookup };
}
