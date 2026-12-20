'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const snapshot = require('../project-snapshot');

const manifest = 'schema = "semaprax.manifest.v1"\n[modules]\nsources = ["src/a.spx", "src/b.spx"]\n[dependencies]\nstd.x = "=1.0.0"\n[dependency-sources]\nacme.x = "vendor/x.json"\n[rust-dependencies]\nfoo = ["1.0.0"]\n';
test('closed manifest source inventory includes local dependency subjects', () => {
  assert.deepEqual(snapshot.sources(Buffer.from(manifest)), ['src/a.spx', 'src/b.spx', 'vendor/x.json']);
  for (const bad of [manifest.replace('src/a.spx', '../x.spx'), manifest.replace('vendor/x.json', '../x.json'),
    manifest + 'sources = ["extra.spx"]\n', manifest.replace('src/a.spx', 'src/b.spx'),
    manifest.replace('acme.x = "vendor/x.json"', 'acme.x = "../escape.json"')]) {
    assert.equal(snapshot.sources(Buffer.from(bad)), null);
  }
});

test('project capture detects source, dependency, manifest and open-document drift', { skip: !(process.env.SEMAPRAX_EDITOR_BUFFER_TMP || process.env.TMPDIR) }, () => {
  const scratch = process.env.SEMAPRAX_EDITOR_BUFFER_TMP || process.env.TMPDIR;
  const root = fs.mkdtempSync(path.join(scratch, 'semaprax-project-snapshot-'));
  try {
    fs.mkdirSync(path.join(root, 'src')); fs.mkdirSync(path.join(root, 'vendor'));
    const m = path.join(root, 'semaprax.toml'), a = path.join(root, 'src/a.spx'), b = path.join(root, 'src/b.spx'), d = path.join(root, 'vendor/x.json');
    fs.writeFileSync(m, manifest); fs.writeFileSync(a, 'a'); fs.writeFileSync(b, 'b'); fs.writeFileSync(d, '{}');
    const docs = new Map(), open = file => docs.get(file);
    const first = snapshot.capture(fs, m, open); assert.ok(first); assert.equal(snapshot.unchanged(fs, first, open), true);
    for (const file of [a, b, d, m]) {
      const original = fs.readFileSync(file); fs.appendFileSync(file, 'changed');
      assert.equal(snapshot.unchanged(fs, first, open), false); fs.writeFileSync(file, original);
    }
    docs.set(b, { isDirty: true, version: 1, getText: () => 'b' });
    assert.equal(snapshot.unchanged(fs, first, open), false);
    assert.equal(snapshot.capture(fs, m, open), null);
    docs.set(b, { isDirty: false, version: 1, getText: () => 'b' });
    const openSnapshot = snapshot.capture(fs, m, open); assert.ok(openSnapshot);
    docs.set(b, { isDirty: false, version: 1, getText: () => 'b' });
    assert.equal(snapshot.unchanged(fs, openSnapshot, open), false, 'closed/reopened document is distinct');
    docs.clear();
    const control = path.join(root, '.semaprax-strict-law');
    fs.mkdirSync(control);
    assert.equal(snapshot.unchanged(fs, first, open), false, 'new host-policy selection invalidates the snapshot');
    assert.equal(snapshot.capture(fs, m, open), null, 'unmodeled host-policy store is refused');
    fs.rmdirSync(control);
    fs.unlinkSync(b); fs.symlinkSync(a, b);
    assert.equal(snapshot.capture(fs, m, open), null, 'symlink destination is not followed');
  } finally { fs.rmSync(root, { recursive: true, force: true }); }
});

function framed(domain, bytes) {
  const crypto = require('node:crypto'), length = Buffer.alloc(8);
  length.writeBigUInt64LE(BigInt(bytes.length));
  return 'sha256:' + crypto.createHash('sha256').update(domain).update(length).update(bytes).digest('hex');
}
function privateDirectory(file) { fs.mkdirSync(file); fs.chmodSync(file, 0o700); }
function privateFile(file, bytes) { fs.writeFileSync(file, bytes, { mode: 0o600 }); fs.chmodSync(file, 0o600); }
function selectedFixture(root) {
  const control = path.join(root, '.semaprax-strict-law'), revisions = path.join(control, 'revisions');
  privateDirectory(control); privateDirectory(revisions);
  const baseManifest = Buffer.from('baseline manifest\n'), workspace = Buffer.from('baseline workspace\n'), source = Buffer.from('module baseline;\n');
  const revision = 'sha256:' + 'b'.repeat(64), dummy = 'sha256:' + 'c'.repeat(64);
  const header = {
    schema:'semaprax.project-revision-store-entry.v1', project_schema:'semaprax.project.v1', project_revision:revision,
    workspace_manifest_schema:'fixture', workspace_revision:dummy, project_graph_digest:dummy,
    manifest:{digest:framed('semaprax.project-revision-store.manifest-digest.v1\0', baseManifest), bytes:baseManifest.length},
    workspace_manifest:{digest:framed('semaprax.project-revision-store.workspace-manifest-digest.v1\0', workspace), bytes:workspace.length},
    sources:[{path:'src/base.spx', source_graph_schema:'semaprax.graph.v10', source_revision:dummy,
      source_digest:framed('semaprax.semantic-review.source-digest.v1\0', source), bytes:source.length}],
    limits:{}, budget:{}, nonclaims:[]
  };
  const entry = Buffer.from(JSON.stringify(header) + '\n');
  const digest = framed('semaprax.project-revision-store.entry-digest.v1\0', entry);
  const selected = path.join(revisions, digest.slice(7));
  privateDirectory(selected); privateDirectory(path.join(selected, 'sources')); privateDirectory(path.join(selected, 'sources/src'));
  privateFile(path.join(selected, 'entry.json'), entry);
  privateFile(path.join(selected, 'semaprax.toml'), baseManifest);
  privateFile(path.join(selected, 'workspace-manifest.json'), workspace);
  const retained = path.join(selected, 'sources/src/base.spx'); privateFile(retained, source);
  const marker = Buffer.from(JSON.stringify({ schema:'semaprax.host-strict-law-selection.v1', baseline_entry_digest:digest,
    baseline_project_revision:revision, proof_profile:'fixture', baseline_law_set:'fixture', requirements:{}, editable_bodies:[],
    policy_digest:dummy, protection_digest:dummy }) + '\n');
  privateFile(path.join(control, 'SELECTED'), marker);
  return { control, revisions, selected, retained, marker, entry, source };
}

