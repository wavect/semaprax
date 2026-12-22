// Owned-payload Vec imports of the generated Web loader. `build_web` splices
// this source into `browser_runtime.js` only for a module that imports it.
// Every handle is a one-generation authority: a successful consuming operation
// retires it, and a zero result means nothing was consumed.
function createOwnedVecImports({ decode, resolve, allocate, release, output }) {
  const MAX_CAPACITY = 8192n;
  const vectors = new Map();
  const iterators = new Map();
  let nextHandle = 1n;
  const mint = (table, value) => {
    const handle = nextHandle++;
    table.set(handle, value);
    return handle;
  };
  const invariant = detail => { throw new Error(`SEMAPRAX owned Vec ${detail} invariant`); };
  const bytesOf = word => resolve(decode(word));
  // A leaf descriptor packs one byte per field, type code in the high nibble
  // and storage slot in the low nibble. Codes 1..8 are scalars, 9 is Bytes and
  // 10 is String.
  const shapes = new Map();
  const fields = shape => {
    const known = shapes.get(shape);
    if (known !== undefined) return known;
    const list = [];
    let seen = 0, owned = 0;
    for (let raw = BigInt.asUintN(64, shape); raw !== 0n; raw >>= 8n) {
      const code = Number(raw & 255n) >> 4, slot = Number(raw & 15n);
      if (code < 1 || code > 10 || slot > 7 || (seen & (1 << slot)) !== 0) invariant("descriptor");
      seen |= 1 << slot;
      if (code >= 9) owned++;
      list.push({ code, slot });
    }
    if (owned < 1 || owned > 2 || seen !== (1 << list.length) - 1) invariant("descriptor");
    const scalars = list.length - owned;
    // The two-Bytes-and-one-scalar record keeps its older element tag.
    const tag = owned === 2 && scalars === 1
      && list.every(field => field.code === 9 ? field.slot < 2 : field.code < 9 && field.slot === 2) ? 10 : 11;
    const byScalars = scalars === 0 ? MAX_CAPACITY : MAX_CAPACITY / BigInt(scalars);
    const byOwned = 131072n / (16n * BigInt(owned));
    const described = { list, tag, limit: byScalars < byOwned ? byScalars : byOwned };
    shapes.set(shape, described);
    return described;
  };
  const vector = (handle, tag) => {
    const value = vectors.get(handle);
    if (value === undefined || value.tag !== tag) invariant("handle");
    return value;
  };
  const leaves = (handle, identity, shape) => {
    const value = vectors.get(handle);
    if (value === undefined || value.shape !== shape || value.identity !== identity) invariant("element identity");
    return value;
  };
  const renew = (handle, value) => {
    vectors.delete(handle);
    return mint(vectors, value);
  };
  const inside = (index, value) => typeof index === "bigint" && index >= 0n && index < BigInt(value.values.length);
  const dropRow = (row, shape) => {
    for (const { code, slot } of fields(shape).list) if (code >= 9 && row[slot] !== 0n) release(row[slot]);
  };
  const dropValues = value => {
    if (value.shape !== undefined) for (const row of value.values) dropRow(row, value.shape);
    else if (value.tag === 9) for (const word of value.values) release(word);
  };
  // Validates every declared word before the caller transfers any of them.
  const rowOf = (shape, words) => {
    const { list } = fields(shape), row = new Array(list.length).fill(0n), seen = new Set();
    for (let position = 0; position < words.length; position++) {
      const word = words[position];
      if (position >= list.length) {
        if (word !== 0n) invariant("spare word");
        continue;
      }
      const { code, slot } = list[position];
      if (code >= 9 && word !== 0n) {
        bytesOf(word);
        if (seen.has(word)) invariant("distinct owner");
        seen.add(word);
      }
      row[slot] = word;
    }
    return row;
  };
  // Total order shared with the interpreter and native sort: signed integers,
  // IEEE total order for floats, raw order otherwise.
  const orderKey = (word, code) => {
    const width = code === 2 || code === 6 ? 32 : 64, sign = 1n << BigInt(width - 1);
    const bits = BigInt.asUintN(width, word);
    if (code === 1 || code === 2) return bits ^ sign;
    if (code === 6 || code === 7) return (bits & sign) !== 0n ? bits ^ ((sign << 1n) - 1n) : bits ^ sign;
    return bits;
  };
  const NONE = new Uint8Array(0);
  const compare = (left, right, code) => {
    if (code < 9) {
      const a = orderKey(left, code), b = orderKey(right, code);
      return a < b ? -1 : a > b ? 1 : 0;
    }
    const a = left === 0n ? NONE : bytesOf(left), b = right === 0n ? NONE : bytesOf(right);
    const bound = Math.min(a.length, b.length);
    for (let index = 0; index < bound; index++) if (a[index] !== b[index]) return a[index] - b[index];
    return a.length - b.length;
  };
  const cursorOf = (handle, cursor, identity, shape) => {
    const state = iterators.get(handle);
    if (state === undefined || state.cursor !== cursor || state.identity !== identity || state.shape !== shape) {
      invariant("iterator");
    }
    return state;
  };
  return {
    spx_vec_with_capacity_v2: (tag, capacity) => {
      if (tag < 1 || tag > 9) invariant("element tag");
      if (capacity < 0n || capacity > MAX_CAPACITY) return 0n;
      return mint(vectors, { tag, capacity, values: [] });
    },
    spx_vec_push_v2: (handle, tag, word) => {
      const value = vector(handle, tag);
      if (tag > 9) invariant("element tag");
      if (tag === 9) bytesOf(word);
      if (BigInt(value.values.length) >= value.capacity) return 0n;
      value.values.push(word);
      return renew(handle, value);
    },
    spx_vec_len_v2: (handle, tag) => BigInt(vector(handle, tag).values.length),
    spx_vec_capacity_v2: (handle, tag) => vector(handle, tag).capacity,
    spx_vec_get_v2: (handle, tag, index) => {
      const value = vector(handle, tag);
      if (tag >= 9 || !inside(index, value)) invariant("read");
      return value.values[Number(index)];
    },
    spx_vec_drop_v2: handle => {
      const value = vectors.get(handle);
      if (value === undefined) invariant("handle");
      vectors.delete(handle);
      dropValues(value);
    },
    spx_vec_reserve_exact_v2: (handle, tag, additional) => {
      const value = vector(handle, tag);
      if (tag > 9) invariant("element tag");
      const target = BigInt(value.values.length) + additional;
      if (additional < 0n || target > MAX_CAPACITY) return 0n;
      if (target > value.capacity) value.capacity = target;
      return renew(handle, value);
    },
    spx_vec_set_v2: (handle, tag, index, word) => {
      const value = vector(handle, tag);
      if (tag > 9) invariant("element tag");
      if (tag === 9) bytesOf(word);
      if (!inside(index, value)) return 0n;
      const old = value.values[Number(index)];
      value.values[Number(index)] = word;
      if (tag === 9) release(old);
      return renew(handle, value);
    },
    spx_vec_clear_v2: (handle, tag) => {
      const value = vector(handle, tag);
      dropValues(value);
      value.values = [];
      return renew(handle, value);
    },
    spx_vec_leaf_new_v1: (identity, shape, capacity) => {
      const { tag, limit } = fields(shape);
      if (capacity < 0n || capacity > limit) return 0n;
      return mint(vectors, { tag, identity, shape, capacity, values: [] });
    },
    spx_vec_leaf_push_v1: (handle, identity, shape, ...words) => {
      const value = leaves(handle, identity, shape), row = rowOf(shape, words);
      if (BigInt(value.values.length) >= value.capacity) return 0n;
      value.values.push(row);
      return renew(handle, value);
    },
    spx_vec_leaf_clone_at_v1: (handle, identity, shape, index, offset) => {
      const value = leaves(handle, identity, shape);
      if (!inside(index, value)) return 2;
      const target = output(offset, 64), row = value.values[Number(index)], { list } = fields(shape);
      for (let position = 0; position < 8; position++) {
        const field = list[position], word = field === undefined ? 0n : row[field.slot];
        const copied = field !== undefined && field.code >= 9 && word !== 0n ? allocate(bytesOf(word)) : word;
        target.setBigInt64(position * 8, BigInt.asIntN(64, copied), true);
      }
      return 0;
    },
    spx_vec_leaf_replace_v1: (handle, identity, shape, index, ...words) => {
      const value = leaves(handle, identity, shape), row = rowOf(shape, words);
      if (!inside(index, value)) return 0n;
      const old = value.values[Number(index)];
      value.values[Number(index)] = row;
      dropRow(old, shape);
      return renew(handle, value);
    },
    spx_vec_leaf_reserve_v1: (handle, identity, shape, additional) => {
      const value = leaves(handle, identity, shape), target = BigInt(value.values.length) + additional;
      if (additional < 0n || target > fields(shape).limit) return 0n;
      if (target > value.capacity) value.capacity = target;
      return renew(handle, value);
    },
    spx_vec_leaf_sort_v1: (handle, identity, shape) => {
      const value = leaves(handle, identity, shape), { list } = fields(shape);
      value.values.sort((left, right) => {
        for (const { code, slot } of list) {
          const order = compare(left[slot], right[slot], code);
          if (order !== 0) return order;
        }
        return 0;
      });
      return renew(handle, value);
    },
    spx_vec_leaf_field_read_v1: (handle, identity, shape, index, position, offset) => {
      const value = leaves(handle, identity, shape);
      const field = fields(shape).list[Number(position)];
      if (field === undefined) invariant("field position");
      if (!inside(index, value)) return 2;
      const word = value.values[Number(index)][field.slot];
      if (field.code >= 9 && word !== 0n) bytesOf(word);
      output(offset, 8).setBigInt64(0, BigInt.asIntN(64, word), true);
      return 0;
    },
    spx_vec_leaf_into_iter_v1: (handle, identity, shape, offset) => {
      const value = leaves(handle, identity, shape), target = output(offset, 16);
      vectors.delete(handle);
      target.setBigInt64(0, mint(iterators, { identity, shape, rows: value.values, cursor: 0n }), true);
      target.setBigInt64(8, 0n, true);
      return 0;
    },
    spx_vec_leaf_iter_next_v1: (handle, cursor, identity, shape, offset) => {
      const state = cursorOf(handle, cursor, identity, shape), target = output(offset, 88);
      const words = new Array(11).fill(0n);
      iterators.delete(handle);
      if (cursor < BigInt(state.rows.length)) {
        const row = state.rows[Number(cursor)];
        words[0] = 1n;
        fields(shape).list.forEach(({ slot }, position) => { words[position + 1] = row[slot]; });
        words[9] = mint(iterators, { ...state, cursor: cursor + 1n });
        words[10] = cursor + 1n;
      }
      words.forEach((word, position) => target.setBigInt64(position * 8, BigInt.asIntN(64, word), true));
      return 0;
    },
    spx_vec_leaf_iter_drop_v1: (handle, cursor, identity, shape) => {
      const state = cursorOf(handle, cursor, identity, shape);
      iterators.delete(handle);
      for (let index = Number(cursor); index < state.rows.length; index++) dropRow(state.rows[index], shape);
    },
  };
}
