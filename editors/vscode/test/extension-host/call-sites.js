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
  throw new Error('call-site compiler did not finish its read');
}
exports.run = async function () {
  const compiler = process.env.SPX, scratch = process.env.SEMAPRAX_EDITOR_BUFFER_TMP || process.env.TMPDIR;
  assert.ok(compiler && path.isAbsolute(compiler) && fs.existsSync(compiler));
  assert.ok(scratch && path.isAbsolute(scratch)); assert.equal(vscode.workspace.isTrusted, true);
  const api = await vscode.extensions.getExtension('wavect.semaprax').activate();
  const providers = api.checks, settings = vscode.workspace.getConfiguration('semaprax');
  const prior = settings.inspect('compilerPath')?.globalValue;
  const root = fs.mkdtempSync(path.join(scratch, 'semaprax-call-sites-'));
  const file = path.join(root, 'demo.spx'), wrapper = path.join(root, 'delayed');
  const output = path.join(root, 'out'), ready = path.join(root, 'ready'), release = path.join(root, 'release');
  const source = 'module demo;\r\n// 😀 helper in comment\r\n@id("demo.helper")\r\nfn helper() -> i64 { 7 }\r\n@id("demo.other")\r\nfn other(helper: i64) -> i64 { helper }\r\n@id("app.main")\r\nfn main() -> i64 { helper() + helper() }\r\n';
  const token = new vscode.CancellationTokenSource().token;
  const replace = async (doc, text) => {
    const edit = new vscode.WorkspaceEdit();
    edit.replace(doc.uri, new vscode.Range(doc.positionAt(0), doc.positionAt(doc.getText().length)), text);
    assert.equal(await vscode.workspace.applyEdit(edit), true);
  };
  try {
    fs.writeFileSync(file, source);
    await settings.update('compilerPath', compiler, vscode.ConfigurationTarget.Global);
    const doc = await vscode.workspace.openTextDocument(vscode.Uri.file(file));
    const exercise = async () => {
      const at = doc.positionAt(doc.getText().indexOf('helper()', doc.getText().indexOf('fn main')) + 1);
      const definition = await providers.callDefinitionProvider.provideDefinition(doc, at, token);
      assert.equal(doc.getText(definition.range), 'helper');
      assert.equal(definition.range.start.line, 3);
      const hover = await providers.callSiteHoverProvider.provideHover(doc, at, token);
      assert.ok(hover);
      const expected = new vscode.MarkdownString().appendText('Stable identity: demo.helper\nDirect calls: 2');
      assert.deepEqual(hover.contents.map(item => item.value), [expected.value]);
      assert.equal(doc.getText(hover.range), 'helper');
      assert.equal(hover.contents[0].isTrusted, false);
      assert.equal(await providers.callSiteHoverProvider.provideHover(doc, doc.positionAt(doc.getText().indexOf('helper in comment')), token), undefined);
      const refs = await providers.callReferencesProvider.provideReferences(doc, at, { includeDeclaration: false }, token);
      assert.equal(refs.length, 2); assert.ok(refs.every(ref => doc.getText(ref.range) === 'helper'));
      assert.equal((await providers.callReferencesProvider.provideReferences(doc, at, { includeDeclaration: true }, token)).length, 3);
      assert.equal(await providers.callDefinitionProvider.provideDefinition(doc, doc.positionAt(doc.getText().indexOf('helper in comment')), token), undefined);
      const prepared = await providers.callRenameProvider.prepareRename(doc, at, token);
      assert.equal(prepared.placeholder, 'helper');
      const edits = await providers.callRenameProvider.provideRenameEdits(doc, at, 'compute', token);
      assert.ok(edits); assert.equal(edits.get(doc.uri).length, 3);
      assert.ok((await providers.lensProvider.provideCodeLenses(doc, token)).some(lens => lens.command.title === '@id demo.helper'));
      return edits;
    };
    await exercise(); // Saved route never writes the file.
    await replace(doc, source.replace('// 😀 helper in comment', '// 😀 helper in comment, unsaved'));
    const edits = await exercise();
    assert.equal(fs.readFileSync(file, 'utf8'), source);
    assert.equal(await vscode.workspace.applyEdit(edits), true);
    assert.ok(doc.getText().includes('// 😀 helper in comment, unsaved'));
    assert.ok(doc.getText().includes('fn other(helper: i64) -> i64 { helper }'), 'parameter and local reference must not be renamed');
    assert.equal((doc.getText().match(/compute/g) || []).length, 3);
    assert.equal(fs.readFileSync(file, 'utf8'), source);
    await replace(doc, source + '// unsaved\r\n');
    const cancelled = new vscode.CancellationTokenSource(); cancelled.cancel();
    assert.equal(await providers.callDefinitionProvider.provideDefinition(doc, doc.positionAt(source.lastIndexOf('helper()')), cancelled.token), undefined);
    cancelled.dispose();
    const automatic = path.join(root, 'automatic.spx');
    const autoSource = 'module automatic;\nfn main() -> i64 { 1 }\n';
    fs.writeFileSync(automatic, autoSource);
    const autoDoc = await vscode.workspace.openTextDocument(vscode.Uri.file(automatic));
    assert.equal(await providers.callDefinitionProvider.provideDefinition(autoDoc, autoDoc.positionAt(autoSource.indexOf('main')), token), undefined);
    const generic = path.join(root, 'generic.spx');
    const genericSource = 'module generic;\n@id("generic.id")\nfn identity<T>(value: T) -> T { value }\n@id("app.main")\nfn main() -> i64 { identity<i64>(1) }\n';
    fs.writeFileSync(generic, genericSource);
    const genericDoc = await vscode.workspace.openTextDocument(vscode.Uri.file(generic));
    assert.equal(await providers.callDefinitionProvider.provideDefinition(genericDoc, genericDoc.positionAt(genericSource.lastIndexOf('identity')), token), undefined);
    const project = path.join(root, 'project'); fs.mkdirSync(project);
    fs.writeFileSync(path.join(project, 'semaprax.toml'), '');
    const member = path.join(project, 'main.spx'); fs.writeFileSync(member, source);
    const memberDoc = await vscode.workspace.openTextDocument(vscode.Uri.file(member));
    assert.equal(await providers.callDefinitionProvider.provideDefinition(memberDoc, memberDoc.positionAt(source.lastIndexOf('helper()')), token), undefined);
    const script = '#!/bin/sh\nset +e\n' + quote(compiler) + ' "$@" > ' + quote(output) + '\nstatus=$?\n' +
      ': > ' + quote(ready) + '\nwhile [ ! -f ' + quote(release) + ' ]; do sleep 0.05; done\ncat ' + quote(output) + '\nexit "$status"\n';
    fs.writeFileSync(wrapper, script, { mode: 0o700 });
    await settings.update('compilerPath', wrapper, vscode.ConfigurationTarget.Global);
    const pending = providers.callDefinitionProvider.provideDefinition(doc, doc.positionAt(source.lastIndexOf('helper()')), token);
    await waitFor(ready); await replace(doc, doc.getText() + '// changed\r\n'); fs.writeFileSync(release, 'continue\n');
    assert.equal(await pending, undefined);
    assert.equal(fs.readFileSync(file, 'utf8'), source);
    // Let symbols return immediately and delay only the second, rename response.
    fs.unlinkSync(ready); fs.unlinkSync(release);
    const renameScript = '#!/bin/sh\nif [ "$2" != rename ]; then exec ' + quote(compiler) + ' "$@"; fi\n' + script.slice('#!/bin/sh\n'.length);
    fs.writeFileSync(wrapper, renameScript, { mode: 0o700 });
    const renamePending = providers.callRenameProvider.provideRenameEdits(doc, doc.positionAt(source.lastIndexOf('helper()')), 'compute', token);
    await waitFor(ready); await replace(doc, doc.getText() + '// changed during rename\r\n'); fs.writeFileSync(release, 'continue\n');
    assert.equal(await renamePending, undefined);
    assert.equal(fs.readFileSync(file, 'utf8'), source);
  } finally {
    try { fs.writeFileSync(release, 'continue\n'); } catch {}
    await settings.update('compilerPath', prior, vscode.ConfigurationTarget.Global);
  }
};
