// Explicit, fail-closed field migration and whole-candidate pairwise constraints.
import { createHash } from "node:crypto";
import * as rt from "./runtime.js";
// A stored upload must include contents matching its own digest.
const intact = (v) => !!v?.bytes && createHash("sha256").update(v.bytes).digest("hex") === v.sha256;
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
  for (const [path, t] of tables) for (const rule of t.ent.constraints || []) {
    const other = rows.get(rule.other);
    if (!other) throw new Error("constraint references unknown entity " + rule.other);
    for (const row of rows.get(path).values()) for (const candidate of other.values()) {
      if (path === rule.other && row.id === candidate.id) continue;
      if (!passesPair(rule, row, candidate)) return pairFailure(t, rule, !change || change.path === path);
    }
  }
  return [];
}

function passesPair(rule, row, other) {
  try { return rule.test(row, other) === true; } catch { return false; }
}

function pairFailure(t, rule, local) {
  return [{ field: local ? rule.fields[0] || "" : "", message: `${t.ent.name}: ${rule.name} cross-row constraint failed` }];
}

// Only the live writer may assume all committed pairs already passed.
// Rules read exactly two rows. A deletion introduces no pairs, and an
// insertion or replacement affects only pairs containing its new row.
// Startup, recovery and migration must always use the full check above.
export function liveConstraintErrors(tables, change) {
  const { path, id, row } = change;
  if (row === null) return [];
  for (const [left, t] of tables) for (const rule of t.ent.constraints || []) {
    const local = left === path, incoming = rule.other === path;
    if (!local && !incoming) continue;
    const other = tables.get(rule.other);
    if (!other) throw new Error("constraint references unknown entity " + rule.other);
    // Preserve the full scan's order. On a self-join a replacement keeps
    // its original position, while an insertion follows the committed rows.
    const outgoing = () => {
      for (const candidate of other.rows.values()) {
        if (incoming && candidate.id === id) continue;
        if (!passesPair(rule, row, candidate)) return false;
      }
      return true;
    };
    if (incoming) {
      for (const current of t.rows.values()) {
        if (local && current.id === id) {
          if (!outgoing()) return pairFailure(t, rule, true);
        } else if (!passesPair(rule, current, row)) return pairFailure(t, rule, local);
      }
    }
    if (local && (!incoming || !t.rows.has(id)) && !outgoing()) return pairFailure(t, rule, true);
  }
  return [];
}

// Only errors raised during target validation get a migration code.
// Historical failures still indicate that the supplied backup is invalid.
class ConstraintFailure extends Error {}
export class MigrationError extends Error {
  constructor(code, message = code) {
    super(message);
    this.code = code;
  }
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
    // A newly added entity can share a name with an Object prototype property.
    for (const original of Object.hasOwn(db.rows, path) ? db.rows[path] || [] : []) {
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
      for (const f of table.ent.fields) if (f.type === "upload" && !intact(row[f.name])) errors.push({ field: f.name, message: "stored upload is damaged" });
      if (errors.length || row.id === undefined || row.id <= 0n || rows.has(row.id)) throw new Error(`invalid stored row ${path}: ${JSON.stringify(errors)}`);
      rows.set(row.id, row); if (row.id >= next) next = row.id + 1n;
    }
    const storedNext = BigInt(numberText(Object.hasOwn(db.next, path) ? db.next[path] ?? "1" : "1"));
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
      if (errors.length) throw new ConstraintFailure(`stored constraints fail ${path}: ${JSON.stringify(errors)}`);
    }
  }
  const errors = constraintErrors(staged);
  if (errors.length) throw new ConstraintFailure(`stored cross-row constraints fail: ${JSON.stringify(errors)}`);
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

const emptyTables = entities => new Map(entities.map(ent => [ent.path, { ent, rows: new Map(), next: 1n }]));

