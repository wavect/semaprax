// Vec imports of the generated Web loader. `build_web` splices
// this source into `browser_runtime.js` only for a module that imports it.
// Every handle is a one-generation authority: a successful consuming operation
// retires it, and a zero result means nothing was consumed. `texts` gives access
// to the vectors that the module keeps in its own memory.
function createOwnedVecImports({ decode, resolve, allocate, release, output, texts = null }) {
  // The limits of `src/vec_ops.rs`: elements of a vector of byte strings or
  // rows, scalars of one vector, and texts of one vector.
  const MAX_CAPACITY = 8192n, SCALAR_LIMIT = 16777216n, TEXT_LIMIT = 1048576n;
  // What the capacities of all vectors here may add up to before a large one is
  // refused, which is an allocation failure rather than the end of the page.
  const HOST_LIMIT = 33554432n;
  const vectors = new Map();
  const iterators = new Map();
  let nextHandle = 1n;
  const mint = (table, value) => {
    const handle = nextHandle++;
    table.set(handle, value);
    return handle;
  };
  // A vector of the module is read as a copy. The result of an operation goes
  // back to the module, which reads elements without a call; the host keeps
  // those for which there is no room.
  const seen = handle => vectors.get(handle) ?? texts?.readVector(handle);
  const forget = handle => { if (!vectors.delete(handle)) texts?.dropVector(handle); };
  const keep = value => {
    const handle = texts === null ? 0n : texts.putVector(value);
    return handle === 0n ? mint(vectors, value) : handle;
  };
  const fits = (capacity, before = 0n) => {
    if (capacity <= 65536n) return true;
    let total = capacity - before;
    for (const value of vectors.values()) total += value.capacity;
    return total <= HOST_LIMIT;
  };
  const invariant = detail => { throw new Error(`SEMAPRAX owned Vec ${detail} invariant`); };
  const bytesOf = word => resolve(decode(word));
  // A leaf descriptor packs one byte per field, type code in the high nibble
  // and storage slot in the low nibble. Codes 1..8 are scalars, 9 is Bytes and
  // 10 is String. A row that is itself a scalar Vec is code 11 in slot 0,
  // followed by the element tag of that row. A scalar Vec in a field of a record
  // is code 11 with its element tag in the low nibble; its slot is its position.
  // That tag is 11 for a Vec whose elements own texts.
  const shapes = new Map();
  const fields = shape => {
    const known = shapes.get(shape);
    if (known !== undefined) return known;
    const list = [], nested = BigInt.asUintN(64, shape);
    if ((nested & 255n) === 0xb0n) {
      const cell = Number(nested >> 8n);
      if (cell < 1 || cell > 8) invariant("descriptor");
      const row = { list: [{ code: 11, slot: 0, cell, table: true }], tag: 11, limit: MAX_CAPACITY };
      shapes.set(shape, row);
      return row;
    }
    let seen = 0, owned = 0;
    for (let raw = BigInt.asUintN(64, shape); raw !== 0n; raw >>= 8n) {
      const code = Number(raw & 255n) >> 4, low = Number(raw & 15n);
      const slot = code === 11 ? list.length : low;
      if (code < 1 || code > 11 || slot > 7 || (seen & (1 << slot)) !== 0) invariant("descriptor");
      if (code === 11 && (low < 1 || low > 8 && low !== 11)) invariant("descriptor");
      seen |= 1 << slot;
      if (code >= 9) owned++;
      list.push(code === 11 ? { code, slot, cell: low } : { code, slot });
    }
    if (owned < 1 || seen !== (1 << list.length) - 1) invariant("descriptor");
    const scalars = list.length - owned;
    // The two-Bytes-and-one-scalar record keeps its older element tag.
    const tag = owned === 2 && scalars === 1
      && list.every(field => field.code === 9 ? field.slot < 2 : field.code < 9 && field.slot === 2) ? 10 : 11;
    const texts = list.every(field => field.code !== 9 && field.code !== 11);
    const words = texts ? SCALAR_LIMIT : MAX_CAPACITY;
    const byScalars = scalars === 0 ? words : words / BigInt(scalars);
    const byOwned = (texts ? TEXT_LIMIT : MAX_CAPACITY) / BigInt(owned);
    const described = { list, tag, limit: byScalars < byOwned ? byScalars : byOwned };
    shapes.set(shape, described);
    return described;
  };
  const vector = (handle, tag) => {
    const value = seen(handle);
    if (value === undefined || value.tag !== tag) invariant("handle");
    return value;
  };
  const leaves = (handle, identity, shape) => {
    const value = seen(handle);
    if (value === undefined || value.shape !== shape || value.identity !== identity) invariant("element identity");
    return value;
  };
  // The host reads the rows of a table, so it owns those of its tables. A vector
  // in a field of a record is only copied and ended, wherever it is.
  const adopt = word => {
    if (vectors.has(word)) return;
    const cells = seen(word);
    if (cells === undefined) invariant("handle");
    forget(word);
    vectors.set(word, cells);
  };
  const renew = (handle, value) => {
    const moves = !vectors.has(handle);
    forget(handle);
    const next = keep(value);
    if (moves && value.shape !== undefined && fields(value.shape).list[0].table && vectors.has(next)) {
      for (const [word] of value.values) adopt(word);
    }
    return next;
  };
  const inside = (index, value) => typeof index === "bigint" && index >= 0n && index < BigInt(value.values.length);
  const endVector = (handle, cell) => {
    const value = cell === 11 ? vector(handle, cell) : undefined;
    forget(handle);
    if (value !== undefined) dropValues(value);
  };
  const dropRow = (row, shape) => {
    for (const { code, slot, cell } of fields(shape).list) {
      if (code === 11) endVector(row[slot], cell);
      else if (code >= 9 && row[slot] !== 0n) release(row[slot]);
    }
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
      const { code, slot, cell, table } = list[position];
      if (code >= 9 && word !== 0n) {
        if (code === 11) {
          vector(word, cell);
          if (table) adopt(word);
        }
        else bytesOf(word);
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
  const copyOf = ({ tag, capacity, values, identity, shape }) => {
    if (shape === undefined) return keep({ tag, capacity, values: [...values] });
    // The elements own texts and nothing else.
    const made = [];
    try {
      const rows = values.map(row => {
        const copy = [...row];
        for (const { code, slot } of fields(shape).list) {
          if (code < 9 || row[slot] === 0n) continue;
          copy[slot] = allocate(bytesOf(row[slot]));
          made.push(copy[slot]);
        }
        return copy;
      });
      return keep({ tag, identity, shape, capacity, values: rows });
    } catch (error) {
      for (const text of made) release(text);
      throw error;
    }
  };
  // A Copy record vector is a tag-1 carrier of consecutive field words. Its
  // descriptor is bound beside the words, never as `shape`: it owns nothing.
  const strideOf = shape => {
    const list = [];
    let seen = 0;
    for (let raw = BigInt.asUintN(64, shape); raw !== 0n; raw >>= 8n) {
      const code = Number(raw & 255n) >> 4, slot = Number(raw & 15n);
      if (code < 1 || code > 8 || slot > 7 || (seen & (1 << slot)) !== 0) invariant("Copy descriptor");
      seen |= 1 << slot;
      list.push({ code, slot });
    }
    if (list.length === 0 || seen !== (1 << list.length) - 1) invariant("Copy descriptor");
    return list;
  };
  const rowsOf = (handle, identity, shape) => {
    const value = seen(handle);
    if (value === undefined || value.tag !== 1) {
      const owned = leaves(handle, identity, shape);
      return { value: owned, list: fields(shape).list, rows: owned.values };
    }
    if (value.copyShape !== shape || value.copyIdentity !== identity) invariant("Copy descriptor");
    const list = strideOf(shape), rows = [];
    if (value.values.length % list.length !== 0) invariant("Copy stride");
    for (let at = 0; at < value.values.length; at += list.length) rows.push(value.values.slice(at, at + list.length));
    return { value, list, rows };
  };
  const nestedRow = (handle, identity, shape, index) => {
    const value = leaves(handle, identity, shape), [field] = fields(shape).list;
    if (field.code !== 11 || !inside(index, value)) invariant("nested row");
    return vector(value.values[Number(index)][0], field.cell).values;
  };
  const cursorOf = (handle, cursor, identity, shape) => {
    const state = iterators.get(handle);
    if (state === undefined || state.cursor !== cursor || state.identity !== identity || state.shape !== shape) {
      invariant("iterator");
    }
    return state;
  };
  const payload = {
    spx_vec_with_capacity_v2: (tag, capacity) => {
      if (tag < 1 || tag > 9) invariant("element tag");
      if (capacity < 0n || capacity > (tag === 9 ? MAX_CAPACITY : SCALAR_LIMIT) || !fits(capacity)) return 0n;
      return keep({ tag, capacity, values: [] });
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
      const value = seen(handle);
      if (value === undefined) invariant("handle");
      forget(handle);
      dropValues(value);
    },
    spx_vec_reserve_exact_v2: (handle, tag, additional) => {
      const value = vector(handle, tag);
      if (tag > 9) invariant("element tag");
      const target = BigInt(value.values.length) + additional;
      if (additional < 0n || target > (tag === 9 ? MAX_CAPACITY : SCALAR_LIMIT)) return 0n;
      if (target > value.capacity && !fits(target, value.capacity)) return 0n;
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
    // `count` words of a Copy row, or one element, which is dropped.
    spx_vec_pop_v1: (handle, tag, count) => {
      const value = vector(handle, tag), length = BigInt(value.values.length);
      if (count < 1n || (tag >= 9 && count !== 1n)) invariant("pop count");
      if (count > length) return 0n;
      const values = value.values.splice(Number(length - count));
      dropValues({ ...value, values });
      return renew(handle, value);
    },
    spx_vec_leaf_new_v1: (identity, shape, capacity) => {
      const { tag, limit } = fields(shape);
      if (capacity < 0n || capacity > limit || !fits(capacity)) return 0n;
      return keep({ tag, identity, shape, capacity, values: [] });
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
      const row = value.values[Number(index)], { list } = fields(shape), made = [];
      const words = new Array(8).fill(0n);
      try {
        list.forEach((field, position) => {
          const word = row[field.slot];
          words[position] = field.code < 9 || word === 0n ? word
            : field.code === 11 ? copyOf(vector(word, field.cell)) : allocate(bytesOf(word));
          if (field.code >= 9 && word !== 0n) made.push([field, words[position]]);
        });
      } catch (error) {
        // Without memory for a copy the element has none.
        if (!(error instanceof RangeError) || /call stack/.test(error.message)) throw error;
        for (const [{ code, cell }, word] of made) if (code === 11) endVector(word, cell); else release(word);
        return 1;
      }
      const target = output(offset, 64);
      words.forEach((word, position) => target.setBigInt64(position * 8, BigInt.asIntN(64, word), true));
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
      if (target > value.capacity && !fits(target, value.capacity)) return 0n;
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
      forget(handle);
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
    spx_vec_leaf_row_len_v1: (handle, identity, shape, index) =>
      BigInt(nestedRow(handle, identity, shape, index).length),
    spx_vec_leaf_cell_v1: (handle, identity, shape, index, column) => {
      const cells = nestedRow(handle, identity, shape, index);
      if (column < 0n || column >= BigInt(cells.length)) invariant("nested column");
      return cells[Number(column)];
    },
    spx_vec_sort_v3: (handle, tag) => {
      const value = vector(handle, tag);
      if (tag > 8) invariant("element tag");
      if (tag === 2 || tag === 6) value.values.sort((left, right) => compare(left, right, tag));
      else {
        // Words of 64 bits come back from their keys, which sort as numbers.
        const sign = 1n << 63n, all = 2n * sign - 1n;
        const wordOf = key => tag === 1 || (tag === 7 && (key & sign) !== 0n) ? key ^ sign
          : tag === 7 ? key ^ all : key;
        const keys = BigUint64Array.from(value.values, word => orderKey(word, tag)).sort();
        value.values = Array.from(keys, key => BigInt.asIntN(64, wordOf(key)));
      }
      return renew(handle, value);
    },
    // Policy zero binds the descriptor of a Copy record vector. Any other policy lists one byte per key: position + 1, then the
    // descending bit.
    spx_vec_sort_by_v1: (handle, identity, shape, policy) => {
      if (policy === 0n) {
        const value = vector(handle, 1);
        if (value.values.length % strideOf(shape).length !== 0) invariant("Copy stride");
        if (value.copyShape !== undefined && (value.copyShape !== shape || value.copyIdentity !== identity)) {
          invariant("Copy descriptor");
        }
        value.copyIdentity = identity;
        value.copyShape = shape;
        return renew(handle, value);
      }
      const { value, list, rows } = rowsOf(handle, identity, shape), keys = [];
      for (let raw = BigInt.asUintN(64, policy); raw !== 0n; raw >>= 8n) {
        const key = Number(raw & 255n), field = list[(key >> 1) - 1];
        if (field === undefined || keys.some(known => known.slot === field.slot)) invariant("sort key");
        keys.push({ ...field, sign: (key & 1) === 0 ? 1 : -1 });
      }
      rows.sort((left, right) => {
        for (const { code, slot, sign } of keys) {
          const order = compare(left[slot], right[slot], code);
          if (order !== 0) return order * sign;
        }
        return 0;
      });
      value.values = value.tag === 1 ? rows.flat() : rows;
      return renew(handle, value);
    },
    spx_vec_unique_by_v1: (handle, identity, shape, position) => {
      const { list, rows } = rowsOf(handle, identity, shape), field = list[Number(position)];
      if (field === undefined || field.code === 6 || field.code === 7 || field.code === 9) invariant("unique key");
      const keys = rows.map(row => row[field.slot]).sort((left, right) => compare(left, right, field.code));
      return keys.every((key, index) => index === 0 || compare(keys[index - 1], key, field.code) !== 0) ? 1 : 0;
    },
    spx_vec_update_field_v1: (handle, identity, shape, index, position, word) => {
      const value = leaves(handle, identity, shape), field = fields(shape).list[Number(position)];
      if (field === undefined || field.code > 8) invariant("update field");
      if (!inside(index, value)) return 0n;
      value.values[Number(index)][field.slot] = word;
      return renew(handle, value);
    },
  };
  // A program whose vectors hold only scalars imports the unversioned names.
  // Their operations are the same, without the owned `Bytes` element.
  const scalar = tag => {
    if (tag < 1 || tag > 8) invariant("scalar element tag");
  };
  return {
    ...payload,
    spx_vec_with_capacity: (tag, capacity) => {
      scalar(tag);
      return payload.spx_vec_with_capacity_v2(tag, capacity);
    },
    spx_vec_push: (handle, tag, word) => {
      scalar(tag);
      return payload.spx_vec_push_v2(handle, tag, word);
    },
    spx_vec_len: payload.spx_vec_len_v2,
    spx_vec_capacity: payload.spx_vec_capacity_v2,
    spx_vec_get: payload.spx_vec_get_v2,
    spx_vec_drop: payload.spx_vec_drop_v2,
    spx_vec_reserve_exact: payload.spx_vec_reserve_exact_v2,
    spx_vec_set: payload.spx_vec_set_v2,
    spx_vec_clear: payload.spx_vec_clear_v2,
  };
}
