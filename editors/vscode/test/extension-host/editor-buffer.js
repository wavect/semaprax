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
  const root = fs.mkdtempSync(path.join(scratch, 'semaprax-editor-buffer-'));
  const file = path.join(root, 'buffer.spx'), wrapper = path.join(root, 'delayed');
  const output = path.join(root, 'output');
  const ready = path.join(root, 'ready'), release = path.join(root, 'release');
  const disk = 'module demo;\r\n@id("demo.main")\r\nfn main() -> i64 { 1 }\r\n';
  const unsaved = 'module demo;\r\n// 😀 unsaved\r\n@id("demo.main")\r\nfn main() -> i64 { 7 }\r\n';
  try {
    fs.writeFileSync(file, disk);
    await settings.update('compilerPath', compiler, vscode.ConfigurationTarget.Global);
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
    assert.equal(fs.readFileSync(file, 'utf8'), disk, 'editor buffer operations cannot write the saved source');
    const script = '#!/bin/sh\nset +e\n' + quote(compiler) + ' "$@" > ' + quote(output) + '\nstatus=$?\n' +
      ': > ' + quote(ready) + '\nwhile [ ! -f ' + quote(release) + ' ]; do sleep 0.05; done\ncat ' + quote(output) + '\nexit "$status"\n';
    fs.writeFileSync(wrapper, script, { mode: 0o700 });
    await settings.update('compilerPath', wrapper, vscode.ConfigurationTarget.Global);
    const pending = api.checks.outlineProvider.provideDocumentSymbols(doc, token);
    await waitFor(ready);
    const second = new vscode.WorkspaceEdit();
    second.insert(doc.uri, doc.positionAt(doc.getText().length), '\n// newer editor version\n');
    assert.equal(await vscode.workspace.applyEdit(second), true);
    fs.writeFileSync(release, 'continue\n');
    assert.deepEqual(await pending, []);
    assert.equal(fs.readFileSync(file, 'utf8'), disk);
    fs.writeFileSync(path.join(root, 'passed.txt'), 'unsaved outline, hover, formatting and stale response controls passed\n');
  } finally {
    try { fs.writeFileSync(release, 'continue\n'); } catch {}
    await settings.update('compilerPath', prior, vscode.ConfigurationTarget.Global);
  }
};
