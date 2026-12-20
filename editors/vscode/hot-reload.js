'use strict';
const { EventEmitter } = require('node:events');
const path = require('node:path');
const { parse: parseStrictJson } = require('./protocol');
const EVENTS = { start: new Set(['started', 'rejected']), status: new Set(['status', 'rejected']), plan: new Set(['candidate_admitted', 'candidate_rejected', 'unchanged', 'waiting_safe_point', 'stopped', 'rejected']), activate: new Set(['activated', 'activation_rejected', 'terminal_uncertainty', 'rejected']), invoke: new Set(['invoked', 'runtime_terminal_failure', 'rejected']), stop: new Set(['stopped', 'rejected']) };
const WATCH_STATES = new Set(['watching', 'stopped', 'failed']);
const MAX_FRAME = 8192, MAX_HISTORY = 32, MAX_PENDING = 64, STOP_GRACE_MS = 1000;
class HotReload extends EventEmitter {
  constructor(spawn, compiler, manifest, timeoutMs = 30000) {
    super();
    if (!Number.isInteger(timeoutMs) || timeoutMs < 1 || timeoutMs > 0x7fffffff) throw new Error('Invalid hot reload deadline');
    this.timeoutMs = timeoutMs;
    if (!path.isAbsolute(compiler) || !path.isAbsolute(manifest)) throw new Error('Hot reload requires absolute machine paths'); this.spawn = spawn; this.compiler = compiler; this.manifest = manifest; this.child = null; this.id = 0; this.epoch = 0; this.chunks = []; this.frameBytes = 0; this.closed = true; this.terminal = false; this.stopping = false; this.pending = new Map(); this.state = { lane:'interpreter', active:null, pending:null, dirty:false, sourceChanged:false, event:'stopped', detail:'Not started', history:[] }; }
  start() {
    if (!this.closed) throw new Error('Hot reload is already started');
    const child = this.spawn(this.compiler, ['dev', this.manifest, '--jsonl'], { shell: false, windowsHide: true, cwd: require('node:path').dirname(this.manifest), stdio: ['pipe','pipe','pipe'] });
    this.child = child; this.closed = false; this.terminal = false; this.stopping = false; const epoch = ++this.epoch;
    this.chunks = []; this.frameBytes = 0;
    // The error consumer is never removed: a late EPIPE after Stop or from a superseded epoch is consumed here.
    child.stdin.on('error', () => this.#writeFailed(epoch));
    child.stdout.on('data', chunk => this.#data(epoch, chunk));
    child.stdout.on('end', () => this.#terminal(epoch, this.frameBytes
      ? 'response stream ended inside an unterminated frame'
      : 'response stream ended without a clean stop'));
    child.stdout.on('error', () => this.#terminal(epoch, 'response stream failed'));
    child.stderr.on('error', () => this.#terminal(epoch, 'diagnostic stream failed'));
    child.stderr.on('data', () => {}); // Drain the pipe without storing or displaying child output.
    child.once('exit', () => this.#terminal(epoch, 'process exited without a clean stop'));
    child.once('error', () => this.#terminal(epoch, 'process failed'));
    return this.request('start');
  }
  request(op) {
    if (this.closed || this.terminal || !this.child) throw new Error('Hot reload is not started');
    const id = ++this.id; const frame = JSON.stringify({ schema: 'semaprax.hot-reload-control.v1', id, op }) + '\n';
    if (Buffer.byteLength(frame) > MAX_FRAME) throw new Error('Hot reload request exceeds its bound');
    if (this.pending.size >= MAX_PENDING) throw new Error('Hot reload request queue is full');
    const epoch = this.epoch;
    const timer = setTimeout(() => {
      if (this.pending.get(id)?.epoch !== epoch) return;
      this.#terminal(epoch, 'Hot reload request timed out; active state is unknown');
    }, this.timeoutMs);
    timer.unref();
    this.pending.set(id, { op, epoch, timer });
    try { this.child.stdin.write(frame, error => { if (error) this.#writeFailed(epoch); }); } catch { this.#writeFailed(epoch); }
    return id;
  }
  markDirty() { if (!this.closed) { this.state.dirty = true; this.state.detail = 'Editor has unsaved source; active code remains the last checked revision'; this.emit('status', this.detail()); } }
  markSaved() { if (!this.closed) { this.state.dirty = false; this.state.sourceChanged = true; this.state.detail = 'Saved source changed; active code may be older than the saved file'; this.emit('status', this.detail()); } }
  detail() { return { ...this.state, history: [...this.state.history] }; }
  #clearPending() {
    for (const request of this.pending.values()) clearTimeout(request.timer);
    this.pending.clear();
    this.chunks = [];
    this.frameBytes = 0;
  }
  stop() {
    if (this.closed) return;
    const child = this.child;
    const uncertain = ['terminal_uncertainty', 'unknown'].includes(this.state.event) ||
      [...this.pending.values()].some(row => row.op === 'activate');
    this.stopping = true;
    try { this.request('stop'); } catch {}
    this.closed = true;
    this.#clearPending();
    this.child = null;
    this.state = { ...this.state, event: uncertain ? 'unknown' : 'stopped', pending: null,
      detail: uncertain ? 'Activation acknowledgement was interrupted; active state is unknown' : 'Stopped' };
    if (uncertain) {
      // The grace period belongs to this process even after a new start.
      const grace = setTimeout(() => child.kill(), STOP_GRACE_MS);
      grace.unref();
      child.once('exit', () => clearTimeout(grace));
    } else child.kill();
    this.emit('status', this.detail());
    if (uncertain) this.emit('terminal', this.state.detail);
  }
  // Frames are LF-delimited wire bytes. The bound applies to each frame (LF included), never to a read chunk, and
  // decoding is strict UTF-8 on the complete frame so a code point split across reads survives intact.
  #data(epoch, chunk) {
    let offset = 0;
    while (offset < chunk.length) {
      if (this.closed || epoch !== this.epoch) return;
      const lf = chunk.indexOf(0x0a, offset), end = lf < 0 ? chunk.length : lf;
      if (this.frameBytes + (end - offset) + 1 > MAX_FRAME) return this.#terminal(epoch, 'response exceeds its bound');
      if (end > offset) { this.chunks.push(chunk.subarray(offset, end)); this.frameBytes += end - offset; }
      if (lf < 0) return;
      const line = Buffer.concat(this.chunks, this.frameBytes); this.chunks = []; this.frameBytes = 0; offset = lf + 1;
      if (!this.#frame(epoch, line)) return;
    }
  }
  #frame(epoch, line) {
    try {
      const value = parseStrictJson(new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(line), MAX_FRAME);
      if (!value || typeof value !== 'object' || Array.isArray(value)) throw Error();
      const request = this.pending.get(value.id);
      if (value.schema !== 'semaprax.hot-reload-control.v1' || !Number.isSafeInteger(value.id) ||
          value.id !== this.pending.keys().next().value || !request || request.epoch !== epoch || !EVENTS[request.op]?.has(value.event)) throw Error();
      const rejected = value.event === 'rejected';
      const terminalStop = value.event === 'stopped' && request.op === 'stop';
      const status = !rejected && !terminalStop;
      if (value.terminal_uncertainty !== undefined && typeof value.terminal_uncertainty !== 'boolean') throw Error();
      if (value.watch_state !== undefined && !WATCH_STATES.has(value.watch_state)) throw Error();
      if (value.event === 'terminal_uncertainty' && value.terminal_uncertainty === false) throw Error();
      if (value.event === 'activated' && (value.terminal_uncertainty !== false || value.watch_state !== 'watching' ||
          (this.state.pending && this.state.pending !== value.active_project_revision))) throw Error();
      if (status && (!Number.isSafeInteger(value.generation) || value.generation < 0 || !this.#revision(value.active_project_revision))) throw Error();
      const candidate = value.plan?.candidate_project_revision;
      if (candidate !== undefined && !this.#revision(candidate)) throw Error();
      if (value.terminal_uncertainty === true || value.watch_state === 'failed' || value.watch_state === 'stopped' ||
          value.event === 'terminal_uncertainty' || value.event === 'runtime_terminal_failure' || (value.event === 'stopped' && request.op === 'plan')) {
        this.#terminal(epoch, 'Hot reload session ended or reported uncertainty; active state is unknown');
        return false;
      }
      const migration = rejected && /source-Agent.*migration/i.test(String(value.message || ''));
      clearTimeout(request.timer);
      this.pending.delete(value.id);
      if (status) this.state.active = value.active_project_revision;
      this.state.pending = candidate || null;
      this.state.event = migration ? 'migration_required' : value.event;
      this.state.detail = value.event === 'candidate_rejected' ? 'Candidate rejected; previous active code remains available' : value.event === 'candidate_admitted' ? 'Checked candidate pending explicit activation' : value.event === 'waiting_safe_point' ? 'Waiting for a safe activation boundary' : value.event === 'activated' ? 'Active new checked code' : migration ? 'Source-Agent migration required; editor supports interpreter sessions only' : rejected ? String(value.message || 'Request rejected') : value.event;
      this.state.history.push({ event: this.state.event, active: this.state.active });
      if (this.state.history.length > MAX_HISTORY) this.state.history.shift();
      this.emit('status', this.detail());
    } catch { this.#terminal(epoch, 'malformed, stale, or unsolicited hot reload response'); return false; }
    return true;
  }
  #writeFailed(epoch) {
    if (this.closed || this.stopping || epoch !== this.epoch) return;
    const dispatched = [...this.pending.values()].some(row => row.op === 'activate');
    this.#terminal(epoch, dispatched ? 'Activation acknowledgement was interrupted; active state is unknown' : 'Hot reload control channel failed');
  }
  #revision(value) { return typeof value === 'string' && /^sha256:[0-9a-f]{64}$/.test(value); }
  #terminal(epoch, message) {
    if (this.closed || epoch !== this.epoch) return;
    this.terminal = true;
    this.closed = true;
    this.#clearPending();
    this.child?.kill();
    this.state = { ...this.state, event: 'unknown', pending: null, detail: message };
    this.emit('status', this.detail());
    this.emit('terminal', message);
  }
}
module.exports = { HotReload, MAX_HISTORY };
