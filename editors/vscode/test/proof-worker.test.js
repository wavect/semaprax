'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs/promises');
const os = require('node:os');
const path = require('node:path');
const { setTimeout: delay } = require('node:timers/promises');
const { createWorker, reply, update } = require('../proof-worker');
const { runProof } = require('../proof-process');

test('SPX2 counts bytes and strict session parsing rejects duplicate and trailing fields', () => {
  const frame = update(2, Buffer.from('α'));
  assert.equal(frame.toString('ascii', 0, 4), 'SPX2');
  assert.equal(frame.readUInt32BE(4), 2);
  assert.equal(frame.readUInt32BE(8), 2);
  assert.equal(frame.subarray(12).toString(), 'α');
  for (const data of [Buffer.alloc(0), Buffer.alloc(1048577), Buffer.from([255])]) assert.throws(() => update(2, data));
  assert.throws(() => reply(Buffer.from('{"version":2,"version":2,"exit":0,"result":{}}\n'), 2, {}), /Duplicate/);
  assert.throws(() => reply(Buffer.from('{"version":2,"exit":0,"result":{},"extra":1}\n'), 2, {}), /fields/);
});

const skip = process.platform === 'win32' || !process.env.SPX_PYTHON;
const fake = String.raw`
import hashlib, json, os, struct, sys, time
assert sys.argv[-1] == '--session' and sys.flags.isolated and sys.dont_write_bytecode
assert os.path.samefile(os.environ['HOME'], '.') and os.path.samefile(os.environ['TMPDIR'], '.')
assert os.getpid() == os.getpgrp() and os.environ['PATH'] == '/usr/bin:/bin'
def digest(data):
    return 'sha256:' + hashlib.sha256(data).hexdigest()
read = sys.stdin.buffer.read
for n in range(1,129):
    tag, arg, size = struct.unpack('>4sII', read(12))
    if n == 1:
        assert tag == b'SPX1'
        before = read(arg)
    else:
        assert tag == b'SPX2' and arg == n
    after = read(size)
    if after == b'wait': time.sleep(20)
    if after == b'drift': open(__file__, 'a').write('\n')
    if after == b'stderr': print('private details', file=sys.stderr, flush=True)
    if after == b'broken': sys.exit(2)
    report = dict(schema='semaprax.compact-edit-preview.v1',profile='body',status='clear',
        proofs=['proved','proved'],contracts='compatible',counts=dict(lost=0),full=digest(after))
    result = dict(schema='semaprax.buffer-preview.v1',authority='none',before=digest(before),
        after=digest(before if after == b'hash' else after),preview=report)
    row = dict(version=n-(after == b'stale'),exit=3 if after == b'exit' else 0,result=result)
    line = json.dumps(row,separators=(',',':')) + '\n'
    if after == b'oversize': line = 'a'*262145
    if after == b'malformed': line = 'private details\n'
    if after == b'extra': line += line
    sys.stdout.write(line)
    sys.stdout.flush()
    if after == b'idle':
        time.sleep(0.25)
        print('unsolicited', flush=True)
`;
async function fixture(t, options) {
  const scratch = await fs.mkdtemp(path.join(os.tmpdir(), 'proof-worker-'));
  const worker = createWorker(options);
  t.after(async () => {
    try { await worker.retire(); }
    finally { await fs.rm(scratch, {recursive:true, force:true}); }
  });
  const driver = path.join(scratch, 'fake.py');
  await fs.writeFile(driver, fake);
  const request = { doc:{}, before:Buffer.from('saved'), profile:'body', python:process.env.SPX_PYTHON,
    compiler:process.env.SPX_PYTHON, driver, scratch };
  return { ...worker, request, clean:async () => assert.deepEqual(await fs.readdir(scratch), ['fake.py']),
    send:(after, opts) => worker.run({...request, after:Buffer.from(after), ...opts}) };
}

