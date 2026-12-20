'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const { create, render } = require('../proof-preview');
function fixture(run, worker) {
  const listeners = {};
  const event = name => fn => { listeners[name] = fn; return { dispose() {} }; };
  const values = { compilerPath:'/compiler', proofPythonPath:'/python', proofDriverPath:'/driver', proofScratchPath:'/scratch', proofProfile:'body' };
  const doc = { uri:{ scheme:'file', fsPath:'/x/file.spx' }, isDirty:true, version:1, getText:() => 'after' };
  let disk = Buffer.from('before'), shown = '';
  const vscode = { workspace:{ isTrusted:true, getConfiguration:() => ({ inspect:key => ({ globalValue:values[key] }) }),
    onDidChangeTextDocument:event('change'), onDidSaveTextDocument:event('save'), onDidCloseTextDocument:event('close'), onDidChangeConfiguration:event('config') },
    window:{ activeTextEditor:{ document:doc }, onDidChangeActiveTextEditor:event('active'), createOutputChannel:() => ({ clear() { shown = ''; }, append(s) { shown += s; }, show() {}, dispose() {} }) } };
  const fs = { constants:{ O_RDONLY:0, O_NONBLOCK:4 }, existsSync:() => false, watch:() => ({ on() {}, close() {} }), promises:{ open:async () => { let offset = 0; return { stat:async () => ({ isFile:() => true, size:disk.length }), read:async (buffer, start, length) => { const count = Math.min(length, disk.length - offset); disk.copy(buffer, start, offset, offset + count); offset += count; return { bytesRead:count }; }, close:async () => {} }; } } };
  const instance = create(vscode, fs, run, worker);
  return { ...instance, vscode, values, doc, listeners, setDisk(bytes) { disk = Buffer.from(bytes); }, shown:() => shown };
}
const report = { schema:'semaprax.compact-edit-preview.v1', profile:'body', status:'review', proofs:['proved','unknown'], contracts:'unchecked', counts:{lost:0} };
test('explicit preview passes saved and unsaved bytes and returns plain text', async () => {
  let args; const f = fixture(async value => { args = value; return report; });
  const text = await f.preview();
  assert.equal(args.before.toString(), 'before'); assert.equal(args.after.toString(), 'after');
  assert.equal(args.profile, 'body'); assert.equal(text, f.shown()); assert.match(text, /unchecked/);
});
test('trust and workspace overrides fail closed', async () => {
  const f = fixture(async () => report); f.vscode.workspace.isTrusted = false;
  await assert.rejects(f.preview(), /trusted workspace/);
  f.vscode.workspace.isTrusted = true;
  f.vscode.workspace.getConfiguration = () => ({ inspect:() => ({ globalValue:'/x', workspaceValue:'/unsafe' }) });
  await assert.rejects(f.preview(), /override/);
});
test('changed document or saved bytes discard an in-flight result', async () => {
  let resolve; const f = fixture(() => new Promise(r => { resolve = r; }));
  const pending = f.preview(); await new Promise(r => setImmediate(r));
  f.doc.version++; f.listeners.change({ document:f.doc }); resolve(report);
  assert.equal(await pending, undefined); assert.equal(f.shown(), '');
  const g = fixture(async () => { g.setDisk('different'); return report; });
  assert.equal(await g.preview(), undefined); assert.equal(g.shown(), '');
});
test('renderer escapes terminal control characters and bounds output', () => {
  assert.match(render({ ...report, incomplete:['\u001b[31m'] }), /\\u001b/);
  assert.throws(() => render({ ...report, incomplete:['a'.repeat(1024 * 1024)] }), /limit/);
});

