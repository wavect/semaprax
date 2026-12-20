'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const { EventEmitter } = require('node:events');
const buffer = require('../editor-buffer');
const { runCommand, failureReason } = require('../navigation');

function document(text) {
  return { version: 1, isDirty: true, getText() { return text; }, set(value) { text = value; this.version++; } };
}
function envelope(op, bytes, projection = { schema:'fixture' }) {
  return { code:0, stderr:'', stdout:JSON.stringify({ schema:'semaprax.editor-buffer.v1', operation:op,
    source_sha256:buffer.hash(bytes), projection }) + '\n' };
}

test('dirty editor snapshots preserve exact UTF-8 bytes and reject changed identity or contents', () => {
  const doc = document('\ufeffmodule x;\r\n// 😀\n');
  const snap = buffer.capture(doc);
  assert.ok(snap);
  assert.equal(buffer.unchanged(snap, doc), true);
  assert.equal(buffer.unchanged(snap, document(doc.getText())), false);
  doc.set(doc.getText() + 'x');
  assert.equal(buffer.unchanged(snap, doc), false);
  assert.equal(buffer.capture(document('\ud800')), null);
  assert.equal(buffer.capture(document('x'.repeat(buffer.MAX_SOURCE + 1))), null);
});

test('editor response requires exact snapshot digest, strict envelope, framing and status', () => {
  const bytes = Buffer.from('😀\r\n');
  const good = envelope('query', bytes);
  assert.deepEqual(buffer.projection(good, 'query', bytes), { schema:'fixture' });
  for (const bad of [
    { ...good, code:1 }, { ...good, inputFailed:true }, { ...good, stderr:'error' },
    { ...good, stdout:good.stdout.slice(0,-1) }, { ...good, stdout:good.stdout + good.stdout },
    envelope('format-edits', bytes), envelope('query', Buffer.from('changed')),
    { ...good, stdout:good.stdout.replace('"operation":"query"', '"operation":"query","\\u006fperation":"query"') },
    { ...good, stdout:good.stdout.replace('"schema":"fixture"', '"schema":"fixture","schema":"other"') }
  ]) assert.equal(buffer.projection(bad, 'query', bytes), null);
});

class Child extends EventEmitter {
  constructor(mode) { super(); this.stdout = new EventEmitter(); this.stderr = new EventEmitter(); this.stdin = new EventEmitter(); this.killed = false;
    this.stdin.end = (bytes, callback) => { this.input = bytes; if (mode === 'epipe') queueMicrotask(() => { this.stdin.emit('error', Error('EPIPE')); this.emit('close', 0); }); else queueMicrotask(() => { callback(); this.stdout.emit('data', Buffer.from('{"ok":')); this.stdout.emit('data', Buffer.from('true}\n')); this.emit('close', 0); }); };
  }
  kill() { this.killed = true; }
}

test('bounded stdin is piped once, closed, and EPIPE cannot publish output', async () => {
  for (const mode of ['ok', 'epipe']) {
    const child = new Child(mode); let seen;
    const result = await runCommand((exe, args, options) => { seen = options; return child; }, '/compiler', ['editor-buffer','query'], '/work', { stdin:Buffer.from('abc') });
    assert.deepEqual(seen.stdio, ['pipe','pipe','pipe']);
    assert.deepEqual(child.input, Buffer.from('abc'));
    if (mode === 'ok') { assert.equal(result.stdout, '{"ok":true}\n'); assert.equal(failureReason(result, '/compiler'), null); }
    else { assert.equal(result.inputFailed, true); assert.equal(child.killed, true); assert.match(failureReason(result, '/compiler'), /input/); }
  }
  let launched = false;
  const refused = await runCommand(() => { launched = true; }, '/compiler', [], '/work', { stdin:Buffer.alloc(buffer.MAX_SOURCE + 1) });
  assert.equal(launched, false); assert.equal(refused.inputFailed, true);
});
