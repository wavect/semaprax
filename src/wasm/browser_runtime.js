const SPX_MIN = -(1n << 63n);
const SPX_MAX = (1n << 63n) - 1n;
const SPX_POISON_I64 = 0x5a5a5a5a5a5a5a5an;
const SPX_POISON_HANDLE = 0x5a5a5a5a;
const SPX_MAX_RUNTIME_TAG = 0x7ff;
const SPX_MAX_SLOT = 0x3ff;
const SPX_MAX_GENERATION = 0x3ff;
const SPX_MAX_DYNAMIC_STATUS = 0x7ffffffe;
const SPX_EXHAUSTED_STATUS = 0x7fffffff;
const SPX_OWNED_EXPORTS = __SEMAPRAX_OWNED_EXPORTS__;
const SPX_WASM_SHA256 = "__SEMAPRAX_WASM_SHA256__";
// The custom section of a module that takes the results below for missing memory.
const SPX_HOST_MEMORY = "semaprax.host-memory.v1";
class SpxSemanticFailure extends RangeError {
  constructor(domainId, code, message) { super(message); this.domainId = domainId; this.code = code; }
}
export function semanticStatus(error) {
  return error instanceof SpxSemanticFailure
    ? Object.freeze({ schema: "semaprax.status.v1", domain_id: error.domainId, code: error.code })
    : null;
}
const SPX_RUNTIME_TAG_ALLOCATOR_KEY = Symbol.for("semaprax.wasm-owned.runtime-tags.v1");
const spxLocalRuntimeTags = new Set();

function runtimeTagAllocator() {
  const installed = globalThis[SPX_RUNTIME_TAG_ALLOCATOR_KEY];
  if (installed !== undefined) {
    if (typeof installed !== "object" || installed === null || typeof installed.take !== "function") {
      throw new Error("SEMAPRAX runtime-tag allocator global is invalid");
    }
    return installed;
  }
  let next = 1;
  const allocator = Object.freeze({
    take() {
      if (next > SPX_MAX_RUNTIME_TAG) {
        throw new Error("SEMAPRAX owned runtime instance identity space exhausted");
      }
      return next++;
    },
  });
  Object.defineProperty(globalThis, SPX_RUNTIME_TAG_ALLOCATOR_KEY, {
    value: allocator,
    configurable: false,
    enumerable: false,
    writable: false,
  });
  return allocator;
}

