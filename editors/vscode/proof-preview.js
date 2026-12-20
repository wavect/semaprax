'use strict';
const path = require('node:path');
const editorBuffer = require('./editor-buffer');
const checks = require('./diagnostics');
const { createWorker } = require('./proof-worker');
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
  result.reuse = read('proofReuse');
  if (result.reuse === undefined) result.reuse = false;
  if (typeof result.reuse !== 'boolean') throw new Error('Invalid proof reuse setting');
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
function create(vscode, fs, runProof, worker = createWorker({ trusted: () => vscode.workspace.isTrusted })) {
  let current, owner;
  const output = vscode.window.createOutputChannel('SEMAPRAX Proof Preview');
  function retire() {
    owner = undefined;
    return worker.retire();
  }
  function dispose() {
    current?.controller.abort();
    current = undefined;
    return retire();
  }
  const close = doc => { if (doc === owner || doc === current?.doc) dispose(); };
  const subscriptions = [output,
    vscode.workspace.onDidChangeTextDocument(({document}) => {
      if (!vscode.workspace.isTrusted || current?.doc === document) dispose();
    }),
    vscode.workspace.onDidSaveTextDocument(close),
    vscode.workspace.onDidCloseTextDocument(close),
    vscode.workspace.onDidChangeConfiguration(e => { if (e.affectsConfiguration('semaprax')) dispose(); }),
    vscode.window.onDidChangeActiveTextEditor(editor => {
      if (!vscode.workspace.isTrusted || editor?.document !== (current?.doc || owner)) dispose();
    }),
    { dispose }];
  if (vscode.workspace.onDidGrantWorkspaceTrust) subscriptions.push(vscode.workspace.onDidGrantWorkspaceTrust(dispose));
  async function read(file) {
    const handle = await fs.promises.open(file, fs.constants.O_RDONLY | fs.constants.O_NONBLOCK);
    try {
      const stat = await handle.stat({bigint:true});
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
      const id = s => [s.dev, s.ino, s.size, s.ctimeNs, s.mtimeNs].join('/');
      if (id(stat) !== id(await handle.stat({bigint:true}))) throw new Error('Saved source changed during preview');
      return { bytes:Buffer.concat(chunks, size), disk:id(stat) };
    } finally { await handle.close(); }
  }
  async function preview() {
    const doc = vscode.window.activeTextEditor?.document;
    if (current || owner !== doc) dispose();
    const controller = new AbortController();
    current = { controller, doc };
    try {
      const result = await execute(doc, controller);
      if (!result && current?.controller === controller) retire();
      return result;
    } catch (error) {
      if (current?.controller === controller) retire();
      throw error;
    } finally { if (current?.controller === controller) current = undefined; }
  }
  async function execute(doc, controller) {
    const config = settings(vscode, doc?.uri);
    if (!vscode.workspace.isTrusted || !doc || doc.uri.scheme !== 'file' || !doc.uri.fsPath.endsWith('.spx') || !doc.isDirty) throw new Error('Proof preview requires a trusted workspace and an active unsaved local .spx file');
    const file = doc.uri.fsPath;
    const standalone = () => checks.checkSubject(file, fs.existsSync) === file;
    if (!standalone()) throw new Error('Proof preview requires a standalone .spx file');
    const snapshot = editorBuffer.capture(doc);
    if (!snapshot || snapshot.bytes.length > LIMIT) throw new Error('Editor source exceeds the preview limit or is not valid UTF-8');
    if (!config.reuse && owner) retire();
    const valid = () => {
      try { return current?.controller === controller && !controller.signal.aborted && vscode.workspace.isTrusted && vscode.window.activeTextEditor?.document === doc && editorBuffer.unchanged(snapshot, doc) && standalone() && JSON.stringify(settings(vscode, doc.uri)) === JSON.stringify(config); }
      catch { return false; }
    };
    let watcher;
    try {
      watcher = fs.watch(file, () => controller.abort());
      watcher.on("error", () => controller.abort());
      const { bytes:before, disk } = await read(file);
      if (!valid()) return;
      const request = { ...config, before, after:snapshot.bytes, signal:controller.signal };
      if (config.reuse) owner = doc;
      const report = config.reuse
        ? await worker.run({ ...request, doc, disk, valid })
        : await runProof(request);
      if (!valid()) return;
      const latest = await read(file);
      if (!valid() || disk !== latest.disk || !before.equals(latest.bytes)) return;
      const text = render(report);
      output.clear(); output.append(text); output.show(true);
      return text;
    } catch (error) {
      if (!valid()) return;
      throw error;
    } finally { watcher?.close(); }
  }
  return { preview, subscriptions, dispose, stats:worker.stats };
}
module.exports = { create, settings, render, LIMIT };