test('strict-law snapshot reads only selected revision and detects selection/store drift',
  { skip: !(process.env.SEMAPRAX_EDITOR_BUFFER_TMP || process.env.TMPDIR) || typeof process.geteuid !== 'function' }, () => {
    const scratch = process.env.SEMAPRAX_EDITOR_BUFFER_TMP || process.env.TMPDIR;
    const root = fs.mkdtempSync(path.join(scratch, 'semaprax-strict-snapshot-'));
    try {
      fs.mkdirSync(path.join(root, 'src')); fs.mkdirSync(path.join(root, 'vendor'));
      const m = path.join(root, 'semaprax.toml');
      fs.writeFileSync(m, manifest); fs.writeFileSync(path.join(root, 'src/a.spx'), 'a');
      fs.writeFileSync(path.join(root, 'src/b.spx'), 'b'); fs.writeFileSync(path.join(root, 'vendor/x.json'), '{}');
      const fixture = selectedFixture(root), open = () => undefined;
      const unrelated = path.join(fixture.revisions, 'd'.repeat(64));
      privateDirectory(unrelated); privateFile(path.join(unrelated, 'private'), 'not selected');
      const guarded = Object.create(fs);
      guarded.openSync = (file, ...args) => { if (String(file).startsWith(unrelated + path.sep)) throw new Error('unselected store read'); return fs.openSync(file, ...args); };
      const first = snapshot.capture(guarded, m, open); assert.ok(first); assert.equal(snapshot.unchanged(guarded, first, open), true);
      fs.writeFileSync(path.join(unrelated, 'private'), 'changed unrelated');
      assert.equal(snapshot.unchanged(guarded, first, open), true, 'unselected entry is not inspected');
      fs.appendFileSync(fixture.retained, 'drift');
      assert.equal(snapshot.unchanged(guarded, first, open), false);
      fs.writeFileSync(fixture.retained, fixture.source);
      assert.equal(snapshot.unchanged(guarded, first, open), true);
      const spare = fixture.retained + '.old'; fs.renameSync(fixture.retained, spare);
      privateFile(fixture.retained, fixture.source); fs.unlinkSync(spare);
      assert.equal(snapshot.unchanged(guarded, first, open), false, 'same bytes at a new inode are drift');
      const second = snapshot.capture(guarded, m, open); assert.ok(second);
      const extra = path.join(fixture.selected, 'sources/src/extra.spx'); privateFile(extra, 'extra');
      assert.equal(snapshot.unchanged(guarded, second, open), false, 'selected inventory additions are refused');
      fs.unlinkSync(extra);
      fs.appendFileSync(path.join(fixture.control, 'SELECTED'), ' ');
      assert.equal(snapshot.unchanged(guarded, second, open), false, 'marker drift is refused');
      assert.equal(snapshot.capture(guarded, m, open), null);
      const markerFile = path.join(fixture.control, 'SELECTED');
      fs.writeFileSync(markerFile, fixture.marker);
      const duplicate = fixture.marker.toString().replace('{', '{"schema":"duplicate",');
      fs.writeFileSync(markerFile, duplicate);
      assert.equal(snapshot.capture(guarded, m, open), null, 'duplicate marker members are refused');
      fs.writeFileSync(markerFile, fixture.marker);
      fs.chmodSync(fixture.retained, 0o644);
      assert.equal(snapshot.capture(guarded, m, open), null, 'non-private retained sources are refused');
      fs.chmodSync(fixture.retained, 0o600);
      const link = path.join(root, 'hardlink'); fs.linkSync(fixture.retained, link);
      assert.equal(snapshot.capture(guarded, m, open), null, 'hard-linked retained sources are refused');
      fs.unlinkSync(link);
      const entryFile = path.join(fixture.selected, 'entry.json');
      fs.appendFileSync(entryFile, ' ');
      assert.equal(snapshot.capture(guarded, m, open), null, 'entry digest mismatch is refused');
      fs.writeFileSync(entryFile, fixture.entry);
      fs.unlinkSync(fixture.retained); fs.symlinkSync(path.join(root, 'src/a.spx'), fixture.retained);
      assert.equal(snapshot.capture(guarded, m, open), null, 'retained symlink is refused');
    } finally { fs.rmSync(root, { recursive:true, force:true }); }
  });
