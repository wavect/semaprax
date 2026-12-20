'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const { records, Controller } = require('../live-diagnostics');

test('live diagnostics map UTF-8 bytes to UTF-16 and reject malformed projections', () => {
  const bytes = Buffer.from('😀x\r\ny');
  const diagnostic = { code: 'SPX-B147', severity: 'error', message: 'problem', start: 4, end: 5 };
  const projection = { status: 'rejected', diagnostics: [diagnostic] };
  assert.deepEqual(records(projection, bytes)[0].range, { startLine: 0, startColumn: 2, endLine: 0, endColumn: 3 });
  assert.equal(records({ ...projection, diagnostics: [{ ...diagnostic, start: 1 }] }, bytes), null);
  assert.equal(records({ ...projection, diagnostics: [{ ...diagnostic, end: 100 }] }, bytes), null);
  assert.equal(records({ ...projection, diagnostics: [{ ...diagnostic, extra: true }] }, bytes), null);
  assert.equal(records({ ...projection, status: 'valid' }, bytes), null);
  assert.deepEqual(records({ status: 'valid', diagnostics: [] }, bytes), []);
});

test('new changes abort an outstanding check and cannot publish its response', async () => {
  let resolve, published = 0;
  const doc = { uri: { fsPath: '/a.spx' }, version: 1, isDirty: true };
  const controller = new Controller({ capture: d => ({ document: d, version: d.version }), unchanged: (s, d) => s.document === d && s.version === d.version,
    document: () => doc, allowed: () => true, run: () => new Promise(r => { resolve = r; }), clear: () => {}, publish: () => { published++; } });
  controller.pending.set('/a.spx', { file: '/a.spx', doc, snapshot: { document: doc, version: 1 } });
  const waiting = controller.pump();
  doc.version++; controller.schedule(doc); resolve([]); await waiting;
  assert.equal(published, 0); controller.dispose();
});


test('live check manifest is a machine-scoped opt-in independent of save checks', () => {
  const settings = require('../package.json').contributes.configuration.properties;
  assert.equal(settings['semaprax.checkWhileEditing'].default, false);
  assert.equal(settings['semaprax.checkWhileEditing'].scope, 'machine');
  assert.equal(settings['semaprax.checkOnSave'].default, true);
});

test('revocation cancels in-flight checks and clears published diagnostics', async () => {
  let resolve, published = 0, cleared = 0, signal;
  const doc = { uri: { fsPath: '/a.spx' }, version: 1, isDirty: true };
  const controller = new Controller({ capture: d => ({ document: d, version: d.version }), unchanged: (s, d) => s.document === d && s.version === d.version,
    document: () => doc, allowed: () => true, run: (d, s, token) => { signal = token; return new Promise(r => { resolve = r; }); },
    clear: () => { cleared++; }, publish: () => { published++; } });
  controller.displayed.add('/old.spx');
  controller.pending.set('/a.spx', { file: '/a.spx', doc, snapshot: { document: doc, version: 1 } });
  const waiting = controller.pump();
  controller.reset();
  assert.equal(signal.aborted, true);
  assert.equal(cleared, 2);
  resolve([]); await waiting;
  assert.equal(published, 0);
  controller.dispose();
});
