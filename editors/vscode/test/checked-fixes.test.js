'use strict';
const assert = require('node:assert/strict');
const test = require('node:test');
const { hash, projection } = require('../editor-buffer');
const { reconstruct, confirmed } = require('../checked-fixes');

function fixture() {
  const b = Buffer.from('// 😀\r\n# one\r\n# two\r\n');
  const source = b.toString().replaceAll('#', '//');
  const digest = hash(Buffer.from(source));
  const edits = [b.indexOf('#'), b.lastIndexOf('#')].map(i => [i, i + 1, '//', 'SPX-P001']);
  const p = { status: 'rejected', outcome: 'checked', candidate_sha256: digest, candidate_warnings: 1, rounds: 1, edits };
  return { b, p, preview: { status: 'valid', candidate_sha256: digest, source, warnings: 1 } };
}

test('reconstruction keeps CRLF, UTF-8 bytes and UTF-16 ranges, and compares the full preview', () => {
  const { b, p, preview } = fixture();
  const batch = reconstruct(b, p);
  assert.deepEqual(batch.edits[1].range, { startLine: 2, startColumn: 0, endLine: 2, endColumn: 1 });
  assert.equal(confirmed(batch, preview), true);
  for (const change of [{ status: 'rejected' }, { warnings: 0 }, { source: preview.source.trim() },
    { candidate_sha256: hash(b) }, { command: 'external' }]) {
    assert.equal(confirmed(batch, { ...preview, ...change }), false);
  }
  assert.equal(reconstruct(Buffer.concat([b, Buffer.from(' ')]), p), null);
});

test('all closed edit shapes must match the source, including literal spellings', () => {
  for (const [old, text, code] of [['i64', '', 'SPX-P003'], ['=', '', 'SPX-P106'],
    ['', 'u8', 'SPX-T232'], ['"a\\"b" + "c"', 'string_concat("a\\"b", "c")', 'SPX-T250']]) {
    const { p } = fixture();
    const prefix = '😀5', start = Buffer.byteLength(prefix);
    p.edits = [[start, start + Buffer.byteLength(old), text, code]];
    p.candidate_sha256 = hash(Buffer.from(prefix + text));
    const b = Buffer.from(prefix + old);
    assert.equal(reconstruct(b, p).edits[0].range.startColumn, 3);
    p.edits[0][2] = 'arbitrary text';
    p.candidate_sha256 = hash(Buffer.from(prefix + p.edits[0][2]));
    assert.equal(reconstruct(b, p), null);
  }
});

test('rejects malformed, reordered, stale, oversized, partial and duplicate fields', () => {
  for (const mutate of [p => p.edits.reverse(), p => p.edits.pop(), p => p.edits.push(p.edits[0]),
    p => { p.edits[1][0] = 4; }, p => { p.edits[1][0] = true; }, p => { p.edits[1][1] = 300; },
    p => { p.edits[0][3] = 'SPX-UNKNOWN'; }, p => { p.rounds = 13; }, p => { p.candidate_warnings = -1; },
    p => { p.edits = Array(129).fill(p.edits[0]); }, p => { p.outcome = 'limit'; }, p => { p.extra = true; }]) {
    const { b, p } = fixture(); mutate(p);
    assert.equal(reconstruct(b, p), null);
  }
  const { b, p } = fixture();
  const wire = JSON.stringify({ schema: 'semaprax.editor-buffer.v1', source_sha256: hash(b), operation: 'suggest', projection: p });
  const result = { code: 0, stdout: wire.replace('"rounds":1', '"rounds":0,"rounds":1') + '\n' };
  assert.equal(projection(result, 'suggest', b), null);
});