test('reuse is bound to the document, exact saved bytes, disk and tool identity', {skip}, async t => {
  const f = await fixture(t);
  await f.send('first');
  await f.send('α');
  assert.deepEqual(f.stats(), {starts:1, requests:2, active:true});
  f.request.doc = {};
  await f.send('third');
  f.request.before = Buffer.from('other');
  await f.send('fourth');
  f.request.disk = 'replacement';
  await f.send('fifth');
  await fs.appendFile(f.request.driver, '\n');
  await f.send('sixth');
  assert.deepEqual(f.stats(), {starts:5, requests:6, active:true});
  await f.retire();
  await f.clean();
});
test('failed sessions discard all output, remove scratch and recover only on another explicit call', {skip}, async t => {
  const f = await fixture(t, {timeout:5000});
  for (const mode of ['stale','hash','exit','extra','oversize','malformed','stderr','broken','drift']) {
    await assert.rejects(f.send(mode), e => !e.message.includes('private details') && !e.message.includes('timed out'), mode);
    assert.equal(f.stats().active, false);
    await f.clean();
  }
  assert.equal((await f.send('recovered')).status, 'clear');
  await assert.rejects(f.send(Buffer.from([255])));
  await f.clean();
});
test('broken stdin rejects an outstanding large write and cleans scratch', {skip}, async t => {
  const f = await fixture(t, {timeout:3000});
  await fs.writeFile(f.request.driver, 'import os, time\nos.close(0)\ntime.sleep(10)\n');
  await assert.rejects(f.send(Buffer.alloc(1024 * 1024, 97)), /input failed/);
  await f.clean();
});
test('abort, timeout, disposal and trust loss terminate the process group and clean scratch', {skip}, async t => {
  let trust = true;
  const f = await fixture(t, {trusted:() => trust});
  for (const mode of ['abort','dispose','trust']) {
    await f.send('ready');
    const controller = new AbortController();
    const pending = assert.rejects(f.send('wait', {signal:controller.signal}), /cancelled/);
    await delay(50);
    if (mode === 'abort') controller.abort();
    if (mode === 'dispose') await f.retire();
    if (mode === 'trust') trust = false;
    await pending;
    await f.clean();
  }
  const short = await fixture(t, {timeout:100});
  await assert.rejects(short.send('wait'), /timed out/);
  await short.clean();
});
test('unsolicited output, idle expiry and the hard session cap retire the worker', {skip}, async t => {
  for (const idle of [100, 5000]) {
    const f = await fixture(t, {idle});
    await f.send(idle === 100 ? 'ok' : 'idle');
    for (let i=0; i<100 && f.stats().active; i++) await delay(20);
    assert.equal(f.stats().active, false);
    await f.retire();
    await f.clean();
  }
  const f = await fixture(t);
  for (let n=1; n<=128; n++) await f.send('edit'+n);
  assert.deepEqual(f.stats(), {starts:1, requests:128, active:false});
  await f.clean();
  await f.send('new');
  assert.equal(f.stats().starts, 2);
});
test('real session and cold driver agree on two independent edits', {skip:skip || !process.env.SPX}, async t => {
  const f = await fixture(t);
  const source = 'module probe;\n@id("probe.score") fn score(x: i64) -> i64 requires true ensures result == x { x }\n@id("app.main") fn main() -> i64 { 0 }\n';
  const wrong = source.replace('{ x }','{ 0 }');
  for (const text of [wrong, wrong.replace('result == x','true')]) {
    const request = { ...f.request, compiler:process.env.SPX, before:Buffer.from(source), after:Buffer.from(text),
      driver:path.resolve(__dirname, '../../../scripts/graph_review/buffer_preview.py') };
    const cold = await runProof(request);
    assert.equal(cold.status, 'refuted');
    assert.deepEqual(await f.run(request), cold);
  }
  assert.deepEqual(f.stats(), {starts:1, requests:2, active:true});
  await f.retire();
  await f.clean();
});
