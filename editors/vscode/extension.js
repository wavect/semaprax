'use strict';
const vscode = require('vscode');
const path = require('node:path');
const { spawn } = require('node:child_process');
const crypto = require('node:crypto');
const fs = require('node:fs');
const os = require('node:os');
const { McpClient, parse, digest, invalidates } = require('./protocol');
const { fetchReview } = require('./review');
const { HoleDraft } = require('./holes');
const { Repairs, validateCandidateHandle } = require('./repairs');
const { CandidateTestTask, METHODS: TEST_TASK_METHODS } = require('./tasks');
const checks = require('./diagnostics');
const navigation = require('./navigation');
const formatting = require('./format');
const editorBuffer = require('./editor-buffer');
const proofPreview = require('./proof-preview');
const liveDiagnostics = require('./live-diagnostics');
const semanticSites = require('./semantic-sites');
const checkedFixes = require('./checked-fixes');
const projectSnapshot = require('./project-snapshot');
const { SourceIndex } = require('./positions');
const { openExplorer, stableId } = require('./explorer');
const { revealCurrentSource } = require('./explorer-reveal');
const tokenReport = require('./token-report');
const harness = require('./harness');
const { HotReload } = require('./hot-reload');
const { activateCompilerSetup } = require('./compiler-ui');
const { ContentStore, REVIEW_LIMITS, TOKEN_REPORT_LIMITS } = require('./virtual-documents');
// Grace before a closed view's content is released; a reopen of the same URI
// (a language change) within it cancels the release.
const VIEW_RELEASE_GRACE_MS = 50;
const pendingViewRelease = new Map();
let stopActive = () => {};
// Check-on-save: run the user-selected compiler's read-only `check --json` on
// the saved file's project and publish the result as editor diagnostics. It
// starts no session, writes no file and never discovers a binary; an empty
// `semaprax.compilerPath` disables it entirely.
function activateChecks(context, testMode, onCompilerUnusable = () => {}) {
  const collection = vscode.languages.createDiagnosticCollection('semaprax');
  const output = vscode.window.createOutputChannel('SEMAPRAX Check');
  const ledger = new checks.DiagnosticLedger();
  const running = new Map();
  const severity = { error: vscode.DiagnosticSeverity.Error, warning: vscode.DiagnosticSeverity.Warning };
  const machineSetting = key => {
    const inspected = vscode.workspace.getConfiguration('semaprax').inspect(key);
    if (!inspected || inspected.workspaceValue !== undefined || inspected.workspaceFolderValue !== undefined) return undefined;
    return inspected.globalValue;
  };
  const compiler = () => {
    const value = machineSetting('compilerPath');
    return typeof value === 'string' && path.isAbsolute(value) && !/[\u0000-\u001f\u007f]/.test(value) ? value : undefined;
  };
  const enabled = () => machineSetting('checkOnSave') !== false;
  const editingEnabled = () => machineSetting('checkWhileEditing') === true;
  const isSource = doc => doc.uri.scheme === 'file' && (doc.uri.fsPath.endsWith('.spx') || path.basename(doc.uri.fsPath) === checks.MANIFEST);
  const exists = candidate => { try { return fs.statSync(candidate).isFile(); } catch { return false; } };
  // The saved bytes of one file, indexed for byte-offset to UTF-16 position
  // mapping, or null when they cannot be read. Never a buffer's text: the
  // compiler answered for saved source and its offsets mean nothing else.
  const savedIndex = file => { try { return new SourceIndex(fs.readFileSync(file)); } catch { return null; } };
  const openDocument = file => vscode.workspace.textDocuments.find(doc => doc.uri.scheme === 'file' && doc.uri.fsPath === file);
  // Project members and overlapping diagnostics use open-document versions.
  // The standalone subject also gets a saved-byte check around the child run.
  const unchangedSince = (file, versions) => {
    const doc = openDocument(file);
    if (!doc) return true;
    return !doc.isDirty && (!versions.has(file) || versions.get(file) === doc.version);
  };
  const sourceVersions = () => new Map(vscode.workspace.textDocuments
    .filter(doc => doc.uri.scheme === 'file' && isSource(doc))
    .map(doc => [doc.uri.fsPath, doc.version]));
  async function check(subject, binary) {
    running.get(subject)?.kill();
    running.delete(subject);
    let own;
    const standalone = path.basename(subject) !== checks.MANIFEST;
    const snapshot = standalone ? checks.beginStandalone(fs, subject, openDocument(subject)) : null;
    if (standalone && !snapshot) {
      const failure = 'Could not capture the clean saved source for this standalone check';
      output.appendLine(`${subject}: ${failure}`);
      return { failure, retained: ledger.subjects().includes(subject) };
    }
    const versions = sourceVersions();
    const result = await checks.runCheck(spawn, binary, subject, { onChild: child => { own = child; running.set(subject, child); } });
    // A binary that cannot start (moved or removed) is surfaced by the status item, never by a prompt per save.
    if (result.error) onCompilerUnusable();
    if (running.get(subject) !== own) return { ...result, failure: 'superseded by a newer check of the same subject' };
    running.delete(subject);
    // A run the adapter cannot believe leaves the ledger exactly as it was:
    // whatever the last trustworthy check published stays visible, and the
    // reason is reported instead of an invented clean result.
    const outcome = checks.checkOutcome(result, binary);
    if (outcome.failure) {
      output.appendLine(`${subject}: ${outcome.failure}`);
      if (result.stderr) output.appendLine(result.stderr.trimEnd());
      return { ...result, failure: outcome.failure, retained: ledger.subjects().includes(subject) };
    }
    // For a standalone source, positions are decoded against the bytes read
    // before launching the compiler. Other subjects can still contribute
    // their own diagnostics to the same file through the shared ledger.
    if (standalone && outcome.verified && (!outcome.verified.path || path.resolve(path.dirname(subject), outcome.verified.path) !== path.resolve(subject))) {
      const failure = 'The verified record did not identify this standalone source';
      output.appendLine(`${subject}: ${failure}`);
      return { ...result, failure, retained: ledger.subjects().includes(subject) };
    }
    let standaloneIndex;
    const indexForCheck = file => {
      if (!standalone || path.resolve(file) !== path.resolve(subject)) return savedIndex(file);
      standaloneIndex ??= new SourceIndex(snapshot.bytes);
      return standaloneIndex;
    };
    const records = checks.toDiagnosticRecords(outcome.diagnostics, subject, path.dirname(subject), indexForCheck);
    // Byte offsets belong to the source the compiler read. A file the editor
    // has since changed would receive stale positions, so the run is reported
    // as failed and the previous diagnostics are retained instead. Clearing is
    // also publication, so the subject and previously owned paths participate
    // even when the new result is empty.
    const stalenessCandidates = new Set(records.map(record => record.path));
    stalenessCandidates.add(subject);
    for (const file of ledger.paths(subject)) stalenessCandidates.add(file);
    // A subject the routing no longer supports (a standalone file a project
    // now owns, or a project whose manifest is gone) is retired with this
    // publication; its files are republished from their remaining owners.
    const retire = checks.obsoleteSubjects(ledger.subjects(), subject, exists);
    for (const owner of retire) for (const file of ledger.paths(owner)) stalenessCandidates.add(file);
    // For a project subject, any open project member edited during the check
    // must also prevent a stale clear; otherwise a member absent from the new
    // empty list would lose its previous diagnostics.
    const isProjectSubject = path.basename(subject) === checks.MANIFEST;
    if (isProjectSubject) {
      const root = path.dirname(subject);
      for (const file of versions.keys()) {
        if (file === subject || file.startsWith(root + path.sep)) stalenessCandidates.add(file);
      }
    }
    if (standalone && !checks.standaloneUnchanged(fs, subject, snapshot, openDocument(subject))) {
      const failure = 'The standalone source changed or could not be read while the check ran';
      output.appendLine(`${subject}: ${failure}`);
      return { ...result, failure, retained: ledger.subjects().includes(subject) };
    }
    const changed = [...stalenessCandidates].filter(file => !unchangedSince(file, versions)).sort();
    if (changed.length) {
      const reason = `${path.basename(changed[0])} changed while the check ran; its positions were not published`;
      output.appendLine(`${subject}: ${reason}`);
      return { ...result, failure: reason, retained: ledger.subjects().includes(subject) };
    }
    const update = ledger.apply(subject, records, { retire });
    for (const file of update.clear) collection.delete(vscode.Uri.file(file));
    for (const [file, rows] of update.set) {
      collection.set(vscode.Uri.file(file), rows.map(row => {
        const range = new vscode.Range(row.range.startLine, row.range.startColumn, row.range.endLine, row.range.endColumn);
        const diagnostic = new vscode.Diagnostic(range, row.message, severity[row.severity]);
        diagnostic.source = 'semaprax'; diagnostic.code = row.code;
        return diagnostic;
      }));
    }
    return { ...result, records };
  }
  const onSave = doc => {
    const binary = compiler();
    if (!binary || !enabled() || !vscode.workspace.isTrusted || !isSource(doc)) return;
    void check(checks.checkSubject(doc.uri.fsPath, exists), binary);
  };
  async function checkProject() {
    const binary = compiler();
    if (!binary) throw new Error('Run SEMAPRAX: Configure Compiler (or set the user setting semaprax.compilerPath to the absolute path of a semaprax binary) to check a project');
    if (!vscode.workspace.isTrusted) throw new Error('A trusted workspace is required');
    const doc = vscode.window.activeTextEditor?.document;
    let subject;
    if (doc && isSource(doc)) subject = checks.checkSubject(doc.uri.fsPath, exists);
    else if (vscode.workspace.workspaceFolders?.length) subject = path.join(vscode.workspace.workspaceFolders[0].uri.fsPath, checks.MANIFEST);
    else throw new Error('Open a .spx file or a folder containing semaprax.toml first');
    const result = await check(subject, binary);
    if (result.failure) throw new Error(result.retained ? `${result.failure}; the diagnostics shown for ${path.basename(subject)} are the previous check's and may be stale` : result.failure);
    const count = result.records.length;
    void vscode.window.showInformationMessage(count ? `SEMAPRAX check of ${path.basename(subject)}: ${count} diagnostic${count === 1 ? '' : 's'}` : `SEMAPRAX check of ${path.basename(subject)}: no diagnostics`);
    return result.records;
  }
  // Navigation by meaning: read-only `query <file> --json` and `doc <file>`
  // runs of the same user-selected binary over the saved active file. Nothing
  // here starts a session, writes a file, or reads workspace settings.
  const requireCompiler = purpose => {
    const binary = compiler();
    if (!binary) throw new Error(`Run SEMAPRAX: Configure Compiler (or set the user setting semaprax.compilerPath to the absolute path of a semaprax binary) to ${purpose}`);
    if (!vscode.workspace.isTrusted) throw new Error('A trusted workspace is required');
    return binary;
  };
  const activeSource = () => {
    const doc = vscode.window.activeTextEditor?.document;
    if (!doc || doc.uri.scheme !== 'file' || !doc.uri.fsPath.endsWith('.spx')) throw new Error('Open a saved .spx file first');
    if (doc.isDirty) throw new Error('Save the file first; navigation reads saved source');
    return doc;
  };
  async function runNavigation(binary, args, file, signal) {
    const result = await navigation.runCommand(spawn, binary, args, path.dirname(file), { signal });
    const reason = navigation.failureReason(result, binary);
    if (reason) {
      output.appendLine(`${file}: ${reason}`);
      if (result.stderr) output.appendLine(result.stderr.trimEnd());
      const error = new Error(result.stderr.trim() ? `${reason}\n${result.stderr.trim().slice(0, 2048)}` : reason);
      // The child ran but its output could not be admitted: whatever it did
      // may have completed, so a mutation-bearing caller must not repeat it.
      error.unreadableOutput = Boolean(result.invalidUtf8 || result.truncated || result.timedOut);
      throw error;
    }
    return result.stdout;
  }
  const selectedRustIndex = () => {
    const value = machineSetting('rustIndexPath');
    return typeof value === 'string' && path.isAbsolute(value) && !/[\u0000-\u001f\u007f]/.test(value) ? value : undefined;
  };
  const rustPathAt = (doc, position) => {
    const line = doc.lineAt(position.line).text;
    return [...line.matchAll(/(?:[A-Za-z_][A-Za-z0-9_]*::)+[A-Za-z_][A-Za-z0-9_]*/g)]
      .find(hit => hit.index <= position.character && position.character < hit.index + hit[0].length);
  };
  async function rustCandidates(doc, prefix) {
    const binary = compiler(), indexFile = selectedRustIndex();
    if (!binary || !indexFile || !vscode.workspace.isTrusted || doc.uri.scheme !== 'file' || !doc.uri.fsPath.endsWith('.spx')) return;
    const snapshot = navigation.captureRustInputs(fs, doc.uri.fsPath, doc, indexFile);
    if (!snapshot) return;
    let stdout;
    try { stdout = await runNavigation(binary, navigation.rustCandidateArguments(doc.uri.fsPath, prefix, indexFile), doc.uri.fsPath); }
    catch { return; }
    if (binary !== compiler() || !navigation.rustInputsUnchanged(fs, doc.uri.fsPath, snapshot, openDocument(doc.uri.fsPath), selectedRustIndex())) return;
    return navigation.parseRustCandidates(stdout, prefix);
  }
  async function rustImportHover(doc, position) {
    if (!vscode.workspace.isTrusted || doc.uri.scheme !== 'file' || !doc.uri.fsPath.endsWith('.spx') || doc.isDirty) return;
    const binary = compiler();
    if (!binary) return;
    const match = rustPathAt(doc, position);
    if (!match || match[0].length > 512) return;
    const rustPath = match[0];
    const indexFile = selectedRustIndex();
    const snapshot = navigation.captureRustInputs(fs, doc.uri.fsPath, doc, indexFile);
    if (!snapshot) return;
    let stdout;
    try {
      stdout = await runNavigation(binary, navigation.rustImportContextArguments(doc.uri.fsPath, rustPath, indexFile), doc.uri.fsPath);
    } catch { return; }
    if (binary !== compiler() || !navigation.rustInputsUnchanged(fs, doc.uri.fsPath, snapshot, openDocument(doc.uri.fsPath), selectedRustIndex())) return;
    const value = navigation.parseRustImportContext(stdout, rustPath);
    if (!value) return;
    const selected = value.selected_import;
    const markdown = new vscode.MarkdownString();
    markdown.isTrusted = false;
    markdown.appendText(`${selected.path}\n`);
    if (value.index.status === 'index_unprepared') {
      markdown.appendText('Prepared Rust API index required to show the compiler-resolved signature.');
    } else {
      markdown.appendCodeblock(selected.signature, 'rust');
      markdown.appendText(`Crate: ${value.package.name} ${value.package.version} (Cargo alias ${value.package.cargo_alias})\n`);
      markdown.appendText(`Receiver: ${selected.ownership}; index support: ${selected.support}${selected.reason ? ` (${selected.reason})` : ''}\n`);
      if (selected.docs) markdown.appendText(String(selected.docs).slice(0, 1024));
    }
    return new vscode.Hover(markdown, new vscode.Range(position.line, match.index, position.line, match.index + rustPath.length));
  }
  const rustCompletionProvider = {
    async provideCompletionItems(doc, position) {
      const before = doc.lineAt(position.line).text.slice(0, position.character);
      const match = before.match(/\bfrom\s+"([A-Za-z_][A-Za-z0-9_:]*)$/);
      if (!match) return [];
      const prefix = match[1], candidates = await rustCandidates(doc, prefix);
      if (!candidates) return [];
      const range = new vscode.Range(position.line, position.character - prefix.length, position.line, position.character);
      return candidates.items.filter(item => item.support === 'supported').map(item => {
        const result = new vscode.CompletionItem(item.path, item.kind === 'function' ? vscode.CompletionItemKind.Function : vscode.CompletionItemKind.Method);
        result.detail = item.signature;
        result.insertText = item.path;
        result.range = range;
        return result;
      });
    }
  };
  const rustDefinitionProvider = {
    async provideDefinition(doc, position) {
      if (doc.isDirty || !vscode.workspace.isTrusted) return;
      const match = rustPathAt(doc, position);
      if (!match) return;
      const binary = compiler(), indexFile = selectedRustIndex();
      if (!binary) return;
      const snapshot = navigation.captureRustInputs(fs, doc.uri.fsPath, doc, indexFile);
      if (!snapshot) return;
      let stdout;
      try { stdout = await runNavigation(binary, navigation.rustImportContextArguments(doc.uri.fsPath, match[0], indexFile), doc.uri.fsPath); }
      catch { return; }
      if (binary !== compiler() || !navigation.rustInputsUnchanged(fs, doc.uri.fsPath, snapshot, openDocument(doc.uri.fsPath), selectedRustIndex())) return;
      const value = navigation.parseRustImportContext(stdout, match[0]);
      const location = value?.selected_import?.location;
      const index = new SourceIndex(snapshot.source.bytes);
      const mapped = location && index.range(location.start, location.end);
      if (!mapped) return;
      return new vscode.Location(doc.uri, new vscode.Range(mapped.startLine, mapped.startColumn, mapped.endLine, mapped.endColumn));
    }
  };
  const rustImportFixProvider = {
    async provideCodeActions(doc, range, codeActionContext) {
      if (doc.isDirty || !codeActionContext.diagnostics.some(row => String(row.code) === 'SPX-B141')) return [];
      const line = doc.lineAt(range.start.line).text;
      const match = /\bfrom\s+"((?:[A-Za-z_][A-Za-z0-9_]*::)+[A-Za-z_][A-Za-z0-9_]*)"/.exec(line);
      if (!match) return [];
      const indexFile = selectedRustIndex(), binary = compiler();
      if (!binary || !indexFile) return [];
      const snapshot = navigation.captureRustInputs(fs, doc.uri.fsPath, doc, indexFile);
      if (!snapshot) return [];
      const full = match[1], split = full.lastIndexOf('::');
      const prefix = full.slice(0, split + 2), candidates = await rustCandidates(doc, prefix);
      if (!candidates || binary !== compiler() || !navigation.rustInputsUnchanged(fs, doc.uri.fsPath, snapshot, openDocument(doc.uri.fsPath), selectedRustIndex())) return [];
      const start = match.index + match[0].indexOf(full);
      const replace = new vscode.Range(range.start.line, start, range.start.line, start + full.length);
      return candidates.items.filter(item => item.support === 'supported' && item.path !== full).slice(0, 5).map(item => {
        const action = new vscode.CodeAction(`Use Rust API ${item.path}`, vscode.CodeActionKind.QuickFix);
        action.diagnostics = codeActionContext.diagnostics.filter(row => String(row.code) === 'SPX-B141');
        action.edit = new vscode.WorkspaceEdit();
        action.edit.replace(doc.uri, replace, item.path);
        return action;
      });
    }
  };
  // The subject a read-only navigation query answers for, resolved exactly as
  // check-on-save resolves a saved file: the project manifest that owns it, or
  // the file alone. A module with `use` imports has no standalone meaning —
  // the compiler answers `SPX-G172` for it — so its declarations, callers and
  // lenses are only ever read from its project.
  const navigationSubject = doc => {
    const file = doc.uri.fsPath, subject = checks.checkSubject(file, exists);
    return subject === file
      ? { project: false, file, subject, root: path.dirname(file) }
      : { project: true, file, subject, root: path.dirname(subject) };
  };
  // One bounded query for a saved document, carrying the subject it answered
  // for and the `SourceIndex` of the exact saved bytes each match's byte
  // offsets belong to. A document the editor changed while the compiler ran is
  // refused rather than mapped against offsets that no longer describe it.
  // Destination files are also snapshotted before the query and validated
  // after, so a saved-source location is never revealed in a dirty or changed
  // destination buffer.
  async function queryDeclarations(binary, doc, filters, signal) {
    const subject = navigationSubject(doc), version = doc.version;
    const projectState = subject.project ? projectSnapshot.capture(fs, subject.subject, openDocument) : null;
    if (subject.project && (!projectState || !projectState.entries.has(subject.file))) throw new Error('Cannot capture the complete saved Project inputs');
    const sourceSnapshot = navigation.captureSource(fs, subject.file, doc);
    if (!sourceSnapshot || (projectState && !projectSnapshot.matches(projectState, subject.file, sourceSnapshot.bytes))) throw new Error('Cannot capture the clean saved source for navigation');
    const snapshotVersions = new Map(vscode.workspace.textDocuments
      .filter(d => d.uri.scheme === 'file')
      .map(d => [d.uri.fsPath, d.version]));
    const stdout = await runNavigation(binary, navigation.queryArguments(subject.subject, filters, projectState?.strictSelection.present), subject.subject, signal);
    const parsed = subject.project ? navigation.parseProjectQueryResult(stdout, subject.root) : navigation.parseQueryResult(stdout);
    // A result with any malformed or out-of-root row is rejected whole; it is
    // an invalid answer, never an empty one.
    if (!parsed) throw new Error(`The compiler returned an invalid ${subject.project ? 'project ' : ''}query result; nothing is reported from it`);
    if (subject.project && !projectSnapshot.unchanged(fs, projectState, openDocument)) throw new Error('Project inputs changed while the compiler ran');
    if (doc.isDirty || doc.version !== version) throw new Error('The document changed while the compiler ran; save it and repeat the command');
    if (!navigation.sourceUnchanged(fs, subject.file, sourceSnapshot, openDocument(subject.file))) throw new Error('The saved source changed while the compiler ran');
    // Validate that any destination that was open at query start is still at
    // the same saved snapshot; a dirty or version-changed destination would
    // receive stale byte offsets.
    if (parsed.matches) {
      for (const match of parsed.matches) {
        const file = match.file || subject.file;
        const open = openDocument(file);
        if (!open) continue;
        const snap = snapshotVersions.get(file);
        if (snap !== undefined && (open.isDirty || open.version !== snap)) {
          throw new Error(`The destination ${path.basename(file)} changed while the compiler ran; save it and repeat the command`);
        }
        if (open.isDirty) throw new Error(`The destination ${path.basename(file)} has unsaved changes; save it and repeat the command`);
      }
    }
    const snapshots = new Map();
    snapshots.set(subject.file, sourceSnapshot);
    for (const match of parsed.matches || []) {
      const file = match.file || subject.file;
      if (projectState && !projectState.entries.has(file)) throw new Error('Project result refers to an uncaptured source');
      if (!snapshots.has(file)) {
        const snapshot = navigation.captureSource(fs, file, openDocument(file));
        if (!snapshot || (projectState && !projectSnapshot.matches(projectState, file, snapshot.bytes))) throw new Error(`Cannot capture the saved destination ${path.basename(file)}`);
        snapshots.set(file, snapshot);
      }
    }
    if (projectState && !projectSnapshot.unchanged(fs, projectState, openDocument)) throw new Error('Project inputs changed while capturing destinations');
    const indexes = new Map();
    const sources = match => {
      const file = match.file || subject.file, snapshot = snapshots.get(file);
      if (!snapshot) return null;
      if (!indexes.has(file)) indexes.set(file, new SourceIndex(snapshot.bytes));
      return indexes.get(file);
    };
    return { ...parsed, subject, sources, snapshotVersions, snapshots, projectState };
  }
  function requireCurrent(result, file) {
    if (result.projectState && !projectSnapshot.unchanged(fs, result.projectState, openDocument)) throw new Error('Project inputs changed while the command was pending');
    if (!navigation.sourceUnchanged(fs, file, result.snapshots.get(file), openDocument(file))) {
      throw new Error(`The destination ${path.basename(file)} changed while the command was pending`);
    }
  }
  async function reveal(file, range, result) {
    const snapshot = result.snapshots.get(file);
    if (!snapshot) throw new Error('The destination was not captured');
    await navigation.revealSnapshot(vscode, fs, file, range, snapshot,
      () => !result.projectState || projectSnapshot.unchanged(fs, result.projectState, openDocument));
  }
  async function goToDeclaration(pick) {
    const binary = requireCompiler('navigate by stable identity');
    const candidate = vscode.window.activeTextEditor?.document;
    if (candidate?.isDirty) {
      if (candidate.uri.scheme !== 'file' || !candidate.uri.fsPath.endsWith('.spx') || navigationSubject(candidate).project) throw new Error('Unsaved navigation requires a standalone SEMAPRAX file.');
      const snapshot = editorBuffer.capture(candidate), file = candidate.uri.fsPath;
      if (!snapshot) return;
      const current = () => vscode.workspace.isTrusted && binary === compiler() && vscode.window.activeTextEditor?.document === candidate && !navigationSubject(candidate).project && editorBuffer.unchanged(snapshot, openDocument(file));
      const rows = await semanticRows(candidate, undefined, 'goto');
      if (!rows || !current()) return;
      const items = rows.map(row => ({ label: row.name, description: `${row.kind} · ${row.id}`, detail: navigation.header(row.signature), id: row.id, range: row.range }));
      if (!items.length) { void vscode.window.showInformationMessage('SEMAPRAX: the module declares nothing'); return; }
      const chosen = await pick(items, { placeHolder: 'Declaration (name · kind · stable identity)', matchOnDescription: true, matchOnDetail: true });
      if (!chosen || !items.includes(chosen) || !current()) return items;
      const editor = await vscode.window.showTextDocument(candidate);
      if (!current() || editor.document !== candidate) return items;
      const r = chosen.range, range = new vscode.Range(r.startLine, r.startColumn, r.endLine, r.endColumn);
      editor.selection = new vscode.Selection(range.start, range.end);
      editor.revealRange(range);
      return items;
    }
    const doc = activeSource();
    const result = await queryDeclarations(binary, doc, {});
    const items = navigation.declarationItems(result, result.sources);
    if (!items.length) { void vscode.window.showInformationMessage(`SEMAPRAX: the ${result.subject.project ? 'project' : 'module'} declares nothing`); return; }
    const chosen = await pick(items, { placeHolder: 'Declaration (name · kind · stable identity)', matchOnDescription: true, matchOnDetail: true });
    if (chosen) await reveal(chosen.file || doc.uri.fsPath, chosen.range, result);
    return items;
  }
  async function showReferences(pick) {
    const binary = requireCompiler('show semantic references');
    const doc = activeSource();
    const result = await queryDeclarations(binary, doc, { kind: 'function,method' });
    const scope = result.subject.project ? 'project' : 'module';
    const callables = navigation.declarationItems(result, result.sources);
    if (!callables.length) { void vscode.window.showInformationMessage(`SEMAPRAX: the ${scope} declares no callable`); return; }
    const target = await pick(callables, { placeHolder: 'Callable whose callers to show', matchOnDescription: true });
    if (!target) return;
    requireCurrent(result, target.file || doc.uri.fsPath);
    const callers = await queryDeclarations(binary, doc, { calls: target.id });
    requireCurrent(result, target.file || doc.uri.fsPath);
    const items = navigation.referenceItems(callers, target.id, callers.sources);
    if (!items.length) { void vscode.window.showInformationMessage(`SEMAPRAX: nothing in this ${scope} calls ${target.id}`); return items; }
    const chosen = await pick(items, { placeHolder: `Callers of ${target.id}`, matchOnDescription: true });
    if (chosen) await reveal(chosen.file || doc.uri.fsPath, chosen.range, callers);
    return items;
  }
  async function showDocumentation() {
    const binary = requireCompiler('render module documentation');
    const doc = activeSource();
    if (doc.isDirty) throw new Error('Save the source before rendering documentation.');
    const subject = navigationSubject(doc);
    const modulePath = subject.project ? path.relative(subject.root, doc.uri.fsPath).split(path.sep).join('/') : null;
    const markdown = await runNavigation(binary, navigation.docArguments(subject.subject, modulePath), subject.subject);
    const view = await vscode.workspace.openTextDocument({ language: 'markdown', content: markdown });
    await vscode.window.showTextDocument(view, { preview: true, viewColumn: vscode.ViewColumn.Beside, preserveFocus: true });
    return markdown;
  }
  async function openBeside(content, language) {
    const view = await vscode.workspace.openTextDocument({ language, content });
    await vscode.window.showTextDocument(view, { preview: true, viewColumn: vscode.ViewColumn.Beside, preserveFocus: true });
    return content;
  }
  async function showOwnership(pick) {
    const binary = requireCompiler('show ownership and contracts');
    const doc = activeSource();
    const result = await queryDeclarations(binary, doc, { kind: 'function,method' });
    const { project, subject } = result.subject;
    const callables = navigation.declarationItems(result, result.sources);
    if (!callables.length) { void vscode.window.showInformationMessage(`SEMAPRAX: the ${project ? 'project' : 'module'} declares no callable`); return; }
    const target = await pick(callables, { placeHolder: 'Callable whose ownership, contracts, and effects to show', matchOnDescription: true });
    if (!target) return;
    requireCurrent(result, target.file || doc.uri.fsPath);
    // `context` answers for a project as well as a file; the project route
    // resolves across modules and admits no facet filter.
    const context = await runNavigation(binary, navigation.contextArguments(subject, target.id, project), subject);
    requireCurrent(result, target.file || doc.uri.fsPath);
    if (!navigation.parseSchemaDocument(context, 'semaprax.')) throw new Error('The compiler returned an unexpected context document');
    return openBeside(context, 'json');
  }
  async function inspectAgent() {
    const binary = requireCompiler('inspect an agent definition');
    const doc = vscode.window.activeTextEditor?.document;
    if (!doc || doc.uri.scheme !== 'file' || !doc.uri.fsPath.endsWith('.json')) throw new Error('Open a saved AgentDefinition v1 .json file first');
    if (doc.isDirty) throw new Error('Save the file first; inspection reads saved source');
    const graph = await runNavigation(binary, navigation.agentInspectArguments(doc.uri.fsPath), doc.uri.fsPath);
    if (!navigation.parseSchemaDocument(graph, 'semaprax.agent-graph.')) throw new Error('The compiler returned an unexpected agent graph');
    return openBeside(graph, 'json');
  }
  // Safe rename: the editor authors a one-line semantic patch, shows the
  // compiler's impact analysis, and only then lets the compiler's replay-checked
  // `patch` route rewrite the saved file. The patch text lives in a temporary
  // file for the duration of the command and is removed afterwards.
  async function safeRename(pick, input) {
    const binary = requireCompiler('rename by stable identity');
    const doc = activeSource();
    // A standalone patch rewrites one file. An importing module's rename is a
    // project-wide semantic change, so it belongs to the saved-source session's
    // replay-checked typed intent, not to this route.
    if (navigationSubject(doc).project) throw new Error('This file belongs to a SEMAPRAX project. Rename it through the saved-source session: SEMAPRAX: Start Saved-Source Session, Select Stable Target ID, then New Typed Intent Scratch with a rename_declaration intent.');
    const entryVersion = doc.version, entryPath = doc.uri.fsPath;
    const revalidateBeforePatch = () => {
      const current = openDocument(entryPath);
      if (!current) throw new Error('The document was closed while the rename was pending; repeat the command');
      if (current.isDirty || current.version !== entryVersion) throw new Error('The document changed while the rename was pending; save it and repeat the command');
    };
    const result = await queryDeclarations(binary, doc, {});
    const items = navigation.declarationItems(result, result.sources).filter(item => item.kind === 'function' || item.kind === 'method');
    if (!items.length) { void vscode.window.showInformationMessage('SEMAPRAX: the module declares no callable to rename'); return; }
    const target = await pick(items, { placeHolder: 'Declaration to rename (stable identity stays the same)', matchOnDescription: true });
    if (!target) return;
    const newName = await input({ prompt: `New name for ${target.id} (currently ${target.label})`, validateInput: value => { try { navigation.renamePatch(result.revision, target.id, value); return null; } catch (error) { return String(error.message); } } });
    if (!newName) return;
    const patchPath = path.join(os.tmpdir(), `semaprax-rename-${process.pid}-${crypto.randomUUID()}.spatch`);
    fs.writeFileSync(patchPath, navigation.renamePatch(result.revision, target.id, newName), { flag: 'wx' });
    try {
      const impact = navigation.impactSummary(await runNavigation(binary, navigation.impactArguments(doc.uri.fsPath, patchPath), doc.uri.fsPath));
      if (!impact) throw new Error('The compiler returned an unexpected impact document');
      const apply = await pick([
        { label: `Apply: rename ${target.id} to ${newName}`, description: `${impact.changes} change${impact.changes === 1 ? '' : 's'}, ${impact.consumers.length} consumer${impact.consumers.length === 1 ? '' : 's'}${impact.consumers.length ? ': ' + impact.consumers.join(', ') : ''}`, apply: true },
        { label: 'Cancel', description: 'Leave the source unchanged', apply: false }
      ], { placeHolder: 'Impact of the rename' });
      if (!apply || !apply.apply) return impact;
      revalidateBeforePatch();
      let applied;
      try { applied = await runNavigation(binary, navigation.patchArguments(doc.uri.fsPath, patchPath), doc.uri.fsPath); }
      catch (error) {
        // Never replayed: a dispatched patch whose reply is unreadable may
        // already have rewritten the saved file.
        if (error.unreadableOutput) throw new Error(`${error.message}\nThe patch was dispatched but its result could not be read; the source may already be rewritten. Inspect ${path.basename(doc.uri.fsPath)} before repeating the rename.`);
        throw error;
      }
      void vscode.window.showInformationMessage(`SEMAPRAX: ${applied.trim()}`);
      return { ...impact, applied: applied.trim() };
    } finally {
      try { fs.unlinkSync(patchPath); } catch { /* already gone */ }
    }
  }
  async function showCleanupPlan(pick) {
    const binary = requireCompiler('show a cleanup plan');
    const doc = activeSource();
    const result = await queryDeclarations(binary, doc, { kind: 'function,method' });
    const callables = navigation.declarationItems(result, result.sources).filter(item => !item.file || item.file === doc.uri.fsPath);
    if (!callables.length) { void vscode.window.showInformationMessage('SEMAPRAX: this module declares no callable'); return; }
    const target = await pick(callables, { placeHolder: 'Function whose canonical cleanup plan to show', matchOnDescription: true });
    if (!target) return;
    requireCurrent(result, target.file || doc.uri.fsPath);
    // `graph` is a module route: it renders the cleanup plans of one file. A
    // module with `use` imports has no standalone graph, so that boundary is
    // reported rather than hidden behind the compiler's own diagnostic.
    let graph;
    try { graph = await runNavigation(binary, navigation.graphArguments(doc.uri.fsPath), doc.uri.fsPath); }
    catch (error) { throw new Error(`${error.message}\nCleanup plans are read from the module graph, which a module with \`use\` imports does not have on its own.`); }
    requireCurrent(result, target.file || doc.uri.fsPath);
    const plan = navigation.cleanupPlan(graph, target.id);
    if (!plan) throw new Error(`The module graph records no cleanup plan for ${target.id}`);
    return openBeside(JSON.stringify(plan, null, 2) + '\n', 'json');
  }
  async function runAgentTranscript(pick) {
    const binary = requireCompiler('run an agent transcript');
    const doc = vscode.window.activeTextEditor?.document;
    if (!doc || doc.uri.scheme !== 'file' || !doc.uri.fsPath.endsWith('.json')) throw new Error('Open a saved AgentDefinition v1 .json file first');
    if (doc.isDirty) throw new Error('Save the file first; the run reads saved documents');
    const choose = async title => {
      const chosen = await vscode.window.showOpenDialog({ canSelectMany: false, openLabel: title, filters: { JSON: ['json'] }, title });
      return chosen && chosen[0] ? chosen[0].fsPath : undefined;
    };
    const task = await choose('Select the agent task document');
    if (!task) return;
    const transcript = await choose('Select the provider/tool transcript');
    if (!transcript) return;
    const output = await pick([
      { label: 'Trace', description: 'The canonical semaprax.agent-runtime-trace.v1 document', output: 'trace' },
      { label: 'Evidence', description: 'The canonical semaprax.agent-runtime-evidence.v1 document', output: 'evidence' },
      { label: 'Receipt', description: 'Status, final message, and digests', output: 'receipt' }
    ], { placeHolder: 'What to show from the scripted run' });
    if (!output) return;
    const text = await runNavigation(binary, navigation.agentRunArguments(doc.uri.fsPath, task, transcript, output.output), doc.uri.fsPath);
    if (!navigation.parseSchemaDocument(text, 'semaprax.agent-')) throw new Error('The compiler returned an unexpected run document');
    return openBeside(text, 'json');
  }
  const lensesEnabled = () => machineSetting('codeLens') !== false;
  // Concurrent lens requests for members of one project share one in-flight
  // query. Any relevant source, manifest, compiler, configuration or trust
  // change advances the generation, which both separates new requests from
  // old ones and discards results that were in flight across the change.
  const lensQueries = new navigation.SharedLensQueries();
  let lensGeneration = 0;
  const invalidateLenses = () => { lensGeneration++; lensQueries.invalidate(); };
  const relevantSource = uri => uri.scheme === 'file' && (uri.fsPath.endsWith('.spx') || path.basename(uri.fsPath) === checks.MANIFEST);
  const runLensQuery = async (binary, args, subject, signal) => {
    const result = await navigation.runCommand(spawn, binary, args, subject.root, { signal });
    if (navigation.failureReason(result, binary)) return null;
    return subject.project ? navigation.parseProjectQueryResult(result.stdout, subject.root) : navigation.parseQueryResult(result.stdout);
  };
  const lensProvider = {
    async provideCodeLenses(doc, token) {
      const binary = compiler();
      if (!binary || !lensesEnabled() || !vscode.workspace.isTrusted || doc.uri.scheme !== 'file' || !doc.uri.fsPath.endsWith('.spx')) return [];
      if (doc.isDirty) {
        const snapshot = editorBuffer.capture(doc), file = doc.uri.fsPath;
        if (!snapshot || navigationSubject(doc).project || token?.isCancellationRequested) return [];
        // Multiple visible editors can request the same version. Share only
        // the in-flight checked result, with independent cancellation and
        // a separate document identity check for each subscriber.
        const key = JSON.stringify(['editor-buffer', binary, file, snapshot.version, editorBuffer.hash(snapshot.bytes)]);
        const rows = await lensQueries.request(key, signal => queryBuffer(binary, file, snapshot.bytes, signal), token);
        if (!rows || token?.isCancellationRequested || !lensesEnabled() || !vscode.workspace.isTrusted ||
            binary !== compiler() || navigationSubject(doc).project || !editorBuffer.unchanged(snapshot, openDocument(file))) return [];
        return navigation.outlineLensRecords(rows).map(lens => new vscode.CodeLens(
          new vscode.Range(lens.range.startLine, lens.range.startColumn, lens.range.endLine, lens.range.endColumn),
          { title: lens.title, command: '' }));
      }
      const version = doc.version, generation = lensGeneration;
      // An importing module would fail every standalone query, so the lenses
      // come from its project when it has one, filtered to this file.
      const subject = navigationSubject(doc);
      const projectState = subject.project ? projectSnapshot.capture(fs, subject.subject, openDocument) : null;
      if (subject.project && (!projectState || !projectState.entries.has(subject.file))) return [];
      const snapshot = navigation.captureSource(fs, subject.file, doc);
      if (!snapshot) return [];
      const args = navigation.queryArguments(subject.subject, {}, projectState?.strictSelection.present);
      const sharedKey = navigation.lensQueryKey({ binary, subject: subject.subject, project: subject.project, cwd: subject.root, args, generation });
      // A caller whose saved bytes differ cannot safely share an earlier
      // standalone child even if the filesystem watcher has not fired yet.
      const key = projectState ? `${sharedKey}:${projectState.fingerprint}` : navigation.lensSnapshotKey(sharedKey, false, snapshot.bytes);
      const parsed = await lensQueries.request(key, signal => runLensQuery(binary, args, subject, signal), token);
      if (!parsed || token?.isCancellationRequested || generation !== lensGeneration ||
          (projectState && !projectSnapshot.unchanged(fs, projectState, openDocument))) return [];
      const here = { ...parsed, matches: parsed.matches.filter(match => !match.file || match.file === subject.file) };
      // The lens ranges are byte offsets into the saved source the query
      // answered for; a document edited since is left to the next request.
      if (doc.isDirty || doc.version !== version || !navigation.sourceUnchanged(fs, subject.file, snapshot, openDocument(subject.file))) return [];
      return navigation.lensRecords(here, new SourceIndex(snapshot.bytes)).map(lens => new vscode.CodeLens(
        new vscode.Range(lens.range.startLine, lens.range.startColumn, lens.range.endLine, lens.range.endColumn),
        { title: lens.title, command: '' }
      ));
    }
  };
  // These providers expose only checked declaration-name spans. Each request
  // owns its cancellation signal and validates its own saved-source snapshot.
  const semanticRuns = new Map();
  const symbolKinds = {
    record: vscode.SymbolKind.Struct, variant: vscode.SymbolKind.Enum, class: vscode.SymbolKind.Class,
    method: vscode.SymbolKind.Method, resource: vscode.SymbolKind.Struct, interface: vscode.SymbolKind.Interface,
    protocol: vscode.SymbolKind.Interface, session_protocol: vscode.SymbolKind.Interface,
    implementation: vscode.SymbolKind.Class, function: vscode.SymbolKind.Function, law: vscode.SymbolKind.Function
  };
  async function queryBuffer(binary, file, bytes, signal) {
    const result = await navigation.runCommand(spawn, binary, ['editor-buffer', 'query'], path.dirname(file), { signal, stdin: bytes });
    if (signal.aborted) return null;
    const projection = editorBuffer.projection(result, 'query', bytes);
    const parsed = projection && navigation.parseQueryResult(JSON.stringify(projection));
    return parsed ? navigation.outlineRecords(parsed, file, new SourceIndex(bytes)) : null;
  }
  async function semanticRows(doc, token, operation) {
    if (!vscode.workspace.isTrusted || doc.uri.scheme !== 'file' || !doc.uri.fsPath.endsWith('.spx') || token?.isCancellationRequested) return null;
    const binary = compiler(), file = doc.uri.fsPath;
    if (!binary) return null;
    const dirtySnapshot = doc.isDirty ? editorBuffer.capture(doc) : null;
    if (doc.isDirty && (!dirtySnapshot || navigationSubject(doc).project)) return null;
    const key = `${operation}:${file}`;
    semanticRuns.get(key)?.abort();
    const controller = new AbortController(); semanticRuns.set(key, controller);
    const subscription = token?.onCancellationRequested(() => controller.abort());
    try {
      if (dirtySnapshot) {
        const rows = await queryBuffer(binary, file, dirtySnapshot.bytes, controller.signal);
        if (controller.signal.aborted || token?.isCancellationRequested || semanticRuns.get(key) !== controller ||
            !vscode.workspace.isTrusted || binary !== compiler() || navigationSubject(doc).project ||
            !editorBuffer.unchanged(dirtySnapshot, openDocument(file))) return null;
        return rows;
      }
      const result = await queryDeclarations(binary, doc, {}, controller.signal);
      if (controller.signal.aborted || token?.isCancellationRequested || semanticRuns.get(key) !== controller ||
          !vscode.workspace.isTrusted || binary !== compiler() || navigationSubject(doc).subject !== result.subject.subject ||
          !navigation.sourceUnchanged(fs, file, result.snapshots.get(file), openDocument(file))) return null;
      return navigation.outlineRecords(result, file, new SourceIndex(result.snapshots.get(file).bytes));
    } catch { return null; }
    finally { subscription?.dispose(); if (semanticRuns.get(key) === controller) semanticRuns.delete(key); }
  }
  const transient = vscode.languages.createDiagnosticCollection('semaprax-buffer');
  const live = new liveDiagnostics.Controller({
    capture: editorBuffer.capture,
    unchanged: editorBuffer.unchanged,
    document: openDocument,
    allowed: doc => Boolean(doc && doc.isDirty && doc.uri.scheme === 'file' && doc.uri.fsPath.endsWith('.spx') &&
      editingEnabled() && compiler() && vscode.workspace.isTrusted && !navigationSubject(doc).project),
    run: async (doc, snapshot, signal) => {
      const binary = compiler();
      const result = await navigation.runCommand(spawn, binary, ['editor-buffer', 'check'], path.dirname(doc.uri.fsPath), { signal, stdin: snapshot.bytes });
      if (binary !== compiler()) return null;
      return liveDiagnostics.records(editorBuffer.projection(result, 'check', snapshot.bytes), snapshot.bytes);
    },
    clear: file => transient.delete(vscode.Uri.file(file)),
    publish: (file, records) => transient.set(vscode.Uri.file(file), records.map(record => {
      const r = record.range;
      const diagnostic = new vscode.Diagnostic(new vscode.Range(r.startLine, r.startColumn, r.endLine, r.endColumn), record.message, severity[record.severity]);
      diagnostic.code = record.code; diagnostic.source = 'SEMAPRAX'; return diagnostic;
    }))
  });
  // Symbol sites are compiler-resolved against the captured standalone buffer.
  // Every operation checks cancellation, identity, version, bytes and (for a
  // clean document) the saved source around each child invocation.
  const siteRuns = new Set();
  async function withSiteSnapshot(doc, token, action) {
    const binary = compiler(), file = doc?.uri?.fsPath;
    if (!binary || !vscode.workspace.isTrusted || doc?.uri?.scheme !== 'file' || !file.endsWith('.spx') ||
        token?.isCancellationRequested || navigationSubject(doc).project || siteRuns.size >= 4) return null;
    const snapshot = editorBuffer.capture(doc);
    const saved = doc.isDirty ? null : navigation.captureSource(fs, file, doc);
    if (!snapshot || snapshot.bytes.length > 1024 * 1024 || (!doc.isDirty && !saved)) return null;
    const controller = new AbortController(); siteRuns.add(controller);
    const subscription = token?.onCancellationRequested(() => controller.abort());
    const current = () => !controller.signal.aborted && !token?.isCancellationRequested && vscode.workspace.isTrusted &&
      compiler() === binary && !navigationSubject(doc).project && editorBuffer.unchanged(snapshot, openDocument(file)) &&
      (!saved || navigation.sourceUnchanged(fs, file, saved, openDocument(file)));
    const request = async (operation, args = []) => {
      if (!current()) return null;
      const result = await navigation.runCommand(spawn, binary, ['editor-buffer', operation, ...args], path.dirname(file),
        { signal: controller.signal, stdin: snapshot.bytes });
      return current() ? editorBuffer.projection(result, operation, snapshot.bytes) : null;
    };
    try {
      const result = await action(request, snapshot.bytes);
      return current() ? result : null;
    } catch { return null; }
    finally { subscription?.dispose(); siteRuns.delete(controller); }
  }
  // Resolve only the chosen action. A stale menu item has no edit or command
  // attached and cannot supply its own replacement bytes to the compiler.
  const offeredFixes = new WeakMap();
  const checkedFixProvider = {
    async provideCodeActions(doc, range, context, token) {
      if (!doc.isDirty || !editingEnabled() || context.triggerKind !== vscode.CodeActionTriggerKind.Invoke ||
          (context.only && !context.only.contains(vscode.CodeActionKind.QuickFix))) return [];
      const diagnostics = context.diagnostics.filter(d => d.source === 'SEMAPRAX' &&
        checkedFixes.supported(d.code) && d.range.intersection(range));
      if (!diagnostics.length) return [];
      const binary = compiler(), version = doc.version;
      return await withSiteSnapshot(doc, token, async (request, bytes) => {
        if (bytes.length > checkedFixes.MAX_BUFFER) return null;
        const batch = checkedFixes.reconstruct(bytes, await request('suggest', ['65536']));
        if (!batch || !editingEnabled() || compiler() !== binary) return null;
        const matching = diagnostics.filter(d => batch.edits.some(({ range: r, code }) =>
          d.code === code && d.range.intersection(new vscode.Range(r.startLine, r.startColumn, r.endLine, r.endColumn))));
        if (!matching.length) return null;
        const n = batch.edits.length;
        const title = `Apply ${n} checked SEMAPRAX ${n === 1 ? 'edit' : 'edits'} to this buffer`;
        const action = new vscode.CodeAction(title, vscode.CodeActionKind.QuickFix);
        action.diagnostics = matching;
        offeredFixes.set(action, { doc, binary, version, source: editorBuffer.hash(bytes), batch });
        return [action];
      }) || [];
    },
    async resolveCodeAction(action, token) {
      const offer = offeredFixes.get(action);
      if (!offer) return undefined;
      const { doc, binary, version, source, batch } = offer;
      const eligible = () => editingEnabled() && doc.isDirty && doc.version === version && compiler() === binary;
      if (!eligible()) return undefined;
      const edit = await withSiteSnapshot(doc, token, async (request, bytes) => {
        if (editorBuffer.hash(bytes) !== source) return null;
        const preview = await request('preview', [source, batch.digest]);
        if (!checkedFixes.confirmed(batch, preview)) return null;
        const edit = new vscode.WorkspaceEdit();
        // Reconstruct via the editor's UTF-16 offsets too. Withhold the
        // whole action if an offset was clamped or a line ending changed.
        const original = doc.getText(), pieces = [];
        let cursor = 0;
        for (const { range: r, text } of batch.edits) {
          const range = new vscode.Range(r.startLine, r.startColumn, r.endLine, r.endColumn);
          const start = doc.offsetAt(range.start), end = doc.offsetAt(range.end);
          if (start < cursor || end < start) return null;
          pieces.push(original.slice(cursor, start), text);
          cursor = end;
          edit.replace(doc.uri, range, text);
        }
        pieces.push(original.slice(cursor));
        return pieces.join('') === preview.source ? edit : null;
      });
      if (!edit || !eligible() || token?.isCancellationRequested) return undefined;
      action.edit = edit;
      return action;
    }
  };
  const withSites = (doc, token, action) => withSiteSnapshot(doc, token, async (request, bytes) => {
    const sites = semanticSites.decode(await request('symbols'), bytes);
    return sites ? action(sites, request, bytes) : null;
  });
  const withSiteAt = (doc, position, token, action) => withSiteSnapshot(doc, token, async (request, bytes) => {
    const offset = semanticSites.byteOffset(bytes, position);
    if (offset === null) return null;
    const selected = semanticSites.decodeAt(await request('at', [String(offset)]), bytes, offset);
    return selected ? action(selected) : null;
  });
  const siteRange = r => new vscode.Range(r.startLine, r.startColumn, r.endLine, r.endColumn);
  const callDefinitionProvider = {
    async provideDefinition(doc, position, token) {
      return (await withSiteAt(doc, position, token, selected =>
        new vscode.Location(doc.uri, siteRange(selected.target.range)))) || undefined;
    }
  };
  const callSiteHoverProvider = {
    async provideHover(doc, position, token) {
      return (await withSiteAt(doc, position, token, selected => {
        if (!selected.isCall) return null;
        const content = new vscode.MarkdownString(); content.isTrusted = false;
        content.appendText(`Stable identity: ${selected.target.id}\nDirect calls: ${selected.uses}`);
        return new vscode.Hover(content, siteRange(selected.item.range));
      })) || undefined;
    }
  };
  const callReferencesProvider = {
    async provideReferences(doc, position, context, token) {
      return (await withSites(doc, token, sites => {
        const selected = semanticSites.select(sites, position);
        if (!selected) return [];
        const matches = sites.calls.filter(call => call.target === selected.target.id);
        if (context.includeDeclaration) matches.unshift(selected.target);
        return matches.map(row => new vscode.Location(doc.uri, siteRange(row.range)));
      })) || [];
    }
  };
  const callRenameProvider = {
    async prepareRename(doc, position, token) {
      return (await withSiteAt(doc, position, token, selected => {
        if (selected.target.name === 'main') return null;
        return { range: siteRange(selected.item.range), placeholder: selected.target.name };
      })) || undefined;
    },
    async provideRenameEdits(doc, position, newName, token) {
      return (await withSites(doc, token, async (sites, request, bytes) => {
        const selected = semanticSites.select(sites, position);
        if (!selected || selected.target.name === 'main' || typeof newName !== 'string' || newName.length > 128 || !/^[a-z_][a-z0-9_]*$/.test(newName)) return null;
        const projection = await request('rename', [selected.target.id, newName]);
        const edits = semanticSites.rename(projection, sites, bytes, selected.target, newName);
        if (!edits) return null;
        const workspaceEdit = new vscode.WorkspaceEdit();
        for (const edit of edits) workspaceEdit.replace(doc.uri, siteRange(edit.range), edit.replacement);
        return workspaceEdit;
      })) || undefined;
    }
  };
  const outlineProvider = {
    async provideDocumentSymbols(doc, token) {
      const rows = await semanticRows(doc, token, 'outline');
      if (!rows || token?.isCancellationRequested) return [];
      return rows.map(row => {
        const r = row.range, range = new vscode.Range(r.startLine, r.startColumn, r.endLine, r.endColumn);
        return new vscode.DocumentSymbol(row.name, row.id, symbolKinds[row.kind], range, range);
      });
    }
  };
  const declarationHoverProvider = {
    async provideHover(doc, position, token) {
      const rows = await semanticRows(doc, token, 'hover');
      if (!rows || token?.isCancellationRequested) return;
      const row = navigation.declarationAt(rows, position);
      if (!row) return;
      const text = new vscode.MarkdownString(); text.isTrusted = false;
      text.appendText(`Stable identity: ${row.id}\n`);
      text.appendCodeblock(row.signature, 'semaprax');
      const r = row.range;
      return new vscode.Hover(text, new vscode.Range(r.startLine, r.startColumn, r.endLine, r.endColumn));
    }
  };
  // The formatter returns proposed edits only. VS Code decides whether to
  // apply them, and no compiler writing route is used.
  const formatRuns = new Map();
  const formatProvider = {
    async provideDocumentFormattingEdits(doc, options, token) {
      if (!vscode.workspace.isTrusted || doc.uri.scheme !== 'file' || !doc.uri.fsPath.endsWith('.spx') || token?.isCancellationRequested) return [];
      const binary = compiler(), file = doc.uri.fsPath;
      if (!binary || navigationSubject(doc).project) return [];
      const dirty = doc.isDirty;
      const snapshot = dirty ? editorBuffer.capture(doc) : navigation.captureSource(fs, file, doc);
      if (!snapshot) return [];
      formatRuns.get(file)?.abort();
      const controller = new AbortController();
      formatRuns.set(file, controller);
      const subscription = token?.onCancellationRequested(() => controller.abort());
      try {
        const result = dirty
          ? await navigation.runCommand(spawn, binary, ['editor-buffer', 'format-edits'], path.dirname(file), { signal: controller.signal, stdin: snapshot.bytes })
          : await navigation.runCommand(spawn, binary, ['fmt', file, '--check', '--edits'], path.dirname(file), { signal: controller.signal });
        if (controller.signal.aborted || token?.isCancellationRequested || formatRuns.get(file) !== controller ||
            !vscode.workspace.isTrusted || binary !== compiler() || navigationSubject(doc).project ||
            !(dirty ? editorBuffer.unchanged(snapshot, openDocument(file)) : navigation.sourceUnchanged(fs, file, snapshot, openDocument(file)))) return [];
        const projected = dirty ? editorBuffer.projection(result, 'format-edits', snapshot.bytes) : null;
        if (dirty && !projected) return [];
        const formattedResult = dirty ? { code: projected.canonical ? 0 : 1, stderr: '', stdout: JSON.stringify(projected) + '\n' } : result;
        const edits = formatting.replay(formattedResult, dirty ? 'editor.spx' : file, snapshot.bytes);
        if (!edits) return [];
        return edits.map(edit => new vscode.TextEdit(new vscode.Range(edit.range.startLine, edit.range.startColumn,
          edit.range.endLine, edit.range.endColumn), edit.text));
      } catch { return []; }
      finally { subscription?.dispose(); if (formatRuns.get(file) === controller) formatRuns.delete(file); }
    }
  };
  const dispose = () => { live.dispose(); for (const controller of siteRuns) controller.abort(); siteRuns.clear(); for (const child of running.values()) child.kill(); running.clear(); for (const controller of formatRuns.values()) controller.abort(); formatRuns.clear(); for (const controller of semanticRuns.values()) controller.abort(); semanticRuns.clear(); lensQueries.dispose(); };
  const sourceWatcher = vscode.workspace.createFileSystemWatcher('**/{*.spx,semaprax.toml}');
  for (const event of [sourceWatcher.onDidCreate, sourceWatcher.onDidChange, sourceWatcher.onDidDelete]) context.subscriptions.push(event(uri => { if (relevantSource(uri)) invalidateLenses(); }));
  context.subscriptions.push(collection, transient, output, vscode.workspace.onDidSaveTextDocument(onSave), { dispose }, sourceWatcher,
    vscode.workspace.onDidChangeTextDocument(event => { if (relevantSource(event.document.uri)) { invalidateLenses(); live.schedule(event.document); } }),
    vscode.workspace.onDidSaveTextDocument(doc => { if (relevantSource(doc.uri)) { invalidateLenses(); live.cancel(doc.uri.fsPath); } }),
    vscode.workspace.onDidCloseTextDocument(doc => { if (relevantSource(doc.uri)) live.cancel(doc.uri.fsPath); }),
    vscode.workspace.onDidChangeConfiguration(event => { if (event.affectsConfiguration('semaprax')) { invalidateLenses(); live.reset(); if (editingEnabled()) for (const doc of vscode.workspace.textDocuments) live.schedule(doc); } }),
    vscode.workspace.onDidGrantWorkspaceTrust(() => { invalidateLenses(); for (const doc of vscode.workspace.textDocuments) live.schedule(doc); }),
    vscode.languages.registerCodeLensProvider({ language: 'semaprax', scheme: 'file' }, lensProvider),
    vscode.languages.registerDocumentFormattingEditProvider({ language: 'semaprax', scheme: 'file' }, formatProvider),
    vscode.languages.registerDocumentSymbolProvider({ language: 'semaprax', scheme: 'file' }, outlineProvider),
    vscode.languages.registerDefinitionProvider({ language: 'semaprax', scheme: 'file' }, callDefinitionProvider),
    vscode.languages.registerReferenceProvider({ language: 'semaprax', scheme: 'file' }, callReferencesProvider),
    vscode.languages.registerRenameProvider({ language: 'semaprax', scheme: 'file' }, callRenameProvider),
    vscode.languages.registerHoverProvider({ language: 'semaprax', scheme: 'file' }, declarationHoverProvider),
    vscode.languages.registerHoverProvider({ language: 'semaprax', scheme: 'file' }, callSiteHoverProvider),
    vscode.languages.registerHoverProvider({ language: 'semaprax', scheme: 'file' }, { provideHover: rustImportHover }),
    vscode.languages.registerCompletionItemProvider({ language: 'semaprax', scheme: 'file' }, rustCompletionProvider, ':'),
    vscode.languages.registerDefinitionProvider({ language: 'semaprax', scheme: 'file' }, rustDefinitionProvider),
    vscode.languages.registerCodeActionsProvider({ language: 'semaprax', scheme: 'file' }, checkedFixProvider,
      { providedCodeActionKinds: [vscode.CodeActionKind.QuickFix] }),
    vscode.languages.registerCodeActionsProvider({ language: 'semaprax', scheme: 'file' }, rustImportFixProvider));
  return { checkProject, goToDeclaration, showReferences, showDocumentation, showOwnership, inspectAgent, safeRename, showCleanupPlan, runAgentTranscript, test: testMode ? { check, ledger, collection, goToDeclaration, lensProvider, lensQueries, invalidateLenses, formatProvider, outlineProvider, declarationHoverProvider, callDefinitionProvider, callReferencesProvider, callRenameProvider, callSiteHoverProvider, checkedFixProvider, live, transient } : undefined };
}
function activate(context) {
  let hotReload;
  let client, config, image, candidate, target, stale = true, epoch = 0, busy = false;
  let holes, selectedHole, holeNavigation;
  let imageProject, candidateHandle, repairs;
  let reportBindingOverride;
  let testTask, testTaskUsed = false;
  let explorerPanel = null, explorerGeneration = 0;
  const explorerRenders = [], explorerActions = [], explorerReplies = [];
  let watchers = [];
  const testMode = context.extensionMode === vscode.ExtensionMode.Test;
  let compilerSetup;
  const proof = proofPreview.create(vscode, fs, require('./proof-process').runProof);
  context.subscriptions.push(...proof.subscriptions, vscode.commands.registerCommand('semaprax.previewProof', async () => {
    try { return await proof.preview(); } catch (error) { if (testMode) throw error; void vscode.window.showErrorMessage(String(error.message || error).slice(0, 4096)); }
  }));
  const checking = activateChecks(context, testMode, () => { void compilerSetup?.refresh(); });
  compilerSetup = activateCompilerSetup(vscode, { spawn, fs });
  context.subscriptions.push(compilerSetup.item,
    vscode.commands.registerCommand('semaprax.configureCompiler', () => compilerSetup.configure().catch(error => { void vscode.window.showErrorMessage(String(error.message || error).slice(0, 4096)); })),
    vscode.workspace.onDidChangeConfiguration(event => { if (event.affectsConfiguration('semaprax')) void compilerSetup.refresh(); }),
    vscode.workspace.onDidGrantWorkspaceTrust(() => { void compilerSetup.refresh(); }));
  void compilerSetup.refresh();
  const testInputs = [], testPicks = [], testReports = [];
  const input = options => testMode && testInputs.length ? Promise.resolve(testInputs.shift()) : vscode.window.showInputBox(options);
  const pick = (items, options) => {
    if (!testMode || !testPicks.length) return vscode.window.showQuickPick(items, options);
    const label = testPicks.shift();
    const selected = items.find(item => (typeof item === 'string' ? item : item.label) === label);
    if (!selected) throw new Error(`Extension-host test selection is unavailable: ${label}`);
    return Promise.resolve(selected);
  };
  // Review views are source-bound session state: invalidated by `clear`,
  // released by `stop`. Token reports are independent snapshots with their own
  // bounds, released when their document is retired or the extension is
  // disposed. Either store reclaims a view's quota once VS Code retires it.
  const holeReports = new Set();
  const attemptReports = new Set();
  const documents = new ContentStore({ ...REVIEW_LIMITS, onRelease: uri => { holeReports.delete(uri); attemptReports.delete(uri); } });
  const scratch = new Set(), changed = new vscode.EventEmitter();
  const tokenDocuments = new ContentStore(TOKEN_REPORT_LIMITS), tokenChanged = new vscode.EventEmitter();
  const holeScratch = new Map();
  const status = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Left);
  status.text = 'SEMAPRAX: stopped'; status.show();
  const clear = label => {
    testTask?.requestCancel();
    testTaskUsed = false;
    epoch++; stale = true; candidate = undefined; target = undefined;
    candidateHandle = undefined; repairs = undefined; attemptReports.clear();
    holes = undefined; selectedHole = undefined; holeNavigation = undefined;
    holeScratch.clear(); scratch.clear();
    holeReports.clear();
    for (const uri of documents.keys()) { documents.set(uri, 'SEMAPRAX view invalidated. Explicitly refresh saved source and open a new candidate.'); changed.fire(vscode.Uri.parse(uri)); }
    status.text = `SEMAPRAX: ${label}`;
  };
  const stop = () => {
    hotReload?.stop(); hotReload = undefined;
    const old = client; client = undefined; image = undefined; imageProject = undefined;
    for (const watcher of watchers) watcher.dispose(); watchers = [];
    clear('stopped'); documents.clear(); scratch.clear(); if (old) old.stop();
  };
  stopActive = () => { stop(); return proof.dispose(); };
  const discardError = message => { const error = new Error(message); error.discardOnly = true; return error; };
  function saved() {
    if (!vscode.workspace.isTrusted) throw new Error('A trusted workspace is required');
    if (vscode.workspace.textDocuments.some(doc => doc.isDirty && (doc.uri.path.endsWith('.spx') || doc.uri.fsPath === config?.manifest || path.basename(doc.uri.path) === 'semaprax.toml'))) {
      clear('unsaved source'); throw discardError('Save or revert all source and manifest buffers first');
    }
  }
  function configured() {
    const settings = vscode.workspace.getConfiguration('semaprax'); const result = {};
    for (const [key, field] of [['compilerPath', 'compiler'], ['manifestPath', 'manifest'], ['hostPolicyPath', 'policy']]) {
      const inspected = settings.inspect(key);
      if (!inspected || inspected.workspaceValue !== undefined || inspected.workspaceFolderValue !== undefined) throw new Error('Only user/machine SEMAPRAX path settings are permitted');
      const value = inspected.globalValue;
      if (typeof value !== 'string' || !path.isAbsolute(value) || /[\u0000-\u001f\u007f]/.test(value)) throw new Error(`Set an absolute user setting: semaprax.${key}`);
      result[field] = value;
    }
    if (path.basename(result.manifest) !== 'semaprax.toml') throw new Error('Select a saved semaprax.toml manifest');
    return result;
  }
  async function invoke(method, params, permitStale = false) {
    saved(); if (!client || client.closed || (!permitStale && stale)) throw discardError('Start or explicitly refresh the session');
    const current = epoch, selected = client;
    try {
      const response = await selected.call(method, params);
      if (epoch !== current || client !== selected) throw discardError('Source changed while the request was pending; result discarded');
      if (method !== 'workspace/open' && method !== 'workspace/refresh' && response.image_revision !== image) {
        const error = new Error('Unexpected image revision'); selected.fail(error); throw error;
      }
      return response;
    } catch (error) { if (invalidates(error)) clear(error.semantic ? 'source binding rejected; refresh required' : 'request failed'); throw error; }
  }
  async function requireExplorerSession() {
    saved();
    if (client && !client.closed && !stale && image) return true;
    const choice = await vscode.window.showInformationMessage('Start a saved-source session before opening the explorer.', 'Start Session');
    if (choice === 'Start Session') await commands.start();
    return Boolean(client && !client.closed && !stale && image);
  }
  function showExplorer(query) {
    return openExplorer(vscode, context, {
      get panel() { return explorerPanel; }, set panel(value) { explorerPanel = value; },
      get panelGeneration() { return explorerGeneration; }, set panelGeneration(value) { explorerGeneration = value; },
      invoke, live: () => Boolean(client && !client.closed && !stale && image), image: () => image, candidate: () => candidate,
      rendered: value => { if (testMode) explorerRenders.push(value); },
      message: value => { if (testMode && explorerActions.length < 128) explorerActions.push(typeof value?.action === 'string' ? value.action : '<invalid>'); },
      reply: value => { if (testMode && explorerReplies.length < 128) explorerReplies.push(value); },
      reveal: reference => {
        if (!config?.manifest) throw new Error('Explorer manifest root is unavailable');
        return revealCurrentSource(vscode, path.dirname(config.manifest), reference, () => Boolean(client && !client.closed && !stale && image));
      }
    }, query);
  }
  const requireCandidate = () => { saved(); if (stale || !candidate) throw new Error('Open a current candidate first'); };
  const requireNoDraft = () => { if (holes?.draftRevision) throw new Error('Complete or discard the typed-hole draft before changing or reviewing a candidate'); };
  const invalidResponse = message => { const error = new Error(message); if (client) client.fail(error); throw error; };
  function ensureEpoch(current) {
    saved(); if (epoch !== current || stale || !client || client.closed) throw discardError('Editor view invalidated while awaiting input');
  }
  function repairToken() {
    requireNoDraft(); requireCandidate();
    return { epoch, image, candidate, controller: repairs, revision: repairs?.attemptRevision };
  }
  function ensureRepairToken(token, afterMutation = false) {
    ensureEpoch(token.epoch); requireNoDraft();
    if (image !== token.image || candidate !== token.candidate || repairs !== token.controller || (!afterMutation && repairs?.attemptRevision !== token.revision)) throw discardError('Diagnostic attempt changed while awaiting input');
  }
  function clearAttemptViews() {
    for (const uri of attemptReports) {
      if (documents.has(uri)) { documents.set(uri, 'Previous diagnostic attempt invalidated. Inspect the current attempt explicitly.'); changed.fire(vscode.Uri.parse(uri)); }
    }
    attemptReports.clear();
  }
  async function repairOperation(operation) {
    try { return await operation(); }
    catch (error) { if (error.protocolInvalid) { if (client) client.fail(error); clear('invalid diagnostic response; restart required'); } throw error; }
  }
  async function retireAttempt() {
    if (repairs?.attemptRevision) {
      const token = repairToken();
      await repairOperation(() => repairs.discard()); ensureRepairToken(token, true);
    }
    repairs = undefined; clearAttemptViews();
  }
  function adoptCandidate(handle, expectedBase = candidateHandle?.base_revision || imageProject) {
    try { validateCandidateHandle(handle, expectedBase); }
    catch (error) { if (client) client.fail(error); clear('invalid candidate response; restart required'); throw error; }
    candidateHandle = handle; candidate = handle.candidate_revision;
    repairs = undefined; clearAttemptViews(); scratch.clear();
    status.text = 'SEMAPRAX: candidate ' + candidate.slice(7, 19);
  }
  function requireDiagnosticMethods() {
    const methods = ['candidate/attempt', 'attempt/summary', 'attempt/query', 'attempt/repair-catalog', 'attempt/repair-apply', 'attempt/discard'];
    if (!client || methods.some(method => !client.tools.has(method))) throw new Error('This host has not selected the diagnostic attempt and repair methods; the extension cannot enable them');
  }
  function requireTestTaskMethods() {
    if (!client || TEST_TASK_METHODS.some(method => !client.tools.has(method))) throw new Error('This host has not selected the complete candidate test-task surface; the extension cannot enable it');
  }
  async function showAttemptReport(value, label, token) {
    ensureRepairToken(token);
    const text = '// Retained diagnostic evidence, not a valid candidate or permission to repair.\n// Large report integers may be rounded for display; only the exact repair ID is submitted.\n' + JSON.stringify(value, null, 2) + '\n';
    const uri = await virtual(text, label + '.jsonc', 'jsonc', token.epoch); ensureRepairToken(token);
    attemptReports.add(uri.toString());
    await vscode.window.showTextDocument(uri, { preview: true }); ensureRepairToken(token);
  }
  function holeToken() {
    requireCandidate();
    return { epoch, image, candidate, controller: holes, revision: holes?.draftRevision, hole: selectedHole };
  }
  function ensureHoleToken(token, afterMutation = false) {
    ensureEpoch(token.epoch);
    if (image !== token.image || candidate !== token.candidate || holes !== token.controller || (!afterMutation && (holes?.draftRevision !== token.revision || selectedHole !== token.hole))) throw discardError('Typed-hole selection changed while awaiting input');
  }
  function requireHole() {
    requireCandidate();
    if (!holes?.draftRevision || !selectedHole || !holes.pending.some(row => row.holeId === selectedHole)) throw new Error('Open or select a pending typed hole first');
    return holeToken();
  }
  function changedDraft() {
    holeScratch.clear(); scratch.clear(); holeNavigation = undefined;
    for (const uri of holeReports) {
      if (documents.has(uri)) { documents.set(uri, 'Previous draft context invalidated. Request fresh context for the current draft.'); changed.fire(vscode.Uri.parse(uri)); }
    }
    holeReports.clear();
    if (!holes?.pending.some(row => row.holeId === selectedHole)) selectedHole = holes?.pending[0]?.holeId;
    status.text = holes?.draftRevision ? `SEMAPRAX: draft · ${holes.pending.length} pending · ${holes.pending.length ? 'unvalidated holes' : 'complete explicitly'}` : 'SEMAPRAX: candidate ' + candidate.slice(7, 19);
  }
  async function draftOperation(operation) {
    try { return await operation(); }
    catch (error) { if (error.protocolInvalid) { if (client) client.fail(error); clear('invalid draft response; restart required'); } throw error; }
  }
  async function showHoleReport(value, label, token) {
    ensureHoleToken(token);
    const notice = label.includes('unbundled') ? '// Full proof subtrees are unbundled; large integer values may be rounded by this editor.\n' : '';
    const text = '// Descriptive compiler context. Not fill validation, owned-value liveness or execution authority.\n' + notice + JSON.stringify(value, null, 2) + '\n';
    const uri = await virtual(text, label + '.jsonc', 'jsonc', token.epoch); ensureHoleToken(token);
    holeReports.add(uri.toString());
    await vscode.window.showTextDocument(uri, { preview: true }); ensureHoleToken(token);
  }
  async function holeFillScratch(expression, token) {
    ensureHoleToken(token);
    if (holeScratch.size >= 64) throw new Error('Hole scratch reference budget reached; fill or discard this draft before creating more');
    const doc = await vscode.workspace.openTextDocument({ language: 'json', content: JSON.stringify(expression, null, 2) + '\n' });
    ensureHoleToken(token);
    holeScratch.set(doc.uri.toString(), { image: token.image, sourceCandidate: token.controller.sourceCandidate, draftRevision: token.revision, holeId: token.hole });
    try { await vscode.window.showTextDocument(doc, { preview: false }); ensureHoleToken(token); }
    catch (error) { holeScratch.delete(doc.uri.toString()); throw error; }
  }
  async function virtual(text, suffix, language = 'plaintext', current = epoch) {
    ensureEpoch(current);
    const uri = vscode.Uri.from({ scheme: 'semaprax-review', path: '/' + crypto.randomUUID() + '/' + suffix });
    // Pinned until the open settles: the language change below emits a close
    // and an open for this URI, and that close must not retire it.
    documents.admit(uri.toString(), text);
    try {
      const doc = await vscode.workspace.openTextDocument(uri); ensureEpoch(current);
      await vscode.languages.setTextDocumentLanguage(doc, language); ensureEpoch(current);
      documents.unpin(uri.toString()); return uri;
    } catch (error) { documents.rollback(uri.toString()); changed.fire(uri); throw error; }
  }
  function readSelectedTokenReport(uri) {
    if (!uri || uri.scheme !== 'file') throw new Error('Select one local token report file');
    let handle;
    try {
      const before = fs.lstatSync(uri.fsPath);
      if (!before.isFile() || before.isSymbolicLink() || before.size > tokenReport.MAX_REPORT_BYTES) throw new Error('Token report must be a bounded regular local file');
      handle = fs.openSync(uri.fsPath, 'r');
      const checked = fs.fstatSync(handle);
      if (!checked.isFile() || checked.size !== before.size || checked.size > tokenReport.MAX_REPORT_BYTES) throw new Error('Token report changed while opening');
      const bytes = Buffer.alloc(checked.size); let offset = 0;
      while (offset < bytes.length) { const read = fs.readSync(handle, bytes, offset, bytes.length - offset, offset); if (!read) throw new Error('Token report changed while reading'); offset += read; }
      return new TextDecoder('utf-8', { fatal: true }).decode(bytes);
    } catch (error) {
      if (error instanceof Error && /Token report/.test(error.message)) throw error;
      throw new Error(`Cannot read selected token report: ${String(error.message || error)}`);
    } finally { if (handle !== undefined) fs.closeSync(handle); }
  }
  function activeTokenReportProjectRevision() {
    if (testMode && reportBindingOverride !== undefined) return reportBindingOverride;
    return client && !client.closed && !stale && imageProject ? imageProject : undefined;
  }
  // Harness profile: a client of the same `harness status --json` contract the CLI and
  // external hosts use.  Runs the configured compiler with shell:false; writes nothing.
  function runHarness(argv) {
    const config = configured();
    return new Promise((resolve, reject) => {
      const selected = harness.command(config.compiler, argv);
      const env = {}; for (const key of ['HOME', 'PATH', 'SEMAPRAX_HARNESS_HOME']) if (process.env[key] !== undefined) env[key] = process.env[key];
      require('node:child_process').execFile(selected.file, selected.args, { shell: false, windowsHide: true, cwd: path.dirname(config.manifest), env, timeout: 30000, maxBuffer: 1 << 20 }, (error, stdout, stderr) => {
        if (error && !stdout) reject(new Error(String(stderr || error.message).slice(0, 2048))); else resolve({ stdout, stderr, code: error ? error.code : 0 });
      });
    });
  }
  async function showHarnessStatus() {
    const config = configured();
    const result = await runHarness(harness.statusArgv(path.dirname(config.manifest)));
    const parsed = harness.parseStatus(result.stdout);
    // Default skills and pending updates share the status view; a failure is shown as a reason, not hidden.
    const project = path.dirname(config.manifest);
    const attempt = async (argv, parse) => { try { return parse((await runHarness(argv)).stdout); } catch (error) { return { unavailable: String(error.message).split('\n')[0].slice(0, 200) }; } };
    const skills = await attempt(harness.skillsStatusArgv(require('node:fs').realpathSync(project)), harness.parseSkillsStatus);
    const updates = await attempt(harness.updatesStatusArgv(), harness.parseUpdatesStatus);
    const doc = await vscode.workspace.openTextDocument({ content: harness.summary(parsed, skills, updates), language: 'plaintext' });
    await vscode.window.showTextDocument(doc, { preview: true });
    return harness.selectedProviders(parsed);
  }
  async function inspectHarnessProvider() {
    const config = configured();
    const parsed = harness.parseStatus((await runHarness(harness.statusArgv(path.dirname(config.manifest)))).stdout);
    const ids = [...new Set(Object.values(harness.selectedProviders(parsed)))];
    const id = await pick(ids.map(label => ({ label })), { placeHolder: 'Select a provider to inspect' });
    if (!id) return;
    const result = await runHarness(harness.inspectArgv(id.label || id));
    const doc = await vscode.workspace.openTextDocument({ content: result.stdout, language: 'plaintext' });
    await vscode.window.showTextDocument(doc, { preview: true });
    return result.stdout;
  }
  async function showTokenReport() {
    const uri = testMode && testReports.length ? testReports.shift() : (await vscode.window.showOpenDialog({ canSelectFiles: true, canSelectFolders: false, canSelectMany: false, openLabel: 'Open Token Report', filters: { 'Token reports': ['json'] } }))?.[0];
    if (!uri) return;
    const report = tokenReport.validate(readSelectedTokenReport(uri));
    const text = tokenReport.render(report, { activeProjectRevision: activeTokenReportProjectRevision() });
    const view = vscode.Uri.from({ scheme: 'semaprax-token-report', path: '/' + crypto.randomUUID() + '/report.txt' });
    tokenDocuments.admit(view.toString(), text);
    try {
      const doc = await vscode.workspace.openTextDocument(view);
      await vscode.window.showTextDocument(doc, { preview: true });
      tokenDocuments.unpin(view.toString());
    } catch (error) { tokenDocuments.rollback(view.toString()); tokenChanged.fire(view); throw error; }
    return report;
  }
  async function catalog(selectedTarget = target) {
    requireCandidate(); if (!selectedTarget) throw new Error('Select a stable target ID first');
    const response = await invoke('change/catalog', { image_revision: image, candidate_revision: candidate, target: selectedTarget });
    if (response.payload.schema !== 'semaprax.project-change-catalog.v1' || response.payload.candidate_digest !== candidate || response.payload.target !== selectedTarget || response.payload.source_authority !== false || !Array.isArray(response.payload.operations)) invalidResponse('Unexpected target catalog');
    return response.payload;
  }
  const commands = {
    async startHotReload() {
      saved(); if (!vscode.workspace.isTrusted || vscode.workspace.workspaceFolders?.some(folder => folder.uri.scheme !== 'file')) throw new Error('Hot reload requires a trusted local filesystem workspace'); const selected = configured();
      hotReload?.stop(); hotReload = new HotReload(spawn, selected.compiler, selected.manifest);
      hotReload.on('status', value => { status.text = `SEMAPRAX hot reload: ${value.event} · ${String(value.active || '').slice(7,19)}`; });
      hotReload.on('terminal', reason => { status.text = `SEMAPRAX hot reload: terminal · ${reason}`; });
      hotReload.start();
    },
    async stopHotReload() { const controller = hotReload; controller?.stop(); const detail = controller?.detail(); hotReload = undefined; status.text = detail?.event === 'unknown' ? `SEMAPRAX hot reload: unknown · ${detail.detail}` : 'SEMAPRAX hot reload: stopped'; },
    async hotReloadStatus() { if (!hotReload) throw new Error('Start Hot Reload first'); hotReload.request('status'); },
    async hotReloadDetail() { if (!hotReload) throw new Error('Start Hot Reload first'); const detail = hotReload.detail(); void vscode.window.showInformationMessage(`Hot reload ${detail.event}: ${detail.detail}. Active: ${detail.active || 'none'}; pending: ${detail.pending || 'none'}; editor dirty: ${detail.dirty ? 'yes' : 'no'}; saved source changed: ${detail.sourceChanged ? 'yes' : 'no'}`); return detail; },
    async hotReloadPlan() { if (!hotReload) throw new Error('Start Hot Reload first'); hotReload.request('plan'); },
    async hotReloadActivate() { if (!hotReload) throw new Error('Start Hot Reload first'); hotReload.request('activate'); },
    async hotReloadInvoke() { if (!hotReload) throw new Error('Start Hot Reload first'); saved(); hotReload.request('invoke'); },
    async showTokenReport() { return showTokenReport(); },
    async showHarnessStatus() { return showHarnessStatus(); },
    async inspectHarnessProvider() { return inspectHarnessProvider(); },
    async openExplorer() {
      if (!await requireExplorerSession()) return;
      return showExplorer({ mode: 'overview', target: null, direction: 'both', depth: 1, side: 'current' });
    },
    async exploreSelection() {
      if (!await requireExplorerSession()) return;
      const selected = target || await input({ prompt: 'Exact declaration stable ID', ignoreFocusOut: true });
      if (selected === undefined) return;
      if (!stableId(selected)) throw new Error('Invalid stable declaration ID');
      return showExplorer({ mode: 'context', target: selected, direction: 'both', depth: 1, side: 'current' });
    },
    async reviewCandidateGraph() {
      if (!await requireExplorerSession()) return;
      requireCandidate();
      if (!client.tools.has('candidate/explorer-summary') || !client.tools.has('candidate/explorer-page')) throw new Error('This host policy does not permit candidate explorer reads');
      return showExplorer({ mode: 'overview', target: null, direction: 'both', depth: 1, side: 'candidate' });
    },
    async start() {
      saved(); stop(); config = configured(); saved();
      const child = spawn(config.compiler, ['serve-workspace-mcp', config.manifest, config.policy], { shell: false, windowsHide: true, cwd: path.dirname(config.manifest), stdio: ['pipe', 'pipe', 'pipe'] });
      const selected = new McpClient(child, () => { if (client === selected) clear('terminal; restart required'); });
      client = selected;
      try {
        await selected.initialize();
        const response = await invoke('workspace/open', {}, true);
        if (response.payload.schema !== 'semaprax.image-agent-workspace.v1' || response.payload.state !== 'open' || response.payload.image_revision !== response.image_revision || response.payload.project_revision !== response.project_revision) invalidResponse('Invalid workspace handle');
        image = response.image_revision; imageProject = response.project_revision; stale = false;
        const watch = vscode.workspace.createFileSystemWatcher(new vscode.RelativePattern(path.dirname(config.manifest), '**/*'));
        const hint = uri => { if (uri.fsPath.endsWith('.spx') || uri.fsPath === config.manifest) clear('disk changed; refresh required'); };
        watchers = [watch, watch.onDidChange(hint), watch.onDidCreate(hint), watch.onDidDelete(hint)];
        status.text = 'SEMAPRAX: saved source ready';
      } catch (error) { stop(); throw error; }
    },
    async stop() { stop(); },
    async openCandidate() {
      requireNoDraft();
      await retireAttempt();
      const response = await invoke('candidate/open', { image_revision: image });
      if (response.payload.schema !== 'semaprax.image-candidate-handle.v1' || !digest(response.payload.candidate_revision) || response.payload.source_authority !== false) invalidResponse('Invalid candidate handle');
      adoptCandidate(response.payload, imageProject); target = undefined;
    },
    async selectTarget() {
      requireCandidate(); const current = epoch;
      const selection = await input({ prompt: 'Exact declaration stable ID (not its display name)', ignoreFocusOut: true });
      ensureEpoch(current);
      if (selection === undefined) return;
      if (!selection || Buffer.byteLength(selection) > 512 || /[\u0000-\u001f\u007f]/.test(selection)) throw new Error('Invalid stable ID');
      await catalog(selection); ensureEpoch(current);
      if (selection !== target) { await retireAttempt(); ensureEpoch(current); scratch.clear(); }
      target = selection;
    },
    async changeCatalog() {
      const current = epoch; const value = await catalog(); ensureEpoch(current);
      const uri = await virtual(JSON.stringify(value, null, 2), 'change-catalog.json', 'json', current); ensureEpoch(current);
      await vscode.window.showTextDocument(uri, { preview: true }); ensureEpoch(current);
    },
    async newIntent() {
      requireNoDraft();
      const current = epoch; const value = await catalog(); ensureEpoch(current);
      const operation = await pick(value.operations.map(row => ({ label: row.kind, description: 'Compiler-described intention; fill required fields', row })), { title: 'Choose typed intention' });
      ensureEpoch(current);
      if (!operation) return;
      const uri = await virtual(JSON.stringify(operation.row, null, 2), 'constructor.json', 'json', current); ensureEpoch(current);
      await vscode.window.showTextDocument(uri, { preview: true }); ensureEpoch(current);
      const doc = await vscode.workspace.openTextDocument({ language: 'json', content: JSON.stringify({ kind: operation.label, target }, null, 2) + '\n' });
      ensureEpoch(current); scratch.add(doc.uri.toString());
      try { await vscode.window.showTextDocument(doc, { preview: false }); ensureEpoch(current); }
      catch (error) { scratch.delete(doc.uri.toString()); throw error; }
    },
    async applyIntent() {
      requireNoDraft();
      requireCandidate(); const doc = vscode.window.activeTextEditor?.document;
      if (!doc || !scratch.has(doc.uri.toString()) || doc.languageId !== 'json') throw new Error('Use New Typed Intent Scratch, then edit and apply that JSON document');
      const intent = parse(doc.getText(), 60 * 1024, true);
      const value = await catalog();
      if (intent.target !== target || !value.operations.some(row => row.kind === intent.kind)) throw new Error('Intent must target the selected ID and a catalogued operation');
      await retireAttempt();
      const response = await invoke('candidate/apply-intent', { image_revision: image, candidate_revision: candidate, intent });
      if (response.payload.schema !== 'semaprax.image-candidate-handle.v1' || !digest(response.payload.candidate_revision) || response.payload.source_authority !== false) invalidResponse('Invalid candidate result');
      adoptCandidate(response.payload);
    },
    async tryIntent() {
      requireDiagnosticMethods(); const token = repairToken();
      const doc = vscode.window.activeTextEditor?.document;
      if (!doc || !scratch.has(doc.uri.toString()) || doc.languageId !== 'json') throw new Error('Use New Typed Intent Scratch, then edit that JSON document');
      const intent = parse(doc.getText(), 60 * 1024, true);
      const value = await catalog(); ensureRepairToken(token);
      if (intent.target !== target || !value.operations.some(row => row.kind === intent.kind)) throw new Error('Intent must target the selected ID and a catalogued operation');
      const controller = repairs || await repairOperation(() => new Repairs((method, params) => invoke(method, params), { image_revision: image, project_revision: imageProject }, candidateHandle));
      ensureRepairToken(token);
      const result = await repairOperation(() => controller.tryIntent(intent)); ensureRepairToken(token, true);
      if (result.status === 'accepted') { adoptCandidate(result.candidate); return; }
      repairs = controller; clearAttemptViews();
      status.text = 'SEMAPRAX: rejected attempt · candidate unchanged';
      await showAttemptReport(result.attempt, 'attempt-summary', repairToken());
    },
    async attemptSummary() {
      const token = repairToken();
      if (!repairs?.attemptRevision) throw new Error('Try an intent with diagnostics first');
      const value = await repairOperation(() => repairs.summary()); ensureRepairToken(token);
      await showAttemptReport(value, 'attempt-summary', token);
    },
    async attemptDiagnostics() {
      const token = repairToken();
      if (!repairs?.attemptRevision) throw new Error('No rejected attempt is selected');
      const raw = await repairOperation(() => repairs.report()); ensureRepairToken(token);
      const uri = await virtual(raw, 'retained-attempt-diagnostics.json', 'json', token.epoch); ensureRepairToken(token);
      attemptReports.add(uri.toString());
      await vscode.window.showTextDocument(uri, { preview: true }); ensureRepairToken(token);
    },
    async repairCatalog() {
      const token = repairToken();
      if (!repairs?.attemptRevision) throw new Error('No rejected attempt is selected');
      const value = await repairOperation(() => repairs.catalog()); ensureRepairToken(token);
      await showAttemptReport(value, 'repair-catalog-explicit-selection', token);
    },
    async applyRepair() {
      const token = repairToken();
      if (!repairs?.attemptRevision) throw new Error('No rejected attempt is selected');
      const value = await repairOperation(() => repairs.catalog()); ensureRepairToken(token);
      if (!value.repairs.length) throw new Error('The compiler did not admit a repair for this attempt');
      const selected = await vscode.window.showQuickPick(value.repairs.map(row => ({ label: row.class, description: row.repair_id, row })), { title: 'Explicitly apply one compiler-admitted repair to a new candidate' });
      ensureRepairToken(token); if (!selected) return;
      const result = await repairOperation(() => repairs.apply(selected.row.repair_id)); ensureRepairToken(token, true);
      adoptCandidate(result);
    },
    async discardAttempt() {
      const token = repairToken();
      if (!repairs?.attemptRevision) throw new Error('No rejected attempt is selected');
      const choice = await vscode.window.showWarningMessage('Discard this diagnostic attempt? The current valid candidate and source remain unchanged.', { modal: true }, 'Discard Attempt');
      ensureRepairToken(token); if (choice !== 'Discard Attempt') return;
      await retireAttempt(); scratch.clear();
      status.text = 'SEMAPRAX: candidate ' + candidate.slice(7, 19);
    },
    async previewSourceDiff() {
      requireNoDraft();
      requireCandidate(); const current = epoch;
      let report;
      try { report = await fetchReview((method, params) => invoke(method, params), image, candidate); }
      catch (error) { if (!error.semantic && !error.discardOnly && client) client.fail(error); throw error; }
      const file = await pick(report.files.map(row => ({ label: row.path, row })), { title: 'Verified changed source files (read-only)' });
      if (!file) return; ensureEpoch(current);
      const left = await virtual(file.row.base_source, 'base.spx', 'plaintext', current), right = await virtual(file.row.candidate_source, 'candidate.spx', 'plaintext', current);
      ensureEpoch(current);
      await vscode.commands.executeCommand('vscode.diff', left, right, `SEMAPRAX ${file.label} · ${report.report_revision.slice(7, 19)} · read-only`);
      ensureEpoch(current);
    },
    async runCandidateTests() {
      requireNoDraft(); requireCandidate(); requireTestTaskMethods();
      if (testTask) throw new Error('A candidate test task is already selected');
      if (testTaskUsed) throw new Error('This saved-source image already scheduled its one candidate test task; refresh explicitly to replace it');
      const token = { epoch, image, project: imageProject, candidate, client };
      const controller = new CandidateTestTask((method, params) => token.client.call(method, params), {
        image_revision: token.image, project_revision: token.project, candidate_revision: token.candidate
      });
      testTask = controller; testTaskUsed = true;
      let outcome;
      try {
        outcome = await vscode.window.withProgress({
          location: vscode.ProgressLocation.Notification,
          title: 'SEMAPRAX candidate interpreter tests',
          cancellable: true
        }, async (progress, cancellation) => {
          const subscription = cancellation.onCancellationRequested(() => controller.requestCancel());
          try {
            return await controller.run(value => {
              status.text = `SEMAPRAX: candidate tests ${value.state}`;
              progress.report({ message: value.state === 'running' ? 'Running under the host-selected interpreter policy' : value.state });
            });
          } finally { subscription.dispose(); }
        });
      } catch (error) {
        if (error.semantic && invalidates(error)) clear('source binding rejected; refresh required');
        if (!error.semantic && !error.discardOnly && !token.client.closed) token.client.fail(error);
        throw error;
      } finally {
        if (testTask === controller) testTask = undefined;
      }
      if (epoch !== token.epoch || client !== token.client || image !== token.image || candidate !== token.candidate || stale) throw discardError('Source or candidate changed while the test task was pending; its result was discarded');
      if (outcome.status.state === 'cancelled') {
        status.text = 'SEMAPRAX: candidate tests cancelled';
        void vscode.window.showInformationMessage('Candidate interpreter tests cancelled. No passing report or source authority was produced.');
        return outcome.status;
      }
      if (outcome.status.state === 'failed') {
        status.text = 'SEMAPRAX: candidate tests failed to execute';
        throw new Error(`Candidate test task failed: ${JSON.stringify(outcome.status.diagnostics).slice(0, 3072)}`);
      }
      const notice = '// Bounded reference-interpreter test report. No native/Wasm, deployment, generated-artifact, external API, runtime-environment, external-consumer, or source-publication claim.\n';
      const uri = await virtual(notice + outcome.raw, 'candidate-test-report.jsonc', 'jsonc', token.epoch);
      await vscode.window.showTextDocument(uri, { preview: true }); ensureEpoch(token.epoch);
      status.text = outcome.status.passed ? 'SEMAPRAX: candidate tests passed' : 'SEMAPRAX: candidate tests returned failure';
      const message = outcome.status.passed ? 'Candidate interpreter tests passed. External and target-runtime blind spots remain.' : 'Candidate interpreter tests completed with a failing result. Inspect the bounded report.';
      void (outcome.status.passed ? vscode.window.showInformationMessage(message) : vscode.window.showWarningMessage(message));
      return outcome.status;
    },
    async cancelCandidateTests() {
      if (!testTask || !testTask.requestCancel()) throw new Error('No running candidate test task is available to cancel');
      status.text = 'SEMAPRAX: cancelling candidate tests';
    },
    async openHole() {
      requireCandidate();
      const token = holeToken();
      const kind = await vscode.window.showQuickPick([
        { label: 'Function body', kind: 'body' },
        { label: 'Body expression', kind: 'expression' },
        { label: 'Contract expression', kind: 'contract' }
      ], { title: 'Open an unvalidated typed hole' });
      ensureHoleToken(token); if (!kind) return;
      const selectedTarget = await vscode.window.showInputBox({ prompt: 'Exact function stable ID for this hole', value: target || '', ignoreFocusOut: true });
      ensureHoleToken(token); if (selectedTarget === undefined) return;
      if (!selectedTarget || Buffer.byteLength(selectedTarget) > 512 || /[\u0000-\u001f\u007f]/.test(selectedTarget)) throw new Error('Invalid stable target ID');
      const controller = holes || new HoleDraft((method, params) => invoke(method, params), image, candidate);
      let expressionId;
      if (kind.kind !== 'body') {
        const choices = await draftOperation(() => controller.expressionChoices(kind.kind, selectedTarget)); ensureHoleToken(token);
        if (!choices.length) throw new Error('The compiler catalogue has no replaceable expressions for this selection');
        const choice = await vscode.window.showQuickPick(choices.map(row => ({ label: row.expression_id, description: `${row.phase || kind.kind} · ${row.expected_type || row.type || row.kind || 'compiler expression'}`, row })), { title: 'Select an exact compiler expression identity' });
        ensureHoleToken(token); if (!choice) return;
        expressionId = choice.row.expression_id;
      }
      const holeId = await vscode.window.showInputBox({ prompt: 'New hole ID for the current draft', ignoreFocusOut: true });
      ensureHoleToken(token); if (holeId === undefined) return;
      if (!holeId || Buffer.byteLength(holeId) > 128 || !/^[A-Za-z0-9_.-]+$/.test(holeId)) throw new Error('Use a hole ID of at most 128 ASCII letters, digits, dots, underscores or hyphens');
      await retireAttempt(); ensureHoleToken(token);
      await draftOperation(() => controller.open(kind.kind, selectedTarget, holeId, expressionId)); ensureHoleToken(token, true);
      holes = controller; selectedHole = holeId; target = selectedTarget; changedDraft();
    },
    async selectHole() {
      const token = holeToken();
      if (!holes?.pending.length) throw new Error('No pending holes; complete or discard any ready draft');
      const choice = await vscode.window.showQuickPick(holes.pending.map(row => ({ label: row.holeId, description: `${row.kind} · ${row.target}`, row })), { title: 'Select a pending typed hole' });
      ensureHoleToken(token); if (!choice) return;
      selectedHole = choice.row.holeId; holeNavigation = undefined;
    },
    async holeSummary() {
      const token = requireHole();
      const value = await draftOperation(() => holes.summary(selectedHole)); ensureHoleToken(token);
      await showHoleReport(value, 'hole-summary-descriptive', token);
    },
    async holeFacet() {
      const token = requireHole();
      const previous = holeNavigation;
      const resumable = previous && previous.controller === token.controller && previous.revision === token.revision && previous.hole === token.hole;
      const summary = resumable ? previous.summary : await draftOperation(() => holes.summary(selectedHole)); ensureHoleToken(token);
      const choices = summary.facets.map(row => ({ label: row.facet, description: `${row.count} descriptive items · start at zero`, facet: row.facet, offset: 0 }));
      if (resumable && previous.nextOffset !== null) choices.unshift({ label: 'Next page', description: `${previous.facet} · offset ${previous.nextOffset}`, facet: previous.facet, offset: previous.nextOffset });
      const choice = await vscode.window.showQuickPick(choices, { title: 'Read one bounded hole page (up to 16 items)' });
      ensureHoleToken(token); if (!choice) return;
      const page = await draftOperation(() => holes.page(summary, choice.facet, choice.offset, 16)); ensureHoleToken(token);
      holeNavigation = { controller: holes, revision: holes.draftRevision, hole: selectedHole, summary, facet: choice.facet, nextOffset: page.next_offset };
      await showHoleReport(page, 'hole-' + choice.facet + '-descriptive', token);
    },
    async holeContext() {
      const token = requireHole();
      const value = await draftOperation(() => holes.context(selectedHole)); ensureHoleToken(token);
      await showHoleReport(value, 'hole-full-context-unbundled', token);
    },
    async showHoleConstructors() {
      const token = requireHole();
      const value = await draftOperation(() => holes.constructorSchemas()); ensureHoleToken(token);
      await showHoleReport(value, 'hole-constructor-structural-schemas', token);
    },
    async newHoleFillScratch() {
      const token = requireHole();
      await holeFillScratch({ kind: 'place', name: 'REPLACE_WITH_SCOPE_NAME' }, token);
    },
    async suggestHoleFill() {
      const token = requireHole();
      if (!client?.tools.has('hole/fill-suggestions')) throw new Error('This host has not selected hole/fill-suggestions; the extension cannot enable it');
      const summary = await draftOperation(() => holes.summary(selectedHole)); ensureHoleToken(token);
      const report = await draftOperation(() => holes.fillSuggestions(summary)); ensureHoleToken(token);
      const scope = report.search_exhausted ? 'defined place/call search exhausted' : 'search stopped at its preview limit';
      if (!report.suggestions.length) {
        void vscode.window.showInformationMessage(`No checked fill suggestions from ${report.considered} previews; ${scope}. This does not prove no valid fill exists. You can still create a Hole Fill Scratch.`);
        ensureHoleToken(token); return;
      }
      const choices = report.suggestions.map((row, index) => {
        const expression = row.expression;
        const label = expression.kind === 'place' ? `Use ${expression.name}` : `Call ${expression.target}(${expression.arguments.map(argument => argument.name).join(', ')})`;
        const characters = Array.from(label);
        return { label: characters.length > 180 ? characters.slice(0, 177).join('') + '...' : label,
          description: 'Source replay admitted; behavior is not proven',
          detail: row.preview_draft_revision, index };
      });
      const choice = await vscode.window.showQuickPick(choices, {
        title: 'Choose a checked fill to copy into scratch; nothing is applied',
        placeHolder: `${report.suggestions.length} suggestions from ${report.considered} previews; ${scope}`
      });
      ensureHoleToken(token); if (!choice) return;
      if (!choices.includes(choice)) throw new Error('Select a suggestion from the current compiler report');
      // Only the finite typed expression becomes editable scratch. A preview
      // digest never becomes the current draft; ordinary Fill replays it later.
      await holeFillScratch(report.suggestions[choice.index].expression, token);
    },
    async fillHole() {
      const token = requireHole(), doc = vscode.window.activeTextEditor?.document;
      const binding = doc && holeScratch.get(doc.uri.toString());
      if (!binding || doc.languageId !== 'json' || binding.image !== image || binding.sourceCandidate !== holes.sourceCandidate || binding.draftRevision !== holes.draftRevision || binding.holeId !== selectedHole) throw new Error('Create a new Hole Fill Scratch for this exact draft and selected hole; older scratch documents are stale');
      const expression = parse(doc.getText(), 60 * 1024, true);
      await draftOperation(() => holes.fill(selectedHole, expression)); ensureHoleToken(token, true); changedDraft();
    },
    async completeDraft() {
      const token = holeToken();
      if (!holes?.draftRevision) throw new Error('No typed-hole draft to complete');
      if (holes.pending.length) throw new Error('Fill every pending hole before completing the draft');
      const result = await draftOperation(() => holes.complete()); ensureHoleToken(token, true);
      adoptCandidate(result); holes = undefined; selectedHole = undefined; changedDraft();
    },
    async discardDraft() {
      const token = holeToken();
      if (!holes?.draftRevision) throw new Error('No typed-hole draft to discard');
      const choice = await vscode.window.showWarningMessage('Discard this retained draft and return to its original candidate? No source is changed.', { modal: true }, 'Discard Draft');
      ensureHoleToken(token); if (choice !== 'Discard Draft') return;
      await draftOperation(() => holes.discard()); ensureHoleToken(token, true);
      holes = undefined; selectedHole = undefined; changedDraft();
    },
    // These return what they found so the Extension Host test can assert it;
    // the registered command wrapper discards every return value.
    async checkProject() { return checking.checkProject(); },
    async goToDeclaration() { return checking.goToDeclaration(pick); },
    async showReferences() { return checking.showReferences(pick); },
    async showDocumentation() { return checking.showDocumentation(); },
    async showOwnership() { return checking.showOwnership(pick); },
    async inspectAgent() { return checking.inspectAgent(); },
    async safeRename() { return checking.safeRename(pick, input); },
    async showCleanupPlan() { return checking.showCleanupPlan(pick); },
    async runAgentTranscript() { return checking.runAgentTranscript(pick); },
    async refresh() {
      saved(); if (!client || !image) throw new Error('Start a session first');
      const refreshEpoch = epoch, refreshClient = client, refreshImage = image, refreshDraft = holes, refreshRevision = holes?.draftRevision;
      const preview = await invoke('workspace/refresh-preview', { image_revision: image }, true);
      const observed = preview.payload.observed_project_revision;
      if (preview.payload.schema !== 'semaprax.image-workspace-refresh-preview.v1' || preview.payload.old_image_revision !== image || !digest(observed) || !digest(preview.payload.observed_image_revision) || preview.payload.source_authority !== false || preview.payload.current_state_replaced !== false || preview.payload.requires_explicit_refresh !== true) invalidResponse('Invalid refresh preview');
      const decision = await vscode.window.showInformationMessage('Replace the held image with this saved-source revision? Candidate selection, diagnostic attempts, typed-hole drafts, scratch bindings and previews will be cleared.', { modal: true }, 'Refresh Saved Source');
      saved();
      if (epoch !== refreshEpoch || client !== refreshClient || image !== refreshImage || holes !== refreshDraft || holes?.draftRevision !== refreshRevision) throw discardError('Session or draft changed while awaiting refresh confirmation');
      if (decision !== 'Refresh Saved Source') return;
      const response = await invoke('workspace/refresh', { image_revision: image, expected_new_project_revision: observed }, true);
      if (response.payload.schema !== 'semaprax.image-workspace-refresh.v1' || response.payload.image_revision !== response.image_revision || response.payload.old_image_revision !== image || response.payload.project_revision !== observed || response.project_revision !== observed || response.payload.source_authority !== false) invalidResponse('Invalid refreshed image');
      clear('saved source refreshed'); image = response.image_revision; imageProject = response.project_revision; stale = false;
    }
  };
  context.subscriptions.push(status, changed, tokenChanged, vscode.workspace.registerTextDocumentContentProvider('semaprax-review', {
    onDidChange: changed.event,
    provideTextDocumentContent(uri) { if (!documents.has(uri.toString())) throw new Error('Unknown virtual source reference'); return documents.get(uri.toString()); }
  }), vscode.workspace.registerTextDocumentContentProvider('semaprax-token-report', {
    onDidChange: tokenChanged.event,
    provideTextDocumentContent(uri) { if (!tokenDocuments.has(uri.toString())) throw new Error('Unknown token report reference'); return tokenDocuments.get(uri.toString()); }
  }), vscode.workspace.onDidChangeTextDocument(event => {
    if (event.document.uri.path.endsWith('.spx') || path.basename(event.document.uri.path) === 'semaprax.toml') {
      hotReload?.markDirty();
      if (event.document.isDirty) clear('unsaved source');
    }
  }), vscode.workspace.onDidSaveTextDocument(document => {
    if (document.uri.path.endsWith('.spx') || path.basename(document.uri.path) === 'semaprax.toml') hotReload?.markSaved();
  }), vscode.workspace.onDidCloseTextDocument(doc => {
    const key = doc.uri.toString();
    holeScratch.delete(key); scratch.delete(key);
    // Presentation state only: a retired view's content and quota are
    // released, never a candidate, session, approval or unrelated work.
    // A language change closes and then reopens the same URI; in a real
    // Extension Host the reopen can arrive after the next macrotask. The
    // decision therefore waits a short grace period, a reopen of the URI
    // cancels it, and the content is released only when no open document (in
    // any editor) still shows the URI.
    const store = doc.uri.scheme === 'semaprax-review' ? documents : doc.uri.scheme === 'semaprax-token-report' ? tokenDocuments : null;
    if (store) {
      clearTimeout(pendingViewRelease.get(key));
      pendingViewRelease.set(key, setTimeout(() => {
        pendingViewRelease.delete(key);
        store.closed(key, vscode.workspace.textDocuments.some(open => open !== doc && !open.isClosed && open.uri.toString() === key));
      }, VIEW_RELEASE_GRACE_MS));
    }
  }), vscode.workspace.onDidOpenTextDocument(doc => {
    const key = doc.uri.toString();
    const pending = pendingViewRelease.get(key);
    if (pending !== undefined) { clearTimeout(pending); pendingViewRelease.delete(key); }
  }), { dispose: () => { for (const timer of pendingViewRelease.values()) clearTimeout(timer); pendingViewRelease.clear(); tokenDocuments.clear(); } }, vscode.workspace.onDidChangeConfiguration(event => { if (event.affectsConfiguration('semaprax')) stop(); }), { dispose: stop });
  for (const [name, command] of Object.entries(commands)) context.subscriptions.push(vscode.commands.registerCommand('semaprax.' + name, async () => {
    if (name === 'stop') { stop(); return; }
    if (name === 'cancelCandidateTests') {
      try { await command(); } catch (error) { void vscode.window.showErrorMessage(String(error.message || error).slice(0, 4096)); }
      return;
    }
    if (busy) { void vscode.window.showWarningMessage('A SEMAPRAX command is already pending'); return; }
    busy = true;
    try { await command(); } catch (error) { void vscode.window.showErrorMessage(String(error.message || error).slice(0, 4096)); } finally { busy = false; }
  }));
  if (testMode) return Object.freeze({
    proofWorkerStats: proof.stats,
    enqueueInput(value) { testInputs.push(value); },
    enqueuePick(label) { testPicks.push(label); },
    enqueueReport(uri) { testReports.push(uri); },
    setReportBinding(projectRevision) { reportBindingOverride = projectRevision; },
    async execute(name) {
      if (!Object.prototype.hasOwnProperty.call(commands, name)) throw new Error(`Unknown SEMAPRAX test command: ${name}`);
      return commands[name]();
    },
    state() {
      return {
        running: Boolean(client && !client.closed), stale, image: image || null, candidate: candidate || null,
        target: target || null, status: status.text, scratch: [...scratch], hotReload: hotReload ? hotReload.detail() : null,
        tools: client ? [...client.tools].sort() : [],
        testTask: testTask ? { taskRevision: testTask.taskRevision, state: testTask.state, cancellationRequested: testTask.cancellationRequested } : null,
        testTaskUsed,
        explorerRenders: explorerRenders.map(value => ({ ...value, loaded: [...value.loaded] })),
        explorerActions: [...explorerActions],
        explorerReplies: [...explorerReplies],
        documents: documents.list().map(([uri, text]) => ({ uri, text })),
        virtualStores: { review: { count: documents.size, bytes: documents.bytes }, tokenReports: { count: tokenDocuments.size, bytes: tokenDocuments.bytes, uris: tokenDocuments.keys() } }
      };
    },
    // The check-on-save half, so the host test can exercise the diagnostic
    // ledger, its classification of a compiler run, and the code lenses.
    checks: checking.test,
    compilerSetup
  });
}
function deactivate() { return stopActive(); }
module.exports = { activate, deactivate };
