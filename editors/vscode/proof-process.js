'use strict';
// Only the user-selected Python and checked driver see the two buffers.
// No workspace path or source text goes into argv, cwd or the environment.
const { spawn } = require('node:child_process');
const fs = require('node:fs/promises');
const path = require('node:path');
const { TextDecoder } = require('node:util');
const { hash } = require('./editor-buffer');
const { digest, exact, parse } = require('./protocol');

const MAX_OUTPUT = 256 * 1024;
const MAX_INPUT = 1024 * 1024;
const PROFILES = ['body', 'calls', 'induction', 'templates'];
const STATUS = { clear: 0, refuted: 3, review: 4 };
const KINDS = ['lost', 'removed', 'added', 'recovered', 'changed', 'moved', 'unchanged'];
const bad = () => new Error('Invalid proof preview response');
function check(ok) { if (!ok) throw bad(); }
function printable(s) {
  return typeof s === 'string' && s.length > 0 && !/[\u0000-\u001f\u007f-\u009f\u202a-\u202e\u2066-\u2069]/u.test(s);
}
function strings(row) { return Array.isArray(row) && row.every(printable); }

function checkSource(buf) {
  check(Buffer.isBuffer(buf) && buf.length > 0 && buf.length <= MAX_INPUT);
  new TextDecoder('utf-8', { fatal: true }).decode(buf);
}

function frame(before, after) {
  const header = Buffer.alloc(12);
  header.write('SPX1');
  for (const [i, buf] of [before, after].entries()) {
    checkSource(buf);
    header.writeUInt32BE(buf.length, 4 + 4 * i);
  }
  return Buffer.concat([header, before, after]);
}

function endpoint(row) {
  if (row === null) return;
  check(Array.isArray(row) && row.length >= 2 && row.length <= 4 && Number.isSafeInteger(row[0]) && row[0] >= 0);
  check(['proved', 'refuted', 'incomplete', 'blocked', 'conditional'].includes(row[1]));
  check(row[1] === 'proved' ? row.length === 2 : row.length >= 3);
  check(row[2] == null || printable(row[2]));
  if (row.length === 4) {
    check(Array.isArray(row[3]) && row[3].every(arg => {
      if (typeof arg === 'string') return printable(arg);
      exact(arg, ['type', 'value']);
      return printable(arg.type) && (typeof arg.value === 'boolean' || Number.isSafeInteger(arg.value));
    }));
  }
}

function parseLine(data) {
  const text = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(data);
  check(text.endsWith('\n') && text.indexOf('\n') === text.length - 1);
  return parse(text, MAX_OUTPUT, true);
}

function validate(data, code, request) {
  return validateEnvelope(parseLine(data), code, request);
}

function validateEnvelope(envelope, code, request) {
  exact(envelope, ['schema', 'authority', 'before', 'after', 'preview']);
  check(envelope.schema === 'semaprax.buffer-preview.v1' && envelope.authority === 'none' &&
    envelope.before === hash(request.before) && envelope.after === hash(request.after));
  const r = envelope.preview;
  const optional = ['changes', 'findings', 'incomplete'].filter(k => Object.hasOwn(r, k));
  exact(r, ['schema', 'profile', 'status', 'proofs', 'contracts', 'counts', 'full', ...optional]);
  check(r.schema === 'semaprax.compact-edit-preview.v1' && r.profile === request.profile && digest(r.full));
  check(Array.isArray(r.proofs) && r.proofs.length === 2 && r.proofs.every(s => ['proved', 'refuted', 'incomplete'].includes(s)));
  check(r.profile === 'body' ? ['compatible', 'breaking', 'inconclusive'].includes(r.contracts) : r.contracts === 'unchecked');
  check(r.counts && typeof r.counts === 'object' && !Array.isArray(r.counts) && Object.hasOwn(r.counts, 'lost'));
  for (const [k, n] of Object.entries(r.counts)) check(KINDS.includes(k) && Number.isSafeInteger(n) && n >= 0);
  const rows = r.changes === undefined ? [] : r.changes;
  check(Array.isArray(rows));
  for (const row of rows) {
    check(Array.isArray(row) && row.length === 5);
    const [kind, owner, phase, old, next] = row;
    check(KINDS.includes(kind) && kind !== 'unchanged' && ['requires','ensures','body','domain','decrease','dependency'].includes(phase));
    check(printable(owner) || (strings(owner) && owner.length === 3 && owner[0] === 'instance'));
    endpoint(old); endpoint(next);
    check((old === null) === (kind === 'added') && (next === null) === (kind === 'removed'));
    if (old && next) {
      if (kind === 'moved') check(old[0] !== next[0]);
      // A change can affect replay or core details omitted by both compact endpoints.
      if (kind === 'changed') check(old[0] === next[0]);
      check((kind === 'lost') === (old[1] === 'proved' && next[1] !== 'proved'));
      check((kind === 'recovered') === (old[1] !== 'proved' && next[1] === 'proved'));
    }
  }
  for (const kind of KINDS.slice(0, -1)) check(rows.filter(row => row[0] === kind).length === (r.counts[kind] || 0));
  const findings = r.findings === undefined ? [] : r.findings;
  check(Array.isArray(findings) && findings.every(f => Array.isArray(f) && f.length === 3 && printable(f[0]) && strings(f[1]) && strings(f[2])));
  check(r.incomplete === undefined || strings(r.incomplete));
  if (r.profile === 'body') {
    const breaking = findings.some(f => f[1].length);
    const pending = r.incomplete?.length || findings.some(f => f[2].length);
    check(r.contracts === (breaking ? 'breaking' : pending ? 'inconclusive' : 'compatible'));
  } else check(!findings.length && !r.incomplete?.length);
  const expected = r.proofs[1] === 'refuted' || r.contracts === 'breaking' ? 'refuted' :
    r.proofs[1] !== 'proved' || r.contracts !== 'compatible' || r.counts.lost || r.counts.removed ? 'review' : 'clear';
  check(r.status === expected && STATUS[expected] === code);
  return r;
}

