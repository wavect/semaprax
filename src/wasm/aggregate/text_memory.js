// Host side of the module texts of `text_memory.txt`. The module makes, copies
// and drops them; this gives the host the bytes of one and lets it drop one it
// was handed, such as an element of a vector. Both sides count towards the same
// limits, and a module makes no text before `open` publishes them. The same holds
// for the maps of `map_memory.txt`, of which `takeMap` moves one to the host, and
// for the vectors of `vec_memory.txt` and `leaf_memory.txt`, which the host reads,
// ends and makes too. Of the writes that `output_memory.txt` gathers, `takeOutput`
// gives those of one channel.
function createTextMemory() {
  const BASE = 262144;
  const VEC_COUNT = 4096, KEEPS_LEAVES = true;
  const TOKEN_BIT = 0x40000000, ENTRY_COUNT = 2048, MAX_PAGES = 8475;
  const MOST_PAGES = BASE + 188;
  const FREE = BASE + 32, MAP_TABLE = BASE + 192, TABLE_AT = MAP_TABLE + 256 * 16 + 32 + 384,
    VEC_TABLE = TABLE_AT + 16, TABLE = VEC_TABLE + VEC_COUNT * 16, ARENA = TABLE + ENTRY_COUNT * 16;
  const [MAX_ENTRIES, MAX_BYTES, HOST_ENTRIES, HOST_BYTES, ENTRIES, BYTES, , BUMP] =
    Array.from({ length: 8 }, (_, word) => BASE + word * 4);
  // The most and the host's number of maps, their text bytes and their entries,
  // then the module's.
  const MAP_LIMITS = BASE + 136, MAP_COUNTS = BASE + 160;
  // The block and the used bytes of stdout and of stderr, then the bytes of the call.
  const OUTPUT = BASE + 32;
  const VEC_KNOWN = BASE + 176, VEC_FREE = BASE + 180, VEC_USED = BASE + 184;
  // What `spx_vec_sort_by_v1` bound to vectors of records; a block names one by its
  // number here, from 1 on.
  const descriptors = [];
  let memory = null, view = null, mostPages = 0;
  // The module grows its memory, and that detaches every earlier view.
  const words = () => {
    if (view.buffer !== memory.buffer) view = new DataView(memory.buffer);
    return view;
  };
  const load = at => words().getUint32(at, true);
  const store = (at, value) => words().setUint32(at, value, true);
  // Where the entry for a token is in the present table of the module.
  const place = token => load(TABLE_AT) + (token * 16 & load(TABLE_AT + 4));
  // An entry starts with the carrier: its length, then its root.
  const slot = ({ token, length }) => {
    if (memory === null || (token & TOKEN_BIT) === 0) return 0;
    const at = place(token);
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
  // A block for `size` bytes, or 0, by the rule of `block` in the module.
  const claim = size => {
    const log = Math.max(5, 32 - Math.clz32(size + 15));
    if (log > 24) return 0;
    const first = FREE + log * 4, known = load(first);
    const block = known === 0 ? load(BUMP) : known, next = block + 2 ** log;
    expect(block >= ARENA && block % 16 === 0);
    const pages = memory.buffer.byteLength / 65536, more = Math.ceil(next / 65536) - pages;
    if (known !== 0) {
      expect(more <= 0);
      store(first, load(block + 8));
    } else {
      if (more > 0) {
        if (pages + more > mostPages) return 0;
        try { memory.grow(Math.min(Math.max(more, pages >>> 2), mostPages - pages)); } catch { return 0; }
      }
      store(BUMP, next);
    }
    store(block, log);
    return block;
  };
  // The fields of an element of a vector that holds texts: the place of each with
  // the host, in the order of the module.
  const LEAF_TAG = 11;
  // A row is one word, whatever its scalars are. A vector in a field of a record
  // has the tag of its scalars where other fields have their place, which is that
  // of the byte in the shape.
  const isTable = shape => (shape & 0xffn) === 0xb0n;
  const places = shape => {
    if (isTable(shape)) return [0];
    const list = [];
    for (let raw = BigInt.asUintN(64, shape); raw !== 0n; raw >>= 8n) {
      list.push((raw & 0xf0n) === 0xb0n ? list.length : Number(raw & 15n));
    }
    return list;
  };
  // Where a live module vector is.
  const vector = handle => {
    if (memory === null || typeof handle !== "bigint") return null;
    const at = VEC_TABLE + Number(handle & BigInt(VEC_COUNT - 1)) * 16, block = load(at + 8);
    const other = BigInt.asUintN(64, words().getBigInt64(at, true) ^ handle), tag = Number(other >> 56n);
    return block === 0 || BigInt.asUintN(56, other) !== 0n || tag < 1 || tag > 8 && tag !== LEAF_TAG ? null : { at, block, tag };
  };
  return Object.freeze({
    // `maxMemoryBytes` is where the memory stops growing. The module and `claim`
    // ask for no page above it, and the host holds what then has no room.
    open(instance, maxEntries, maxBytes, maxMemoryBytes) {
      const found = instance.exports.__spx_byte_memory ?? instance.exports.__spx_read_window;
      if (!(found instanceof WebAssembly.Memory) || found.buffer.byteLength < ARENA) return;
      memory = found;
      view = new DataView(memory.buffer);
      if (load(BUMP) === 0) {
        store(BUMP, ARENA);
        store(TABLE_AT, TABLE);
        store(TABLE_AT + 4, ENTRY_COUNT * 16 - 16);
      }
      mostPages = Math.max(memory.buffer.byteLength / 65536, Math.floor(maxMemoryBytes / 65536));
      store(MOST_PAGES, mostPages);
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
      while (token <= 0x7fffffff && load(place(token) + 4) === token + 0x80000000) token++;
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
    // A view of what the module gathered for channel 0 or 1 and nobody took yet.
    // It holds until the module runs again.
    takeOutput(channel) {
      const at = OUTPUT + channel * 8, length = memory === null ? 0 : load(at + 4);
      if (length === 0) return new Uint8Array(0);
      const from = load(at) + 16;
      whole(from, length);
      store(at + 4, 0);
      return new Uint8Array(memory.buffer, from, length);
    },
    // Forgets what a call gathered. The blocks stay for the next one.
    clearOutput() {
      if (memory !== null) [4, 12, 16].forEach(word => store(OUTPUT + word, 0));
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
    // text before all of them fit; a map that does not stays as it is. So does one
    // for whose texts the host has no memory.
    takeMap(token, maxBytes) {
      if (memory === null) return null;
      const at = MAP_TABLE + Number(token & 255n) * 16;
      if (token === 0n || words().getBigInt64(at, true) !== token) return null;
      const map = load(at + 8);
      whole(map, 44);
      const [kind, capacity, size, edge, order, length, head, entries, room, , used] =
        Array.from({ length: 11 }, (_, word) => words().getInt32(map + word * 4, true));
      expect(capacity >= 0 && capacity <= 1048576 && size >= 0 && size <= capacity);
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
      const blocks = [];
      const part = (start, tag) => {
        if (tag !== 1) return tag < 5 ? words().getBigInt64(start, true) : words().getBigUint64(start, true);
        const text = new Uint8Array(memory.buffer, load(start), load(start + 4)).slice();
        blocks.push(load(start + 8));
        return text;
      };
      const rows = from.map(start => tags.map((tag, index) => part(start + index * 16, tag)));
      blocks.forEach(free);
      for (const block of [entries, order, map]) if (block !== 0) free(block - 16);
      words().setBigInt64(at, 0n, true);
      store(at + 8, 0);
      [1, bytes, size].forEach((less, word) => store(MAP_COUNTS + word * 4, load(MAP_COUNTS + word * 4) - less));
      return { kind, capacity, edge, bytes, rows };
    },
    // A copy of a module vector, whatever its element tag is.
    readVector(handle) {
      const found = vector(handle);
      if (found === null) return undefined;
      const { at, block, tag } = found;
      whole(block + 16, 0);
      const capacity = load(block + 8), length = load(at + 12), bound = load(block + 12);
      if (tag === LEAF_TAG) {
        whole(block + 16, 16);
        const [identity, shape] = [16, 24].map(offset => words().getBigInt64(block + offset, true));
        const order = places(shape), stride = order.length * 8;
        expect(stride > 0 && new Set(order).size === order.length && order.every(place => place < order.length));
        expect(length <= capacity && capacity <= 1048576);
        whole(block + 16, 16 + capacity * stride);
        const memoryWords = words(), rows = new Array(length);
        for (let index = 0, from = block + 32; index < length; index++, from += stride) {
          const row = new Array(order.length);
          for (let field = 0; field < order.length; field++) row[order[field]] = memoryWords.getBigInt64(from + field * 8, true);
          rows[index] = row;
        }
        return { tag, identity, shape, capacity: BigInt(capacity), values: rows };
      }
      expect(length <= capacity && capacity <= 16777216 && bound <= descriptors.length);
      whole(block + 16, capacity * 8);
      const elements = words(), values = new Array(length);
      for (let index = 0; index < length; index++) values[index] = elements.getBigInt64(block + 16 + index * 8, true);
      return { tag, capacity: BigInt(capacity), values, ...descriptors[bound - 1] };
    },
    // Ends one that `readVector` read, whose entry and block are whole then. The
    // texts of its elements stay.
    dropVector(handle) {
      const found = vector(handle);
      if (found === null) return;
      free(found.block);
      words().setBigInt64(found.at, handle + BigInt(VEC_COUNT), true);
      store(found.at + 8, 0);
      store(found.at + 12, load(VEC_FREE));
      store(VEC_FREE, found.at);
    },
    // Makes a module vector and gives its handle, or 0 if there is no room. A module
    // without the functions of `leaf_memory.txt` cannot end the texts of a vector.
    putVector({ tag, capacity, values, copyShape, copyIdentity, identity, shape }) {
      if (memory === null || tag > 8 && (!KEEPS_LEAVES || tag !== LEAF_TAG || isTable(shape))) return 0n;
      const order = tag === LEAF_TAG ? places(shape) : null;
      const size = order === null ? Number(capacity) * 8 : 16 + Number(capacity) * order.length * 8;
      const known = load(VEC_FREE), used = load(VEC_USED), at = known === 0 ? VEC_TABLE + used : known;
      if (known === 0 && used === VEC_COUNT * 16) return 0n;
      expect(at >= VEC_TABLE && at < ARENA && at % 16 === 0);
      const block = claim(size);
      if (block === 0) return 0n;
      if (known === 0) store(VEC_USED, used + 16);
      else store(VEC_FREE, load(at + 12));
      let bound = 0;
      if (copyShape !== undefined) {
        const same = known => known.copyShape === copyShape && known.copyIdentity === copyIdentity;
        bound = descriptors.findIndex(same) + 1 || descriptors.push({ copyShape, copyIdentity });
      }
      const memoryWords = words();
      const handle = known === 0 ? (1n << 62n) | BigInt(used / 16) : memoryWords.getBigInt64(at, true);
      [1, Number(capacity), bound].forEach((value, word) => store(block + 4 + word * 4, value));
      if (order === null) {
        values.forEach((value, index) => memoryWords.setBigInt64(block + 16 + index * 8, value, true));
      } else {
        memoryWords.setBigInt64(block + 16, identity, true);
        memoryWords.setBigInt64(block + 24, shape, true);
        let to = block + 32;
        for (const row of values) for (const place of order) {
          memoryWords.setBigInt64(to, row[place], true);
          to += 8;
        }
      }
      memoryWords.setBigInt64(at, handle ^ (BigInt(tag) << 56n), true);
      store(at + 8, block);
      store(at + 12, values.length);
      return handle;
    },
  });
}
