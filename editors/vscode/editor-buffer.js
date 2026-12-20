'use strict';
const crypto = require('node:crypto');
const { TextDecoder } = require('node:util');
const { parse } = require('./protocol');
const MAX_SOURCE = 16 * 1024 * 1024;
const MAX_RESPONSE = 16 * 1024 * 1024;
const hash = bytes => 'sha256:' + crypto.createHash('sha256').update(bytes).digest('hex');
function capture(document) {
  try {
    if (!document || typeof document.getText !== 'function') return null;
    const text = document.getText();
    if (typeof text !== 'string' || Buffer.byteLength(text) > MAX_SOURCE) return null;
    const bytes = Buffer.from(text, 'utf8');
    if (new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(bytes) !== text) return null;
    return { document, version: document.version, dirty: document.isDirty, bytes };
  } catch { return null; }
}
function unchanged(snapshot, current) {
  if (!snapshot || current !== snapshot.document || current.version !== snapshot.version || current.isDirty !== snapshot.dirty) return false;
  const now = capture(current);
  return Boolean(now && now.bytes.equals(snapshot.bytes));
}
function projection(result, operation, bytes) {
  try {
    if (!result || result.code !== 0 || result.error || result.timedOut || result.truncated || result.cancelled || result.invalidUtf8 || result.inputFailed || result.stderr ||
        typeof result.stdout !== 'string' || !result.stdout.endsWith('\n') || result.stdout.indexOf('\n') !== result.stdout.length - 1) return null;
    const value = parse(result.stdout, MAX_RESPONSE);
    if (!value || Array.isArray(value) || typeof value !== 'object' || Object.keys(value).length !== 4 ||
        value.schema !== 'semaprax.editor-buffer.v1' || value.operation !== operation || value.source_sha256 !== hash(bytes) ||
        !value.projection || typeof value.projection !== 'object' || Array.isArray(value.projection)) return null;
    return value.projection;
  } catch { return null; }
}
module.exports = { MAX_SOURCE, capture, unchanged, projection, hash };