test('resource configuration and language overrides are rejected', async () => {
  const f = fixture(async () => report); let resource;
  f.vscode.workspace.getConfiguration = (section, uri) => { resource = uri; return { inspect:key => ({ globalValue:f.values[key], globalLanguageValue:'override' }) }; };
  await assert.rejects(f.preview(), /language override/);
  assert.equal(resource, f.doc.uri);
});
test('unrelated document edits do not cancel, while active editor and trust changes discard results', async () => {
  let resolve; const f = fixture(() => new Promise(r => { resolve = r; }));
  const pending = f.preview(); await new Promise(r => setImmediate(r));
  f.listeners.change({ document:{} }); resolve(report);
  assert.ok(await pending);
  let finish; const g = fixture(() => new Promise(r => { finish = r; }));
  const stale = g.preview(); await new Promise(r => setImmediate(r));
  g.vscode.workspace.isTrusted = false; finish(report);
  assert.equal(await stale, undefined);
  let done; const h = fixture(() => new Promise(r => { done = r; }));
  const inactive = h.preview(); await new Promise(r => setImmediate(r));
  h.listeners.active({ document:{} }); done(report);
  assert.equal(await inactive, undefined);
});
test('new invocation supersedes the first and rendering describes changes', async () => {
  const calls = []; const f = fixture(args => new Promise(resolve => calls.push({ args, resolve })));
  const first = f.preview(); await new Promise(r => setImmediate(r));
  const second = f.preview(); await new Promise(r => setImmediate(r));
  assert.equal(calls[0].args.signal.aborted, true);
  calls[0].resolve(report); calls[1].resolve({ ...report, counts:{ lost:1 }, findings:[['f',['break'],[]]], changes:[['lost','f','post',[0,'proved'],[0,'refuted','reason',[{type:'i32',value:1}]]]] });
  assert.equal(await first, undefined);
  const text = await second;
  assert.match(text, /Decision:/); assert.match(text, /Finding/); assert.match(text, /reason/); assert.match(text, /"lost": 1/);
});
test('manifest opts into a single explicit command and machine settings', () => {
  const manifest = require('../package.json');
  assert.equal(manifest.contributes.commands.filter(c => c.command === 'semaprax.previewProof').length, 1);
  assert.ok(manifest.activationEvents.includes('onCommand:semaprax.previewProof'));
  assert.equal(manifest.contributes.configuration.properties['semaprax.proofReuse'].default, false);
  for (const key of ['compilerPath','proofPythonPath','proofDriverPath','proofScratchPath','proofProfile','proofReuse']) {
    assert.equal(manifest.contributes.configuration.properties['semaprax.'+key].scope, 'machine');
  }
});
test('save, close, setting drift and missing paths refuse pending previews', async () => {
  for (const event of ['save','close','config']) {
    const f = fixture(async args => {
      f.listeners[event](event === 'config' ? {affectsConfiguration:() => true} : f.doc);
      assert.ok(args.signal.aborted);
      return report;
    });
    assert.equal(await f.preview(), undefined);
    assert.equal(f.shown(), '');
  }
  const drift = fixture(async () => { drift.values.proofProfile = 'calls'; return report; });
  assert.equal(await drift.preview(), undefined);
  const missing = fixture(async () => assert.fail('must not launch'));
  missing.values.proofPythonPath = 'python';
  await assert.rejects(missing.preview(), /absolute/);
});
test('render separates recovered and blocked obligations and escapes direction controls', () => {
  const text = render({...report, proofs:['incomplete','incomplete'], counts:{lost:0, recovered:1},
    changes:[['recovered','probe','body',[0,'blocked','dependency'],[0,'proved']]],
    findings:[['f\u202e',[],['unexamined_contract']]]});
  assert.match(text, /recovered: 1/);
  assert.match(text, /blocked/);
  assert.match(text, /unexamined_contract/);
  assert.ok(!text.includes('\u202e'));
});

test('only explicit machine opt-in reuses idle work across same-document edits', async () => {
  for (const event of ['save','close','active','config','trust','dispose']) {
    let calls = 0, active = false;
    const f = fixture(async () => report, {
      run:async () => { ++calls; active = true; return report; },
      retire() { active = false; }
    });
    await f.preview();
    assert.equal(calls, 0);
    f.values.proofReuse = 'true';
    await assert.rejects(f.preview(), /reuse setting/);
    f.values.proofReuse = true;
    await f.preview();
    f.doc.version++;
    f.listeners.change({document:f.doc});
    assert.equal(active, true);
    assert.equal(calls, 1);
    await f.preview();
    assert.equal(calls, 2);
    if (event === 'dispose') f.dispose();
    else if (event === 'trust') {
      f.vscode.workspace.isTrusted = false;
      await assert.rejects(f.preview(), /trusted workspace/);
    } else f.listeners[event](event === 'config' ? {affectsConfiguration:() => true} : f.doc);
    assert.equal(active, false, event);
  }
});

test('superseding an active session aborts it and stale completions cannot retire the new one', async () => {
  let active;
  const calls = [];
  const f = fixture(assert.fail, {
    run:request => new Promise(resolve => { active = request; calls.push({request, resolve}); }),
    retire() { active = undefined; }
  });
  f.values.proofReuse = true;
  const first = f.preview(); await new Promise(resolve => setImmediate(resolve));
  const next = f.preview(); await new Promise(resolve => setImmediate(resolve));
  assert.ok(calls[0].request.signal.aborted);
  calls[0].resolve(report);
  assert.equal(await first, undefined);
  assert.equal(active, calls[1].request);
  f.setDisk('replaced');
  calls[1].resolve(report);
  assert.equal(await next, undefined);
  assert.equal(active, undefined);
  assert.equal(f.shown(), '');
});
