'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const crypto = require('node:crypto');
const { replay } = require('../format');
const hash = data => 'sha256:' + crypto.createHash('sha256').update(data).digest('hex');
const file = '/work/input.spx';
const wire = doc => ({ code: 1, stdout: JSON.stringify(doc) + '\n', stderr: '' });
function fixture(source, edits, mode = 'lines') {
  const bytes = Buffer.from(source), chunks = []; let pos = 0, replacement = 0;
  for (const [start, end, text] of edits) { chunks.push(bytes.subarray(pos, start), Buffer.from(text)); pos = end; replacement += Buffer.byteLength(text); }
  chunks.push(bytes.subarray(pos));
  return { schema: 'semaprax.fmt-edits.v1', checked: 1, canonical: false, max_replacement_bytes: 4096, max_edits: 64,
    changes: [{ path: file, line: 1, source_sha256: hash(bytes), canonical_sha256: hash(Buffer.concat(chunks)), mode, edits, replacement_bytes: replacement }] };
}

test('format replay maps multiple UTF-8 edits to UTF-16 and verifies the whole result', () => {
  const source = Buffer.from('// 😀\r\nfn x(){}\n');
  const start = source.indexOf('x'), insert = source.indexOf('{}');
  const doc = fixture(source, [[start, start + 1, 'main'], [insert, insert, ' ']]);
  const edits = replay(wire(doc), file, source);
  assert.equal(edits.length, 2);
  assert.deepEqual(edits[0].range, { startLine: 1, startColumn: 3, endLine: 1, endColumn: 4 });
  assert.equal(edits[0].text, 'main');
  assert.equal(edits[1].text, ' ');
});

test('format replay refuses stale, malformed, incomplete or forged previews', () => {
  const source = Buffer.from('😀abc\n');
  const good = fixture(source, [[4, 5, 'x']], 'range');
  for (const mutate of [
    d => d.changes[0].path = '/other', d => d.changes[0].source_sha256 = hash('other'),
    d => d.changes[0].canonical_sha256 = hash('wrong'), d => d.changes[0].edits = [[1, 4, 'x']],
    d => d.changes[0].edits = [[4, 5, 'x'], [4, 5, 'y']], d => d.changes[0].replacement_bytes = 9999,
    d => d.changes[0].omitted = 'edit_budget_exceeded', d => d.changes[0].extra = true,
    d => d.changes[0].edits[0][1] = 999, d => d.checked = 2
  ]) {
    const value = structuredClone(good); mutate(value);
    assert.equal(replay(wire(value), file, source), null, JSON.stringify(value));
  }
  assert.equal(replay({ ...wire(good), code: 0 }, file, source), null);
  assert.equal(replay({ ...wire(good), cancelled: true }, file, source), null);
  const duplicate = JSON.stringify(good).replace('"checked":1', '"checked":1,"\\u0063hecked":1');
  assert.equal(replay({ code: 1, stdout: duplicate + '\n', stderr: '' }, file, source), null);
});

test('canonical source requires a successful empty response', () => {
  const doc = { schema: 'semaprax.fmt-edits.v1', checked: 1, canonical: true,
    max_replacement_bytes: 4096, max_edits: 64, changes: [] };
  assert.deepEqual(replay({ code: 0, stdout: JSON.stringify(doc) + '\n', stderr: '' }, file, Buffer.from('ok')), []);
  assert.equal(replay(wire(doc), file, Buffer.from('ok')), null);
});
