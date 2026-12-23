// Host side of the module texts of `text_memory.txt`. The module makes, copies
// and drops them; this gives the host the bytes of one and lets it drop one it
// was handed, such as an element of a vector. Both sides count towards the same
// limits, and a module makes no text before `open` publishes them.
function createTextMemory() {
  const SIZE = 17367040, ARENA = 589824, TOKEN_BIT = 0x40000000;
  const MAX_ENTRIES = 524416, MAX_BYTES = 524420, HOST_ENTRIES = 524424, HOST_BYTES = 524428;
  const ENTRIES = 524432, BYTES = 524436, BUMP = 524444, FREE = 524448, TABLE = 524608;
  let words = null;
  const load = at => words.getUint32(at, true);
  const store = (at, value) => words.setUint32(at, value, true);
  // An entry starts with the carrier: its length, then its root.
  const slot = ({ token, length }) => {
    if (words === null || (token & TOKEN_BIT) === 0) return 0;
    const at = TABLE + (token & 2047) * 16;
    return load(at + 4) === token + 0x80000000 && load(at) === length ? at : 0;
  };
  return Object.freeze({
    open(instance, maxEntries, maxBytes) {
      const memory = instance.exports.__spx_byte_memory;
      if (!(memory instanceof WebAssembly.Memory) || memory.buffer.byteLength !== SIZE) return;
      words = new DataView(memory.buffer);
      if (load(BUMP) === 0) store(BUMP, ARENA);
      store(MAX_BYTES, maxBytes);
      store(MAX_ENTRIES, maxEntries);
    },
    entries: () => words === null ? 0 : load(ENTRIES),
    bytes: () => words === null ? 0 : load(BYTES),
    note(entries, bytes) {
      if (words === null) return;
      store(HOST_ENTRIES, entries);
      store(HOST_BYTES, bytes);
    },
    // Host tokens reach the module's range after 2^30 of them. The module then
    // makes no more texts, and the host passes over those still alive.
    unused(token) {
      if (words === null || token < TOKEN_BIT) return token;
      store(MAX_ENTRIES, 0);
      while (token <= 0x7fffffff && load(TABLE + (token & 2047) * 16 + 4) === token + 0x80000000) token++;
      return token;
    },
    resolve(carrier) {
      const at = slot(carrier);
      return at === 0 ? null : new Uint8Array(words.buffer, load(at + 12), carrier.length);
    },
    owns: bytes => words !== null && bytes.buffer === words.buffer,
    release(carrier) {
      const at = slot(carrier);
      if (at === 0) return false;
      store(at, 0);
      store(at + 4, 0);
      store(ENTRIES, load(ENTRIES) - 1);
      store(BYTES, load(BYTES) - carrier.length);
      const block = load(at + 8), texts = load(block + 4) - 1;
      store(block + 4, texts);
      if (texts === 0) {
        const free = FREE + load(block) * 4;
        store(block + 8, load(free));
        store(free, block);
      }
      return true;
    },
  });
}
