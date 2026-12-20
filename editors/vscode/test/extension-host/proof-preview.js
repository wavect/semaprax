'use strict';
const vscode = require('vscode');
const fs = require('node:fs/promises');
const path = require('node:path');
const assert = require('node:assert/strict');

exports.run = async () => {
  const root = vscode.workspace.workspaceFolders[0].uri.fsPath;
  assert.equal(root, process.env.SPX_PREVIEW_FIXTURE);
  const extension = vscode.extensions.getExtension('wavect.semaprax');
  assert.equal(extension.extensionPath, path.resolve(__dirname, '../..'));
  const progress = stage => fs.appendFile(path.join(root, '..', 'stages'), stage+'\n');
  await progress('activate');
  const api = await extension.activate();
  const reuse = process.env.SPX_PROOF_REUSE === '1';
  const stats = () => api.proofWorkerStats();
  const replies = [];
  let worker;
  assert.equal(stats().active, false);
  await progress('open');
  const file = path.join(root, 'probe.spx');
  const saved = await fs.readFile(file, 'utf8');
  await progress('read');
  const doc = await vscode.workspace.openTextDocument(vscode.Uri.file(file));
  await progress('show');
  if (vscode.window.activeTextEditor?.document !== doc) await vscode.window.showTextDocument(doc, {preview:false});
  assert.equal(doc.getText(), saved);
  assert.ok(!doc.isDirty);
  const wrong = saved.replace('\n    x\n', '\n    0\n');
  const weak = wrong.replace('result == x', 'true');
  assert.notEqual(wrong, saved);
  assert.notEqual(weak, wrong);
  async function preview(next) {
    await progress('edit');
    const range = new vscode.Range(doc.positionAt(0), doc.positionAt(doc.getText().length));
    const edit = new vscode.WorkspaceEdit();
    edit.replace(doc.uri, range, next);
    assert.ok(await vscode.workspace.applyEdit(edit));
    const version = doc.version;
    await progress('command');
    const result = await vscode.commands.executeCommand('semaprax.previewProof');
    await progress('result '+typeof result);
    assert.equal(typeof result, 'string');
    assert.match(result, /"status": "refuted"/);
    assert.ok(doc.isDirty);
    assert.equal(doc.version, version);
    assert.equal(doc.getText(), next);
    assert.equal(await fs.readFile(file, 'utf8'), saved);
    assert.deepEqual(await fs.readdir(root), ['probe.spx']);
    replies.push(require('node:crypto').createHash('sha256').update(result).digest('hex'));
    return result;
  }
  try {
    const first = await preview(wrong);
    assert.match(first, /"lost": 1/);
    assert.match(first, /"contracts": "compatible"/);
    const second = await preview(weak);
    assert.match(second, /"lost": 0/);
    assert.match(second, /"contracts": "breaking"/);
    assert.match(second, /"added_result"/);
    worker = stats();
    assert.equal(worker.active, reuse);
    assert.equal(worker.starts, reuse ? 1 : 0);
    assert.equal(worker.requests, reuse ? 2 : 0);
  } finally {
    await progress('revert');
    assert.equal(vscode.window.activeTextEditor.document, doc);
    await vscode.commands.executeCommand('workbench.action.files.revert');
  }
  await progress('done');
  assert.equal(doc.getText(), saved);
  await vscode.commands.executeCommand('workbench.action.closeActiveEditor');
  const scratch = vscode.workspace.getConfiguration('semaprax').get('proofScratchPath');
  for (let i=0; i<100 && (stats().active || (await fs.readdir(scratch)).length); i++) {
    await new Promise(resolve => setTimeout(resolve, 50));
  }
  assert.equal(stats().active, false);
  assert.deepEqual(await fs.readdir(scratch), []);
  await fs.writeFile(path.join(root, '..', 'result.json'), JSON.stringify({
    reuse, worker, replies, cleaned:true,
    vscode:vscode.version, command:'semaprax.previewProof', unchanged_disk:true, preserved_edits:2,
    body_loss:1, weakened_postcondition:'added_result', authority:'none'
  }), {flag:'wx'});
};
