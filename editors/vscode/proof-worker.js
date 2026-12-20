'use strict';
// One explicit preview at a time. Never retry a failed request with a new
// worker: only a subsequent command may send the editor buffer again.
const fs = require('node:fs/promises');
const path = require('node:path');
const { exact } = require('./protocol');
const { hash } = require('./editor-buffer');
const { frame, checkSource, checkSettings, launch, killGroup, MAX_OUTPUT,
  parseLine, validateEnvelope } = require('./proof-process');

function update(version, after) {
  checkSource(after);
  const header = Buffer.alloc(12);
  header.write('SPX2');
  header.writeUInt32BE(version, 4);
  header.writeUInt32BE(after.length, 8);
  return Buffer.concat([header, after]);
}

function reply(data, version, request) {
  const row = parseLine(data);
  exact(row, ['version', 'exit', 'result']);
  if (row.version !== version) throw new Error('Stale proof preview response');
  return validateEnvelope(row.result, row.exit, request);
}

// The driver also verifies compiler and proof dependency digests. Check the
// selected paths here, including Python and the loaded driver itself.
async function identity({ compiler, python, driver, scratch, profile, before, disk }) {
  const tools = await Promise.all([compiler, python, driver, scratch].map(async (file, i) => {
    const real = await fs.realpath(file);
    const s = await fs.stat(real, { bigint:true });
    if (i === 3 ? !s.isDirectory() : !s.isFile()) throw new Error('Invalid proof tool');
    const id = [file, real, s.dev, s.ino, s.mode];
    // Creating the private directory changes timestamps on the scratch root.
    if (i !== 3) id.push(s.size, s.mtimeNs, s.ctimeNs);
    return id.map(String);
  }));
  return JSON.stringify([tools, profile, disk, hash(before)]);
}

function createWorker({ timeout = 90000, idle = 60000, trusted = () => true } = {}) {
  let worker, starts = 0, requests = 0, epoch = 0;
  let cleanup = Promise.resolve(), queue = Promise.resolve();
  const stats = () => Object.freeze({ starts, requests, active: Boolean(worker) });

  function stop(w, reason = 'Proof preview cancelled') {
    if (!w || w !== worker) return;
    worker = undefined;
    clearTimeout(w.idle);
    clearInterval(w.trust);
    killGroup(w.child);
    w.child.stdin.destroy();
    w.pending?.reject(new Error(reason));
    // Keep the rejection observable to the next caller or deactivation even
    // when an idle child fails without an outstanding request.
    cleanup = w.closed.then(() => fs.rm(w.directory, { recursive:true, force:true }));
    cleanup.catch(() => {});
  }
  function retire() {
    epoch++;
    stop(worker);
    const done = queue.then(() => cleanup);
    // VS Code event listeners cannot await asynchronous disposal.
    done.catch(() => {});
    return done;
  }

  function start(request, directory, key) {
    const child = launch(request, directory, true);
    const closed = new Promise(resolve => child.once('close', resolve));
    const w = worker = { child, directory, key, closed, doc:request.doc, version:0 };
    starts++;
    const fail = reason => stop(w, reason);
    w.trust = setInterval(() => { if (!trusted()) fail(); }, 500);
    child.once('error', () => fail('Cannot start the configured proof verifier'));
    // The protocol closes normally after frame 128. Pipe data
    // can still be queued at 'exit', so only inspect completeness at 'close'.
    child.once('exit', code => {
      if (w.version !== 128 || code !== 0) fail('Proof worker exited unexpectedly');
    });
    child.once('close', code => {
      if (w.version !== 128 || code !== 0 || !w.final) fail('Proof worker closed unexpectedly');
    });
    child.stdin.on('error', () => fail('Proof preview input failed'));
    child.stderr.on('data', () => fail('Proof preview refused'));
    for (const stream of [child.stdout, child.stderr]) {
      stream.on('error', () => fail('Proof preview output failed'));
      stream.on('end', () => { if (w.version !== 128) fail('Proof worker output ended'); });
    }
    child.stdout.on('data', chunk => {
      const p = w.pending;
      if (!p || p.complete) return fail('Unsolicited proof preview response');
      if (p.size + chunk.length > MAX_OUTPUT) return fail('Proof preview exceeds the response limit');
      chunk.copy(p.data, p.size);
      p.size += chunk.length;
      const lf = chunk.indexOf(10);
      if (lf < 0) return;
      if (lf !== chunk.length - 1) return fail('Unexpected trailing proof preview data');
      p.complete = true;
      try {
        p.report = reply(p.data.subarray(0, p.size), w.version, p.request);
        if (w.version === 128) w.final = true;
        // Allow other ready pipe events (stderr, extra output, EPIPE) to
        // invalidate the response before the caller verifies tool identity.
        if (p.written) setImmediate(() => p.resolve(p.report));
      } catch { fail('Invalid proof preview response'); }
    });
    return w;
  }

  async function send(request, ticket) {
    const { signal, before, after, scratch, doc } = request;
    const valid = () => ticket === epoch && !signal?.aborted && trusted() && (!request.valid || request.valid());
    const guard = () => { if (!valid()) throw new Error('Proof preview cancelled'); };
    guard();
    let w;
    try {
      checkSettings(request);
      checkSource(before);
      checkSource(after);
      const key = await identity(request);
      guard();
      if (worker && (worker.key !== key || worker.doc !== doc)) stop(worker);
      await cleanup;
      guard();
      if (!worker) {
        const directory = await fs.mkdtemp(path.join(scratch, 'semaprax-preview-'));
        try {
          guard();
          start(request, directory, key);
        } catch (error) {
          await fs.rm(directory, { recursive:true, force:true });
          throw error;
        }
      }
      w = worker;
      clearTimeout(w.idle);
      const input = ++w.version === 1 ? frame(before, after) : update(w.version, after);
      const cancel = () => stop(w);
      signal?.addEventListener('abort', cancel, { once:true });
      const timer = setTimeout(() => stop(w, 'Proof preview timed out'), timeout);
      try {
        requests++;
        const report = await new Promise((resolve, reject) => {
          const p = w.pending = { request, resolve, reject, data:Buffer.alloc(MAX_OUTPUT), size:0 };
          // An early reply cannot excuse a short write or a broken input pipe.
          w.child.stdin.write(input, error => {
            if (error) return stop(w, 'Proof preview input failed');
            p.written = true;
            if (p.complete) setImmediate(() => resolve(p.report));
          });
        });
        w.pending = undefined;
        if (await identity(request) !== key || worker !== w) throw new Error('Proof worker or tools changed');
        guard();
        if (w.version >= 128) {
          stop(w);
          await cleanup;
        } else w.idle = setTimeout(() => stop(w), idle);
        return report;
      } finally {
        clearTimeout(timer);
        signal?.removeEventListener('abort', cancel);
      }
    } catch (error) {
      stop(worker);
      await cleanup;
      throw error;
    }
  }

  function run(request) {
    const ticket = epoch;
    const result = queue.then(() => send(request, ticket));
    queue = result.catch(() => {});
    return result;
  }
  return { run, retire, stats };
}
module.exports = { createWorker, update, reply };
