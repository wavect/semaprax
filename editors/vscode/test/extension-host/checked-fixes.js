'use strict';
const vscode = require('vscode');
const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');

exports.run = async function () {
  const compiler = process.env.SPX, scratch = process.env.SEMAPRAX_EDITOR_BUFFER_TMP;
  assert.ok(path.isAbsolute(compiler) && path.isAbsolute(scratch) && vscode.workspace.isTrusted);
  const api = await vscode.extensions.getExtension('wavect.semaprax').activate();
  const provider = api.checks.checkedFixProvider;
  const settings = vscode.workspace.getConfiguration('semaprax'), global = vscode.ConfigurationTarget.Global;
  const previous = ['compilerPath', 'checkWhileEditing', 'checkOnSave'].map(key => [key, settings.inspect(key).globalValue]);
  const root = fs.mkdtempSync(path.join(scratch, 'semaprax-fixes-'));
  const file = path.join(root, 'fix.spx');
  const progress = step => fs.appendFileSync(path.join(root, 'steps.txt'), step + '\n');
  const disk = 'module demo;\r\n@id("app.main") fn main() -> i64 { 1 }\r\n';
  const dirty = disk.replace('@id', '// 😀\r\n' + '# note\r\n'.repeat(13) + '@id');
  const tokenSource = new vscode.CancellationTokenSource();
  const { token } = tokenSource;
  try {
    fs.writeFileSync(file, disk);
    for (const [key, value] of [['compilerPath', compiler], ['checkOnSave', false], ['checkWhileEditing', true]]) {
      progress('configure ' + key);
      if (settings.inspect(key).globalValue !== value) await settings.update(key, value, global);
    }
    progress('open document');
    const doc = await vscode.workspace.openTextDocument(vscode.Uri.file(file));
    const set = async text => {
      const edit = new vscode.WorkspaceEdit();
      edit.replace(doc.uri, new vscode.Range(doc.positionAt(0), doc.positionAt(doc.getText().length)), text);
      assert.equal(await vscode.workspace.applyEdit(edit), true);
    };
    progress('set dirty text');
    await set(dirty);
    progress('await live diagnostic');
    const deadline = Date.now() + 10000;
    let diagnostic;
    do {
      await new Promise(resolve => setTimeout(resolve, 50));
      diagnostic = api.checks.transient.get(doc.uri)?.find(d => d.code === 'SPX-P001');
    } while (!diagnostic && Date.now() < deadline);
    assert.ok(diagnostic, 'no live marker diagnostic');
    progress('invoke registered Quick Fix');
    const actions = await vscode.commands.executeCommand('vscode.executeCodeActionProvider',
      doc.uri, diagnostic.range, vscode.CodeActionKind.QuickFix.value, 1);
    const registered = actions.find(item => item.title === 'Apply 13 checked SEMAPRAX edits to this buffer');
    assert.equal(registered?.edit?.get(doc.uri).length, 13, 'registered provider should resolve the selected fix');
    const context = { diagnostics: [diagnostic], triggerKind: vscode.CodeActionTriggerKind.Invoke };
    const offer = (ctx = context) => provider.provideCodeActions(doc, diagnostic.range, ctx, token);
    assert.deepEqual(await offer({ ...context, triggerKind: vscode.CodeActionTriggerKind.Automatic }), []);
    assert.deepEqual(await offer({ ...context, diagnostics: [] }), []);
    progress('request stale action');
    const [stale] = await offer();
    assert.ok(stale && !stale.edit && !stale.command);
    await set(dirty + '// moved\r\n');
    await set(dirty);
    assert.equal(await provider.resolveCodeAction(stale, token), undefined);
    progress('request fresh action');
    const [fresh] = await offer();
    assert.equal(fresh.title, 'Apply 13 checked SEMAPRAX edits to this buffer');
    progress('resolve');
    const resolved = await provider.resolveCodeAction(fresh, token);
    assert.equal(resolved.edit.get(doc.uri).length, 13);
    assert.equal(doc.getText(), dirty);
    progress('apply');
    assert.equal(await vscode.workspace.applyEdit(resolved.edit), true);
    assert.equal(doc.getText(), dirty.replaceAll('# note', '// note'));
    assert.equal(doc.isDirty, true);
    assert.equal(fs.readFileSync(file, 'utf8'), disk);
    const nav = require(path.join(vscode.extensions.getExtension('wavect.semaprax').extensionPath, 'navigation.js'));
    progress('check');
    const result = await nav.runCommand(require('node:child_process').spawn, compiler,
      ['editor-buffer', 'check'], root, { stdin: Buffer.from(doc.getText()) });
    assert.equal(result.code, 0);
    assert.equal(JSON.parse(result.stdout).projection.status, 'valid');
    progress('negative controls');
    await set(dirty.replace('{ 1 }', '{ false }'));
    assert.deepEqual(await offer(), []);
    await set(dirty);
    const [pending] = await offer();
    tokenSource.cancel();
    assert.equal(await provider.resolveCodeAction(pending, token), undefined);
    assert.equal(fs.readFileSync(file, 'utf8'), disk);
    fs.writeFileSync(path.join(root, 'passed.txt'), '13 edits, CRLF, unsaved recheck, stale and mixed refusal, cancellation passed\n');
    console.log('SEMAPRAX_CHECKED_FIXES_PASS ' + root);
  } finally {
    tokenSource.dispose();
    for (const [key, value] of previous.reverse()) {
      progress('configure ' + key);
      if (settings.inspect(key).globalValue !== value) await settings.update(key, value, global);
    }
  }
};
