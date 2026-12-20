'use strict';
// Navigation by meaning: the pure half. Nothing here touches VS Code, the
// filesystem or a process; extension.js supplies those through arguments so
// every decision below is testable with `node --test`.
//
// The compiler's `query <file> --json` prints one `semaprax.query.v1` line:
// {schema, module, revision, filters, matches:[{kind, id, name, persistent,
// signature, location{line,column,start,end}, effects, calls, called_by}]}.
// `line` and `column` are one-based and name the declaration's own name
// token; `start`/`end` are byte offsets of that token. `doc <file>` prints the
// module's Markdown documentation.
const path = require('node:path');
const { TextDecoder } = require('node:util');
const { SourceIndex, locationRange } = require('./positions');
const { parse: parseStrictJson } = require('./protocol');

const MAX_OUTPUT_BYTES = 4 * 1024 * 1024;
const TIMEOUT_MS = 30 * 1000;
const QUERY_SCHEMA = 'semaprax.query.v1';
// A module that imports another with `use` has no standalone meaning: the
// compiler answers `SPX-G172` for it and only the project route can resolve it.
// The project result is a different document — `project_revision` and
// `graph_revision` instead of one `revision`, a per-match `path` and
// `source_revision`, and array-form locations — so it is parsed separately and
// normalised into the same match shape the rest of this module consumes.
const PROJECT_QUERY_SCHEMA = 'semaprax.project-query.v1';
const PROJECT_LAW_SCHEMA = 'semaprax.project-query.v2';

// These guards detect observable disk or editor drift. The query protocol does
// not attest the bytes its child read between the two observations.
function captureSource(fs, file, document) {
  const checks = require('./diagnostics');
  const snapshot = checks.beginStandalone(fs, file, document);
  if (!snapshot) return null;
  try {
    if (document && (typeof document.getText !== 'function' || !Buffer.from(document.getText(), 'utf8').equals(snapshot.bytes))) return null;
    return snapshot;
  } catch { return null; }
}
function sourceUnchanged(fs, file, snapshot, document) {
  const checks = require('./diagnostics');
  try {
    return checks.standaloneUnchanged(fs, file, snapshot, document) &&
      (!document || typeof document.getText === 'function' && Buffer.from(document.getText(), 'utf8').equals(snapshot.bytes));
  } catch { return false; }
}
async function revealSnapshot(vscode, fs, file, range, snapshot, current = () => true) {
  const find = () => vscode.workspace.textDocuments.find(doc => doc.uri.scheme === 'file' && doc.uri.fsPath === file);
  if (!current() || !sourceUnchanged(fs, file, snapshot, find())) throw new Error('The destination changed while the command was pending');
  const document = await vscode.workspace.openTextDocument(vscode.Uri.file(file));
  const opened = find();
  if (!current() || !document || opened !== document || document.isDirty || typeof document.getText !== 'function' ||
      !Buffer.from(document.getText(), 'utf8').equals(snapshot.bytes)) throw new Error('The destination changed while opening');
  const fresh = captureSource(fs, file, document);
  if (!fresh || !fresh.bytes.equals(snapshot.bytes) || (snapshot.document && (snapshot.document !== document || snapshot.version !== document.version))) throw new Error('The destination changed while opening');
  const editor = await vscode.window.showTextDocument(document);
  if (!current() || editor.document !== document || find() !== document || !sourceUnchanged(fs, file, fresh, document)) throw new Error('The destination changed while showing');
  const target = new vscode.Range(range.startLine, range.startColumn, range.endLine, range.endColumn);
  editor.selection = new vscode.Selection(target.start, target.end);
  editor.revealRange(target, vscode.TextEditorRevealType.InCenter);
  return editor;
}

