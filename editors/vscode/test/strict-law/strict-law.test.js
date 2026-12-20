'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { spawnSync } = require('node:child_process');
const snapshot = require('../../project-snapshot');
const navigation = require('../../navigation');

test('real installed strict-law project snapshots selected inputs and rejects drift', () => {
  const scratch = process.env.SEMAPRAX_EDITOR_BUFFER_TMP;
  const driver = process.env.STRICT_LAW_DRIVER;
  const compiler = process.env.SPX;
  assert.ok(scratch && path.isAbsolute(scratch), 'set SEMAPRAX_EDITOR_BUFFER_TMP to an absolute SSD directory');
  assert.ok(driver && path.isAbsolute(driver), 'set STRICT_LAW_DRIVER to the compiled fixture driver');
  assert.ok(compiler && path.isAbsolute(compiler), 'set SPX to the prebuilt compiler');
  const root = fs.mkdtempSync(path.join(scratch, 'semaprax-strict-real-'));
  try {
    const made = spawnSync(driver, [root], { encoding:'utf8', timeout:120000, maxBuffer:1024*1024 });
    assert.equal(made.status, 0, `fixture failed: ${made.error || made.stderr}`);
    const manifest = path.join(root, 'semaprax.toml'), source = path.join(root, 'src/app.spx');
    const open = () => undefined, first = snapshot.capture(fs, manifest, open);
    assert.ok(first, 'real installed selection must be capturable');
    assert.equal(first.strictSelection.present, true);
    const generic = spawnSync(compiler, navigation.queryArguments(manifest, {}), { encoding:'utf8', timeout:120000, maxBuffer:8*1024*1024 });
    assert.notEqual(generic.status, 0, 'generic query must refuse selected policy');
    assert.match(generic.stderr, /SPX-LW150/);
    const result = spawnSync(compiler, navigation.queryArguments(manifest, {}, first.strictSelection.present), { encoding:'utf8', timeout:120000, maxBuffer:8*1024*1024 });
    assert.equal(result.status, 0, `query failed: ${result.error || result.stderr}`);
    const parsed = navigation.parseProjectQueryResult(result.stdout, root);
    assert.ok(parsed, 'real project query is accepted by the editor');
    assert.equal(parsed.schema, 'semaprax.project-query.v2');
    assert.equal(parsed.matches.find(m => m.kind === 'law').id, 'fresh.law.identity');
    const functions = spawnSync(compiler, navigation.queryArguments(manifest, { kind:'function' }, true),
      { encoding:'utf8', timeout:120000, maxBuffer:8*1024*1024 });
    assert.equal(functions.status, 0, functions.stderr);
    const filtered = navigation.parseProjectQueryResult(functions.stdout, root);
    assert.equal(filtered.schema, 'semaprax.project-query.v1');
    assert.equal(filtered.matches.length, 3);
    assert.equal(snapshot.unchanged(fs, first, open), true);
    const bytes = fs.readFileSync(source);
    fs.appendFileSync(source, '\n');
    assert.equal(snapshot.unchanged(fs, first, open), false, 'source drift refuses the old query');
    fs.writeFileSync(source, bytes);
    const again = snapshot.capture(fs, manifest, open); assert.ok(again);
    const markerFile = path.join(root, '.semaprax-strict-law/SELECTED');
    const marker = JSON.parse(fs.readFileSync(markerFile, 'utf8'));
    const selected = path.join(root, '.semaprax-strict-law/revisions', marker.baseline_entry_digest.slice(7));
    const retained = path.join(selected, 'sources/src/contracts.spx');
    fs.appendFileSync(retained, '\n');
    assert.equal(snapshot.unchanged(fs, again, open), false, 'selected retained source drift refuses the old query');
    assert.equal(snapshot.capture(fs, manifest, open), null, 'corrupted retained revision is refused');
  } finally { fs.rmSync(root, { recursive:true, force:true }); }
});
