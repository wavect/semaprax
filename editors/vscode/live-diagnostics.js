'use strict';
const { SourceIndex } = require('./positions');
const exact = (value, names) => value && typeof value === 'object' && !Array.isArray(value) &&
  Object.keys(value).length === names.length && names.every(name => Object.hasOwn(value, name));

// A projection is admitted as a whole; no partially decoded diagnostic set is
// ever published. The byte offsets belong to this exact captured input.
function records(projection, bytes) {
  if (!Buffer.isBuffer(bytes) || !exact(projection, ['status', 'diagnostics']) ||
      !['valid', 'rejected'].includes(projection.status) || !Array.isArray(projection.diagnostics) || projection.diagnostics.length > 8192) return null;
  const index = new SourceIndex(bytes), out = [];
  for (const diagnostic of projection.diagnostics) {
    if (!exact(diagnostic, ['code', 'severity', 'message', 'start', 'end']) ||
        typeof diagnostic.code !== 'string' || !/^SPX-[A-Z0-9-]+$/.test(diagnostic.code) ||
        !['error', 'warning'].includes(diagnostic.severity) || typeof diagnostic.message !== 'string' ||
        !Number.isSafeInteger(diagnostic.start) || !Number.isSafeInteger(diagnostic.end) ||
        diagnostic.start < 0 || diagnostic.start > diagnostic.end || diagnostic.end > bytes.length) return null;
    const range = index.range(diagnostic.start, diagnostic.end);
    if (!range) return null;
    out.push({ code: diagnostic.code, severity: diagnostic.severity, message: diagnostic.message, range });
  }
  if ((projection.status === 'rejected') !== out.some(d => d.severity === 'error')) return null;
  return out;
}

// At most one compiler child runs for all dirty documents. Superseded work is
// aborted; queued work waits for the child to actually exit before starting.
class Controller {
  constructor(options) { this.options = options; this.timers = new Map(); this.pending = new Map(); this.active = null; this.displayed = new Set(); this.disposed = false; }
  schedule(doc) {
    const file = doc.uri.fsPath;
    this.cancel(file);
    if (this.disposed || !this.options.allowed(doc)) return;
    // Delay the byte copy until typing pauses and bound retained snapshots.
    if (this.timers.size >= 16) this.cancel(this.timers.keys().next().value);
    const timer = setTimeout(() => {
      this.timers.delete(file);
      if (!this.options.allowed(doc) || this.options.document(file) !== doc) return;
      const snapshot = this.options.capture(doc);
      if (!snapshot) return;
      if (this.pending.size >= 2) this.pending.delete(this.pending.keys().next().value);
      this.pending.set(file, { file, doc, snapshot }); this.pump();
    }, 150);
    this.timers.set(file, timer);
  }
  cancel(file) {
    const timer = this.timers.get(file); if (timer) clearTimeout(timer);
    this.timers.delete(file); this.pending.delete(file);
    if (this.active?.file === file) this.active.controller.abort();
    this.options.clear(file); this.displayed.delete(file);
  }
  async pump() {
    if (this.active || this.disposed || !this.pending.size) return;
    const job = this.pending.values().next().value; this.pending.delete(job.file);
    const controller = new AbortController(); this.active = { ...job, controller };
    try {
      const current = () => !this.disposed && !controller.signal.aborted && this.options.allowed(job.doc) &&
        this.options.unchanged(job.snapshot, this.options.document(job.file));
      if (current()) {
        const result = await this.options.run(job.doc, job.snapshot, controller.signal);
        if (result !== null && current()) { this.options.publish(job.file, result); this.displayed.add(job.file); }
      }
    } catch { /* malformed, refused, or unavailable checks publish nothing */ }
    finally { this.active = null; this.pump(); }
  }
  reset() {
    for (const file of new Set([...this.timers.keys(), ...this.pending.keys(), ...this.displayed, ...(this.active ? [this.active.file] : [])])) this.cancel(file);
  }
  dispose() { this.disposed = true; this.reset(); }
}
module.exports = { records, Controller };