// A prepared Rust API index is explicit input to the compiler, so it and the
// saved source must both remain stable around the child query.
function captureRustInputs(fs, file, document, indexFile) {
  const checks = require('./diagnostics');
  const source = captureSource(fs, file, document);
  if (!source) return null;
  const index = indexFile ? checks.beginStandalone(fs, indexFile, null) : null;
  if (indexFile && !index) return null;
  return { source, index, indexFile };
}
function rustInputsUnchanged(fs, file, snapshot, document, indexFile) {
  const checks = require('./diagnostics');
  return Boolean(snapshot && indexFile === snapshot.indexFile && sourceUnchanged(fs, file, snapshot.source, document) &&
    (!indexFile || checks.standaloneUnchanged(fs, indexFile, snapshot.index, null)));
}

function lensSnapshotKey(sharedKey, project, bytes) {
  return project ? sharedKey : `${sharedKey}:${require('node:crypto').createHash('sha256').update(bytes).digest('hex')}`;
}

// The exact argument vector for one bounded declaration query. Only the
// filters navigation needs are exposed; each is a plain string.
function queryArguments(file, filters = {}, inspectProject = false) {
  const args = ['query', file];
  if (inspectProject === true) args.push('--inspect-project');
  if (typeof filters.kind === 'string' && filters.kind) args.push('--kind', filters.kind);
  if (typeof filters.calls === 'string' && filters.calls) args.push('--calls', filters.calls);
  if (typeof filters.calledBy === 'string' && filters.calledBy) args.push('--called-by', filters.calledBy);
  args.push('--json');
  return args;
}

function docArguments(subject, modulePath = null) { return modulePath === null ? ['doc', subject] : ['doc', subject, '--module', modulePath]; }

// One bounded `context` query for a declaration's ownership, contract, and
// effect facts: depth one, the three facet filters, and a fixed byte budget.
const CONTEXT_MAX_BYTES = 8192;
// `context <file|project>` also answers for an authenticated project, which is
// the only route that resolves a module with `use` imports. The compiler
// rejects `--filters` for a project input, so the facet selection is dropped
// there and the whole bounded projection is shown instead.
function contextArguments(subject, id, project = false) {
  const args = ['context', subject, id, '--depth', '1'];
  if (!project) args.push('--filters', 'contracts,ownership,effects');
  args.push('--max-bytes', String(CONTEXT_MAX_BYTES));
  return args;
}

// Rust import hover uses the same bounded compiler context as the CLI. The
// editor supplies only a source path, declared Rust path, and optional exact
// prepared-index file; it does not infer types or invoke a build tool.
function rustImportContextArguments(file, rustPath, indexFile) {
  const args = ['context', file, rustPath, '--max-bytes', String(RUST_CONTEXT_MAX_BYTES)];
  if (indexFile) args.push('--rust-index', indexFile);
  return args;
}
const RUST_CONTEXT_MAX_BYTES = 4096;
function rustCandidateArguments(file, prefix, indexFile) {
  return ['context', file, prefix, '--max-bytes', String(RUST_CONTEXT_MAX_BYTES), '--rust-index', indexFile, '--candidates'];
}

function parseRustCandidates(text, prefix) {
  if (typeof text !== 'string' || Buffer.byteLength(text) > RUST_CONTEXT_MAX_BYTES) return null;
  const value = parseSchemaDocument(text, 'semaprax.rust-api-candidates.v1');
  if (!value || value.schema !== 'semaprax.rust-api-candidates.v1' || value.prefix !== prefix) return null;
  if (value.authority?.execution !== false || value.authority?.publication !== false || value.authority?.tool_invocation !== false) return null;
  if (value.budget?.max_bytes !== RUST_CONTEXT_MAX_BYTES || value.budget?.used_bytes !== Buffer.byteLength(text.trim())) return null;
  if (!Array.isArray(value.items) || !value.items.every(item => item && typeof item.path === 'string' && item.path.startsWith(prefix)
    && typeof item.signature === 'string' && ['supported', 'rejected'].includes(item.support))) return null;
  if (!Number.isSafeInteger(value.truncation?.omitted_items) || value.truncation.omitted_items < 0 || typeof value.truncation.truncated !== 'boolean') return null;
  return value;
}

