'use strict';
// An editor only consumes the compiler's closed repair vocabulary. Never run
// commands or use paths advertised by a diagnostic, proposal or preview.
const { hash } = require('./editor-buffer');
const { SourceIndex } = require('./positions');

const MAX_BUFFER = 256 * 1024;
const codes = new Set(['SPX-P001', 'SPX-P003', 'SPX-P106', 'SPX-T232', 'SPX-T250']);
const count = (value, limit) => Number.isSafeInteger(value) && value >= 0 && value <= limit;
const exact = (obj, keys) => obj && typeof obj === 'object' && !Array.isArray(obj) &&
  Object.keys(obj).length === keys.length && keys.every(k => Object.hasOwn(obj, k));

function allowed(code, old, text) {
  switch (code) {
    case 'SPX-P001': return old === '#' && text === '//';
    case 'SPX-P003': return old === 'i64' && text === '';
    case 'SPX-P106': return old === '=' && text === '';
    case 'SPX-T232': return !old && ['i32', 'u8', 'usize'].includes(text);
    case 'SPX-T250': {
      // Preserve the two literal spellings. The compiler checks escape
      // semantics, type and operator identity again during preview.
      const match = /^("(?:[^"\\\r\n]|\\[^\r\n])*")\s*\+\s*("(?:[^"\\\r\n]|\\[^\r\n])*")$/u.exec(old);
      return match && text === `string_concat(${match[1]}, ${match[2]})`;
    }
    default: return false;
  }
}

function reconstruct(bytes, proposal) {
  if (!Buffer.isBuffer(bytes) || bytes.length > MAX_BUFFER || !Buffer.from(bytes.toString()).equals(bytes) ||
      !exact(proposal, ['status', 'outcome', 'candidate_sha256', 'candidate_warnings', 'rounds', 'edits']) ||
      proposal.status !== 'rejected' || proposal.outcome !== 'checked' || !count(proposal.candidate_warnings, 8192) ||
      !Array.isArray(proposal.edits) || !proposal.edits.length || proposal.edits.length > 128 ||
      !proposal.rounds || !count(proposal.rounds, Math.min(12, proposal.edits.length))) return null;
  const index = new SourceIndex(bytes), pieces = [], edits = [];
  let last = 0, size = 0;
  for (const row of proposal.edits) {
    if (!Array.isArray(row) || row.length !== 4) return null;
    const [start, end, text, code] = row;
    if (!count(start, bytes.length) || !count(end, bytes.length) || start > end ||
        (edits.length && start <= last) || end - start > 4096 ||
        typeof text !== 'string' || Buffer.byteLength(text) > 4128 || !codes.has(code)) return null;
    const range = index.range(start, end);
    if (!range || !allowed(code, bytes.subarray(start, end).toString(), text)) return null;
    size += start - last + Buffer.byteLength(text);
    if (size > MAX_BUFFER) return null;
    pieces.push(bytes.subarray(last, start), Buffer.from(text));
    edits.push({ range, text, code });
    last = end;
  }
  if (size + bytes.length - last > MAX_BUFFER) return null;
  pieces.push(bytes.subarray(last));
  const candidate = Buffer.concat(pieces);
  if (hash(candidate) !== proposal.candidate_sha256) return null;
  return { edits, candidate, digest: proposal.candidate_sha256, warnings: proposal.candidate_warnings };
}

function confirmed(batch, preview) {
  return Boolean(batch && exact(preview, ['status', 'source', 'candidate_sha256', 'warnings']) &&
    preview.status === 'valid' && preview.warnings === batch.warnings &&
    preview.candidate_sha256 === batch.digest && preview.source === batch.candidate.toString());
}

module.exports = { MAX_BUFFER, supported: code => codes.has(code), reconstruct, confirmed };
