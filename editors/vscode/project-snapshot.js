'use strict';
// Closed local-project snapshot: no dependency resolver, filesystem writes or
// inference from a filtered query result. Unknown external inputs fail closed.
const crypto = require('node:crypto');
const { parse } = require('./protocol');
const path = require('node:path');
// Compiler caps: 16 MiB total source plus up to 64 MiB subject envelopes.
const MAX_FILES = 512, MAX_FILE = 17 * 1024 * 1024, MAX_TOTAL = 81 * 1024 * 1024;
const DIGEST = /^sha256:[0-9a-f]{64}$/;
const hash = bytes => crypto.createHash('sha256').update(bytes).digest('hex');
function absent(fs, file) {
  try { fs.lstatSync(file); return false; }
  catch (error) { if (error?.code === 'ENOENT') return true; throw error; }
}
function framed(domain, bytes) {
  const length = Buffer.alloc(8); length.writeBigUInt64LE(BigInt(bytes.length));
  return 'sha256:' + crypto.createHash('sha256').update(domain).update(length).update(bytes).digest('hex');
}
function privateStat(fs, file, directory) {
  if (typeof process.geteuid !== 'function') return null;
  const value = fs.lstatSync(file, { bigint: true });
  if (value.isSymbolicLink() || !(directory ? value.isDirectory() : value.isFile()) ||
      (value.mode & 0o7777n) !== (directory ? 0o700n : 0o600n) || value.uid !== BigInt(process.geteuid()) || (!directory && value.nlink !== 1n)) return null;
  return value;
}
function boundedNames(fs, directory, maximum) {
  const handle = fs.opendirSync(directory), names = [];
  try {
    for (;;) {
      const entry = handle.readSync();
      if (!entry) return names.sort();
      names.push(entry.name);
      if (names.length > maximum) return null;
    }
  } finally { handle.closeSync(); }
}
function safeRelative(value, suffix) {
  return typeof value === 'string' && Buffer.byteLength(value) <= 240 && value.endsWith(suffix) &&
    !path.posix.isAbsolute(value) && !path.win32.isAbsolute(value) && !value.includes('\\') &&
    !value.includes('\0') && value.split('/').length <= 16 &&
    value.split('/').every(part => part && part !== '.' && part !== '..');
}
function selection(fs, root) {
  const control = path.join(root, '.semaprax-strict-law');
  if (absent(fs, control)) return { present: false, fingerprint: 'absent' };
  const revisions = path.join(control, 'revisions'), markerFile = path.join(control, 'SELECTED');
  const identities = new Map();
  const identity = value => [value.dev, value.ino, value.mode, value.uid, value.nlink].map(String);
  function hold(file, directory) {
    const value = privateStat(fs, file, directory);
    if (!value) return false;
    const fingerprint = JSON.stringify(identity(value)), previous = identities.get(file);
    if (previous && previous.fingerprint !== fingerprint) return false;
    identities.set(file, { directory, fingerprint }); return true;
  }
  if (!hold(control, true) || !hold(revisions, true) || !hold(markerFile, false) ||
      JSON.stringify(boundedNames(fs, control, 2)) !== JSON.stringify(['SELECTED', 'revisions'])) return null;
  const marker = regularBytes(fs, root, markerFile);
  if (!marker || marker.length > 2 * 1024 * 1024 || !marker.toString('utf8').endsWith('\n')) return null;
  const document = parse(marker.toString('utf8'), 2 * 1024 * 1024, true);
  const keys = ['schema','baseline_entry_digest','baseline_project_revision','proof_profile','baseline_law_set','requirements','editable_bodies','policy_digest','protection_digest'];
  if (!document || typeof document !== 'object' || Array.isArray(document) || Object.keys(document).length !== keys.length ||
      !keys.every(key => Object.hasOwn(document, key)) || document.schema !== 'semaprax.host-strict-law-selection.v1' ||
      !DIGEST.test(document.baseline_entry_digest) || !DIGEST.test(document.baseline_project_revision) ||
      !DIGEST.test(document.policy_digest) || !DIGEST.test(document.protection_digest) ||
      typeof document.proof_profile !== 'string' || typeof document.baseline_law_set !== 'string' ||
      !document.requirements || typeof document.requirements !== 'object' || Array.isArray(document.requirements) ||
      !Array.isArray(document.editable_bodies) || !document.editable_bodies.every(value => typeof value === 'string')) return null;
  const selected = path.join(revisions, document.baseline_entry_digest.slice(7));
  if (!hold(selected, true)) return null;
  const entryFile = path.join(selected, 'entry.json');
  if (!hold(entryFile, false)) return null;
  const entry = regularBytes(fs, root, entryFile);
  if (!entry || entry.length > 1024 * 1024 || !entry.toString('utf8').endsWith('\n') ||
      framed('semaprax.project-revision-store.entry-digest.v1\0', entry) !== document.baseline_entry_digest) return null;
  const header = parse(entry.toString('utf8'), 1024 * 1024, true);
  const headerKeys = ['schema','project_schema','project_revision','workspace_manifest_schema','workspace_revision','project_graph_digest','manifest','workspace_manifest','sources','limits','budget','nonclaims'];
  if (!header || typeof header !== 'object' || Array.isArray(header) || Object.keys(header).length !== headerKeys.length ||
      !headerKeys.every(key => Object.hasOwn(header, key)) || header.schema !== 'semaprax.project-revision-store-entry.v1' ||
      header.project_revision !== document.baseline_project_revision || !Array.isArray(header.sources) || header.sources.length > 16) return null;
  const expectedDirs = new Map([[selected, new Set(['entry.json','semaprax.toml','workspace-manifest.json','sources'])],
                                [path.join(selected, 'sources'), new Set()]]);
  const tracked = [[markerFile, hash(marker)], [entryFile, hash(entry)]];
  function readExact(file, length, digest, domain, cap) {
    if (!Number.isSafeInteger(length) || length < 0 || length > cap || !DIGEST.test(digest) || !hold(file, false)) return false;
    const bytes = regularBytes(fs, root, file);
    if (!bytes || bytes.length !== length || framed(domain, bytes) !== digest) return false;
    tracked.push([file, hash(bytes)]); return true;
  }
  if (!header.manifest || !header.workspace_manifest ||
      !readExact(path.join(selected, 'semaprax.toml'), header.manifest.bytes, header.manifest.digest,
                 'semaprax.project-revision-store.manifest-digest.v1\0', 65536) ||
      !readExact(path.join(selected, 'workspace-manifest.json'), header.workspace_manifest.bytes, header.workspace_manifest.digest,
                 'semaprax.project-revision-store.workspace-manifest-digest.v1\0', 1024 * 1024)) return null;
  let total = 0, previous = '';
  for (const row of header.sources) {
    if (!row || typeof row !== 'object' || Array.isArray(row) ||
        Object.keys(row).sort().join(',') !== ['bytes','path','source_digest','source_graph_schema','source_revision'].join(',') ||
        !safeRelative(row.path, '.spx') || row.path <= previous || !Number.isSafeInteger(row.bytes) || row.bytes < 0 ||
        !DIGEST.test(row.source_revision) || typeof row.source_graph_schema !== 'string') return null;
    previous = row.path; total += row.bytes;
    if (total > 16 * 1024 * 1024) return null;
    let directory = path.join(selected, 'sources');
    const parts = row.path.split('/');
    for (const part of parts.slice(0, -1)) {
      expectedDirs.get(directory).add(part);
      directory = path.join(directory, part);
      if (!expectedDirs.has(directory)) expectedDirs.set(directory, new Set());
    }
    expectedDirs.get(directory).add(parts[parts.length - 1]);
    if (!readExact(path.join(directory, parts[parts.length - 1]), row.bytes, row.source_digest,
                   'semaprax.semantic-review.source-digest.v1\0', 16 * 1024 * 1024)) return null;
  }
  let entries = 0;
  for (const [directory, expected] of expectedDirs) {
    if (!hold(directory, true)) return null;
    const names = boundedNames(fs, directory, 290 - entries);
    if (!names) return null;
    entries += names.length;
    if (JSON.stringify(names) !== JSON.stringify([...expected].sort())) return null;
  }
  for (const [file, initial] of identities) {
    const current = privateStat(fs, file, initial.directory);
    if (!current || JSON.stringify(identity(current)) !== initial.fingerprint) return null;
  }
  const identityRows = [...identities].map(([file, value]) => [path.relative(root, file), value.fingerprint]);
  return { present: true, fingerprint: hash(Buffer.from(JSON.stringify([tracked.map(([file, digest]) => [path.relative(root, file), digest]), identityRows]))) };
}