// The editor renders only compiler-authenticated, read-only Rust import
// context. Treat every string in the document as inert text, including docs.
function parseRustImportContext(text, rustPath) {
  if (typeof text !== 'string' || Buffer.byteLength(text) > RUST_CONTEXT_MAX_BYTES) return null;
  const value = parseSchemaDocument(text, 'semaprax.rust-api-context.v1');
  if (!value || value.schema !== 'semaprax.rust-api-context.v1') return null;
  if (value.authority?.execution !== false || value.authority?.publication !== false || value.authority?.tool_invocation !== false) return null;
  if (value.budget?.max_bytes !== RUST_CONTEXT_MAX_BYTES || value.budget?.used_bytes !== Buffer.byteLength(text.trim())) return null;
  if (value.selected_import?.path !== rustPath || typeof value.selected_import?.id !== 'string') return null;
  if (!['index_unprepared', 'prepared_metadata'].includes(value.index?.status)) return null;
  if (value.index.status === 'prepared_metadata') {
    if (typeof value.selected_import.signature !== 'string' || !['supported', 'rejected'].includes(value.selected_import.support)) return null;
    if (typeof value.package?.name !== 'string' || typeof value.package?.version !== 'string') return null;
  }
  return value;
}

// Safe rename goes through the compiler's replay-checked semantic patch: the
// editor only authors the patch text and asks `impact`, then `patch`.
const IDENTIFIER = /^[a-z_][a-z0-9_]*$/;
function renamePatch(revision, id, newName) {
  if (typeof revision !== 'string' || !/^sha256:[0-9a-f]{64}$/.test(revision)) throw new Error('A graph revision is required to author a rename');
  if (typeof id !== 'string' || !id) throw new Error('A stable identity is required to author a rename');
  if (typeof newName !== 'string' || !IDENTIFIER.test(newName) || newName.length > 128) throw new Error('A new name must be a lowercase identifier: [a-z_][a-z0-9_]*');
  return `base ${revision}\nrename ${id} to ${newName}\n`;
}
function impactArguments(file, patch) { return ['impact', file, patch]; }
function patchArguments(file, patch) { return ['patch', file, patch]; }

// What a rename would touch, from `semaprax.semantic-impact.v1`, or null.
function impactSummary(text) {
  const value = parseSchemaDocument(text, 'semaprax.semantic-impact.');
  if (!value || !Array.isArray(value.changes)) return null;
  const changes = value.changes.filter(change => change && typeof change === 'object');
  const consumers = new Set();
  for (const change of changes) {
    for (const consumer of Array.isArray(change.source_consumers) ? change.source_consumers : []) {
      if (consumer && typeof consumer.id === 'string') consumers.add(consumer.id);
    }
  }
  return {
    baseRevision: typeof value.base_revision === 'string' ? value.base_revision : null,
    candidateRevision: typeof value.candidate_revision === 'string' ? value.candidate_revision : null,
    changes: changes.length,
    consumers: [...consumers].sort()
  };
}

// The cleanup plan the module graph records for one function, or null.
function graphArguments(file) { return ['graph', file]; }
function cleanupPlan(text, id) {
  const value = parseSchemaDocument(text, 'semaprax.graph.');
  if (!value || !Array.isArray(value.nodes)) return null;
  const node = value.nodes.find(node => node && node.kind === 'function' && node.id === id);
  if (!node || !node.cleanup || typeof node.cleanup !== 'object') return null;
  return { id, revision: typeof value.revision === 'string' ? value.revision : null, cleanup: node.cleanup };
}

// `agent run` with the caller's task and transcript; `output` selects the
// receipt (default), the trace, or the evidence document.
function agentRunArguments(definition, task, transcript, output) {
  const args = ['agent', 'run', definition, task, transcript];
  if (output === 'trace') args.push('--trace');
  else if (output === 'evidence') args.push('--evidence');
  return args;
}