function launch({ python, driver, compiler, profile }, directory, session = false) {
  const args = ['-I', '-B', driver, '--compiler', compiler, '--scratch', directory, '--profile', profile];
  if (session) args.push('--session');
  return spawn(python, args, {
    detached: true, shell: false, cwd: directory, stdio: ['pipe', 'pipe', 'pipe'],
    env: { LC_ALL: 'C', PATH: '/usr/bin:/bin', TMPDIR: directory, HOME: directory }
  });
}

function killGroup(child) {
  if (!child.pid) return;
  try { process.kill(-child.pid, 'SIGKILL'); }
  catch { child.kill('SIGKILL'); }
}

function execute(request, directory, input, timeout) {
  const { signal } = request;
  return new Promise((resolve, reject) => {
    const child = launch(request, directory);
    let failure, size = 0;
    const chunks = [];
    function stop(why) {
      if (failure) return;
      failure = new Error(why);
      killGroup(child);
    }
    const cancel = () => stop('Proof preview cancelled');
    const timer = setTimeout(() => stop('Proof preview timed out'), timeout);
    child.once('error', () => stop('Cannot start the configured proof verifier'));
    child.stdin.on('error', () => stop('Proof preview input failed'));
    child.stderr.on('data', () => stop('Proof preview refused. Check the source, profile and local tool settings.'));
    child.stdout.on('data', chunk => {
      size += chunk.length;
      if (size > MAX_OUTPUT) stop('Proof preview exceeds the response limit');
      else chunks.push(chunk);
    });
    for (const stream of [child.stdout, child.stderr]) stream.on('error', () => stop('Proof preview output failed'));
    child.once('close', code => {
      clearTimeout(timer);
      signal?.removeEventListener('abort', cancel);
      if (failure) return reject(failure);
      try { resolve(validate(Buffer.concat(chunks), code, request)); }
      catch { reject(bad()); }
    });
    signal?.addEventListener('abort', cancel, { once: true });
    if (signal?.aborted) cancel();
    else child.stdin.end(input);
  });
}

function checkSettings({ scratch, compiler, python, driver, profile }) {
  if (process.platform === 'win32') throw new Error('Proof preview needs POSIX process groups');
  check([scratch, compiler, python, driver].every(p => typeof p === 'string' && path.isAbsolute(p)) && PROFILES.includes(profile));
}

async function runProof(request, timeout = 90000) {
  checkSettings(request);
  const { before, after, scratch, signal } = request;
  const input = frame(before, after);
  const directory = await fs.mkdtemp(path.join(scratch, 'semaprax-preview-'));
  try {
    if (signal?.aborted) throw new Error('Proof preview cancelled');
    return await execute(request, directory, input, timeout);
  } finally { await fs.rm(directory, { recursive: true, force: true }); }
}
module.exports = { runProof, validate, frame, checkSource, checkSettings, launch, killGroup,
  MAX_OUTPUT, parseLine, validateEnvelope };
