'use strict';
const vscode = require('vscode');
const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');
const quote = value => "'" + value.replaceAll("'", "'\\''") + "'";
const wait = ms => new Promise(resolve => setTimeout(resolve, ms));
async function waitFor(file) {
  const end = Date.now() + 15000;
  while (Date.now() < end) { if (fs.existsSync(file)) return; await wait(25); }
  throw new Error('editor buffer query did not finish its original read');
}
exports.run = async function () {
  const compiler = process.env.SPX, scratch = process.env.SEMAPRAX_EDITOR_BUFFER_TMP || process.env.TMPDIR;
  assert.ok(compiler && path.isAbsolute(compiler) && fs.existsSync(compiler));
  assert.ok(scratch && path.isAbsolute(scratch), 'set SEMAPRAX_EDITOR_BUFFER_TMP to an absolute external scratch directory');
  assert.equal(vscode.workspace.isTrusted, true);
  const extension = vscode.extensions.getExtension('wavect.semaprax');
  assert.ok(extension);
  const api = await extension.activate();
  assert.ok(api?.checks?.formatProvider && api?.checks?.outlineProvider && api?.checks?.declarationHoverProvider);
  const settings = vscode.workspace.getConfiguration('semaprax');
  const prior = settings.inspect('compilerPath')?.globalValue;
  const priorCheck = settings.inspect('checkOnSave')?.globalValue;
  const priorLive = settings.inspect('checkWhileEditing')?.globalValue;
  const root = fs.mkdtempSync(path.join(scratch, 'semaprax-editor-buffer-'));
  const file = path.join(root, 'buffer.spx'), wrapper = path.join(root, 'delayed');
  const output = path.join(root, 'output');
  const ready = path.join(root, 'ready'), release = path.join(root, 'release');
  const disk = 'module demo;\r\n@id("demo.main")\r\nfn main() -> i64 { 1 }\r\n';
  const unsaved = 'module demo;\r\n// 😀 unsaved\r\n@id("demo.main")\r\nfn main() -> i64 { 7 }\r\n';
  try {
    fs.writeFileSync(file, disk);
    await settings.update('compilerPath', compiler, vscode.ConfigurationTarget.Global);
    await settings.update('checkOnSave', true, vscode.ConfigurationTarget.Global);
    await settings.update('checkWhileEditing', undefined, vscode.ConfigurationTarget.Global);
    assert.equal(settings.inspect('checkWhileEditing').defaultValue, false);
    const doc = await vscode.workspace.openTextDocument(vscode.Uri.file(file));
    const edit = new vscode.WorkspaceEdit();
    edit.replace(doc.uri, new vscode.Range(doc.positionAt(0), doc.positionAt(doc.getText().length)), unsaved);
    assert.equal(await vscode.workspace.applyEdit(edit), true);
    assert.equal(doc.isDirty, true); assert.equal(doc.getText(), unsaved);
    const token = new vscode.CancellationTokenSource().token;
    const symbols = await api.checks.outlineProvider.provideDocumentSymbols(doc, token);
    assert.deepEqual(symbols.map(item => item.name), ['main']);
    assert.equal(doc.getText(symbols[0].selectionRange), 'main');
    const hover = await api.checks.declarationHoverProvider.provideHover(doc, doc.positionAt(unsaved.indexOf('main()') + 1), token);
    assert.ok(hover && hover.contents.some(value => String(value.value || value).includes('demo.main')));
    const formatting = await api.checks.formatProvider.provideDocumentFormattingEdits(doc, {}, token);
    assert.ok(formatting.length > 0);
    assert.equal(doc.getText(), unsaved); assert.equal(doc.isDirty, true);
    const concurrent = await Promise.all([0, 1].map(() => api.checks.lensProvider.provideCodeLenses(doc, token)));
    for (const lenses of concurrent) assert.deepEqual(lenses.map(lens => lens.command.title), ['@id demo.main']);
    await vscode.window.showTextDocument(doc);
    api.enqueuePick('main');
    const choices = await api.execute('goToDeclaration');
    assert.equal(choices[0].id, 'demo.main');
    assert.equal(doc.getText(vscode.window.activeTextEditor.selection), 'main');
    assert.equal(fs.readFileSync(file, 'utf8'), disk, 'editor buffer operations cannot write the saved source');
    const start = new vscode.Position(0, 0);
    vscode.window.activeTextEditor.selection = new vscode.Selection(start, start);
    let pickerRan = false;
    await api.checks.goToDeclaration(async items => {
      pickerRan = true;
      const change = new vscode.WorkspaceEdit();
      const index = doc.getText().indexOf('7 }');
      assert.ok(index > 0);
      change.replace(doc.uri, new vscode.Range(doc.positionAt(index), doc.positionAt(index + 1)), '88');
      assert.equal(await vscode.workspace.applyEdit(change), true);
      return items[0];
    });
    assert.ok(pickerRan);
    assert.ok(vscode.window.activeTextEditor.selection.isEmpty, 'stale picker must not select an old span');
    const cancelled = new vscode.CancellationTokenSource();
    cancelled.cancel();
    assert.deepEqual(await api.checks.lensProvider.provideCodeLenses(doc, cancelled.token), []);
    cancelled.dispose();
    const bad = new vscode.WorkspaceEdit();
    bad.replace(doc.uri, new vscode.Range(doc.positionAt(0), doc.positionAt(doc.getText().length)), 'module demo;\r\nfn broken(\r\n');
    assert.equal(await vscode.workspace.applyEdit(bad), true);
    await wait(600);
    assert.deepEqual(api.checks.transient.get(doc.uri) || [], [], 'live checks default to off');
    // Enabling while already dirty must schedule a check even without a new edit.
    await settings.update('checkOnSave', false, vscode.ConfigurationTarget.Global);
    await settings.update('checkWhileEditing', true, vscode.ConfigurationTarget.Global);
    const deadline = Date.now() + 15000;
    while (Date.now() < deadline && !(api.checks.transient.get(doc.uri) || []).length) await wait(50);
    const diagnostics = api.checks.transient.get(doc.uri) || [];
    assert.ok(diagnostics.some(d => d.severity === vscode.DiagnosticSeverity.Error), 'unsaved parse error is reported even with saved checks disabled');
    await settings.update('checkWhileEditing', false, vscode.ConfigurationTarget.Global);
    assert.deepEqual(api.checks.transient.get(doc.uri) || [], [], 'revoking live checks clears their results');
    // Saved-file checks still work when live checks are disabled.
    await settings.update('checkOnSave', true, vscode.ConfigurationTarget.Global);
    const savedFile = path.join(root, 'saved-probe.spx');
    fs.writeFileSync(savedFile, disk);
    const savedDoc = await vscode.workspace.openTextDocument(vscode.Uri.file(savedFile));
    const savedEdit = new vscode.WorkspaceEdit();
    savedEdit.replace(savedDoc.uri, new vscode.Range(savedDoc.positionAt(0), savedDoc.positionAt(savedDoc.getText().length)), 'module demo;\r\nfn broken(\r\n');
    assert.equal(await vscode.workspace.applyEdit(savedEdit), true);
    assert.equal(await savedDoc.save(), true);
    const savedDeadline = Date.now() + 15000;
    while (Date.now() < savedDeadline && !(api.checks.collection.get(savedDoc.uri) || []).length) await wait(50);
    assert.ok((api.checks.collection.get(savedDoc.uri) || []).some(d => d.severity === vscode.DiagnosticSeverity.Error), 'saved checks do not require live checks');
    assert.deepEqual(api.checks.transient.get(savedDoc.uri) || [], []);
    const restore = new vscode.WorkspaceEdit();
    restore.replace(doc.uri, new vscode.Range(doc.positionAt(0), doc.positionAt(doc.getText().length)), unsaved);
    assert.equal(await vscode.workspace.applyEdit(restore), true);
    assert.deepEqual(api.checks.transient.get(doc.uri) || [], [], 'old positions are cleared on edit');
    const script = '#!/bin/sh\nset +e\n' + quote(compiler) + ' "$@" > ' + quote(output) + '\nstatus=$?\n' +
      ': > ' + quote(ready) + '\nwhile [ ! -f ' + quote(release) + ' ]; do sleep 0.05; done\ncat ' + quote(output) + '\nexit "$status"\n';
    fs.writeFileSync(wrapper, script, { mode: 0o700 });
    await settings.update('compilerPath', wrapper, vscode.ConfigurationTarget.Global);
    const pending = api.checks.outlineProvider.provideDocumentSymbols(doc, token);
    await waitFor(ready);
    const second = new vscode.WorkspaceEdit();
    second.insert(doc.uri, doc.positionAt(doc.getText().length), '\r\n// newer editor version\r\n');
    assert.equal(await vscode.workspace.applyEdit(second), true);
    fs.writeFileSync(release, 'continue\n');
    assert.deepEqual(await pending, []);
    assert.equal(fs.readFileSync(file, 'utf8'), disk);
    fs.writeFileSync(path.join(root, 'passed.txt'), 'unsaved outline, hover, lenses, navigation, diagnostics, formatting and stale response controls passed\n');
  } finally {
    try { fs.writeFileSync(release, 'continue\n'); } catch {}
    await settings.update('compilerPath', prior, vscode.ConfigurationTarget.Global);
    await settings.update('checkOnSave', priorCheck, vscode.ConfigurationTarget.Global);
    await settings.update('checkWhileEditing', priorLive, vscode.ConfigurationTarget.Global);
  }
};