// `agent inspect` over a saved AgentDefinition v1 document.
function agentInspectArguments(file) { return ['agent', 'inspect', file]; }

// A JSON document whose top-level `schema` starts with `prefix`, or null.
function parseSchemaDocument(text, prefix) {
  if (typeof text !== 'string') return null;
  let value;
  try { value = JSON.parse(text.trim()); } catch { return null; }
  if (!value || typeof value !== 'object' || Array.isArray(value)) return null;
  if (typeof value.schema !== 'string' || !value.schema.startsWith(prefix)) return null;
  return value;
}

// The bounded stdout bytes as text, or null when they are not whole UTF-8:
// a malformed sequence or a truncated final scalar. A BOM is kept as text,
// exactly as the former lossy conversion kept it.
const machineDecoder = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true });
function strictUtf8(bytes) {
  try { return machineDecoder.decode(bytes); } catch { return null; }
}

function safeOffset(value) { return Number.isSafeInteger(value) && value >= 0 ? value : null; }

function strings(value) {
  return Array.isArray(value) && value.every(item => typeof item === 'string') ? value.slice() : null;
}

// One validated match, or null when any field is not what the compiler prints.
function parseMatch(value) {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return null;
  const { kind, id, name, signature, location } = value;
  if ([kind, id, name, signature].some(field => typeof field !== 'string') || !id) return null;
  if (!location || typeof location !== 'object' || Array.isArray(location)) return null;
  if (!Number.isSafeInteger(location.line) || location.line < 1 || !Number.isSafeInteger(location.column) || location.column < 1) return null;
  const effects = strings(value.effects), calls = strings(value.calls), calledBy = strings(value.called_by);
  if (!effects || !calls || !calledBy) return null;
  return {
    kind, id, name, signature,
    persistent: value.persistent === true,
    location: { line: location.line, column: location.column, start: safeOffset(location.start), end: safeOffset(location.end) },
    effects, calls, calledBy
  };
}

// An absolute path inside `root`, or null when the compiler named an absolute
// path or one that escapes the project root. A match the editor cannot bind to
// an authenticated file of the project is dropped, never opened.
function resolveInRoot(root, relative) {
  if (typeof relative !== 'string' || !relative || path.isAbsolute(relative)) return null;
  const base = path.resolve(root), resolved = path.resolve(base, relative);
  return resolved === base || resolved.startsWith(base + path.sep) ? resolved : null;
}

// One validated project match, or null. `location` is array-form here, and the
// match carries the authenticated file it was found in and that file's own
// source revision alongside the fields a module match has.
function parseProjectMatch(value, root) {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return null;
  const { path: relative, module, source_revision: sourceRevision, kind, id, name, signature } = value;
  if ([relative, module, sourceRevision, kind, id, name, signature].some(field => typeof field !== 'string') || !id || !sourceRevision) return null;
  const location = value.location;
  if (!Array.isArray(location) || location.length !== 4 || !location.every(number => Number.isSafeInteger(number) && number >= 0)) return null;
  const [line, column, start, end] = location;
  if (line < 1 || column < 1) return null;
  const file = resolveInRoot(root, relative);
  if (!file) return null;
  const effects = strings(value.effects), calls = strings(value.calls), calledBy = strings(value.called_by);
  if (!effects || !calls || !calledBy) return null;
  return {
    kind, id, name, signature,
    persistent: value.persistent === true,
    path: relative, file, module, sourceRevision,
    location: { line, column, start, end },
    effects, calls, calledBy
  };
}

// Every row of a closed-schema match array, or null when any one row fails
// validation. A result is admitted whole: silently dropping a row would let the
// survivors, or an empty list, pose as the complete answer.
function allMatches(values, parse) {
  const matches = [];
  for (const value of values) {
    const match = parse(value);
    if (!match) return null;
    matches.push(match);
  }
  return matches;
}

