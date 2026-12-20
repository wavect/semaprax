'use strict';
// Validate the full saved-source formatter response before exposing any edit.
const crypto = require('node:crypto');
const { TextDecoder } = require('node:util');
const { parse } = require('./protocol');
const { SourceIndex } = require('./positions');
const MAX_FRAME = 4 * 1024 * 1024;
const exact = (obj, keys) => obj && typeof obj === 'object' && !Array.isArray(obj) && Object.keys(obj).length === keys.length && keys.every(key => Object.hasOwn(obj, key));
const sha = bytes => 'sha256:' + crypto.createHash('sha256').update(bytes).digest('hex');

function replay(result, file, source) {
  try {
    if (!result || result.cancelled || result.timedOut || result.truncated || result.invalidUtf8 || result.error || result.stderr ||
        !Buffer.isBuffer(source) || source.length > 16 * 1024 * 1024 || typeof result.stdout !== 'string' ||
        !result.stdout.endsWith('\n') || result.stdout.indexOf('\n') !== result.stdout.length - 1) return null;
    new TextDecoder('utf-8', { fatal: true }).decode(source);
    const doc = parse(result.stdout, MAX_FRAME);
    if (!exact(doc, ['schema','checked','canonical','max_replacement_bytes','max_edits','changes']) || doc.schema !== 'semaprax.fmt-edits.v1' || doc.checked !== 1 || typeof doc.canonical !== 'boolean' ||
        doc.max_edits !== 64 || doc.max_replacement_bytes !== 4096 || !Array.isArray(doc.changes)) return null;
    if (doc.canonical) return result.code === 0 && doc.changes.length === 0 ? [] : null;
    if (result.code !== 1 || doc.changes.length !== 1) return null;
    const row = doc.changes[0];
    if (!exact(row, ['path','line','source_sha256','canonical_sha256','mode','edits','replacement_bytes']) || row.path !== file || row.source_sha256 !== sha(source) || !/^sha256:[0-9a-f]{64}$/.test(row.canonical_sha256) ||
        !Number.isSafeInteger(row.line) || row.line < 1 || !['range', 'lines'].includes(row.mode) ||
        !Array.isArray(row.edits) || row.edits.length < 1 || row.edits.length > 64 || row.mode === 'range' && row.edits.length !== 1 ||
        !Number.isSafeInteger(row.replacement_bytes) || row.replacement_bytes < 0 || row.replacement_bytes > 4096 || row.omitted !== undefined) return null;
    const index = new SourceIndex(source), chunks = [], edits = [];
    let last = 0, priorStart = -1, inserted = 0;
    for (const edit of row.edits) {
      if (!Array.isArray(edit) || edit.length !== 3) return null;
      const [start, end, text] = edit;
      if (!Number.isSafeInteger(start) || !Number.isSafeInteger(end) || start < last || start <= priorStart || end < start || end > source.length || typeof text !== 'string') return null;
      const range = index.range(start, end);
      if (!range) return null;
      const replacement = Buffer.from(text, 'utf8');
      inserted += replacement.length;
      if (inserted > 4096) return null;
      chunks.push(source.subarray(last, start), replacement);
      edits.push({ range, text });
      last = end; priorStart = start;
    }
    if (inserted !== row.replacement_bytes) return null;
    chunks.push(source.subarray(last));
    if (sha(Buffer.concat(chunks)) !== row.canonical_sha256) return null;
    return edits;
  } catch { return null; }
}
module.exports = { replay };
