'use strict';
const { SourceIndex } = require('./positions');
const { hash } = require('./editor-buffer');
const exact = (object, keys) => object && typeof object === 'object' && !Array.isArray(object) &&
  Object.keys(object).length === keys.length && keys.every(key => Object.hasOwn(object, key));
const identifier = value => typeof value === 'string' && /^[A-Za-z_][A-Za-z0-9_]*$/.test(value) && value.length <= 128;
const id = value => typeof value === 'string' && value.length > 0 && Buffer.byteLength(value) <= 256 && !/[\u0000-\u001f\u007f]/.test(value);
function span(item, bytes, index) {
  if (!Number.isSafeInteger(item.start) || !Number.isSafeInteger(item.end) || item.start < 0 || item.start >= item.end || item.end > bytes.length) return null;
  return index.range(item.start, item.end);
}
function decode(value, bytes) {
  if (!Buffer.isBuffer(bytes) || bytes.length > 1024 * 1024 || !exact(value, ['functions', 'calls']) || !Array.isArray(value.functions) || !Array.isArray(value.calls) || value.functions.length > 4096 || value.calls.length > 32768) return null;
  const names = new Set();
  const index = new SourceIndex(bytes), functions = [], calls = [], byId = new Map(), occupied = [];
  let previous = -1;
  for (const row of value.functions) {
    if (!exact(row, ['id', 'name', 'start', 'end']) || !id(row.id) || !identifier(row.name) || byId.has(row.id) || names.has(row.name) || row.start <= previous) return null;
    const range = span(row, bytes, index);
    if (!range || bytes.subarray(row.start, row.end).toString('utf8') !== row.name) return null;
    const item = { ...row, range }; functions.push(item); names.add(item.name); byId.set(row.id, item); occupied.push(item); previous = row.start;
  }
  previous = -1;
  for (const row of value.calls) {
    if (!exact(row, ['caller', 'target', 'start', 'end']) || !byId.has(row.caller) || !byId.has(row.target) || row.start <= previous) return null;
    const range = span(row, bytes, index);
    if (!range || bytes.subarray(row.start, row.end).toString('utf8') !== byId.get(row.target).name) return null;
    const item = { ...row, range }; calls.push(item); occupied.push(item); previous = row.start;
  }
  occupied.sort((a, b) => a.start - b.start);
  for (let i = 1; i < occupied.length; i++) if (occupied[i].start < occupied[i - 1].end) return null;
  return { functions, calls, byId };
}
// Convert one VS Code UTF-16 position to an exact UTF-8 scalar boundary.
function byteOffset(bytes, position) {
  if (!Buffer.isBuffer(bytes) || !position || !Number.isSafeInteger(position.line) || !Number.isSafeInteger(position.character) ||
      position.line < 0 || position.character < 0) return null;
  const index = new SourceIndex(bytes);
  if (position.line >= index.lineCount) return null;
  const start = index.starts[position.line], end = index.contentEnd(position.line);
  const text = bytes.subarray(start, end).toString('utf8');
  if (position.character > text.length) return null;
  const before = text.slice(0, position.character);
  // Encoding a lone surrogate would silently replace it with U+FFFD.
  const prefix = Buffer.from(before, 'utf8');
  if (prefix.toString('utf8') !== before) return null;
  const offset = start + prefix.length, back = index.position(offset);
  return back && back.line === position.line && back.character === position.character ? offset : null;
}

// Validate every field and both spans of the compiler's compact cursor reply.
function decodeAt(value, bytes, offset) {
  if (!Buffer.isBuffer(bytes) || bytes.length > 1024 * 1024 || !exact(value, ['match']) ||
      !Number.isSafeInteger(offset) || offset < 0 || offset > bytes.length) return null;
  if (value.match === null) return null;
  const match = value.match;
  if (!exact(match, ['function', 'call', 'uses']) || !Number.isSafeInteger(match.uses) || match.uses < 0 || match.uses > 32768) return null;
  const target = match.function, index = new SourceIndex(bytes);
  if (!exact(target, ['id', 'name', 'start', 'end']) || !id(target.id) || !identifier(target.name)) return null;
  const targetRange = span(target, bytes, index);
  if (!targetRange || bytes.subarray(target.start, target.end).toString('utf8') !== target.name) return null;
  let item = { ...target, range: targetRange };
  if (match.call !== null) {
    const call = match.call;
    if (!exact(call, ['caller', 'target', 'start', 'end']) || !id(call.caller) || call.target !== target.id || match.uses === 0) return null;
    const range = span(call, bytes, index);
    if (!range || bytes.subarray(call.start, call.end).toString('utf8') !== target.name ||
        call.start < target.end && target.start < call.end) return null;
    item = { ...call, range };
  }
  if (offset < item.start || offset >= item.end) return null;
  return { target: { ...target, range: targetRange }, item, uses: match.uses, isCall: match.call !== null };
}

function select(sites, position) {
  if (!sites || !position || !Number.isSafeInteger(position.line) || !Number.isSafeInteger(position.character)) return null;
  for (const item of [...sites.functions, ...sites.calls]) {
    const r = item.range;
    const after = position.line > r.startLine || position.line === r.startLine && position.character >= r.startColumn;
    const before = position.line < r.endLine || position.line === r.endLine && position.character < r.endColumn;
    if (after && before) return { item, target: sites.byId.get(item.target || item.id) };
  }
  return null;
}
function rename(value, sites, bytes, target, replacement) {
  if (!exact(value, ['target', 'name', 'replacement', 'edits', 'candidate_sha256']) || value.target !== target.id || value.name !== target.name ||
      value.replacement !== replacement || !identifier(replacement) || !/^[a-z_][a-z0-9_]*$/.test(replacement) ||
      target.name === 'main' || replacement === 'main' || sites.functions.some(f => f.name === replacement) || !Array.isArray(value.edits) || !/^sha256:[0-9a-f]{64}$/.test(value.candidate_sha256)) return null;
  const expected = [target, ...sites.calls.filter(call => call.target === target.id)].sort((a, b) => a.start - b.start);
  if (value.edits.length !== expected.length) return null;
  const chunks = [], index = new SourceIndex(bytes), edits = []; let cursor = 0;
  for (let i = 0; i < expected.length; i++) {
    const edit = value.edits[i], site = expected[i];
    if (!exact(edit, ['start', 'end']) || edit.start !== site.start || edit.end !== site.end || edit.start < cursor) return null;
    const range = span(edit, bytes, index); if (!range) return null;
    chunks.push(bytes.subarray(cursor, edit.start), Buffer.from(replacement, 'utf8'));
    edits.push({ range, replacement }); cursor = edit.end;
  }
  chunks.push(bytes.subarray(cursor));
  const candidate = Buffer.concat(chunks);
  if (candidate.length > 1024 * 1024 || hash(candidate) !== value.candidate_sha256) return null;
  return edits;
}
module.exports = { decode, decodeAt, byteOffset, select, rename };