async function authenticatedWasmBytes(bytes) {
  let source;
  if (bytes instanceof ArrayBuffer) {
    source = new Uint8Array(bytes);
  } else if (ArrayBuffer.isView(bytes)) {
    source = new Uint8Array(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  } else {
    throw new TypeError("SEMAPRAX instantiateBytes requires an ArrayBuffer or typed-array view");
  }
  const ownedCopy = new Uint8Array(source);
  if (globalThis.crypto === undefined || globalThis.crypto.subtle === undefined) {
    throw new Error("SEMAPRAX Web Crypto SHA-256 support is required");
  }
  const digest = new Uint8Array(await globalThis.crypto.subtle.digest("SHA-256", ownedCopy));
  const actual = Array.from(digest, byte => byte.toString(16).padStart(2, "0")).join("");
  if (actual !== SPX_WASM_SHA256) {
    throw new Error("SEMAPRAX WebAssembly artifact authentication failed");
  }
  return ownedCopy;
}

function checked(value, operation) {
  if (value < SPX_MIN || value > SPX_MAX) {
    throw new SpxSemanticFailure("semaprax.arithmetic.v1", ({ "addition overflow": 1, "subtraction overflow": 2, "multiplication overflow": 3, "negation overflow": 8 })[operation], `SEMAPRAX checked arithmetic failure: ${operation}`);
  }
  return value;
}

// Where the JavaScript engine has no memory for a value, an import gives zero, which
// no carrier is, or status 38. An older module would read that zero as a value.
function requireHostMemory(module) {
  if (WebAssembly.Module.imports(module).some(item => item.name === "spx_bytes_copy")
      && WebAssembly.Module.customSections(module, SPX_HOST_MEMORY).length === 0) {
    throw new Error(`SEMAPRAX module lacks the section ${SPX_HOST_MEMORY}: an older compiler made it, and this loader cannot run it`);
  }
}

function createByteDataRuntime(options = {}, formatSelected = false) {
  const FIXED_MEMORY_BYTES = 131072;
  const OWNED_UTF8_LITERAL_BASE = 196608;
  const OWNED_UTF8_MEMORY_BYTES = 262144;
  const entries = new Map();
  const maxLiveEntries = boundedLimit(
    options.maxOwnedByteEntries === undefined && formatSelected ? 64 : options.maxOwnedByteEntries,
    formatSelected ? 64 : 16, "owned-byte-entry");
  const encoder = new TextEncoder();
  let nextToken = 1;
  let instance = null;
  const decode = carrier => {
    if (typeof carrier !== "bigint") throw new TypeError("SEMAPRAX byte carrier is not i64");
    const word = BigInt.asUintN(64, carrier);
    const length = Number(word & 0xffffffffn);
    const root = Number((word >> 32n) & 0xffffffffn);
    // Plain fixed-memory roots are invocation inputs and retain the 64 KiB
    // external-root limit. Owned handles and their checked range descriptors
    // may carry the longest text. The module bounds `Bytes` itself.
    const maximum = (root & 0xc0000000) === 0 ? 65536 : 16777216;
    if (length > maximum) throw new Error("SEMAPRAX byte carrier length invariant");
    return { carrier: word, length, root, tagged: (root & 0x80000000) !== 0, token: root & 0x7fffffff };
  };
  const memory = () => {
    const candidate = instance?.exports.__spx_byte_memory;
    if (!(candidate instanceof WebAssembly.Memory)
        || (candidate.buffer.byteLength !== FIXED_MEMORY_BYTES
            && candidate.buffer.byteLength !== OWNED_UTF8_MEMORY_BYTES)) {
      throw new Error("SEMAPRAX fixed byte memory invariant");
    }
    return new Uint8Array(candidate.buffer);
  };
  const resolve = decoded => {
    if (!decoded.tagged || decoded.token === 0) throw new Error("SEMAPRAX owned Bytes token invariant");
    const entry = entries.get(decoded.token);
    if (!(entry instanceof Uint8Array) || entry.byteLength !== decoded.length) {
      throw new Error("SEMAPRAX stale or malformed owned Bytes carrier");
    }
    return entry;
  };
  const fixed = decoded => {
    const bytes = memory();
    if (decoded.root <= FIXED_MEMORY_BYTES - decoded.length) {
      return bytes.subarray(decoded.root, decoded.root + decoded.length);
    }
    // Aggregate owned String literals are compiler-authored data in the fourth
    // fixed page. Only the exact 256 KiB String profile can address this
    // declared table; all ordinary borrowed Byte roots remain in pages 0..1.
    if (bytes.byteLength === OWNED_UTF8_MEMORY_BYTES
        && decoded.root >= OWNED_UTF8_LITERAL_BASE
        && decoded.root < OWNED_UTF8_MEMORY_BYTES
        && decoded.root <= OWNED_UTF8_MEMORY_BYTES - decoded.length) {
      return bytes.subarray(decoded.root, decoded.root + decoded.length);
    }
    throw new Error("SEMAPRAX fixed byte range invariant");
  };
  // A view, which holds only until the module runs again.
  const read = decoded => {
    if (decoded.tagged) return resolve(decoded);
    if ((decoded.root & 0xc0000000) === 0x40000000) {
      // The guest validates the descriptor against its private binding globals
      // immediately before this synchronous import. The adapter independently
      // replays the carrier-to-memory identity, shape, and extent checks before
      // it reads either guest memory or an authenticated owned entry.
      const pointer = (decoded.root & 0xffff) * 8;
      if (pointer > FIXED_MEMORY_BYTES - 32) throw new Error("SEMAPRAX byte range descriptor bounds invariant");
      const bytes = memory();
      const descriptor = new DataView(bytes.buffer, bytes.byteOffset + pointer, 32);
      const identity = descriptor.getUint32(0, true);
      const self = descriptor.getUint32(4, true);
      const carrierIdentity = (decoded.root >>> 16) & 0x1fff;
      if (identity === 0 || identity !== carrierIdentity || self !== pointer) {
        throw new Error("SEMAPRAX byte range descriptor identity invariant");
      }
      const ultimate = decode(descriptor.getBigInt64(8, true));
      const offset = descriptor.getBigUint64(16, true);
      const length = descriptor.getBigUint64(24, true);
      if (length !== BigInt(decoded.length)) throw new Error("SEMAPRAX byte range descriptor length invariant");
      if ((ultimate.root & 0xc0000000) === 0x40000000) {
        throw new Error("SEMAPRAX nested byte range descriptor invariant");
      }
      if (offset > BigInt(ultimate.length) || length > BigInt(ultimate.length) - offset) {
        throw new Error("SEMAPRAX byte range descriptor extent invariant");
      }
      const root = ultimate.tagged ? resolve(ultimate) : fixed(ultimate);
      const start = Number(offset);
      return root.subarray(start, start + Number(length));
    }
    return fixed(decoded);
  };
  const validUtf8 = bytes => {
    for (let index = 0; index < bytes.length;) {
      const first = bytes[index++];
      let extra, minimum, scalar;
      if (first < 128) continue;
      if (first >= 194 && first <= 223) { extra = 1; minimum = 128; scalar = first & 31; }
      else if (first >= 224 && first <= 239) { extra = 2; minimum = 2048; scalar = first & 15; }
      else if (first >= 240 && first <= 244) { extra = 3; minimum = 65536; scalar = first & 7; }
      else return false;
      if (index + extra > bytes.length) return false;
      for (let count = 0; count < extra; count++) {
        const byte = bytes[index++];
        if ((byte & 192) !== 128) return false;
        scalar = (scalar << 6) | (byte & 63);
      }
      if (scalar < minimum || scalar > 1114111 || (scalar >= 55296 && scalar <= 57343)) return false;
    }
    return true;
  };
  // An owned text never changes, so its bytes are validated once.
  const validated = new WeakSet();
  const stringBytes = carrier => {
    const bytes = read(decode(carrier));
    if (validated.has(bytes)) return bytes;
    if (!validUtf8(bytes)) throw new Error("SEMAPRAX String UTF-8 invariant");
    validated.add(bytes);
    return bytes;
  };
  // The JavaScript engine reports missing memory as a RangeError. The operation then
  // gives `none` and has changed nothing that the program can still read, and the
  // module releases the owners of the call.
  const orNone = (none, operation) => (a, b, c, d, e, f) => {
    try {
      return operation(a, b, c, d, e, f);
    } catch (error) {
      // A call stack that is too deep is one too, but no missing value.
      if (!(error instanceof RangeError) || /call stack/.test(error.message)) throw error;
      return none;
    }
  };
  // A join onto the newest text of an earlier join extends that buffer, which
  // keeps the bytes of every older view. A repeated append is then linear.
  const joinedLengths = new WeakMap();
  const join = (left, right) => {
    const length = left.byteLength + right.byteLength;
    const appends = joinedLengths.get(left.buffer) === left.byteLength;
    let buffer = left.buffer;
    if (!appends || buffer.byteLength < length) {
      buffer = new ArrayBuffer(appends ? Math.min(2 * length, 16777216) : length);
      new Uint8Array(buffer).set(left, 0);
    }
    const joined = new Uint8Array(buffer, 0, length);
    joined.set(right, left.byteLength);
    joinedLengths.set(buffer, length);
    validated.add(joined);
    return joined;
  };
  const allocate = (bytes, adopted = false) => {
    if (!(bytes instanceof Uint8Array) || bytes.byteLength > 16777216) {
      throw new Error("SEMAPRAX owned Bytes length invariant");
    }
    if (entries.size >= maxLiveEntries) throw new Error("SEMAPRAX owned Bytes live entry limit exceeded");
    if (nextToken > 0x7fffffff) throw new Error("SEMAPRAX owned Bytes token space exhausted");
    const token = nextToken++;
    const owned = adopted ? bytes : new Uint8Array(bytes);
    if (validated.has(bytes)) validated.add(owned);
    entries.set(token, owned);
    const root = 0x80000000n | BigInt(token);
    return BigInt.asIntN(64, (root << 32n) | BigInt(owned.byteLength));
  };
  // The compiler selects this private import only for a checked literal
  // format worker. Zero is its allocation-failure signal; all other byte
  // imports keep their existing invariant behavior and ABI.
  const formatStep = (operation, left, right) => {
    if (!Number.isInteger(operation) || typeof left !== "bigint" || typeof right !== "bigint") {
      throw new TypeError("SEMAPRAX literal format import shape invariant");
    }
    let bytes;
    try {
      if (operation === 0) {
        if (right !== 0n) throw new Error("SEMAPRAX literal format copy operand invariant");
        bytes = read(decode(left));
      } else if (operation === 1) {
        const a = stringBytes(left), b = stringBytes(right);
        if (a.byteLength > 16777216 - b.byteLength) return 0n;
        bytes = new Uint8Array(a.byteLength + b.byteLength);
        bytes.set(a, 0); bytes.set(b, a.byteLength);
      } else if (operation === 2 || operation === 3) {
        if (right !== 0n) throw new Error("SEMAPRAX literal format numeric operand invariant");
        bytes = encoder.encode((operation === 3 ? BigInt.asUintN(64, left) : left).toString());
      } else {
        throw new Error("SEMAPRAX literal format operation invariant");
      }
      if (bytes.byteLength > 16777216 || entries.size >= maxLiveEntries || nextToken > 0x7fffffff) return 0n;
      return allocate(bytes);
    } catch (failure) {
      if (failure instanceof RangeError) return 0n;
      throw failure;
    }
  };
  const textNumber = (value, unsigned) => {
    if (typeof value !== "bigint") throw new TypeError("SEMAPRAX numeric String input is not i64");
    if (BigInt.asIntN(64, value) !== value) throw new Error("SEMAPRAX numeric String input range invariant");
    return allocate(encoder.encode((unsigned ? BigInt.asUintN(64, value) : value).toString()));
  };
  const beginsWith = (value, prefix) => {
    if (prefix.byteLength > value.byteLength) return 0;
    for (let index = 0; index < prefix.byteLength; index++) {
      if (value[index] !== prefix[index]) return 0;
    }
    return 1;
  };
  // Crochemore-Perrin two-way search. Work in bytes even when from is
  // inside a scalar. No search table or temporary copy of either input.
  const findBytes = (value, needle, from) => {
    const size = needle.length, last = value.length - size;
    if (size === 0) return from;
    if (from > last) return -1;
    if (size === 1) return value.indexOf(needle[0], from);

    // Take the later maximal suffix under the two byte orders. Its start
    // is the critical cut, and its period is a candidate for the full word.
    let cut = 0, period = 1;
    for (let order = 0; order < 2; order++) {
      let suffix = 0, rival = 1, equal = 0, step = 1;
      while (rival + equal < size) {
        const a = needle[suffix + equal], b = needle[rival + equal];
        if (a === b) {
          if (++equal === step) { rival += step; equal = 0; }
        } else if (order === 0 ? a > b : a < b) {
          rival += equal + 1;
          equal = 0;
          step = rival - suffix;
        } else {
          suffix = rival++;
          equal = 0;
          step = 1;
        }
      }
      if (suffix > cut || order === 0) { cut = suffix; period = step; }
    }

    // A periodic shift preserves this much of the already matched suffix.
    // Otherwise a full right match permits a long shift with no reuse.
    let overlap = size - period;
    for (let i = 0; i < cut; i++) {
      if (needle[i] !== needle[i + period]) {
        period = Math.max(cut - 1, size - cut) + 1;
        overlap = 0;
        break;
      }
    }
    let known = 0;
    while (from <= last) {
      let i = Math.max(cut, known);
      while (i < size && needle[i] === value[from + i]) i++;
      if (i < size) {
        from += i - cut + 1;
        known = 0;
      } else {
        i = cut;
        while (i > known && needle[i - 1] === value[from + i - 1]) i--;
        if (i <= known) return from;
        from += period;
        known = overlap;
      }
    }
    return -1;
  };
  // Checked toolkit imports return selected status; they never throw a
  // recoverable semantic failure past the compiler's cleanup transitions.
  const toolkitOutput = (offset, size = 8) => {
    const bytes = memory();
    if (!Number.isInteger(offset) || offset < 65536 || offset % 8 !== 0 || offset > 131072 - size) {
      throw new Error("SEMAPRAX checked text output slot invariant");
    }
    return new DataView(bytes.buffer, offset, size);
  };
  const textBoundary = (bytes, index) => index === bytes.length || (bytes[index] & 192) !== 128;
  const textRange = (value, length) => typeof value === "bigint" && value >= 0n && value <= BigInt(length);
  const textWhitespace = byte => byte === 32 || (byte >= 9 && byte <= 13);
  let fileOperations = 0;
  const fileReadText = (carrier, offset) => {
    const output = toolkitOutput(offset);
    const path = read(decode(carrier));
    // Absence of authority precedes path/budget validation, as on native and interpreter.
    const provider = options.fileReadText;
    if (provider === undefined) return 70;
    if (provider === null || typeof provider.read !== "function") throw new TypeError("SEMAPRAX file text provider invariant");
    if (fileOperations >= 64) return 68;
    fileOperations++;
    if (path.length === 0 || path.length > 4096 || path.includes(0) || path.includes(92) || path.includes(58)) return 65;
    let start = 0;
    for (let index = 0; index <= path.length; index++) {
      if (index === path.length || path[index] === 47) {
        const length = index - start;
        if (length === 0 || (length === 1 && path[start] === 46) || (length === 2 && path[start] === 46 && path[start + 1] === 46)) return 65;
        start = index + 1;
      }
    }
    // A copied path grants only this declared call; no Node/browser filesystem is consulted.
    const asked = orNone(null, () => path.slice())();
    if (asked === null) return 69;
    const result = provider.read(asked, 1048576);
    if (result === null || typeof result !== "object" || typeof result.ok !== "boolean") throw new TypeError("SEMAPRAX file text provider result invariant");
    if (!result.ok) {
      if (!Number.isInteger(result.code) || result.code < 1 || result.code > 7) throw new TypeError("SEMAPRAX file text provider status invariant");
      return 64 + result.code;
    }
    const supplied = result.bytes;
    if (!(supplied instanceof Uint8Array) || Object.getPrototypeOf(supplied) !== Uint8Array.prototype
        || Object.getPrototypeOf(supplied.buffer) !== ArrayBuffer.prototype || supplied.buffer.resizable === true) {
      throw new TypeError("SEMAPRAX file text provider bytes invariant");
    }
    new DataView(supplied.buffer, supplied.byteOffset, 0); // Reject detached provider views.
    if (supplied.length > 1048576) return 68;
    return orNone(38, () => {
      const snapshot = new Uint8Array(supplied);
      if (!validUtf8(snapshot)) return 25;
      output.setBigInt64(0, allocate(snapshot, true), true);
      return 0;
    })();
  };
  // Private Map/Set arena: tokens never enter the frozen Bytes drop protocol.
  const collections = new Map();
  let collectionTag = null;
  const maxCollections = boundedLimit(options.maxOwnedCollections, 16, "owned-collection");
  const maxCollectionBytes = boundedLimit(options.maxOwnedCollectionBytes, 67108864, "owned-collection-byte");
  let nextCollection = 1n, collectionBytes = 0;
  const collectionAtom = (tag, word) => {
    if (typeof word !== "bigint") throw new TypeError("SEMAPRAX collection atom is not i64");
    if (tag === 1) return stringBytes(word);
    if (tag === 2) return BigInt.asIntN(64, word);
    if (tag === 3) { if (word !== 0n && word !== 1n) throw new Error("SEMAPRAX collection bool invariant"); return word; }
    if (tag === 4) { const v = BigInt.asIntN(32, word); if (v !== word) throw new Error("SEMAPRAX collection i32 invariant"); return v; }
    if (tag === 5 && (word < 0n || word > 255n)) throw new Error("SEMAPRAX collection u8 invariant");
    if (tag === 7 && (word < 0n || word > 1114111n || (word >= 55296n && word <= 57343n))) throw new Error("SEMAPRAX collection char invariant");
    if (tag === 8 && BigInt.asUintN(32, word) !== word) throw new Error("SEMAPRAX collection f32 bits invariant");
    if (tag < 4 || tag > 9) throw new Error("SEMAPRAX collection atom tag invariant");
    return BigInt.asUintN(64, word);
  };
  // BEGIN shared sorted collection storage
  const collectionOrder = (tag, a, b) => {
    if (tag !== 1) return a < b ? -1 : a > b ? 1 : 0;
    const n = Math.min(a.length, b.length);
    for (let i = 0; i < n; i++) if (a[i] !== b[i]) return a[i] < b[i] ? -1 : 1;
    return a.length < b.length ? -1 : a.length > b.length ? 1 : 0;
  };
  // Up to collectionChunk entries a map is one sorted chunk. A larger one keeps
  // its entries in `chunks` of the same shape, with the rank of the first entry
  // of each in `starts`, so a change moves the IDs of one chunk at any size.
  const collectionChunk = 4096;
  // Each chunk has a number for every key, in `marks` by slot, so a search
  // reads few keys: a smaller mark is a smaller key, and equal marks decide
  // nothing. The mark of a text is its six bytes after `prefix`, which all keys
  // of the map share. A text without the prefix has NaN, which decides nothing;
  // storing one shortens the prefix, of at most 64 bytes, and marks all anew.
  const collectionMark = (map, key) => {
    if (map.keyTag !== 1) return Number(key);
    const prefix = map.prefix, skip = prefix.length;
    for (let i = 0; i < skip; i++) if (key[i] !== prefix[i]) return NaN;
    const left = key.length - skip;
    let mark = 0;
    for (let i = 0; i < 6; i++) mark = mark * 256 + (i < left ? key[skip + i] : 0);
    return mark;
  };
  const collectionShared = (a, b) => {
    let n = 0;
    while (n < 64 && n < a.length && n < b.length && a[n] === b[n]) n++;
    return a.slice(0, n);
  };
  // In a chunk, a rank selects a slot ID. All IDs, including spare ones, form a
  // permutation of 0..length-1.
  // Entry objects stay put while the compact ID ring moves in bulk.
  const collectionPos = (map, rank) => {
    const at = map.head + rank, length = map.order.length;
    return at < length ? at : at - length;
  };
  const collectionSlot = (map, rank) => map.order === null ? rank : map.order[collectionPos(map, rank)];
  // The chunk that holds `rank`, or the last one for the rank at the end.
  const collectionPart = (map, rank) => {
    let low = 0, high = map.chunks.length;
    while (high - low > 1) {
      const mid = (low + high) >>> 1;
      if (map.starts[mid] <= rank) low = mid; else high = mid;
    }
    return low;
  };
  const collectionAt = (map, rank) => {
    if (map.chunks === null) return map.entries[collectionSlot(map, rank)];
    const at = collectionPart(map, rank), chunk = map.chunks[at];
    return chunk.entries[collectionSlot(chunk, rank - map.starts[at])];
  };
  const collectionReplace = (map, rank, entry) => {
    const at = map.chunks === null ? -1 : collectionPart(map, rank);
    const chunk = at < 0 ? map : map.chunks[at];
    chunk.entries[collectionSlot(chunk, at < 0 ? rank : rank - map.starts[at])] = entry;
  };
  const collectionGrow = map => {
    const n = map.size;
    // Append-only sequences use their rank directly. The first interior
    // edit can therefore arrive at any size, even a full map on removal.
    let length = 4;
    while (length <= n) length *= 2;
    const grown = new Uint16Array(Math.min(map.capacity, length));
    if (map.order !== null) {
      grown.set(map.order.subarray(map.head));
      grown.set(map.order.subarray(0, map.head), n - map.head);
    }
    for (let i = map.order === null ? 0 : n; i < grown.length; i++) grown[i] = i;
    map.order = grown;
    map.head = 0;
  };
  // Copy overlapping runs in logical order for a left shift, backwards
  // for a right shift. Split at either end of the physical array.
  const collectionShift = (map, to, from, count) => {
    const slots = map.order, left = to < from;
    while (count > 0) {
      const offset = left ? 0 : count - 1;
      const dst = collectionPos(map, to + offset), src = collectionPos(map, from + offset);
      if (left) {
        const part = Math.min(count, slots.length - src, slots.length - dst);
        slots.copyWithin(dst, src, src + part);
        to += part;
        from += part;
        count -= part;
      } else {
        const part = Math.min(count, src + 1, dst + 1);
        slots.copyWithin(dst + 1 - part, src + 1 - part, src + 1);
        count -= part;
      }
    }
  };
  const collectionPut = (map, index, entry) => {
    if (map.order === null && index === map.size) {
      map.entries.push(entry);
      map.size++;
      return;
    }
    if (map.order === null || map.size === map.order.length) collectionGrow(map);
    const slots = map.order;
    let spare;
    if (index < map.size - index) {
      map.head = map.head === 0 ? slots.length - 1 : map.head - 1;
      spare = slots[map.head];
      collectionShift(map, 0, 1, index);
    } else {
      spare = collectionSlot(map, map.size);
      collectionShift(map, index + 1, index, map.size - index);
    }
    slots[collectionPos(map, index)] = spare;
    map.entries[spare] = entry;
    map.size++;
  };
  const collectionTake = (map, index) => {
    if (map.order === null) {
      if (index === map.size - 1) {
        map.size--;
        return map.entries.pop();
      }
      collectionGrow(map);
    }
    const spare = collectionSlot(map, index), removed = map.entries[spare];
    const last = map.size - 1;
    if (index < last - index) {
      collectionShift(map, 1, 0, index);
      map.order[map.head] = spare;
      map.head = collectionPos(map, 1);
    } else {
      collectionShift(map, index, index + 1, last - index);
      map.order[collectionPos(map, last)] = spare;
    }
    map.entries[spare] = undefined;
    map.size--;
    return removed;
  };
  const collectionDense = (map, entries) => {
    const marks = new Float64Array(collectionChunk);
    for (let i = 0; i < entries.length; i++) marks[i] = collectionMark(map, entries[i][0]);
    return { capacity: collectionChunk, entries, order: null, head: 0, size: entries.length, marks };
  };
  const collectionRows = (chunk, from, to) => {
    const rows = [];
    for (let rank = from; rank < to; rank++) rows.push(chunk.entries[collectionSlot(chunk, rank)]);
    return rows;
  };
  // `firsts` has the mark of the first key of each chunk, beside `starts`.
  const collectionFirst = chunk => chunk.size === 0 ? NaN : chunk.marks[collectionSlot(chunk, 0)];
  const collectionDivide = map => {
    if (map.keyTag === 1) map.prefix = collectionShared(collectionAt(map, 0)[0], collectionAt(map, map.size - 1)[0]);
    const chunks = [];
    map.starts = [];
    for (let from = 0; from < map.size; from += collectionChunk) {
      chunks.push(collectionDense(map, collectionRows(map, from, Math.min(map.size, from + collectionChunk))));
      map.starts.push(from);
    }
    map.chunks = chunks;
    map.firsts = chunks.map(collectionFirst);
    map.entries = [];
    map.order = null;
    map.head = 0;
  };
  const collectionInsert = (map, index, entry) => {
    map.edge = index === map.size ? 1 : index === 0 ? -1 : 0;
    if (map.chunks === null && map.size < collectionChunk) return collectionPut(map, index, entry);
    if (map.chunks === null) collectionDivide(map);
    let mark = collectionMark(map, entry[0]);
    if (mark !== mark) {
      map.prefix = collectionShared(map.prefix, entry[0]);
      for (const chunk of map.chunks)
        for (let rank = 0; rank < chunk.size; rank++) {
          const slot = collectionSlot(chunk, rank);
          chunk.marks[slot] = collectionMark(map, chunk.entries[slot][0]);
        }
      map.firsts = map.chunks.map(collectionFirst);
      mark = collectionMark(map, entry[0]);
    }
    let at = collectionPart(map, index), place = index - map.starts[at], chunk = map.chunks[at];
    if (chunk.size === collectionChunk) {
      // At either end of the map the full chunk stays, so sorted input packs.
      const half = index === map.size ? collectionChunk : index === 0 ? 0 : collectionChunk / 2;
      if (half === 0) {
        map.chunks.unshift(collectionDense(map, []));
        map.starts.unshift(0);
        map.firsts.unshift(NaN);
      } else {
        map.chunks.splice(at + 1, 0, collectionDense(map, collectionRows(chunk, half, collectionChunk)));
        map.starts.splice(at + 1, 0, map.starts[at] + half);
        map.firsts.splice(at + 1, 0, collectionFirst(map.chunks[at + 1]));
        if (half < collectionChunk) map.chunks[at] = collectionDense(map, collectionRows(chunk, 0, half));
        if (place > half || half === collectionChunk) {
          at++;
          place -= half;
        }
      }
      chunk = map.chunks[at];
    }
    collectionPut(chunk, place, entry);
    chunk.marks[collectionSlot(chunk, place)] = mark;
    if (place === 0) map.firsts[at] = mark;
    map.size++;
    for (let next = at + 1; next < map.starts.length; next++) map.starts[next]++;
  };
  // Join the chunks `at` and `at + 1` where they fill half a chunk or less.
  const collectionJoin = (map, at) => {
    const left = map.chunks[at], right = map.chunks[at + 1];
    if (left === undefined || right === undefined || left.size + right.size > collectionChunk / 2) return;
    const rows = collectionRows(left, 0, left.size).concat(collectionRows(right, 0, right.size));
    let joined;
    // Without memory for it both chunks stay.
    try { joined = collectionDense(map, rows); } catch (error) { if (error instanceof RangeError) return; throw error; }
    map.chunks.splice(at, 2, joined);
    map.starts.splice(at + 1, 1);
    map.firsts.splice(at + 1, 1);
  };
  const collectionRemove = (map, index) => {
    if (map.chunks === null && map.size > collectionChunk) collectionDivide(map);
    if (map.chunks === null) return collectionTake(map, index);
    const at = collectionPart(map, index), chunk = map.chunks[at];
    const removed = collectionTake(chunk, index - map.starts[at]);
    map.size--;
    for (let next = at + 1; next < map.starts.length; next++) map.starts[next]--;
    map.firsts[at] = collectionFirst(chunk);
    if (chunk.size === 0 && map.chunks.length > 1) {
      map.chunks.splice(at, 1);
      map.starts.splice(at, 1);
      map.firsts.splice(at, 1);
    } else if (chunk.size <= collectionChunk / 2) {
      collectionJoin(map, at);
      collectionJoin(map, at - 1);
    }
    return removed;
  };
  const collectionFindMarked = (map, key) => {
    const mark = collectionMark(map, key), tag = map.keyTag;
    const chunks = map.chunks, firsts = map.firsts;
    let first = 0, last = chunks.length;
    while (last - first > 1) {
      const mid = (first + last) >>> 1, held = firsts[mid];
      const order = held < mark ? -1 : held > mark ? 1 : collectionOrder(tag, chunks[mid].entries[collectionSlot(chunks[mid], 0)][0], key);
      if (order <= 0) first = mid; else last = mid;
    }
    const chunk = chunks[first], marks = chunk.marks;
    let low = 0, high = chunk.size;
    while (low < high) {
      const mid = (low + high) >>> 1, slot = collectionSlot(chunk, mid), held = marks[slot];
      const order = held < mark ? -1 : held > mark ? 1 : collectionOrder(tag, chunk.entries[slot][0], key);
      if (order === 0) return { index: map.starts[first] + mid, found: true };
      if (order < 0) low = mid + 1; else high = mid;
    }
    return { index: map.starts[first] + low, found: false };
  };
  const collectionFind = (map, key, updating) => {
    let low = 0, high = map.size;
    // A previous insertion predicts one comparison, never a result.
    if (updating && map.edge !== 0 && high > 0) {
      const end = map.edge > 0 ? high - 1 : 0;
      const order = collectionOrder(map.keyTag, collectionAt(map, end)[0], key);
      if (order === 0) return { index: end, found: true };
      if (order < 0) low = end + 1; else high = end;
    }
    if (map.chunks !== null && low < high) return collectionFindMarked(map, key);
    while (low < high) {
      const mid = (low + high) >>> 1, order = collectionOrder(map.keyTag, map.entries[collectionSlot(map, mid)][0], key);
      if (order === 0) return { index: mid, found: true };
      if (order < 0) low = mid + 1; else high = mid;
    }
    return { index: low, found: false };
  };
  // END shared sorted collection storage
  const collectionTextSize = entry => (entry[0] instanceof Uint8Array ? entry[0].length : 0) + (entry[1] instanceof Uint8Array ? entry[1].length : 0);
  const collectionOut = (output, tag, atom) => output.setBigInt64(0, tag === 1 ? allocate(atom) : BigInt.asIntN(64, atom), true);
  const collectionDrop = token => {
    const map = collections.get(token); if (!map) throw new Error("SEMAPRAX stale collection token");
    // Only successful mutations change the charge carried by this owner.
    collectionBytes -= map.textBytes;
    collections.delete(token);
  };
  const collectionOutput = offset => {
    const bytes = memory();
    if (!Number.isInteger(offset) || offset < 65536 || offset % 8 !== 0 || offset > 131072 - 8) throw new Error("SEMAPRAX collection output slot invariant");
    return new DataView(bytes.buffer, offset, 8);
  };
  const collectionChecked = orNone(38, (op, kind, token, keyWord, valueWord, offset) => {
    if (!Number.isInteger(op) || op < 1 || op > 9 || !Number.isInteger(kind) || (kind & ~0x1ffff) !== 0) throw new Error("SEMAPRAX collection operation invariant");
    const keyTag = kind & 255, valueTag = (kind >>> 8) & 255, legacy = (kind & 65536) !== 0;
    if (keyTag < 1 || keyTag > 3 || valueTag < 1 || valueTag > 9 || (legacy && (keyTag !== 1 || valueTag !== 2))) throw new Error("SEMAPRAX collection type invariant");
    const output = collectionOutput(offset), failure = code => (legacy ? 25 : 29) + code;
    if (op === 1) {
      if (keyWord < 0n || keyWord > (legacy ? 1048576n : 65536n)) return failure(3);
      if (collections.size >= maxCollections || nextCollection > 0xffffffffn) throw new Error("SEMAPRAX collection arena exhausted");
      if (collectionTag === null) collectionTag = runtimeTagAllocator().take();
      const handle = 0x6000000000000000n | (BigInt(collectionTag) << 32n) | nextCollection++;
      collections.set(handle, { keyTag, valueTag, legacy, capacity: Number(keyWord), textBytes: 0, entries: [], order: null, head: 0, size: 0, edge: 0, chunks: null, starts: null, firsts: null, prefix: null }); output.setBigInt64(0, handle, true); return 0;
    }
    const map = collections.get(token);
    if (!map || map.keyTag !== keyTag || map.valueTag !== valueTag || map.legacy !== legacy) throw new Error("SEMAPRAX collection token/type invariant");
    if (op === 7) { output.setBigInt64(0, BigInt(map.size), true); return 0; }
    if (op === 8 || op === 9) {
      if (keyWord < 0n || keyWord >= BigInt(map.size)) return failure(2);
      collectionOut(output, op === 8 ? keyTag : valueTag, collectionAt(map, Number(keyWord))[op === 8 ? 0 : 1]); return 0;
    }
    const key = collectionAtom(keyTag, keyWord), position = collectionFind(map, key, op === 2 || op === 3);
    if (op === 6) { output.setBigInt64(0, position.found ? 1n : 0n, true); return 0; }
    if (op === 5) { collectionOut(output, valueTag, position.found ? collectionAt(map, position.index)[1] : collectionAtom(valueTag, valueWord)); return 0; }
    if (op === 4) {
      if (position.found) {
        const released = collectionTextSize(collectionRemove(map, position.index));
        map.textBytes -= released;
        collectionBytes -= released;
      }
      output.setBigInt64(0, token, true); return 0;
    }
    let value = collectionAtom(valueTag, valueWord);
    if (op === 3) {
      if (valueTag !== 2) throw new Error("SEMAPRAX collection add requires i64");
      if (position.found) { value += collectionAt(map, position.index)[1]; if (value < SPX_MIN || value > SPX_MAX) return failure(4); }
    }
    if (!position.found && map.size === map.capacity) return failure(1);
    const old = position.found ? collectionAt(map, position.index) : null;
    const storedKey = old !== null ? old[0] : keyTag === 1 ? new Uint8Array(key) : key;
    const entry = [storedKey, valueTag === 1 ? new Uint8Array(value) : value];
    const delta = collectionTextSize(entry) - (old === null ? 0 : collectionTextSize(old));
    if (collectionBytes + delta > maxCollectionBytes) throw new Error("SEMAPRAX collection byte arena exhausted");
    if (position.found) collectionReplace(map, position.index, entry);
    else collectionInsert(map, position.index, entry);
    map.textBytes += delta;
    collectionBytes += delta; output.setBigInt64(0, token, true); return 0;
  });
  const byteImports = Object.freeze({
    spx_format_step_v1: formatStep,
    spx_collection_checked_v2: collectionChecked,
    spx_collection_drop_v2: collectionDrop,
    spx_bytes_copy: orNone(0n, carrier => allocate(read(decode(carrier)))),
    spx_bytes_zeroed: orNone(0n, count => {
      if (typeof count !== "bigint" || count < 0n || count > 131072n) {
        throw new Error("SEMAPRAX owned byte buffer capacity invariant");
      }
      return allocate(new Uint8Array(Number(count)), true);
    }),
    spx_bytes_set: (carrier, index, value) => {
      const decoded = decode(carrier);
      const bytes = resolve(decoded);
      if (typeof index !== "bigint" || index < 0n || index >= BigInt(bytes.byteLength)
          || !Number.isInteger(value) || value < 0 || value > 255) {
        throw new Error("SEMAPRAX owned byte buffer element invariant");
      }
      bytes[Number(index)] = value;
      return BigInt.asIntN(64, decoded.carrier);
    },
    spx_bytes_set5: (carrier, index, first, second, third, fourth, fifth) => {
      const decoded = decode(carrier);
      const bytes = resolve(decoded);
      if (typeof index !== "bigint" || index < 0n
          || index > BigInt(bytes.byteLength)
          || BigInt(bytes.byteLength) - index < 5n
          || ![first, second, third, fourth, fifth].every(
            value => Number.isInteger(value) && value >= 0 && value <= 255
          )) {
        throw new Error("SEMAPRAX owned byte buffer five-byte interval invariant");
      }
      const slot = Number(index);
      bytes[slot] = first;
      bytes[slot + 1] = second;
      bytes[slot + 2] = third;
      bytes[slot + 3] = fourth;
      bytes[slot + 4] = fifth;
      return BigInt.asIntN(64, decoded.carrier);
    },
    spx_bytes_set1_or5: (carrier, index, one, sourceCarrier, selector) => {
      const decoded = decode(carrier);
      const bytes = resolve(decoded);
      const source = read(decode(sourceCarrier));
      if (typeof index !== "bigint" || index < 0n || typeof selector !== "bigint"
          || !Number.isInteger(one) || one < 0 || one > 255) {
        throw new Error("SEMAPRAX owned byte buffer one-or-five invariant");
      }
      const selectorBits = BigInt.asUintN(64, selector);
      const wide = (selectorBits & (1n << 63n)) !== 0n;
      const sourceStart = selectorBits & ((1n << 63n) - 1n);
      const width = wide ? 5n : 1n;
      if (index > BigInt(bytes.byteLength) || BigInt(bytes.byteLength) - index < width) {
        throw new Error("SEMAPRAX owned byte buffer one-or-five interval invariant");
      }
      const slot = Number(index);
      if (!wide) {
        bytes[slot] = one;
      } else {
        for (let offset = 0; offset < 5; offset += 1) {
          const sourceIndex = sourceStart + BigInt(offset);
          bytes[slot + offset] = sourceIndex < BigInt(source.byteLength)
            ? source[Number(sourceIndex)] : 0;
        }
      }
      return BigInt.asIntN(64, decoded.carrier);
    },
    spx_bytes_set1_or6_or48: (carrier, index, one, sourceCarrier, selector) => {
      const decoded = decode(carrier);
      const bytes = resolve(decoded);
      const source = read(decode(sourceCarrier));
      if (typeof index !== "bigint" || index < 0n || typeof selector !== "bigint"
          || !Number.isInteger(one) || one < 0 || one > 255) {
        throw new Error("SEMAPRAX owned byte buffer one-or-six-or-forty-eight invariant");
      }
      const selectorBits = BigInt.asUintN(64, selector);
      const copy = (selectorBits & (1n << 63n)) !== 0n;
      const wide48 = (selectorBits & (1n << 62n)) !== 0n;
      const sourceStart = selectorBits & ((1n << 62n) - 1n);
      const width = copy ? (wide48 ? 48n : 6n) : 1n;
      if (index > BigInt(bytes.byteLength) || BigInt(bytes.byteLength) - index < width) {
        throw new Error("SEMAPRAX owned byte buffer one-or-six-or-forty-eight interval invariant");
      }
      const slot = Number(index);
      if (!copy) {
        bytes[slot] = one;
      } else {
        for (let offset = 0; offset < Number(width); offset += 1) {
          const sourceIndex = sourceStart + BigInt(offset);
          bytes[slot + offset] = sourceIndex < BigInt(source.byteLength)
            ? source[Number(sourceIndex)] : 0;
        }
      }
      return BigInt.asIntN(64, decoded.carrier);
    },
    spx_bytes_get: (carrier, index) => {
      const bytes = read(decode(carrier));
      const unsigned = BigInt.asUintN(64, index);
      return unsigned >= BigInt(bytes.byteLength) ? -1 : bytes[Number(unsigned)];
    },
    spx_bytes_drop: carrier => {
      const decoded = decode(carrier);
      resolve(decoded);
      entries.delete(decoded.token);
    },
    spx_bytes_as_slice: carrier => {
      const decoded = decode(carrier);
      if (decoded.tagged) resolve(decoded); else read(decoded);
      return BigInt.asIntN(64, decoded.carrier);
    },
    // String import inputs are authenticated carrier values. Every operation
    // validates UTF-8 before inspection or publication; concat leaves its
    // committed inputs intact for the canonical emitted drop transitions.
    spx_string_slice_v2: orNone(38, (carrier, start, end, offset) => {
      const bytes = stringBytes(carrier), output = toolkitOutput(offset);
      if (!textRange(start, bytes.length) || !textRange(end, bytes.length) || start > end) return 23;
      if (!textBoundary(bytes, Number(start)) || !textBoundary(bytes, Number(end))) return 24;
      output.setBigInt64(0, allocate(bytes.subarray(Number(start), Number(end))), true);
      return 0;
    }),
    spx_string_find_v2: (carrier, needleCarrier, from, offset) => {
      const bytes = stringBytes(carrier), needle = stringBytes(needleCarrier), output = toolkitOutput(offset);
      if (!textRange(from, bytes.length)) return 23;
      const found = findBytes(bytes, needle, Number(from));
      output.setBigInt64(0, BigInt(found), true); return 0;
    },
    spx_string_to_i64_v2: (carrier, offset) => {
      const bytes = stringBytes(carrier), output = toolkitOutput(offset, 16);
      let index = 0, negative = false, valid = true, value = 0n;
      if (bytes[0] === 45) { negative = true; index++; }
      if (index === bytes.length) valid = false;
      for (; valid && index < bytes.length; index++) {
        const digit = bytes[index];
        if (digit < 48 || digit > 57) { valid = false; break; }
        value = value * 10n + BigInt(digit - 48);
        if (value > (negative ? 9223372036854775808n : 9223372036854775807n)) valid = false;
      }
      output.setBigInt64(0, valid ? 1n : 0n, true);
      output.setBigInt64(8, valid ? (negative ? -value : value) : 0n, true);
      return 0;
    },
    spx_string_trim_v2: orNone(38, (carrier, offset) => {
      const bytes = stringBytes(carrier), output = toolkitOutput(offset);
      let start = 0, end = bytes.length;
      while (start < end && textWhitespace(bytes[start])) start++;
      while (end > start && textWhitespace(bytes[end - 1])) end--;
      output.setBigInt64(0, allocate(bytes.subarray(start, end)), true); return 0;
    }),
    spx_string_byte_at_v2: (carrier, index, offset) => {
      const bytes = stringBytes(carrier), output = toolkitOutput(offset);
      if (!textRange(index, bytes.length) || index === BigInt(bytes.length)) return 23;
      output.setBigInt64(0, BigInt(bytes[Number(index)]), true); return 0;
    },
    spx_string_from_utf8_v1: orNone(38, (carrier, offset) => {
      const bytes = read(decode(carrier)), output = toolkitOutput(offset);
      if (!validUtf8(bytes)) return 21;
      output.setBigInt64(0, allocate(bytes), true); return 0;
    }),
    spx_string_from_str_v2: orNone(38, (carrier, offset) => {
      const bytes = read(decode(carrier)), output = toolkitOutput(offset);
      if (!validUtf8(bytes)) return 25;
      output.setBigInt64(0, allocate(bytes), true); return 0;
    }),
    spx_file_read_text_v2: fileReadText,
    spx_string_concat_v1: orNone(0n, (left, right) => {
      const leftBytes = stringBytes(left);
      const rightBytes = stringBytes(right);
      // The module tells a text over the bound from missing memory by the two lengths.
      if (leftBytes.byteLength > 16777216 - rightBytes.byteLength) return 0n;
      return allocate(join(leftBytes, rightBytes), true);
    }),
    spx_string_from_char_v1: orNone(0n, scalar => {
      if (!Number.isInteger(scalar) || scalar < 0 || scalar > 1114111 || (scalar >= 55296 && scalar <= 57343)) {
        throw new Error("SEMAPRAX String character scalar invariant");
      }
      return allocate(encoder.encode(String.fromCodePoint(scalar)));
    }),
    spx_string_len_chars_v1: carrier => {
      const bytes = stringBytes(carrier);
      let count = 0;
      for (const byte of bytes) if ((byte & 192) !== 128) count++;
      return BigInt(count);
    },
    spx_string_from_i64_v1: orNone(0n, value => textNumber(value, false)),
    spx_string_from_usize_v1: orNone(0n, value => textNumber(value, true)),
    spx_string_starts_with_v1: (value, prefix) => beginsWith(stringBytes(value), stringBytes(prefix)),
    spx_string_contains_v1: (value, needle) =>
      findBytes(stringBytes(value), stringBytes(needle), 0) >= 0 ? 1 : 0,
    spx_string_compare_v2: (left, right) => {
      const a = stringBytes(left), b = stringBytes(right);
      const bound = Math.min(a.byteLength, b.byteLength);
      for (let index = 0; index < bound; index++) {
        if (a[index] !== b[index]) return a[index] < b[index] ? -1n : 1n;
      }
      return a.byteLength === b.byteLength ? 0n : a.byteLength < b.byteLength ? -1n : 1n;
    },
  });
  return Object.freeze({
    imports: byteImports,
    bind(wasmInstance) {
      if (instance !== null) throw new Error("SEMAPRAX byte runtime already bound");
      instance = wasmInstance;
    },
  });
}

export const imports = {
  env: {
    spx_add: (a, b) => checked(a + b, "addition overflow"),
    spx_sub: (a, b) => checked(a - b, "subtraction overflow"),
    spx_mul: (a, b) => checked(a * b, "multiplication overflow"),
    spx_div: (a, b) => {
      if (b === 0n) throw new SpxSemanticFailure("semaprax.arithmetic.v1", 4, "SEMAPRAX checked arithmetic failure: invalid division");
      if (a === SPX_MIN && b === -1n) throw new SpxSemanticFailure("semaprax.arithmetic.v1", 5, "SEMAPRAX checked arithmetic failure: invalid division");
      return a / b;
    },
    spx_rem: (a, b) => {
      if (b === 0n) throw new SpxSemanticFailure("semaprax.arithmetic.v1", 6, "SEMAPRAX checked arithmetic failure: invalid remainder");
      if (a === SPX_MIN && b === -1n) throw new SpxSemanticFailure("semaprax.arithmetic.v1", 7, "SEMAPRAX checked arithmetic failure: invalid remainder");
      return a % b;
    },
    spx_neg: value => checked(-value, "negation overflow"),
    spx_contract_fail: code => {
      if (code === 9) throw new SpxSemanticFailure("semaprax.contract.v1", 1, "SEMAPRAX contract failure");
      if (code === 10) throw new SpxSemanticFailure("semaprax.contract.v1", 2, "SEMAPRAX contract failure");
      // Call-depth admission (issue #293 P2-2), shared with the legacy
      // scalar-core Wasm emitter's own `spx_contract_fail` calls: the same
      // wire value `aggregate::call_admission::CALL_DEPTH_STATUS` (18)
      // normalizes to the identical status the native C11 backend's
      // `spx_rt_call_depth_failure` reports.
      if (code === 18) throw new SpxSemanticFailure("semaprax.runtime.v1", 1, "SEMAPRAX call-depth admission failure");
      if (code === 38) throw new SpxSemanticFailure("semaprax.allocation.v1", 1, "SEMAPRAX host has no memory for a value");
      if (code === 36) throw new SpxSemanticFailure("semaprax.runtime.v1", 3, "SEMAPRAX text length limit exceeded");
      if (code === 34) throw new SpxSemanticFailure("semaprax.string-format.v1", 1, "SEMAPRAX checked literal format failure");
      if (code === 11) throw new SpxSemanticFailure("semaprax.byte-range.v1", 1, "SEMAPRAX byte range failure");
      if (code === 12) throw new SpxSemanticFailure("semaprax.byte-range.v1", 2, "SEMAPRAX byte range failure");
      if (code === 35) throw new SpxSemanticFailure("semaprax.byte-buffer.v1", 2, "SEMAPRAX owned byte buffer capacity exceeded");
      if (code === 16) throw new SpxSemanticFailure("semaprax.byte-buffer.v1", 1, "SEMAPRAX owned byte buffer failure");
      if (code >= 26 && code <= 29) throw new SpxSemanticFailure("semaprax.map.v1", code - 25, "SEMAPRAX checked map failure");
      if (code >= 30 && code <= 33) throw new SpxSemanticFailure("semaprax.map.v2", code - 29, "SEMAPRAX checked collection failure");
      if (code >= 23 && code <= 25) throw new SpxSemanticFailure("semaprax.text.v1", code - 22, "SEMAPRAX checked text failure");
      if (code >= 65 && code <= 71) throw new SpxSemanticFailure("semaprax.filesystem.v1", code - 64, "SEMAPRAX explicit file text failure");
      if (code === 21 || code === 22) throw new SpxSemanticFailure("semaprax.convert.v1", code - 20, "SEMAPRAX scalar conversion failure");
      throw new SpxSemanticFailure("semaprax.contract.v1", code, "SEMAPRAX contract failure");
    },
  },
};

function boundedLimit(value, maximum, name) {
  if (value === undefined) return maximum;
  if (!Number.isSafeInteger(value) || value < 1 || value > maximum) {
    throw new RangeError(`invalid SEMAPRAX ${name} limit`);
  }
  return value;
}

function createOwnedRuntime(options = {}) {
  const maxSlot = boundedLimit(options.maxOwnedSlots, SPX_MAX_SLOT, "owned-slot");
  const maxDynamicStatus = boundedLimit(options.maxStatusTokens, SPX_MAX_DYNAMIC_STATUS, "status-token");
  const runtimeTag = runtimeTagAllocator().take();
  if (!Number.isInteger(runtimeTag) || runtimeTag < 1 || runtimeTag > SPX_MAX_RUNTIME_TAG
      || spxLocalRuntimeTags.has(runtimeTag)) {
    throw new Error("SEMAPRAX runtime-tag allocator returned an invalid or repeated identity");
  }
  spxLocalRuntimeTags.add(runtimeTag);
  const context = ((runtimeTag << 20) | 0x5350) | 0;
  const slots = new Map();
  const generations = new Map();
  const freeSlots = [];
  const statuses = new Map();
  statuses.set(SPX_EXHAUSTED_STATUS, Object.freeze({
    schema: "semaprax.status.v1",
    domain_id: "semaprax.wasm-adapter.v1",
    code: 5,
    class: "adapter",
    retryable: false,
  }));
  const events = [];
  const adoptionTickets = new WeakMap();
  let nextSlot = 1;
  let nextStatus = 1;
  let staging = null;
  let activeResult = null;
  let activeStatus = null;
  let semanticInvocation = null;
  let instance = null;

  const recordStatus = (domain, code, classification) => {
    if (nextStatus > maxDynamicStatus) return SPX_EXHAUSTED_STATUS;
    const token = nextStatus++;
    statuses.set(token, Object.freeze({
      schema: "semaprax.status.v1",
      domain_id: domain,
      code,
      class: classification,
      retryable: false,
    }));
    return token;
  };
  const fillStatus = (status, domain, code, classification) => {
    status.domain_id = domain;
    status.code = code;
    status.class = classification;
    Object.freeze(status);
  };
  const adapterFailure = code => {
    if (staging !== null) {
      fillStatus(staging.status, "semaprax.wasm-adapter.v1", code, "adapter");
      staging.retainStatus = true;
      return staging.statusToken;
    }
    if (activeStatus !== null) {
      fillStatus(activeStatus.status, "semaprax.wasm-adapter.v1", code, "adapter");
      const token = activeStatus.token;
      activeStatus = null;
      return token;
    }
    return recordStatus("semaprax.wasm-adapter.v1", code, "adapter");
  };
  const requireContext = candidate => candidate === context;
  const reserveSlot = (value, state) => {
    let slot;
    let generation;
    while (freeSlots.length > 0) {
      slot = freeSlots.pop();
      generation = (generations.get(slot) ?? 0) + 1;
      if (generation <= SPX_MAX_GENERATION) break;
      slot = undefined;
    }
    if (slot === undefined) {
      if (nextSlot > maxSlot) throw new Error("SEMAPRAX owned handle table exhausted");
      slot = nextSlot++;
      generation = 1;
    }
    generations.set(slot, generation);
    const handle = ((runtimeTag << 20) | (generation << 10) | slot) | 0;
    if (handle === 0 || slots.has(handle)) throw new Error("SEMAPRAX handle allocation invariant");
    const entry = { slot, generation, value, state };
    slots.set(handle, entry);
    return { handle, entry };
  };
  const allocate = value => reserveSlot(value, "owned").handle;
  const release = (handle, expected) => {
    const entry = slots.get(handle);
    if (!entry || entry.state !== expected) throw new Error("SEMAPRAX owned runtime invariant");
    slots.delete(handle);
    freeSlots.push(entry.slot);
    return entry;
  };

  const ownedImports = {
    spx_owned_begin: candidate => {
      if (!requireContext(candidate)) return adapterFailure(1);
      if (staging !== null || activeStatus !== null || activeResult !== null) return adapterFailure(2);
      if (nextStatus > maxDynamicStatus) return SPX_EXHAUSTED_STATUS;
      const statusToken = nextStatus++;
      const status = {
        schema: "semaprax.status.v1",
        domain_id: null,
        code: 0,
        class: null,
        retryable: false,
      };
      statuses.set(statusToken, status);
      staging = { handles: [], result: null, statusToken, status, retainStatus: false };
      return 0;
    },
    spx_owned_stage: (candidate, handle) => {
      if (!requireContext(candidate)) return adapterFailure(1);
      if (staging === null) return adapterFailure(2);
      const entry = slots.get(handle);
      if (!entry || entry.state !== "owned") return adapterFailure(3);
      if (staging.handles.includes(handle)) return adapterFailure(4);
      staging.handles.push(handle);
      return 0;
    },
    spx_owned_abort: candidate => {
      if (!requireContext(candidate)) throw new Error("SEMAPRAX owned abort context invariant");
      if (staging !== null && staging.result !== null) release(staging.result, "reserved");
      if (staging !== null && !staging.retainStatus) statuses.delete(staging.statusToken);
      staging = null;
    },
    spx_owned_reserve_result: candidate => {
      if (!requireContext(candidate)) return adapterFailure(1);
      if (staging === null || staging.result !== null) return adapterFailure(2);
      try {
        staging.result = reserveSlot(undefined, "reserved").handle;
      } catch (error) {
        if (error instanceof Error && error.message === "SEMAPRAX owned handle table exhausted") {
          return adapterFailure(5);
        }
        throw error;
      }
      return 0;
    },
    spx_owned_commit: candidate => {
      if (!requireContext(candidate)) return adapterFailure(1);
      if (staging === null) return adapterFailure(2);
      for (const handle of staging.handles) {
        const entry = slots.get(handle);
        if (!entry || entry.state !== "owned") return adapterFailure(3);
      }
      for (const handle of staging.handles) slots.get(handle).state = "inflight";
      activeResult = staging.result;
      activeStatus = { token: staging.statusToken, status: staging.status };
      events.push(Object.freeze({ kind: "commit", handles: Object.freeze([...staging.handles]) }));
      staging = null;
      return 0;
    },
    spx_owned_drop: (candidate, handle) => {
      if (!requireContext(candidate)) throw new Error("SEMAPRAX owned drop context invariant");
      release(handle, "inflight");
      events.push(Object.freeze({ kind: "drop", handle }));
    },
    spx_owned_cancel_result: candidate => {
      if (!requireContext(candidate)) throw new Error("SEMAPRAX owned cancel context invariant");
      if (activeResult === null) throw new Error("SEMAPRAX result reservation invariant");
      release(activeResult, "reserved");
      activeResult = null;
    },
    spx_owned_publish: (candidate, handle) => {
      if (!requireContext(candidate)) throw new Error("SEMAPRAX owned publish context invariant");
      const entry = release(handle, "inflight");
      if (activeResult === null) throw new Error("SEMAPRAX result publication reservation invariant");
      const published = activeResult;
      const reserved = slots.get(published);
      if (!reserved || reserved.state !== "reserved") throw new Error("SEMAPRAX reserved result invariant");
      reserved.value = entry.value;
      reserved.state = "owned";
      activeResult = null;
      events.push(Object.freeze({ kind: "publish", from: handle, to: published }));
      return published;
    },
    spx_status_record: (candidate, classification, code) => {
      if (!requireContext(candidate)) return adapterFailure(1);
      const target = staging ?? activeStatus;
      if (target === null) throw new Error("SEMAPRAX status reservation invariant");
      let domain;
      let statusClass;
      if (classification === 1 || classification === 2) {
        domain = "semaprax.contract.v1";
        statusClass = "contract";
      } else if (classification === 3) {
        domain = "semaprax.arithmetic.v1";
        statusClass = "arithmetic";
      } else if (classification === 4) {
        domain = "semaprax.wasm-adapter.v1";
        statusClass = "adapter";
      } else {
        throw new Error("SEMAPRAX compiler status classification invariant");
      }
      fillStatus(target.status, domain, code, statusClass);
      events.push(Object.freeze({ kind: "status", domain_id: domain, code, class: statusClass }));
      const token = target.token ?? target.statusToken;
      if (staging !== null) staging.retainStatus = true;
      else activeStatus = null;
      return token;
    },
    spx_owned_success: candidate => {
      if (!requireContext(candidate)) throw new Error("SEMAPRAX owned success context invariant");
      if (activeStatus === null || activeResult !== null) throw new Error("SEMAPRAX success reservation invariant");
      statuses.delete(activeStatus.token);
      activeStatus = null;
    },
    spx_semantic_event: (candidate, functionOrdinal, eventOrdinal) => {
      if (!requireContext(candidate)) throw new Error("SEMAPRAX semantic event context invariant");
      if (semanticInvocation === null) throw new Error("SEMAPRAX semantic event outside invocation");
      const contract = semanticInvocation.contract;
      if (functionOrdinal !== contract.function_ordinal
          || !contract.valid_ordinals.includes(eventOrdinal)
          || eventOrdinal === 0) {
        throw new Error("SEMAPRAX semantic event dictionary invariant");
      }
      semanticInvocation.ordinals.push(eventOrdinal);
    },
  };

  const facade = Object.freeze({
    prepareTrustedAdoption(value) {
      const ticket = Object.freeze(Object.create(null));
      adoptionTickets.set(ticket, { consumed: false, value });
      return ticket;
    },
    adopt(ticket) {
      const adoption = adoptionTickets.get(ticket);
      if (adoption === undefined || adoption.consumed) {
        throw new TypeError("SEMAPRAX adoption ticket is invalid or already consumed");
      }
      const handle = allocate(adoption.value);
      adoption.consumed = true;
      adoption.value = undefined;
      return handle;
    },
    dispose(handle) {
      if (!Number.isInteger(handle) || handle === 0) {
        throw new TypeError("SEMAPRAX owned handle is invalid");
      }
      release(handle, "owned");
      events.push(Object.freeze({ kind: "drop", handle }));
    },
    invoke(exportName, args, resultKind) {
      if (instance === null) throw new Error("SEMAPRAX owned runtime is not bound");
      if (typeof exportName !== "string") {
        throw new TypeError("SEMAPRAX owned export name must be a string");
      }
      if (!Object.hasOwn(SPX_OWNED_EXPORTS, exportName)) {
        throw new TypeError(`unknown SEMAPRAX owned export: ${exportName}`);
      }
      const contract = SPX_OWNED_EXPORTS[exportName];
      if (resultKind !== contract.result) {
        throw new TypeError(`SEMAPRAX owned export ${exportName} requires result kind ${contract.result}`);
      }
      if (!Array.isArray(args) || args.length !== contract.parameters.length) {
        throw new TypeError(`SEMAPRAX owned export ${exportName} argument count mismatch`);
      }
      const canonicalArgs = [];
      for (let index = 0; index < contract.parameters.length; index += 1) {
        const kind = contract.parameters[index];
        const value = args[index];
        const valid = kind === "i64" ? typeof value === "bigint" && value >= SPX_MIN && value <= SPX_MAX
          : kind === "bool" ? Number.isInteger(value) && (value === 0 || value === 1)
          : kind === "resource" ? Number.isInteger(value) && value >= 1 && value <= 0x7fffffff
          : false;
        if (!valid) throw new TypeError(`SEMAPRAX owned export ${exportName} argument ${index} kind mismatch`);
        canonicalArgs.push(value);
      }
      const fn = instance.exports[exportName];
      if (typeof fn !== "function") throw new Error(`missing SEMAPRAX owned export: ${exportName}`);
      const memory = instance.exports.memory;
      if (!(memory instanceof WebAssembly.Memory)) throw new Error("SEMAPRAX owned memory export is absent");
      const view = new DataView(memory.buffer);
      if (resultKind === "i64") view.setBigInt64(0, SPX_POISON_I64, true);
      else view.setInt32(0, SPX_POISON_HANDLE, true);
      const callArgs = [context];
      for (let index = 0; index < canonicalArgs.length; index += 1) {
        callArgs.push(canonicalArgs[index]);
      }
      callArgs.push(0);
      semanticInvocation = { contract, ordinals: [] };
      let statusToken;
      try {
        statusToken = Reflect.apply(fn, undefined, callArgs);
      } catch (error) {
        semanticInvocation = null;
        throw error;
      }
      const semantic = Object.freeze({
        schema: contract.dictionary_schema,
        function: contract.function,
        dictionary_fingerprint: contract.dictionary_fingerprint,
        ordinals: Object.freeze([...semanticInvocation.ordinals]),
      });
      semanticInvocation = null;
      if (statusToken !== 0) {
        const preserved = resultKind === "i64"
          ? view.getBigInt64(0, true) === SPX_POISON_I64
          : view.getInt32(0, true) === SPX_POISON_HANDLE;
        if (!preserved) throw new Error("SEMAPRAX failure published a poisoned result slot");
        const status = statuses.get(statusToken);
        if (!status) throw new Error("SEMAPRAX returned an unknown status token");
        return Object.freeze({ ok: false, published: false, statusToken, status, semantic });
      }
      const value = resultKind === "i64" ? view.getBigInt64(0, true) : view.getInt32(0, true);
      return Object.freeze({ ok: true, published: true, value, semantic });
    },
    resolveStatus(token) {
      return statuses.get(token) ?? null;
    },
    trace() {
      return events.map(event => ({ ...event, handles: event.handles ? [...event.handles] : undefined }));
    },
    liveHandleCount() {
      return slots.size;
    },
  });

  return Object.freeze({
    linkImports: Object.freeze({ env: Object.freeze(ownedImports) }),
    bind(wasmInstance) {
      if (instance !== null) throw new Error("SEMAPRAX owned runtime already bound");
      instance = wasmInstance;
    },
    facade,
  });
}

export async function instantiateBytes(bytes, options = {}) {
  const authenticatedBytes = await authenticatedWasmBytes(bytes);
  const inspected = await WebAssembly.compile(authenticatedBytes);
  requireHostMemory(inspected);
  const formatSelected = WebAssembly.Module.imports(inspected).some(item =>
    item.module === "env" && item.name === "spx_format_step_v1" && item.kind === "function");
  const byteRuntime = createByteDataRuntime(options, formatSelected);
  if (Object.keys(SPX_OWNED_EXPORTS).length === 0) {
    const linkedImports = { env: { ...imports.env, ...byteRuntime.imports } };
    const result = await WebAssembly.instantiate(authenticatedBytes, linkedImports);
    byteRuntime.bind(result.instance);
    return Object.freeze(result);
  }
  const runtime = createOwnedRuntime(options);
  const linkedImports = { env: { ...imports.env, ...byteRuntime.imports, ...runtime.linkImports.env } };
  const result = await WebAssembly.instantiate(authenticatedBytes, linkedImports);
  byteRuntime.bind(result.instance);
  runtime.bind(result.instance);
  return Object.freeze({ ...result, owned: runtime.facade });
}

export async function instantiate(url = new URL("./app.wasm", import.meta.url)) {
  const response = await fetch(url);
  return instantiateBytes(await response.arrayBuffer());
}