// The whole project query result, or null when the document is not one.
// `root` is the directory of the manifest the query answered for; a match
// outside it is never trusted, and makes the whole result unusable.
function parseProjectQueryResult(text, root) {
  if (typeof text !== 'string') return null;
  let value;
  try { value = parseStrictJson(text.trim(), MAX_OUTPUT_BYTES); } catch { return null; }
  if (!value || typeof value !== 'object' || Array.isArray(value) || ![PROJECT_QUERY_SCHEMA, PROJECT_LAW_SCHEMA].includes(value.schema)) return null;
  if (typeof value.project !== 'string' || typeof value.project_revision !== 'string' || typeof value.graph_revision !== 'string' || !Array.isArray(value.matches)) return null;
  const matches = allMatches(value.matches, match => parseProjectMatch(match, root));
  if (!matches || matches.some(m => m.kind === 'law') !== (value.schema === PROJECT_LAW_SCHEMA)) return null;
  return {
    schema: value.schema,
    project: value.project,
    projectRevision: value.project_revision,
    graphRevision: value.graph_revision,
    revision: null,
    matches
  };
}

// The whole query result, or null when the document is not a query result
// or any one of its matches is malformed.
function parseQueryResult(text) {
  if (typeof text !== 'string') return null;
  let value;
  try { value = parseStrictJson(text.trim(), MAX_OUTPUT_BYTES); } catch { return null; }
  if (!value || typeof value !== 'object' || Array.isArray(value) || value.schema !== QUERY_SCHEMA) return null;
  if (typeof value.module !== 'string' || typeof value.revision !== 'string' || !Array.isArray(value.matches)) return null;
  const matches = allMatches(value.matches, parseMatch);
  return matches ? { module: value.module, revision: value.revision, matches } : null;
}

// Zero-based editor range of the declaration's name token. `index` is the
// `SourceIndex` of the exact saved source the query answered for, which turns
// the compiler's UTF-8 byte span into a real UTF-16 range; without it the
// fallback is the compiler's one-based line and column with the span's byte
// width, exact on ASCII. A bare position is one character wide either way.
function toRange(location, index = null) {
  return locationRange(location, index);
}

// The first signature line that is not an `@id` attribute.
function header(signature) {
  return signature.split('\n').find(line => line.trim() && !line.trim().startsWith('@id(')) || '';
}

// Source order within a file, and files in the order the compiler named them.
function byPosition(first, second) {
  const left = first.path || '', right = second.path || '';
  if (left !== right) return left < right ? -1 : 1;
  return first.location.line - second.location.line || first.location.column - second.location.column;
}

// `sources` is either the one `SourceIndex` every match belongs to, or a
// function from a match to the `SourceIndex` of its own authenticated file.
function indexer(sources) {
  return typeof sources === 'function' ? sources : () => sources;
}

// Quick-pick records for every declaration the query returned, in source
// order. A project match carries the authenticated file it lives in.
function declarationItems(result, sources = null) {
  const indexOf = indexer(sources);
  return result.matches.slice().sort(byPosition).map(match => ({
    label: match.name,
    description: match.path ? `${match.kind} · ${match.id} · ${match.path}` : `${match.kind} · ${match.id}`,
    detail: header(match.signature),
    id: match.id,
    kind: match.kind,
    path: match.path || null,
    file: match.file || null,
    sourceRevision: match.sourceRevision || null,
    range: toRange(match.location, indexOf(match))
  }));
}

// Quick-pick records for the callers a `--calls <target>` query returned.
function referenceItems(result, target, sources = null) {
  return declarationItems(result, sources).map(item => ({ ...item, description: `${item.kind} · ${item.id}${item.path ? ` · ${item.path}` : ''} · calls ${target}` }));
}