function regularBytes(fs, root, file) {
  const relative = path.relative(root, file);
  if (!relative || relative.startsWith('..' + path.sep) || relative === '..' || path.isAbsolute(relative)) return null;
  let current = root;
  for (const part of relative.split(path.sep)) {
    current = path.join(current, part);
    const info = fs.lstatSync(current);
    if (info.isSymbolicLink()) return null;
  }
  const flags = fs.constants.O_RDONLY | (fs.constants.O_NOFOLLOW || 0);
  const fd = fs.openSync(file, flags);
  try {
    const before = fs.fstatSync(fd);
    if (!before.isFile() || before.size > MAX_FILE) return null;
    const bytes = Buffer.alloc(before.size);
    let offset = 0;
    while (offset < bytes.length) {
      const count = fs.readSync(fd, bytes, offset, bytes.length - offset, null);
      if (!count) return null;
      offset += count;
    }
    const after = fs.fstatSync(fd);
    if (bytes.length !== before.size || before.dev !== after.dev || before.ino !== after.ino ||
        before.size !== after.size || before.mtimeMs !== after.mtimeMs || before.ctimeMs !== after.ctimeMs) return null;
    return bytes;
  } finally { fs.closeSync(fd); }
}
function sources(manifest) {
  if (!Buffer.isBuffer(manifest) || manifest.length > MAX_FILE) return null;
  const text = manifest.toString('utf8');
  if (!Buffer.from(text, 'utf8').equals(manifest) || text.includes('\r') || !text.endsWith('\n')) return null;
  // Ordinary SEMAPRAX dependencies are complete, local Subject-v3 JSON
  // envelopes. Bundled std and Rust crate declarations are manifest inputs;
  // this query does not fetch or build external Rust crates.
  const lines = text.split('\n'), dependencyPaths = [];
  let dependencySection = false;
  for (const line of lines) {
    if (line.startsWith('[')) { dependencySection = line === '[dependency-sources]'; continue; }
    if (dependencySection && line) {
      const match = /^[a-z][a-z0-9._-]* = "([^"\\]+\.json)"$/.exec(line);
      if (!match) return null;
      dependencyPaths.push(match[1]);
    }
  }
  if (dependencyPaths.length > 4) return null;
  const matches = lines.filter(line => line.startsWith('sources = '));
  if (matches.length !== 1) return null;
  let rows;
  try { rows = JSON.parse(matches[0].slice('sources = '.length)); } catch { return null; }
  if (!Array.isArray(rows) || !rows.length || rows.length > MAX_FILES || new Set(rows).size !== rows.length) return null;
  const all = [...rows, ...dependencyPaths];
  if (new Set(all).size !== all.length || !all.every(item => typeof item === 'string' && item.length <= 240 &&
      !path.posix.isAbsolute(item) && !item.includes('\\') && !item.includes('\0') &&
      item.split('/').every(part => part && part !== '.' && part !== '..'))) return null;
  if (!rows.every(item => item.endsWith('.spx'))) return null;
  return all;
}
function capture(fs, manifestFile, openDocument) {
  try {
    const root = path.dirname(manifestFile);
    const strictSelection = selection(fs, root);
    if (!strictSelection) return null;
    const manifest = regularBytes(fs, root, manifestFile), rows = sources(manifest);
    if (!rows) return null;
    const entries = new Map(), files = [manifestFile, ...rows.map(row => path.join(root, ...row.split('/')))];
    let total = 0;
    for (const file of files) {
      const bytes = file === manifestFile ? manifest : regularBytes(fs, root, file);
      if (!bytes || (total += bytes.length) > MAX_TOTAL) return null;
      const document = openDocument(file);
      if (document && (document.isDirty || typeof document.getText !== 'function' || !Buffer.from(document.getText(), 'utf8').equals(bytes))) return null;
      entries.set(file, { digest: hash(bytes), document: document || null, version: document?.version });
    }
    const fingerprint = hash(Buffer.from(JSON.stringify([strictSelection.fingerprint, [...entries].map(([file, value]) => [path.relative(root, file), value.digest])])));
    return { root, manifestFile, entries, fingerprint, strictSelection };
  } catch { return null; }
}
function unchanged(fs, snapshot, openDocument) {
  if (!snapshot) return false;
  try {
    const strictSelection = selection(fs, snapshot.root);
    if (!strictSelection || strictSelection.present !== snapshot.strictSelection.present || strictSelection.fingerprint !== snapshot.strictSelection.fingerprint) return false;
    for (const [file, initial] of snapshot.entries) {
      const bytes = regularBytes(fs, snapshot.root, file), current = openDocument(file);
      if (!bytes || hash(bytes) !== initial.digest || current?.isDirty ||
          (initial.document && (current !== initial.document || current.version !== initial.version)) ||
          (current && (typeof current.getText !== 'function' || !Buffer.from(current.getText(), 'utf8').equals(bytes)))) return false;
    }
    return true;
  } catch { return false; }
}
function matches(snapshot, file, bytes) { return Boolean(snapshot?.entries.has(file) && Buffer.isBuffer(bytes) && hash(bytes) === snapshot.entries.get(file).digest); }
module.exports = { capture, unchanged, sources, matches, selection };
