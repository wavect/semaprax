// The imports of `Box`, of consuming iterators over `Vec<Bytes>`, and of vectors
// of records with two `Bytes` fields and one number. `src/wasm/declared_io.rs`
// adds them to `createOwnedVecImports`, whose tables they share, and
// `src/wasm/owned_vec_web.rs` does so for a Web package with such an iterator.
function createOwnerImports({ payload, vectors, iterators, mint, renew, vector, bytesOf, release, output, invariant }) {
  const BYTES = 9, RECORD = 10;
  // The two `Bytes` in slots 0 and 1, the number in slot 2. Only the cleanup of
  // a row reads it, so the number's type does not matter.
  const RECORD_SHAPE = 0x129190n;
  const boxes = new Map();
  // A zero word is the empty `Bytes` and has no entry.
  const authenticate = word => { if (word !== 0n) bytesOf(word); };
  const free = word => { if (word !== 0n) release(word); };
  const box = (handle, tag) => {
    const value = boxes.get(handle);
    if (value === undefined || value.tag !== tag) invariant("Box handle");
    return value;
  };
  const cursorOf = (handle, cursor, tag) => {
    const state = iterators.get(handle);
    if (state === undefined || state.tag !== tag || state.cursor !== cursor) invariant("iterator");
    return state;
  };
  const into = tag => (handle, offset) => {
    const { values } = vector(handle, tag), target = output(offset, 16);
    vectors.delete(handle);
    target.setBigInt64(0, mint(iterators, { tag, rows: values, cursor: 0n }), true);
    target.setBigInt64(8, 0n, true);
    return 0;
  };
  // Writes `Done`, or `Yield` with the words of a row and the rest.
  const next = (tag, handle, cursor, offset, places, rest) => {
    const state = cursorOf(handle, cursor, tag), row = state.rows[Number(cursor)];
    const target = output(offset, Math.max(rest + 16, ...places.map(place => place + 8)));
    const put = (place, word) => target.setBigInt64(place, row === undefined ? 0n : BigInt.asIntN(64, word()), true);
    iterators.delete(handle);
    put(0, () => 1n);
    places.forEach((place, field) => put(place, () => tag === BYTES ? row : row[field]));
    put(rest, () => mint(iterators, { ...state, cursor: cursor + 1n }));
    put(rest + 8, () => cursor + 1n);
    return 0;
  };
  const drop = tag => (handle, cursor) => {
    const { rows } = cursorOf(handle, cursor, tag);
    iterators.delete(handle);
    for (let index = Number(cursor); index < rows.length; index++) {
      if (tag === BYTES) free(rows[index]);
      else { free(rows[index][0]); free(rows[index][1]); }
    }
  };
  const boxNew = (tag, word) => {
    if (tag < 1 || tag > BYTES) invariant("Box tag");
    if (tag === BYTES) authenticate(word);
    return boxes.size < LAYOUT.boxes ? mint(boxes, { tag, word }) : 0n;
  };
  const boxGet = (handle, tag) => {
    if (tag === BYTES) invariant("Box read");
    return box(handle, tag).word;
  };
  const boxIntoInner = (handle, tag) => {
    const { word } = box(handle, tag);
    boxes.delete(handle);
    return word;
  };
  const boxDrop = handle => {
    const value = boxes.get(handle);
    if (value === undefined) invariant("Box handle");
    boxes.delete(handle);
    if (value.tag === BYTES) free(value.word);
  };
  return {
    spx_vec_with_capacity_v2: (tag, capacity) => {
      if (tag !== RECORD) return payload.spx_vec_with_capacity_v2(tag, capacity);
      if (capacity < 0n || capacity > LAYOUT.records) return 0n;
      return mint(vectors, { tag, shape: RECORD_SHAPE, capacity, values: [] });
    },
    spx_vec_record_push_v2: (handle, tag, first, second, number) => {
      if (tag !== RECORD) invariant("element tag");
      const value = vector(handle, tag);
      authenticate(first);
      authenticate(second);
      if (first !== 0n && first === second) invariant("distinct owner");
      if (BigInt(value.values.length) >= value.capacity) return 0n;
      value.values.push([first, second, number]);
      return renew(handle, value);
    },
    spx_iter_bytes_into_v2: into(BYTES),
    spx_iter_bytes_next_v2: (handle, cursor, offset) => next(BYTES, handle, cursor, offset, [8], 16),
    spx_iter_bytes_drop_v2: drop(BYTES),
    spx_iter_record_into_v3: into(RECORD),
    spx_iter_record_next_v3: (handle, cursor, offset, first, second, number, rest) =>
      next(RECORD, handle, cursor, offset, [first, second, number], rest),
    spx_iter_record_drop_v3: drop(RECORD),
    spx_box_new: boxNew,
    spx_box_get: boxGet,
    spx_box_into_inner: boxIntoInner,
    spx_box_drop: boxDrop,
    spx_box_new_v2: boxNew,
    spx_box_get_v2: boxGet,
    spx_box_into_inner_v2: boxIntoInner,
    spx_box_drop_v2: boxDrop,
  };
}