const OUTLINE_KINDS = new Set(['record', 'variant', 'class', 'method', 'resource', 'interface', 'protocol', 'session_protocol', 'implementation', 'function', 'law']);
// Only compiler-declared name-token spans are exposed. A malformed known row
// invalidates the response instead of silently publishing a partial outline.
function outlineRecords(result, file, index) {
  if (!result || !Array.isArray(result.matches) || !index || !Buffer.isBuffer(index.bytes)) return null;
  const rows = [], ids = new Set(), spans = new Set();
  for (const match of result.matches) {
    if (match.file && match.file !== file) continue;
    if (!OUTLINE_KINDS.has(match.kind)) continue;
    const start = match.location?.start, end = match.location?.end;
    if (typeof match.id !== 'string' || !match.id || typeof match.name !== 'string' || !match.name || typeof match.signature !== 'string' ||
        !Number.isSafeInteger(start) || !Number.isSafeInteger(end) || start < 0 || end <= start || end > index.bytes.length) return null;
    const range = index.range(start, end);
    if (!range || index.bytes.subarray(start, end).toString('utf8') !== match.name || ids.has(match.id) || spans.has(`${start}:${end}`)) return null;
    ids.add(match.id); spans.add(`${start}:${end}`);
    rows.push({ id: match.id, name: match.name, kind: match.kind, signature: match.signature, persistent: match.persistent, effects: match.effects, start, end, range });
  }
  rows.sort((a, b) => a.start - b.start || a.end - b.end);
  for (let i = 1; i < rows.length; i++) if (rows[i].start < rows[i - 1].end) return null;
  return rows;
}
function declarationAt(rows, position) {
  if (!Array.isArray(rows) || !position || !Number.isSafeInteger(position.line) || !Number.isSafeInteger(position.character)) return null;
  const matches = rows.filter(row => {
    const r = row.range;
    const afterStart = position.line > r.startLine || position.line === r.startLine && position.character >= r.startColumn;
    const beforeEnd = position.line < r.endLine || position.line === r.endLine && position.character < r.endColumn;
    return afterStart && beforeEnd;
  });
  return matches.length === 1 ? matches[0] : null;
}

function contractCounts(signature) {
  let requires = 0, ensures = 0;
  for (const line of signature.split('\n')) {
    const trimmed = line.trim();
    if (trimmed.startsWith('requires ')) requires++;
    else if (trimmed.startsWith('ensures ')) ensures++;
  }
  return { requires, ensures };
}

// Code-lens records above every declaration: its stable identity, its
// effects when it uses any, and its contract counts when it declares any.
function lensRecords(result, sources = null) {
  const indexOf = indexer(sources);
  return outlineLensRecords(result.matches.slice().sort(byPosition).map(match => ({
    ...match, range: toRange(match.location, indexOf(match))
  })));
}

function outlineLensRecords(rows) {
  const lenses = [];
  for (const row of rows) {
    lenses.push({ range: row.range, title: `${row.persistent ? '@id' : 'auto id'} ${row.id}` });
    if (row.effects.length) lenses.push({ range: row.range, title: `uses { ${row.effects.join(', ')} }` });
    const { requires, ensures } = contractCounts(row.signature);
    if (requires || ensures) lenses.push({ range: row.range, title: `requires ${requires} · ensures ${ensures}` });
  }
  return lenses;
}

