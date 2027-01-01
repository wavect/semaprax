// Bounded, single-namespace document index ranked by the checked Wasm exports
// support.rank and support.score. All state belongs to one SearchIndex.
import { createHash } from "node:crypto";

const DIMENSION = 32;
const MAX_DOCUMENTS = 64;
const MAX_TEXT_BYTES = 2048;
const MAX_HITS = 3;
const NAME = /^[A-Za-z0-9_-]{1,64}$/;
const REVISION = /^[\x21-\x7e]{1,128}$/;

const sha256 = value => createHash("sha256").update(JSON.stringify(value)).digest("hex");
const hex = bytes => Buffer.from(bytes).toString("hex");

function checkName(value, label) {
  if (typeof value !== "string" || !NAME.test(value)) throw new TypeError(`invalid ${label}`);
}

function checkText(text) {
  // Lone surrogates would all encode as U+FFFD and make distinct texts look equal.
  if (typeof text !== "string" || !text.isWellFormed()) throw new TypeError("invalid text");
  if (Buffer.byteLength(text, "utf8") > MAX_TEXT_BYTES) throw new RangeError("text exceeds 2048 UTF-8 bytes");
}

function checkCount(value, max, label) {
  if (!Number.isInteger(value) || value < 1 || value > max) {
    throw new RangeError(`${label} must be an integer from 1 to ${max}`);
  }
}

function checkAbort(signal) {
  if (signal === undefined) return;
  if (!(signal instanceof AbortSignal)) throw new TypeError("invalid signal");
  signal.throwIfAborted();
}

// A misspelled field must not silently select the embedding provider.
function checkFields(request, allowed) {
  if (request === null || typeof request !== "object") throw new TypeError("invalid request");
  for (const key of Object.keys(request)) {
    if (!allowed.includes(key)) throw new TypeError(`unknown request field ${key}`);
  }
}

function copyVector(vector) {
  if (!Array.isArray(vector) || vector.length !== DIMENSION) {
    throw new TypeError(`vector must be an array of ${DIMENSION} numbers`);
  }
  const copy = Array.from(vector);
  if (!copy.every(Number.isFinite)) throw new TypeError("vector components must be finite numbers");
  if (copy.every(value => value === 0)) throw new RangeError("vector has zero norm");
  return copy;
}

// Unit-normalize, round to [-127, 127] and shift by 128. Dividing by the largest
// magnitude first keeps the norm finite and nonzero for every finite input.
function encode(vector) {
  const largest = Math.max(...vector.map(Math.abs));
  const scaled = vector.map(value => value / largest);
  const norm = Math.sqrt(scaled.reduce((sum, value) => sum + value * value, 0));
  return Uint8Array.from(scaled, value => Math.round((value / norm) * 127) + 128);
}

// Unpack one-based positions, refusing anything but min(3, count) distinct rows.
function decodePositions(packed, count) {
  if (typeof packed !== "bigint" || packed < 0n || packed >= 128n ** 3n) {
    throw new Error("support.rank rejected its input");
  }
  const value = Number(packed);
  const positions = [value % 128, Math.floor(value / 128) % 128, Math.floor(value / 16384)];
  const found = positions.slice(0, Math.min(MAX_HITS, count));
  if (found.some(position => position < 1 || position > count)
      || new Set(found).size !== found.length
      || positions.slice(found.length).some(position => position !== 0)) {
    throw new Error("support.rank returned invalid positions");
  }
  return found.map(position => position - 1);
}

export class SearchIndex {
  #runtime;
  #namespace;
  #revision;
  #provider;
  #documents = new Map();

  constructor(runtime, namespace, revision, provider = null) {
    if (typeof runtime?.call !== "function") throw new TypeError("invalid runtime");
    checkName(namespace, "namespace");
    if (typeof revision !== "string" || !REVISION.test(revision)) throw new TypeError("invalid revision");
    this.#runtime = runtime;
    this.#namespace = namespace;
    this.#revision = revision;
    this.#provider = provider;
    if (provider !== null) this.#checkProvider();
  }

