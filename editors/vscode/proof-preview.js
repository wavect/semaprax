'use strict';
const path = require('node:path');
const editorBuffer = require('./editor-buffer');
const checks = require('./diagnostics');
const LIMIT = 1024 * 1024;
const profiles = new Set(['body', 'calls', 'induction', 'templates']);

function settings(vscode, uri) {
  const config = vscode.workspace.getConfiguration('semaprax', uri);
  const read = key => {
    const item = config.inspect(key);
    if (!item || ['workspaceValue', 'workspaceFolderValue', 'defaultLanguageValue', 'globalLanguageValue', 'workspaceLanguageValue', 'workspaceFolderLanguageValue'].some(field => item[field] !== undefined)) throw new Error(`Workspace or language override is not permitted for ${key}`);
    return item.globalValue === undefined ? item.defaultValue : item.globalValue;
  };
  const result = { compiler: read('compilerPath'), python: read('proofPythonPath'), driver: read('proofDriverPath'), scratch: read('proofScratchPath'), profile: read('proofProfile') };
  for (const key of ['compiler', 'python', 'driver', 'scratch']) {
    const value = result[key];
    if (typeof value !== 'string' || !path.isAbsolute(value) || /[\u0000-\u001f\u007f]/.test(value)) throw new Error(`Configure an absolute trusted ${key} path for proof preview`);
  }
  if (!profiles.has(result.profile)) throw new Error('Invalid proof preview profile');
  return result;
}
function render(report) {
  // Quote report-controlled strings so control characters cannot affect the output channel.
  const quote = text => text.replace(/[\u007f-\u009f\u2028-\u202e\u2066-\u2069]/g, c => '\\u' + c.charCodeAt(0).toString(16).padStart(4,'0'));
  const q = value => quote(JSON.stringify(value));
  const lines = [
    'SEMAPRAX proof preview (read-only; no source authority)',
    `Decision: ${q(report.status)}; profile: ${q(report.profile)}`,
    `Proofs: before ${q(report.proofs[0])}; after ${q(report.proofs[1])}`,
    `Contracts: ${q(report.contracts)}; lost: ${report.counts.lost || 0}; recovered: ${report.counts.recovered || 0}`
  ];
  for (const [id, breaks, incomplete] of report.findings || []) {
    lines.push(`Finding ${q(id)}: breaks ${q(breaks)}; incomplete ${q(incomplete)}`);
  }
  for (const [kind, owner, phase, before, after] of report.changes || []) {
    lines.push(`Change ${q(kind)}: owner ${q(owner)}; phase ${q(phase)}; before ${q(before)}; after ${q(after)}`);
  }
  if (report.incomplete?.length) lines.push(`Incomplete: ${q(report.incomplete)}`);
  lines.push('Compact report', quote(JSON.stringify(report, null, 2)), '');
  const text = lines.join('\n');
  if (Buffer.byteLength(text) > 1024 * 1024) throw new Error('Proof preview report exceeds the display limit');
  return text;
}
function create(vscode, fs, runProof) {
  let current;
  const output = vscode.window.createOutputChannel('SEMAPRAX Proof Preview');
  const cancel = () => { if (current) { current.controller.abort(); current = undefined; } };
  const cancelDocument = doc => { if (current?.doc === doc) cancel(); };
  const subscriptions = [output,
    vscode.workspace.onDidChangeTextDocument(event => cancelDocument(event.document)),
    vscode.workspace.onDidSaveTextDocument(cancelDocument),
    vscode.workspace.onDidCloseTextDocument(cancelDocument),
    vscode.workspace.onDidChangeConfiguration(e => { if (e.affectsConfiguration('semaprax')) cancel(); }),
    vscode.window.onDidChangeActiveTextEditor(editor => { if (current && editor?.document !== current.doc) cancel(); }),
    { dispose: cancel }];
  async function read(file) {
    const handle = await fs.promises.open(file, fs.constants.O_RDONLY | fs.constants.O_NONBLOCK);
    try {
      const stat = await handle.stat();
      if (!stat.isFile() || stat.size > LIMIT) throw new Error('Saved source exceeds the preview limit or is not a regular file');
      const chunks = []; let size = 0;
      for (;;) {
        const chunk = Buffer.alloc(Math.min(65536, LIMIT + 1 - size));
        const { bytesRead } = await handle.read(chunk, 0, chunk.length, null);
        if (!bytesRead) break;
        size += bytesRead;
        if (size > LIMIT) throw new Error('Saved source exceeds the preview limit');
        chunks.push(chunk.subarray(0, bytesRead));
      }
      return Buffer.concat(chunks, size);
    } finally { await handle.close(); }
  }
  async function preview() {
    cancel();
    const controller = new AbortController();
    const doc = vscode.window.activeTextEditor?.document;
    const config = settings(vscode, doc?.uri);
    if (!vscode.workspace.isTrusted || !doc || doc.uri.scheme !== 'file' || !doc.uri.fsPath.endsWith('.spx') || !doc.isDirty) throw new Error('Proof preview requires a trusted workspace and an active unsaved local .spx file');
    const file = doc.uri.fsPath;
    const standalone = () => checks.checkSubject(file, fs.existsSync) === file;
    if (!standalone()) throw new Error('Proof preview requires a standalone .spx file');
    const snapshot = editorBuffer.capture(doc);
    if (!snapshot || snapshot.bytes.length > LIMIT) throw new Error('Editor source exceeds the preview limit or is not valid UTF-8');
    current = { controller, doc };
    const valid = () => {
      try { return current?.controller === controller && !controller.signal.aborted && vscode.workspace.isTrusted && vscode.window.activeTextEditor?.document === doc && editorBuffer.unchanged(snapshot, doc) && standalone() && JSON.stringify(settings(vscode, doc.uri)) === JSON.stringify(config); }
      catch { return false; }
    };
    let watcher;
    try {
      watcher = fs.watch(file, () => controller.abort());
      watcher.on("error", () => controller.abort());
      const before = await read(file);
      if (!valid()) return;
      const report = await runProof({ ...config, before, after: snapshot.bytes, signal: controller.signal });
      if (!valid()) return;
      const latest = await read(file);
      if (!valid() || !before.equals(latest)) return;
      const text = render(report);
      output.clear(); output.append(text); output.show(true);
      return text;
    } catch (error) {
      if (!valid()) return;
      throw error;
    } finally { watcher?.close(); if (current?.controller === controller) current = undefined; }
  }
  return { preview, subscriptions };
}
module.exports = { create, settings, render, LIMIT };