// A recovery copy is an export of a current publication, never a migration.
// Re-encoding the validated tables also detects missing fields, table loss
// and cursors that the more permissive legacy loader would silently repair.
export function recoverySnapshot(text, entities, enums, account, databaseText) {
  const state = JSON.parse(text);
  const tables = checkedTables(state, entities, enums, account, databaseText);
  return sessionFreeSnapshot(state, account, tables);
}

function checkedTables(state, entities, enums, account, databaseText) {
  if (state.version !== 1 || ![state.db, state.auth, state.audit].every(v => typeof v === "string"))
    throw new Error("invalid publication");
  const tables = emptyTables(entities);
  loadState(state.db, tables, enums, account, false);
  if (databaseText(tables, enums) !== state.db) throw new Error("expected current database");
  return tables;
}

function sessionFreeSnapshot(state, account, tables) {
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

// A backup carries only storage descriptors. Reconstruct the compiler's
// closed shapes before replay, never trusting extra entity properties as
// keys, rules, migrations or other executable parts of the current app.
function historicalSchema(schema) {
  const require = ok => { if (!ok) throw new Error("invalid historical schema"); };
  const identifier = name => typeof name === "string" && /^[A-Za-z_][A-Za-z0-9_]*$/.test(name);
  require(object(schema) && Array.isArray(schema.entities) && schema.entities.length && object(schema.enums));
  const enums = Object.create(null);
  for (const name of Object.keys(schema.enums).sort()) {
    const cases = schema.enums[name];
    require(identifier(name) && Array.isArray(cases) && cases.every(identifier) && new Set(cases).size === cases.length);
    enums[name] = cases;
  }
  const paths = new Set();
  for (const ent of schema.entities) {
    require(object(ent) && identifier(ent.path) && ent.path === ent.path.toLowerCase() &&
      !["audit", "session"].includes(ent.path) && !paths.has(ent.path) && Array.isArray(ent.fields));
    paths.add(ent.path);
  }
  const entities = schema.entities.map(({ path, fields }) => {
    const names = new Set(["id", "password"]);
    return { path, fields: fields.map(field => {
      require(object(field) && identifier(field.name) && !names.has(field.name));
      const { name, type } = field;
      names.add(name);
      if (type === "ref") {
        require(paths.has(field.ref) && name === field.ref + "_id");
        return { name, type, ref: field.ref };
      }
      if (type === "enum") {
        require(identifier(field.enum) && Object.hasOwn(enums, field.enum));
        return { name, type, enum: field.enum };
      }
      if (type === "upload") {
        require(typeof field.max === "string" && /^[1-9][0-9]{0,6}$/.test(field.max) && Number(field.max) <= 1048576);
        return { name, type, max: field.max };
      }
      require(["int", "float", "bool", "string", "char"].includes(type));
      require(type !== "int" || !name.endsWith("_id") || !paths.has(name.slice(0, -3)));
      return { name, type };
    }) };
  });
  // checkedTables compares the canonical encoding, including every
  // descriptor and enum, against the original database bytes.
  return { entities, enums };
}

export function changedEnums(before, after) {
  const changes = [];
  for (const name of [...new Set([...Object.keys(before), ...Object.keys(after)])].sort()) {
    const previous = Object.hasOwn(before, name) ? before[name] : null;
    const current = Object.hasOwn(after, name) ? after[name] : null;
    if (JSON.stringify(previous) !== JSON.stringify(current))
      changes.push({ name, before: previous, after: current });
  }
  return changes;
}

function migrationReport(before, after, changed) {
  const fields = table => new Map(table?.ent.fields.map(f => [f.name, f]) ?? []);
  return [...new Set([...before.keys(), ...after.keys()])].sort().map(path => {
    const old = before.get(path), current = after.get(path);
    const from = fields(old), to = fields(current);
    const rows = old?.rows.size ?? 0;
    const report = {
      path, status: !old ? "added" : !current ? "removed" : "retained", rows,
      added: [...to.keys()].filter(name => !from.has(name)).sort(),
      removed: [...from.keys()].filter(name => !to.has(name)).sort(),
      retyped: [...to.keys()].filter(name => from.has(name) &&
        JSON.stringify(from.get(name)) !== JSON.stringify(to.get(name))).sort(),
      transformed: changed && rows && current ? (current.ent.migrations || []).map(m => m.field).sort() : [],
    };
    // loadState copies untransformed fields verbatim. Compare only transformed
    // fields with identical descriptors in a single pass over decoded rows.
    const retyped = new Set(report.retyped);
    const counts = report.transformed.filter(name => from.has(name) && !retyped.has(name))
      .map(field => ({ field, rows: 0 }));
    if (counts.length) {
      for (const [id, previous] of old.rows) {
        const next = current.rows.get(id);
        for (const count of counts) if (previous[count.field] !== next[count.field]) count.rows++;
      }
      const differences = counts.filter(count => count.rows);
      if (differences.length) report.changed_counts = differences;
    }
    return report;
  });
}

export function migrateSnapshot(text, entities, enums, account, databaseText) {
  const state = JSON.parse(text);
  const old = historicalSchema(JSON.parse(state.db).schema);
  const before = checkedTables(state, old.entities, old.enums, account, databaseText);
  if (sessionFreeSnapshot(state, account, before) !== text)
    throw new Error("expected a canonical session-free backup");

  const after = emptyTables(entities);
  let changed;
  try { changed = loadState(state.db, after, enums, account, true); }
  catch (error) {
    const code = error instanceof ConstraintFailure ? "CONSTRAINT_FAILED" : "MIGRATION_FAILED";
    throw new MigrationError(code, error.message);
  }
  if (account) {
    const previous = before.get(account.entity), current = after.get(account.entity);
    if (!previous?.ent.fields.some(f => f.name === account.login && f.type === "string") ||
        previous.rows.size !== current?.rows.size) throw new MigrationError("ACCOUNT_CHANGED", "account binding changed");
    for (const [id, row] of previous.rows) {
      if (row[account.login] !== current.rows.get(id)?.[account.login]) throw new MigrationError("ACCOUNT_CHANGED", "account login changed");
    }
  }
  const copy = sessionFreeSnapshot({ ...state, db: databaseText(after) }, account, after);
  return { copy, changed, entities: migrationReport(before, after, changed), enum_changes: changedEnums(old.enums, enums) };
}

// Shared readers use the same schema, ownership and audit checks as
// recovery. Keep sessions in the private live snapshot only.
export function sharedTables(state, entities, enums, account, databaseText) {
  const tables = checkedTables(state, entities, enums, account, databaseText);
  sessionFreeSnapshot(state, account, tables);
  const auth = JSON.parse(state.auth);
  for (const [digest, record] of Object.entries(auth.sessions)) {
    if (!/^[0-9a-f]{64}$/.test(digest) || !object(record) ||
        typeof record.id !== "string" || !Object.hasOwn(auth.passwords, record.id) ||
        !Number.isSafeInteger(record.issuedAt) || record.issuedAt < 0)
      throw new Error("invalid shared session");
  }
  return tables;
}

// A private shared store uses one SQLite transaction for each generation CAS.
// The caller supplies and protects the directory; it is never a DSN.
export async function openSharedStore(dir, projection, initialize) {
  const fs = await import("node:fs");
  const path = await import("node:path");
  const { randomBytes, createHash } = await import("node:crypto");
  const { DatabaseSync } = await import("node:sqlite");
  if (typeof dir !== "string" || !path.isAbsolute(dir) ||
      typeof projection !== "string" || !/^sha256:[0-9a-f]{64}$/.test(projection) ||
      typeof initialize !== "boolean") throw new Error("invalid shared store options");
  const root = path.resolve(dir);
  const privateEntry = info => typeof process.getuid === "function" &&
    info.uid === process.getuid() && (info.mode & 0o077) === 0;
  const directory = fs.lstatSync(root);
  if (!directory.isDirectory() || !privateEntry(directory) || fs.realpathSync(root) !== root) throw new Error("unsafe shared store directory");
  const file = path.join(root, "shared.sqlite");
  const sidecars = [file + "-journal", file + "-wal", file + "-shm"];
  const safe = (name, required = false) => {
    let info;
    try { info = fs.lstatSync(name); }
    catch (error) { if (error.code === "ENOENT" && !required) return; throw error; }
    if (!info.isFile() || info.nlink !== 1 || !privateEntry(info)) throw new Error("unsafe shared store file");
  };
  const checkFiles = () => {
    safe(file, true);
    for (const name of sidecars) safe(name);
  };
  if (initialize) {
    if (fs.readdirSync(root).length !== 0) throw new Error("shared store directory is not empty");
    const fd = fs.openSync(file, fs.constants.O_CREAT | fs.constants.O_EXCL | fs.constants.O_WRONLY | fs.constants.O_NOFOLLOW, 0o600);
    fs.closeSync(fd);
  } else {
    checkFiles();
  }
  if (fs.readdirSync(root).some(name => ![file, ...sidecars].includes(path.join(root, name))))
    throw new Error("unexpected files in shared store");
  let db;
  try {
    checkFiles();
    db = new DatabaseSync(file);
    db.exec("PRAGMA busy_timeout=250; PRAGMA trusted_schema=OFF; PRAGMA synchronous=FULL; PRAGMA journal_mode=DELETE;");
    if (initialize) {
      db.exec("BEGIN IMMEDIATE");
      try {
        db.exec("CREATE TABLE shared_state (id INTEGER PRIMARY KEY CHECK(id=1), projection TEXT NOT NULL, generation INTEGER NOT NULL, text TEXT, secret TEXT NOT NULL); PRAGMA user_version=1;");
        db.exec("CREATE TABLE shared_attempts (bucket TEXT PRIMARY KEY, until_ms INTEGER NOT NULL, attempts INTEGER NOT NULL CHECK(attempts BETWEEN 1 AND 20)) STRICT;");
        db.prepare("INSERT INTO shared_state (id, projection, generation, text, secret) VALUES (1, ?, 0, NULL, ?)")
          .run(projection, randomBytes(32).toString("hex"));
        db.exec("COMMIT");
      } catch (error) { db.exec("ROLLBACK"); throw error; }
    }
    if (db.prepare("PRAGMA user_version").get().user_version !== 1) throw new Error("invalid shared store version");
    const readRow = db.prepare("SELECT projection, generation, text, secret FROM shared_state WHERE id = 1");
    const update = db.prepare("UPDATE shared_state SET generation = generation + 1, text = ? WHERE id = 1 AND projection = ? AND generation = ?");
    let openedSecret;
    const read = () => {
      checkFiles();
      const rows = db.prepare("SELECT count(*) AS count FROM shared_state").get();
      const value = readRow.get();
      if (rows.count !== 1 || !value || value.projection !== projection ||
          !Number.isSafeInteger(value.generation) || value.generation < (initialize ? 0 : 1) ||
          !(typeof value.text === "string" || (initialize && value.generation === 0 && value.text === null)) ||
          typeof value.secret !== "string" || !/^[0-9a-f]{64}$/.test(value.secret) ||
          (openedSecret !== undefined && value.secret !== openedSecret))
        throw new Error("invalid shared store state");
      return { generation: value.generation, text: value.text, secret: value.secret };
    };
    const initial = read();
    openedSecret = initial.secret;
    // A generation-specific table name fences older prepared statements even
    // when an earlier projection is installed again. The name reveals no secret.
    const attemptName = secret => "shared_attempts_" + createHash("sha256")
      .update("semaprax.shared.attempts.v1\0").update(secret).digest("hex");
    const versioned = attemptName(initial.secret);
    const hasVersioned = db.prepare("SELECT count(*) AS count FROM sqlite_master WHERE type='table' AND name=?").get(versioned).count === 1;
    const attempts = hasVersioned ? versioned : "shared_attempts";
    // An attempt consumes both budgets or neither. Use a separate table
    // so a refused sign-in cannot invalidate an unrelated row update.
    const expire = db.prepare(`DELETE FROM ${attempts} WHERE until_ms <= ?`);
    const count = db.prepare(`SELECT count(*) AS total FROM ${attempts}`);
    const find = db.prepare(`SELECT attempts FROM ${attempts} WHERE bucket = ?`);
    const charge = db.prepare(`INSERT INTO ${attempts} VALUES (?, ?, 1) ON CONFLICT(bucket) DO UPDATE SET attempts = attempts + 1`);
    return {
      read,
      attempt(ip, login, now) {
        if (![ip, login].every(key => typeof key === "string" && /^[0-9a-f]{64}$/.test(key)) ||
            ip === login || !Number.isSafeInteger(now) || now < 0 || !Number.isSafeInteger(now + 60000))
          throw new Error("invalid sign-in budget");
        checkFiles();
        db.exec("BEGIN IMMEDIATE");
        try {
          read(); // Fence projection changes inside the same writer transaction.
          expire.run(now);
          const peer = find.get(ip), user = find.get(login);
          const size = count.get().total + Number(!peer) + Number(!user);
          const admitted = size <= 4096 && (peer?.attempts ?? 0) < 20 && (user?.attempts ?? 0) < 5;
          if (admitted) {
            charge.run(ip, now + 60000);
            charge.run(login, now + 60000);
          }
          db.exec("COMMIT");
          return admitted;
        } catch (error) { db.exec("ROLLBACK"); throw error; }
      },
      save(generation, text) {
        if (!Number.isSafeInteger(generation) || generation < 0 || generation >= Number.MAX_SAFE_INTEGER || typeof text !== "string")
          throw new Error("invalid shared store update");
        checkFiles();
        db.exec("BEGIN IMMEDIATE");
        try {
          const current = read();
          if (current.generation !== generation) { db.exec("ROLLBACK"); return null; }
          if (update.run(text, projection, generation).changes !== 1) throw new Error("shared store update failed");
          db.exec("COMMIT");
          return generation + 1;
        } catch (error) { db.exec("ROLLBACK"); throw error; }
      },
      cutover(expected, newProjection, build) {
        if (!expected || !Number.isSafeInteger(expected.generation) || expected.generation < 1 ||
            expected.generation >= Number.MAX_SAFE_INTEGER || typeof expected.text !== "string" ||
            typeof expected.secret !== "string" || !/^[0-9a-f]{64}$/.test(expected.secret) ||
            typeof newProjection !== "string" || !/^sha256:[0-9a-f]{64}$/.test(newProjection) ||
            newProjection === projection || typeof build !== "function")
          throw new Error("invalid shared store cutover");
        checkFiles();
        db.exec("BEGIN IMMEDIATE");
        try {
          const current = read();
          if (current.generation !== expected.generation || current.text !== expected.text || current.secret !== expected.secret) {
            db.exec("ROLLBACK");
            return null;
          }
          const secret = randomBytes(32).toString("hex");
          const text = build(secret);
          if (typeof text !== "string") throw new Error("invalid shared store candidate");
          const next = attemptName(secret);
          db.exec(`CREATE TABLE ${next} (bucket TEXT PRIMARY KEY, until_ms INTEGER NOT NULL, attempts INTEGER NOT NULL CHECK(attempts BETWEEN 1 AND 20)) STRICT`);
          db.exec(`DROP TABLE ${attempts}`);
          const changed = db.prepare("UPDATE shared_state SET projection = ?, generation = generation + 1, text = ?, secret = ? WHERE id = 1 AND projection = ? AND generation = ? AND text = ? AND secret = ?")
            .run(newProjection, text, secret, projection, current.generation, current.text, current.secret);
          if (changed.changes !== 1) throw new Error("shared store cutover failed");
          db.exec("COMMIT");
          return current.generation + 1;
        } catch (error) { db.exec("ROLLBACK"); throw error; }
      },
      close() { db.close(); },
    };
  } catch (error) {
    if (db) db.close();
    throw error;
  }
}