  upsert(request, signal) {
    checkAbort(signal);
    checkFields(request, ["namespace", "id", "text", "revision", "vector"]);
    const { namespace, id, text, revision, vector } = request;
    this.#checkScope(namespace, revision);
    checkName(id, "id");
    checkText(text);
    const bytes = encode(vector === undefined ? this.#embed(text) : copyVector(vector));
    checkAbort(signal);
    if (!this.#documents.has(id) && this.#documents.size >= MAX_DOCUMENTS) {
      throw new RangeError(`index is full at ${MAX_DOCUMENTS} documents`);
    }
    this.#documents.set(id, Object.freeze({ id, text, bytes }));
  }

  // Returns whether a document was removed.
  remove(namespace, id) {
    this.#checkNamespace(namespace);
    checkName(id, "id");
    return this.#documents.delete(id);
  }

  search(request, signal) {
    return this.#run(request, signal).result;
  }

  // Digests let replay detect drift. They are unsigned and prove no authorship.
  receipt(request, signal) {
    return this.#run(request, signal, true).receipt;
  }

  // Recomputes the search against current state; the receipt is never trusted.
  replay(request, receipt, signal) {
    const current = this.#run(request, signal, true);
    const keys = Object.keys(current.receipt);
    if (receipt === null || typeof receipt !== "object"
        || Object.keys(receipt).length !== keys.length
        || keys.some(key => !Object.hasOwn(receipt, key) || receipt[key] !== current.receipt[key])) {
      throw new Error("receipt does not match the current request, model, index or results");
    }
    return current.result;
  }

  #checkNamespace(namespace) {
    checkName(namespace, "namespace");
    if (namespace !== this.#namespace) throw new Error("namespace does not match this index");
  }

  #checkScope(namespace, revision) {
    this.#checkNamespace(namespace);
    if (revision !== this.#revision) throw new Error("stale or mismatched model revision");
  }

  #checkProvider() {
    const provider = this.#provider;
    if (provider === null) throw new Error("vector omitted and no embedding provider is bound");
    if (typeof provider?.embed !== "function") throw new TypeError("invalid embedding provider");
    if (provider.revision !== this.#revision || provider.dimension !== DIMENSION) {
      throw new Error("embedding provider does not match the index revision and dimension");
    }
  }

  // Check the binding on both sides of the call so a changed model cannot slip in.
  #embed(text) {
    this.#checkProvider();
    const vector = copyVector(this.#provider.embed(text));
    this.#checkProvider();
    return vector;
  }

  #run(request, signal, withReceipt = false) {
    checkAbort(signal);
    checkFields(request, ["namespace", "text", "revision", "vector", "k", "scan"]);
    const { namespace, text, revision, vector, k, scan } = request;
    this.#checkScope(namespace, revision);
    checkText(text);
    checkCount(k, MAX_HITS, "k");
    checkCount(scan, MAX_DOCUMENTS, "scan");
    const supplied = vector === undefined ? null : copyVector(vector);
    const query = encode(supplied ?? this.#embed(text));
    checkAbort(signal);

    // One sorted snapshot serves both ranking and evidence. Names are ASCII, so
    // code-unit order is stable, and the kernel resolves ties to the lowest id.
    const documents = [...this.#documents.values()].sort((a, b) => (a.id < b.id ? -1 : 1));
    const scanned = documents.slice(0, scan);
    const rows = new Uint8Array(scanned.length * DIMENSION);
    scanned.forEach((document, i) => rows.set(document.bytes, i * DIMENSION));
    const ranked = decodePositions(this.#runtime.call("support.rank", query, rows), scanned.length);
    const hits = ranked.slice(0, k).map(position => {
      const { id, text, bytes } = scanned[position];
      const score = this.#runtime.call("support.score", query, bytes);
      if (typeof score !== "bigint" || score <= -1000000n) throw new Error("support.score rejected its input");
      return { id, text, score: Number(score) };
    });
    checkAbort(signal);

    const result = { hits, scanned: scanned.length, truncated: documents.length > scanned.length };
    if (!withReceipt) return { result };
    const body = {
      schema: "support-search.receipt.v1",
      namespace,
      revision,
      dimension: DIMENSION,
      request: sha256([text, supplied, hex(query), k, scan]),
      // Every stored row, including those outside the scan window.
      index: sha256(documents.map(document => [document.id, document.text, hex(document.bytes)])),
      results: sha256(result),
    };
    return { result, receipt: { ...body, digest: sha256(body) } };
  }
}
