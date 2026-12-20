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
  throw new Error('query did not complete its original read');
}
exports.run = async function () {
  const compiler = process.env.SPX;
  assert.ok(compiler && path.isAbsolute(compiler) && fs.existsSync(compiler));
  assert.equal(vscode.workspace.isTrusted, true);
  const extension = vscode.extensions.getExtension('wavect.semaprax');
  assert.ok(extension);
  const api = await extension.activate();
  assert.ok(api?.checks?.outlineProvider && api?.checks?.declarationHoverProvider, 'extension must run in test mode');
  const settings = vscode.workspace.getConfiguration('semaprax');
  const previous = settings.inspect('compilerPath')?.globalValue;
  const work = fs.mkdtempSync(path.join(require('node:os').tmpdir(), 'outline-host-'));
  const root = path.join(work, 'outline-project');
  const file = path.join(work, 'outline-probe.spx');
  const wrapper = path.join(work, 'outline-delayed-compiler');
  const capture = path.join(work, 'outline-response.json');
  const ready = path.join(work, 'outline-ready');
  const release = path.join(work, 'outline-release');
  const source = 'module outline;\n// 😀 utf16\n@id("outline.first")\nfn first() -> i64 { 7 }\n@id("app.main")\nfn main() -> i64 { 8 }\n';
  try {
    fs.writeFileSync(file, source);
    await settings.update('compilerPath', compiler, vscode.ConfigurationTarget.Global);
    const doc = await vscode.workspace.openTextDocument(vscode.Uri.file(file));
    const outline = await api.checks.outlineProvider.provideDocumentSymbols(doc, new vscode.CancellationTokenSource().token);
    assert.deepEqual(outline.map(item => item.name), ['first', 'main']);
    assert.deepEqual(outline.map(item => item.detail), ['outline.first', 'app.main']);
    for (const symbol of outline) assert.equal(doc.getText(symbol.selectionRange), symbol.name);
    const point = doc.positionAt(source.indexOf('first()') + 1);
    const hover = await api.checks.declarationHoverProvider.provideHover(doc, point, new vscode.CancellationTokenSource().token);
    assert.ok(hover && hover.contents.some(value => String(value.value || value).includes('outline.first')));
    assert.equal(hover.contents[0].isTrusted, false);
    assert.equal(doc.getText(hover.range), 'first');
    const noHover = await api.checks.declarationHoverProvider.provideHover(doc, doc.positionAt(source.indexOf('7')), new vscode.CancellationTokenSource().token);
    assert.equal(noHover, undefined);
    const cancelled = new vscode.CancellationTokenSource(); cancelled.cancel();
    assert.deepEqual(await api.checks.outlineProvider.provideDocumentSymbols(doc, cancelled.token), []);
    assert.equal(await api.checks.declarationHoverProvider.provideHover(doc, point, cancelled.token), undefined);

    const repo = path.resolve(__dirname, '../../../..');
    const example = path.join(repo, 'examples/calculator-project');
    fs.mkdirSync(path.join(root, 'src'), { recursive: true });
    for (const item of ['semaprax.toml', 'src/app.spx', 'src/core.spx', 'src/tests.spx']) fs.copyFileSync(path.join(example,item), path.join(root,item));
    const core = path.join(root, 'src/core.spx');
    const coreDoc = await vscode.workspace.openTextDocument(vscode.Uri.file(core));
    const projectSymbols = await api.checks.outlineProvider.provideDocumentSymbols(coreDoc, new vscode.CancellationTokenSource().token);
    assert.ok(projectSymbols.length > 0);
    for (const symbol of projectSymbols) assert.equal(coreDoc.getText(symbol.selectionRange), symbol.name);
    assert.ok(projectSymbols.every(symbol => symbol.detail.startsWith('calculator.')));
    const app = path.join(root, 'src/app.spx'), appBytes = fs.readFileSync(app);
    const editor = await vscode.window.showTextDocument(coreDoc);
    const pointBefore = new vscode.Position(0, 0);
    editor.selection = new vscode.Selection(pointBefore, pointBefore);
    await assert.rejects(api.checks.goToDeclaration(async items => {
      fs.appendFileSync(app, '\n// changed while picker was open\n');
      return items[0];
    }), /changed/);
    assert.ok(editor.selection.isEmpty, 'changed Project inputs refuse stale picker reveal');
    fs.writeFileSync(app, appBytes);

    const script = '#!/bin/sh\nset +e\n' + quote(compiler) + ' "$@" > ' + quote(capture) + '\nstatus=$?\n' +
      ': > ' + quote(ready) + '\nwhile [ ! -f ' + quote(release) + ' ]; do sleep 0.05; done\n' +
      'cat ' + quote(capture) + '\nexit "$status"\n';
    fs.writeFileSync(wrapper, script, { mode: 0o700 });
    await settings.update('compilerPath', wrapper, vscode.ConfigurationTarget.Global);
    const pendingOther = api.checks.outlineProvider.provideDocumentSymbols(coreDoc, new vscode.CancellationTokenSource().token);
    await waitFor(ready);
    assert.ok(fs.statSync(capture).size > 0);
    fs.appendFileSync(app, '\n// another Project input changed\n');
    fs.writeFileSync(release, 'continue\n');
    assert.deepEqual(await pendingOther, [], 'another changed Project input suppresses stale symbols');
    fs.writeFileSync(app, appBytes); fs.unlinkSync(ready); fs.unlinkSync(release);
    const pending = api.checks.outlineProvider.provideDocumentSymbols(coreDoc, new vscode.CancellationTokenSource().token);
    await waitFor(ready);
    fs.appendFileSync(core, '\n// changed externally while query was pending\n');
    fs.writeFileSync(release, 'continue\n');
    assert.deepEqual(await pending, [], 'a changed Project document cannot receive stale symbols');
  } finally {
    try { fs.writeFileSync(release, 'continue\n'); } catch {}
    await settings.update('compilerPath', previous, vscode.ConfigurationTarget.Global);
    fs.rmSync(work, { recursive: true, force: true });
  }
};
