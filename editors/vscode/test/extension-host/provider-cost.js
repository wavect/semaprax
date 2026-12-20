'use strict';
// Real extension-host witness: capture the exact compiler responses used by
// the definition provider and compare with the full symbols response.
const vscode = require('vscode');
const fs = require('node:fs');
const path = require('node:path');
const crypto = require('node:crypto');
const { spawn } = require('node:child_process');
const assert = require('node:assert/strict');
const hash = data => 'sha256:' + crypto.createHash('sha256').update(data).digest('hex');
function fixture(count) {
  let source = 'module site_cost;\n\n// 😀 helper comment\n@id("site.helper")\nfn helper(x: i64) -> i64 { x }\n\n@id("app.main")\nfn main() -> i64 {\n';
  for (let i = 0; i < count; i++) source += `    let v${i} = helper(${i});\n`;
  return source + '    0\n}\n';
}
exports.run = async function () {
  const compiler = process.env.SPX, scratch = process.env.SEMAPRAX_EDITOR_BUFFER_TMP || process.env.TMPDIR;
  const output = process.env.SEMAPRAX_PROVIDER_COST_OUTPUT;
  assert.ok(compiler && path.isAbsolute(compiler) && fs.existsSync(compiler));
  assert.ok(scratch && path.isAbsolute(scratch) && output && path.isAbsolute(output));
  assert.equal(vscode.workspace.isTrusted, true);
  const extension = vscode.extensions.getExtension('wavect.semaprax'), api = await extension.activate();
  assert.ok(api?.checks?.callDefinitionProvider);
  const navigation = require(path.join(extension.extensionPath, 'navigation.js'));
  const original = navigation.runCommand, settings = vscode.workspace.getConfiguration('semaprax');
  const prior = settings.inspect('compilerPath')?.globalValue;
  const root = fs.mkdtempSync(path.join(scratch, 'semaprax-provider-cost-'));
  const files = ['extension.js', 'navigation.js', 'semantic-sites.js', 'editor-buffer.js', 'positions.js', 'protocol.js', 'diagnostics.js', 'project-snapshot.js'];
  const hashes = Object.fromEntries(files.map(file => [file, hash(fs.readFileSync(path.join(extension.extensionPath, file)))]));
  const before = hash(fs.readFileSync(compiler)), rows = [];
  try {
    if (prior !== compiler) await settings.update('compilerPath', compiler, vscode.ConfigurationTarget.Global);
    for (const count of [1, 16, 128]) {
      const source = fixture(count), bytes = Buffer.from(source), file = path.join(root, `case-${count}.spx`);
      fs.writeFileSync(file, bytes);
      const doc = await vscode.workspace.openTextDocument(vscode.Uri.file(file));
      const offset = Buffer.byteLength(source.slice(0, source.lastIndexOf('helper(')));
      const position = doc.positionAt(source.lastIndexOf('helper('));
      const requests = [];
      navigation.runCommand = async (...args) => {
        const result = await original(...args);
        requests.push({ operation: args[2], stdout: result.stdout, code: result.code, stderr: result.stderr });
        return result;
      };
      const location = await api.checks.callDefinitionProvider.provideDefinition(doc, position, new vscode.CancellationTokenSource().token);
      navigation.runCommand = original;
      assert.ok(location); assert.equal(doc.getText(location.range), 'helper');
      assert.equal(requests.length, 1); assert.deepEqual(requests[0].operation, ['editor-buffer', 'at', String(offset)]);
      assert.equal(requests[0].code, 0); assert.equal(requests[0].stderr, '');
      const symbols = await original(spawn, compiler, ['editor-buffer', 'symbols'], root, { stdin: bytes });
      assert.equal(symbols.code, 0); assert.equal(symbols.stderr, '');
      assert.equal(hash(fs.readFileSync(file)), hash(bytes));
      rows.push({ count, source_sha256: hash(bytes), offset, at: requests[0].stdout, symbols: symbols.stdout,
        definition_text: doc.getText(location.range) });
    }
    assert.equal(hash(fs.readFileSync(compiler)), before);
    for (const file of files) assert.equal(hash(fs.readFileSync(path.join(extension.extensionPath, file))), hashes[file]);
    fs.writeFileSync(output, JSON.stringify({ schema: 'semaprax.provider-cost-host.v1', compiler_sha256: before,
      extension: hashes, host_script_sha256: hash(fs.readFileSync(__filename)), vscode_version: vscode.version, rows }) + '\n');
  } finally {
    navigation.runCommand = original;
    if (prior !== compiler) await settings.update('compilerPath', prior, vscode.ConfigurationTarget.Global);
    fs.rmSync(root, { recursive: true, force: true });
  }
};
