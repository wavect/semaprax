'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs/promises');
const os = require('node:os');
const path = require('node:path');
const { frame, runProof, validate } = require('../proof-process');
const { hash } = require('../editor-buffer');
const before = Buffer.from('saved\r\n'), after = Buffer.from('α');
const req = { before, after, profile: 'body' };
const envelope = { schema: 'semaprax.buffer-preview.v1', authority: 'none', before: hash(before), after: hash(after),
  preview: { schema: 'semaprax.compact-edit-preview.v1', profile: 'body', status: 'clear', proofs: ['proved','proved'],
    contracts: 'compatible', counts: { lost: 0 }, full: hash(before) } };
const wire = row => Buffer.from(JSON.stringify(row) + '\n');
test('frame counts bytes and refuses invalid or oversized sources', () => {
  const b = frame(before, after);
  assert.equal(b.readUInt32BE(8), 2);
  assert.deepEqual(b.subarray(12), Buffer.concat([before, after]));
  for (const data of [Buffer.alloc(0), Buffer.alloc(1048577), Buffer.from([255])]) assert.throws(() => frame(before, data));
});
test('refuse forged decisions, drift, extra frames, malformed or oversized data', () => {
  const b = wire(envelope);
  assert.deepEqual(validate(b, 0, req), envelope.preview);
  assert.throws(() => validate(b, 4, req));
  assert.throws(() => validate(b, 0, { ...req, after: before }));
  for (const data of [Buffer.from([255]), Buffer.alloc(262145, 32), Buffer.concat([b, b]), b.subarray(0,-1),
    Buffer.from(b.toString().replace('{','{"before":"x",')), wire({...envelope, authority:'commit'})]) {
    assert.throws(() => validate(data, 0, req));
  }
  for (const fields of [{profile:'calls'}, {counts:{lost:1}}, {proofs:['proved','refuted']}, {contracts:'breaking'},
    {changes:[['lost','x','ensures',[0,'proved'],[0,'proved']]]}, {status:'review'}, {full:'invalid'}]) {
    assert.throws(() => validate(wire({...envelope, preview:{...envelope.preview, ...fields}}), 0, req));
  }
});
const skip = process.platform === 'win32' || !process.env.SPX_PYTHON;
async function setup(t) {
  const scratch = await fs.mkdtemp(path.join(os.tmpdir(), 'proof-runner-'));
  t.after(() => fs.rm(scratch, {recursive:true, force:true}));
  return { ...req, python:process.env.SPX_PYTHON, compiler:process.env.SPX || '/unused', scratch, driver:path.join(scratch, 'fake.py') };
}
test('cancel, timeout, output limit and stderr all clean private runs', {skip}, async t => {
  const args = await setup(t);
  await fs.writeFile(args.driver, 'import time\ntime.sleep(10)\n');
  await assert.rejects(runProof(args, 100), /timed out/);
  const controller = new AbortController();
  const task = runProof({...args, signal:controller.signal});
  setTimeout(() => controller.abort(), 100);
  await assert.rejects(task, /cancelled/);
  await assert.rejects(runProof({...args, python:path.join(args.scratch, 'missing')}), /start|input failed/);
  await fs.writeFile(args.driver, 'import sys\nprint("private details", file=sys.stderr)\n');
  await assert.rejects(runProof(args), err => /refused/.test(err.message) && !err.message.includes('private details'));
  await fs.writeFile(args.driver, 'print("x"*262145)\n');
  await assert.rejects(runProof(args), /response limit/);
  assert.deepEqual(await fs.readdir(args.scratch), ['fake.py']);
});
test('real driver returns proof losses separately from compatible body edits', {skip:skip || !process.env.SPX}, async t => {
  const args = await setup(t);
  const source = 'module probe;\n@id("probe.score") fn score(x: i64) -> i64 requires true ensures result == x { x }\n@id("app.main") fn main() -> i64 { 0 }\n';
  const reply = await runProof({...args, driver:path.resolve(__dirname, '../../../scripts/graph_review/buffer_preview.py'),
    before:Buffer.from(source), after:Buffer.from(source.replace('{ x }','{ 0 }'))});
  assert.equal(reply.status, 'refuted');
  assert.equal(reply.counts.lost, 1);
  assert.equal(reply.contracts, 'compatible');
  assert.deepEqual(await fs.readdir(args.scratch), []);
});
test('live calls, template and induction profiles preserve unchecked compatibility', {skip:skip || !process.env.SPX}, async t => {
  const args = await setup(t);
  const base = path.resolve(__dirname, '../../../benchmarks/cross-language-v1/vera');
  for (const [profile, folder, good, bad] of [
    ['calls', 'calls', 'generic_good', 'generic_bad'],
    ['templates', 'calls', 'generic_good', 'generic_bad'],
    ['induction', 'recursion', 'good', 'bad_base']
  ]) {
    const read = name => fs.readFile(path.join(base, folder, name+'.spx'));
    const reply = await runProof({...args, profile,
      driver:path.resolve(__dirname, '../../../scripts/graph_review/buffer_preview.py'),
      before:await read(good), after:await read(bad)});
    assert.equal(reply.contracts, 'unchecked');
    assert.equal(reply.status, 'refuted');
    assert.ok(reply.counts.lost > 0);
  }
  assert.deepEqual(await fs.readdir(args.scratch), []);
});
test('inconclusive coverage cannot masquerade as a clear decision', () => {
  const preview = {...envelope.preview, incomplete:['module_metadata_changed']};
  assert.throws(() => validate(wire({...envelope, preview}), 0, req));
  Object.assign(preview, {contracts:'inconclusive', status:'review'});
  assert.equal(validate(wire({...envelope, preview}), 4, req).contracts, 'inconclusive');
});
test('a change in full replay evidence can retain identical compact endpoints', () => {
  const preview = {...envelope.preview, profile:'induction', contracts:'unchecked', status:'review',
    counts:{lost:0,changed:1}, changes:[['changed','lib.down','domain',[0,'proved'],[0,'proved']]]};
  assert.equal(validate(wire({...envelope,preview}),4,{...req,profile:'induction'}).counts.changed,1);
});