// Run one bounded read-only compiler command. `spawnFn` is Node's spawn or a
// test double; the child is killed when it exceeds the byte or time budget and
// the result says so instead of returning partial output as truth. Cancellation
// retains ownership until the child is observed to exit, escalating from
// SIGTERM to SIGKILL under a bounded policy, and cleanup cannot replace the
// selected timeout/overflow status.
function runCommand(spawnFn, compiler, args, cwd, options = {}) {
  const maxBytes = options.maxBytes ?? MAX_OUTPUT_BYTES, timeoutMs = options.timeoutMs ?? TIMEOUT_MS;
  const signal = options.signal;
  return new Promise(resolve => {
    let stdout = [], stderr = [], bytes = 0, settled = false, timedOut = false, truncated = false, cancelled = false, inputFailed = false;
    const input = options.stdin;
    if (input !== undefined && (!Buffer.isBuffer(input) || input.length > 16 * 1024 * 1024)) { resolve({ stdout: '', stderr: '', code: null, inputFailed: true }); return; }
    if (signal?.aborted) { resolve({ stdout: '', stderr: '', code: null, timedOut, truncated, cancelled: true }); return; }
    const child = spawnFn(compiler, args, { shell: false, windowsHide: true, cwd, stdio: [input === undefined ? 'ignore' : 'pipe', 'pipe', 'pipe'] });
    let killTimer = null;
    const clearKillEscalation = () => { if (killTimer !== null) { clearTimeout(killTimer); killTimer = null; } };
    const escalateKill = () => {
      try { child.kill('SIGKILL'); } catch {}
    };
    const requestKill = () => {
      try { child.kill(); } catch {}
      if (killTimer === null) killTimer = setTimeout(escalateKill, 2000);
    };
    const onAbort = () => { if (!settled) { cancelled = true; requestKill(); } };
    const finish = result => {
      if (settled) return;
      settled = true; clearTimeout(timer); clearKillEscalation();
      signal?.removeEventListener('abort', onAbort);
      if (cancelled) result = { ...result, code: null, cancelled: true };
      if (inputFailed) result = { ...result, code: null, inputFailed: true };
      // Stdout is protocol data: it is admitted only as strict UTF-8, never
      // replacement-decoded. Stderr stays lossy human text and is never parsed.
      const text = strictUtf8(Buffer.concat(stdout));
      resolve({ stdout: text === null ? '' : text, stderr: Buffer.concat(stderr).toString('utf8'), ...(text === null ? { invalidUtf8: true } : {}), ...result });
    };
    const timer = setTimeout(() => { timedOut = true; requestKill(); }, timeoutMs);
    const collect = sink => chunk => {
      if (truncated || timedOut) return;
      bytes += chunk.length;
      if (bytes > maxBytes) { truncated = true; requestKill(); return; }
      sink.push(chunk);
    };
    child.stdout.on('data', collect(stdout));
    child.stderr.on('data', collect(stderr));
    child.on('error', error => finish({ code: null, timedOut, truncated, error: String(error.message || error) }));
    child.on('close', code => finish({ code: timedOut || truncated ? null : code, timedOut, truncated }));
    // A cancelled run is terminated through the same owned SIGTERM-then-SIGKILL
    // path and still resolves only once the child is observed to exit.
    signal?.addEventListener('abort', onAbort, { once: true });
    if (signal?.aborted) onAbort();
    if (input !== undefined) {
      const failed = () => { if (!settled) { inputFailed = true; requestKill(); } };
      try { child.stdin.on('error', failed); child.stdin.end(input, error => { if (error) failed(); }); } catch { failed(); }
    }
    if (typeof options.onChild === 'function') options.onChild(child);
  });
}

