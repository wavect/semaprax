// Host side of the module texts of `text_memory.txt`. The module makes, copies
// and drops them; this gives the host the bytes of one and lets it drop one it
// was handed, such as an element of a vector. Both sides count towards the same
// limits, and a module makes no text before `open` publishes them.
function createTextMemory() {
  const BASE = 262144;
  const TOKEN_BIT = 0x40000000, TABLE = BASE + 192, ARENA = TABLE + 2048 * 16, FREE = BASE + 32;
  const [MAX_ENTRIES, MAX_BYTES, HOST_ENTRIES, HOST_BYTES, ENTRIES, BYTES, , BUMP] =
    Array.from({ length: 8 }, (_, word) => BASE + word * 4);
  let memory = null, view = null;
  // The module grows its memory, and that detaches every earlier view.
  const words = () => {
    if (view.buffer !== memory.buffer) view = new DataView(memory.buffer);
    return view;
  };
  const load = at => words().getUint32(at, true);
  const store = (at, value) => words().setUint32(at, value, true);
  // An entry starts with the carrier: its length, then its root.
  const slot = ({ token, length }) => {
    if (memory === null || (token & TOKEN_BIT) === 0) return 0;
    const at = TABLE + (token & 2047) * 16;
    return load(at + 4) === token + 0x80000000 && load(at) === length ? at : 0;
  };
  return Object.freeze({
    open(instance, maxEntries, maxBytes) {
      const found = instance.exports.__spx_byte_memory;
      if (!(found instanceof WebAssembly.Memory) || found.buffer.byteLength < ARENA) return;
      memory = found;
      view = new DataView(memory.buffer);
      if (load(BUMP) === 0) store(BUMP, ARENA);
      store(MAX_BYTES, maxBytes);
      store(MAX_ENTRIES, maxEntries);
    },
    entries: () => memory === null ? 0 : load(ENTRIES),
    bytes: () => memory === null ? 0 : load(BYTES),
    note(entries, bytes) {
      if (memory === null) return;
      store(HOST_ENTRIES, entries);
      store(HOST_BYTES, bytes);
    },
    // Host tokens reach the module's range after 2^30 of them. The module then
    // makes no more texts, and the host passes over those still alive.
    unused(token) {
      if (memory === null || token < TOKEN_BIT) return token;
      store(MAX_ENTRIES, 0);
      while (token <= 0x7fffffff && load(TABLE + (token & 2047) * 16 + 4) === token + 0x80000000) token++;
      return token;
    },
    resolve(carrier) {
      const at = slot(carrier);
      return at === 0 ? null : new Uint8Array(memory.buffer, load(at + 12), carrier.length);
    },
    owns: bytes => memory !== null && bytes.buffer === memory.buffer,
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
