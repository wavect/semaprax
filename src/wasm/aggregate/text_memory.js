// Host side of the module texts of `text_memory.txt`. The module makes, copies
// and drops them; this gives the host the bytes of one and lets it drop one it
// was handed, such as an element of a vector. Both sides count towards the same
// limits, and a module makes no text before `open` publishes them. The same holds
// for the maps of `map_memory.txt` and the vectors of `vec_memory.txt`, of which
// `takeMap` and `takeVector` move one to the host.
function createTextMemory() {
  const BASE = 262144;
  const TOKEN_BIT = 0x40000000, TABLE = BASE + 192, VEC_TABLE = TABLE + 2048 * 16 + 256 * 16 + 32,
    ARENA = VEC_TABLE + 1024 * 16, FREE = BASE + 32;
  const [MAX_ENTRIES, MAX_BYTES, HOST_ENTRIES, HOST_BYTES, ENTRIES, BYTES, , BUMP] =
    Array.from({ length: 8 }, (_, word) => BASE + word * 4);
  // The most and the host's number of maps, their text bytes and their entries,
  // then the module's.
  const MAP_LIMITS = BASE + 136, MAP_COUNTS = BASE + 160, MAP_TABLE = BASE + 32960;
  const VEC_KNOWN = BASE + 176, VEC_FREE = BASE + 180;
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
  const free = block => {
    const texts = load(block + 4) - 1;
    store(block + 4, texts);
    if (texts !== 0) return;
    const first = FREE + load(block) * 4;
    store(block + 8, load(first));
    store(first, block);
  };
  const expect = holds => {
    if (!holds) throw new Error("SEMAPRAX module memory invariant");
  };
  // Whether `address` starts a used block that holds `size` bytes.
  const whole = (address, size) => {
    const block = address - 16;
    expect(block >= ARENA && block % 16 === 0 && address <= memory.buffer.byteLength);
    const log = load(block);
    expect(log >= 5 && log <= 24 && size + 16 <= 2 ** log && block + 2 ** log <= memory.buffer.byteLength);
    expect(load(block + 4) !== 0);
  };
  return Object.freeze({
    open(instance, maxEntries, maxBytes) {
      const found = instance.exports.__spx_byte_memory ?? instance.exports.__spx_read_window;
      if (!(found instanceof WebAssembly.Memory) || found.buffer.byteLength < ARENA) return;
      memory = found;
      view = new DataView(memory.buffer);
      if (load(BUMP) === 0) store(BUMP, ARENA);
      store(MAX_BYTES, maxBytes);
      store(MAX_ENTRIES, maxEntries);
      store(VEC_KNOWN, 1);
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
      free(load(at + 8));
      return true;
    },
    limitMaps(...most) {
      if (memory !== null) most.forEach((value, index) => store(MAP_LIMITS + index * 4, value));
    },
    noteMaps(...counts) {
      if (memory !== null) counts.forEach((value, index) => store(MAP_LIMITS + 12 + index * 4, value));
    },
    maps: () => memory === null ? 0 : load(MAP_COUNTS),
    mapBytes: () => memory === null ? 0 : load(MAP_COUNTS + 4),
    mapEntries: () => memory === null ? 0 : load(MAP_COUNTS + 8),
    // Ends a module map and gives what it held, in key order. Whoever holds the
    // exported memory can write it, so this follows no address and copies no
    // text before all of them fit; a map that does not stays as it is.
    takeMap(token, maxBytes) {
      if (memory === null) return null;
      const at = MAP_TABLE + Number(token & 255n) * 16;
      if (token === 0n || words().getBigInt64(at, true) !== token) return null;
      const map = load(at + 8);
      whole(map, 44);
      const [kind, capacity, size, edge, order, length, head, entries, room, , used] =
        Array.from({ length: 11 }, (_, word) => words().getInt32(map + word * 4, true));
      expect(capacity >= 0 && capacity <= 65536 && size >= 0 && size <= capacity);
      expect(size <= used && used <= room && room <= 65536);
      expect(head >= 0 && length >= 0 && length <= 262144 && head + size <= length);
      if (order !== 0 || size !== 0) whole(order, length * 2);
      if (entries !== 0 || size !== 0) whole(entries, room * 32);
      const seen = new Set(), from = [], tags = [kind & 255, (kind >>> 8) & 255];
      let bytes = 0;
      for (let rank = 0; rank < size; rank++) {
        const id = words().getUint16(order + (head + rank) * 2, true);
        expect(id < used && !seen.has(id));
        seen.add(id);
        from.push(entries + id * 32);
        tags.forEach((tag, part) => {
          if (tag !== 1) return;
          const [text, taken, block] = [0, 4, 8].map(word => load(from[rank] + part * 16 + word));
          whole(block + 16, taken);
          expect(text >= block + 16 && text + taken <= block + 2 ** load(block));
          bytes += taken;
          expect(bytes <= maxBytes);
        });
      }
      const part = (start, tag) => {
        if (tag !== 1) return tag < 5 ? words().getBigInt64(start, true) : words().getBigUint64(start, true);
        const text = new Uint8Array(memory.buffer, load(start), load(start + 4)).slice();
        free(load(start + 8));
        return text;
      };
      const rows = from.map(start => tags.map((tag, index) => part(start + index * 16, tag)));
      for (const block of [entries, order, map]) if (block !== 0) free(block - 16);
      words().setBigInt64(at, 0n, true);
      store(at + 8, 0);
      [1, bytes, size].forEach((less, word) => store(MAP_COUNTS + word * 4, load(MAP_COUNTS + word * 4) - less));
      return { kind, capacity, edge, bytes, rows };
    },
    // The same for a module vector, whatever its element tag is.
    takeVector(handle) {
      if (memory === null || typeof handle !== "bigint") return undefined;
      const at = VEC_TABLE + Number(handle & 1023n) * 16, block = load(at + 8);
      const other = BigInt.asUintN(64, words().getBigInt64(at, true) ^ handle), tag = Number(other >> 56n);
      if (block === 0 || BigInt.asUintN(56, other) !== 0n || tag < 1 || tag > 8) return undefined;
      whole(block + 16, 0);
      const capacity = load(block + 8), length = load(at + 12);
      expect(length <= capacity && capacity <= 8192);
      whole(block + 16, capacity * 8);
      const values = Array.from({ length }, (_, index) => words().getBigInt64(block + 16 + index * 8, true));
      free(block);
      words().setBigInt64(at, handle + 1024n, true);
      store(at + 8, 0);
      store(at + 12, load(VEC_FREE));
      store(VEC_FREE, at);
      return { tag, capacity: BigInt(capacity), values };
    },
  });
}
