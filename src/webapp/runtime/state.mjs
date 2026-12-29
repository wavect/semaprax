// Explicit, fail-closed field migration and whole-candidate pairwise constraints.
import * as rt from "./runtime.js";
export const stateSchema = (entities, enums) => ({ entities: entities.map((e) => ({ path: e.path, fields: e.fields })), enums });
export function constraintErrors(tables, change = null) {
  // Constraints read the current tables. Only the proposed change needs
  // a private overlay, and only if a constraint can observe that table.
  const rows = new Map();
  for (const [path, t] of tables) for (const rule of t.ent.constraints || []) {
    rows.set(path, t.rows);
    rows.set(rule.other, tables.get(rule.other)?.rows);
  }
  if (change && rows.get(change.path)) {
    const values = new Map(rows.get(change.path));
    if (change.row === null) values.delete(change.id);
    else values.set(change.id, change.row);
    rows.set(change.path, values);
  }
  const errors = [];
  for (const [path, t] of tables) for (const rule of t.ent.constraints || []) {
    const other = rows.get(rule.other);
    if (!other) throw new Error("constraint references unknown entity " + rule.other);
    for (const row of rows.get(path).values()) for (const candidate of other.values()) {
      if (path === rule.other && row.id === candidate.id) continue;
      let ok; try { ok = rule.test(row, candidate) === true; } catch { ok = false; }
      if (!ok) { errors.push({ field: !change || change.path === path ? rule.fields[0] || "" : "", message: `${t.ent.name}: ${rule.name} cross-row constraint failed` }); return errors; }
    }
  }
  return errors;
}
const numberText = (v) => String(v?.source ?? v);
export function loadState(bytes, tables, enums, account, migrate) {
  const db = rt.parseJSON(bytes);
  if (!["1", "2"].includes(numberText(db.version)) || !db.rows || !db.next) throw new Error("invalid database envelope");
  const schema = stateSchema([...tables.values()].map((t) => t.ent), enums);
  // parseJSON preserves numeric spellings; schema contains only strings/arrays/objects.
  const changed = db.schema ? JSON.stringify(db.schema) !== JSON.stringify(schema) : false;
  if (changed && !migrate) throw new Error("database schema changed; review migrations and restart with --migrate");
  const sourceTables = db.schema?.entities || [];
  const sourceEnums = db.schema?.enums || enums;
  const staged = new Map();
  for (const [path, table] of tables) {
    const source = sourceTables.find((e) => e.path === path);
    const rows = new Map(); let next = 1n;
    for (const original of db.rows[path] || []) {
      let input = original;
      const mismatch = table.ent.fields.some((f) => !Object.hasOwn(original, f.name)) || Object.keys(original).some((f) => f !== "id" && !table.ent.fields.some((d) => d.name === f));
      if ((changed || mismatch) && !migrate) throw new Error(`database fields changed in ${path}; restart with --migrate`);
      if (migrate && (changed || mismatch)) {
        input = Object.assign(Object.create(null), { id: original.id });
        for (const field of table.ent.fields) {
          const steps = (table.ent.migrations || []).filter((m) => m.field === field.name);
          if (steps.length > 1) throw new Error(`duplicate migration for ${path}.${field.name}`);
          if (steps.length) {
            const migration = steps[0], old = Object.create(null);
            for (const descriptor of migration.inputs) {
              if (!Object.hasOwn(original, descriptor.name)) throw new Error(`missing migration input ${path}.${descriptor.name}`);
              const historical = source?.fields.find((f) => f.name === descriptor.name);
              if (historical && ((historical.type === "ref" ? "int" : historical.type) !== descriptor.type || historical.enum !== descriptor.enum)) throw new Error(`migration input type changed: ${path}.${descriptor.name}`);
              const [value, error] = rt.decodeValue(descriptor, sourceEnums, original[descriptor.name]);
              if (error) throw new Error(`invalid migration input ${path}.${descriptor.name}: ${error}`);
              old[descriptor.name] = value;
            }
            let value; try { value = migration.value(old); } catch (e) { throw new Error(`migration failed ${path}.${field.name}: ${e.code || e.message}`); }
            // Encode through the ordinary runtime so BigInt/char/enum checks remain authoritative.
            input[field.name] = rt.parseJSON(rt.encValue(field, value));
          } else {
            const historical = source?.fields.find((f) => f.name === field.name);
            if (!Object.hasOwn(original, field.name) || historical && JSON.stringify(historical) !== JSON.stringify(field)) throw new Error(`explicit migration required for ${path}.${field.name}`);
            input[field.name] = original[field.name];
          }
        }
      }
      const { row, errors } = rt.decodeRow(table.ent, enums, input, true);
      if (errors.length || row.id === undefined || row.id <= 0n || rows.has(row.id)) throw new Error(`invalid stored row ${path}: ${JSON.stringify(errors)}`);
      rows.set(row.id, row); if (row.id >= next) next = row.id + 1n;
    }
    const storedNext = BigInt(numberText(db.next[path] ?? "1"));
    // After allocating i64::MAX the server persists its successor as a
    // decimal string. This is an exhausted cursor, never a row ID. Keep
    // it even if the last row was deleted, so IDs cannot be reused.
    if (db.next[path] !== "9223372036854775808" && (storedNext < 1n || storedNext > 9223372036854775807n))
      throw new Error(`invalid next id ${path}`);
    if (storedNext > next) next = storedNext;
    staged.set(path, { ent: table.ent, rows, next });
  }
  // Removing populated entities needs a dedicated data export instead of silent data loss.
  for (const [path, rows] of Object.entries(db.rows)) if (!staged.has(path) && rows.length) throw new Error(`cannot remove populated entity ${path}`);
  for (const [path, t] of staged) {
    const keys = rt.keysOf(t.ent, account);
    const conflict = rt.firstKeyConflict(keys, t.rows);
    let index = 0;
    for (const row of t.rows.values()) {
      const errors = rt.evalRules(t.ent, row);
      if (index++ === conflict) errors.push(...rt.keyErrors(keys, row, t.rows));
      for (const field of t.ent.fields) if (field.type === "ref" && !staged.get(field.ref)?.rows.has(row[field.name])) errors.push({ field: field.name, message: "missing reference" });
      if (errors.length) throw new Error(`stored constraints fail ${path}: ${JSON.stringify(errors)}`);
    }
  }
  const errors = constraintErrors(staged);
  if (errors.length) throw new Error(`stored cross-row constraints fail: ${JSON.stringify(errors)}`);
  // No caller-visible state changes until every migrated row and all constraints pass.
  for (const [path, t] of staged) { tables.get(path).rows = t.rows; tables.get(path).next = t.next; }
  return migrate && (changed || !db.schema);
}