// In-flight sharing for the one whitelisted read-only route: the unfiltered
// code-lens `query <subject> --json`. Identical concurrent requests share one
// compiler run and its one admitted result; the entry is removed on every
// completion, so nothing is cached and a failure is never reused. This is not
// a general `runCommand` memo: that runner also carries mutation-bearing
// routes such as `patch`, which are never shared.
const MAX_SHARED_QUERIES = 16;
// The sharing key. `generation` is the caller's count of relevant source,
// manifest, compiler, configuration and trust changes; `cwd` names the
// worktree. Any other argument vector is refused.
function lensQueryKey({ binary, subject, project, cwd, args, generation }) {
  const expected = queryArguments(subject, {}, Boolean(project) && args?.[2] === '--inspect-project');
  if (!Array.isArray(args) || args.length !== expected.length || args.some((arg, index) => arg !== expected[index])) throw new Error('Sharing admits only the lens query');
  return JSON.stringify([binary, subject, Boolean(project), cwd, args, generation]);
}
class SharedLensQueries {
  constructor(maxEntries = MAX_SHARED_QUERIES) { this.entries = new Map(); this.maxEntries = maxEntries; }
  get size() { return this.entries.size; }
  // `start(signal)` runs the query and resolves to its admitted value (null
  // for a failed or invalid reply). Resolves to that value, or undefined when
  // this subscriber was cancelled, the entry was invalidated, or the registry
  // is full. `token` is a VS Code CancellationToken or absent.
  request(key, start, token) {
    if (token?.isCancellationRequested) return Promise.resolve(undefined);
    let entry = this.entries.get(key);
    if (!entry) {
      if (this.entries.size >= this.maxEntries) return Promise.resolve(undefined);
      const controller = new AbortController();
      entry = { subscribers: 0, controller, stale: false };
      const current = entry;
      current.promise = Promise.resolve()
        .then(() => start(controller.signal))
        .catch(() => null)
        .finally(() => { if (this.entries.get(key) === current) this.entries.delete(key); });
      this.entries.set(key, entry);
    }
    const shared = entry;
    shared.subscribers++;
    return new Promise(resolve => {
      let done = false, subscription;
      const leave = value => {
        if (done) return;
        done = true; shared.subscribers--;
        subscription?.dispose();
        resolve(value);
      };
      subscription = token?.onCancellationRequested?.(() => {
        leave(undefined);
        if (shared.subscribers === 0) this.abandon(key, shared);
      });
      shared.promise.then(value => leave(shared.stale ? undefined : value));
    });
  }
  abandon(key, entry) {
    entry.stale = true;
    if (this.entries.get(key) === entry) this.entries.delete(key);
    entry.controller.abort();
  }
  // A relevant change: in-flight results are discarded and their children
  // terminated; later requests start fresh.
  invalidate() { for (const [key, entry] of [...this.entries]) this.abandon(key, entry); }
  dispose() { this.invalidate(); }
}

// The reason a run cannot be trusted, or null when it exited with status zero.
function failureReason(result, compiler) {
  if (result.error) return `could not start ${compiler}: ${result.error}`;
  if (result.timedOut) return `command timed out after ${TIMEOUT_MS / 1000}s`;
  if (result.truncated) return `command output exceeded ${MAX_OUTPUT_BYTES} bytes`;
  if (result.cancelled) return 'command was cancelled';
  if (result.invalidUtf8) return 'command output is not valid UTF-8';
  if (result.inputFailed) return 'command input could not be delivered';
  if (result.code !== 0) return `command exited with status ${result.code}`;
  return null;
}

module.exports = {
  MAX_OUTPUT_BYTES, TIMEOUT_MS, QUERY_SCHEMA, PROJECT_QUERY_SCHEMA,
  outlineRecords, outlineLensRecords, declarationAt, captureSource, sourceUnchanged, captureRustInputs, rustInputsUnchanged, revealSnapshot, lensSnapshotKey,
  queryArguments, docArguments, contextArguments, rustImportContextArguments, rustCandidateArguments, parseRustCandidates, parseRustImportContext, RUST_CONTEXT_MAX_BYTES, resolveInRoot, parseProjectQueryResult, agentInspectArguments, parseSchemaDocument, CONTEXT_MAX_BYTES, parseQueryResult,
  SourceIndex, renamePatch, impactArguments, patchArguments, impactSummary, graphArguments, cleanupPlan, agentRunArguments, toRange, header, declarationItems, referenceItems, lensRecords, runCommand, failureReason,
  MAX_SHARED_QUERIES, lensQueryKey, SharedLensQueries,
  cwdOf: file => path.dirname(file)
};