// JSON.parse keeps only the last of duplicate names. For closed shapes
// with scalar leaves, compare the wire count to the decoded member count.
export function jsonMemberCount(text) {
  let members = 0, quoted = false;
  for (let i = 0; i < text.length; i++) {
    if (quoted && text[i] === "\\") i++;
    else if (text[i] === '"') quoted = !quoted;
    else if (!quoted && text[i] === ":") members++;
  }
  return members;
}

const object = v => v !== null && typeof v === "object" && !Array.isArray(v) && !rt.isJSONNumber(v);
const positiveId = v => rt.isJSONNumber(v) && /^[1-9][0-9]{0,18}$/.test(numberText(v)) &&
  BigInt(numberText(v)) <= 9223372036854775807n;
const auditValue = v => v === null || typeof v === "boolean" || typeof v === "string" ||
  (rt.isJSONNumber(v) && Number.isFinite(Number(numberText(v))));

// Historical entity and field names may predate migrations. Check the
// audit wire format without projecting old rows onto today's schema.
function auditEntry(line, previous, account, tables, passwords) {
  const event = rt.parseJSON(line);
  if (!object(event) || Object.keys(event).length !== 7 || !object(event.changes))
    throw new Error("invalid audit entry");
  const { seq, at, by, entity, id, action, changes } = event;
  const n = Number(numberText(seq));
  if (!positiveId(seq) || !Number.isSafeInteger(n) || n <= previous ||
      typeof at !== "string" || !Number.isFinite(Date.parse(at)) || new Date(at).toISOString() !== at ||
      (by !== null && !positiveId(by)) || !positiveId(id) || typeof entity !== "string" || !entity ||
      !["create", "update", "delete"].includes(action) || jsonMemberCount(line) !== 7 + Object.keys(changes).length)
    throw new Error("invalid audit entry");
  for (const [field, pair] of Object.entries(changes)) {
    if (!field || !Array.isArray(pair) || pair.length !== 2 || !pair.every(auditValue))
      throw new Error("invalid audit change");
    if (field !== "password") continue;
    if (pair[0] !== null || pair[1] !== "changed" || action === "delete")
      throw new Error("invalid password audit marker");
    // A setup row can lack a password, and deletion removes the hash.
    // Once set on a surviving account, a password cannot be cleared.
    if (entity === account?.entity && tables.get(entity).rows.has(BigInt(numberText(id))) &&
        !Object.hasOwn(passwords, numberText(id))) throw new Error("missing password record");
  }
  return n;
}

// A recovery copy is an export of a current publication, never a migration.
// Re-encoding the validated tables also detects missing fields, table loss
// and cursors that the more permissive legacy loader would silently repair.
export function recoverySnapshot(text, entities, enums, account, databaseText) {
  const state = JSON.parse(text);
  if (state.version !== 1 || ![state.db, state.auth, state.audit].every(v => typeof v === "string"))
    throw new Error("invalid publication");
  const tables = new Map(entities.map(ent => [ent.path, { ent, rows: new Map(), next: 1n }]));
  loadState(state.db, tables, enums, account, false);
  if (databaseText(tables) !== state.db) throw new Error("expected current database");

  const auth = JSON.parse(state.auth);
  if (auth.version !== 2 || !object(auth.passwords) || !object(auth.sessions))
    throw new Error("invalid auth snapshot");
  for (const [id, hash] of Object.entries(auth.passwords)) {
    if (!account || !/^[1-9][0-9]{0,18}$/.test(id) || !tables.get(account.entity).rows.has(BigInt(id)) ||
        typeof hash !== "string" || !/^[0-9a-f]{32}:[0-9a-f]{64}$/.test(hash))
      throw new Error("invalid password record");
  }
  // Reject malformed history instead of relying on legacy torn-line recovery.
  if (state.audit && !state.audit.endsWith("\n")) throw new Error("incomplete audit");
  let previous = 0;
  for (const line of state.audit.split("\n").slice(0, -1)) {
    previous = auditEntry(line, previous, account, tables, auth.passwords);
  }
  const clean = JSON.stringify({ version: 2, passwords: auth.passwords, sessions: {} }) + "\n";
  return JSON.stringify({ version: 1, db: state.db, auth: clean, audit: state.audit }) + "\n";
}
