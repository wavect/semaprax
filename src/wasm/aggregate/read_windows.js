// Host side of the read windows of `read_windows.rs`. A module that exports
// `__spx_read_window` answers element reads from memory it reserved; this
// wrapper fills that memory. The ordinary imports perform every read here too,
// so a wrong handle, tag or index fails as it does without windows.
function createReadWindows(imports, instance) {
  const BASE = 262144, HEADER = 24, PAYLOAD = 65536, CREDIT = 8;
  // `asked` and `block` name what the last miss read and `last` where; `credit`
  // is how many elements its misses paid for. `held` is the owner whose
  // elements from `start` to `end` are in memory.
  const slots = Array.from({ length: 4 }, (_, number) => ({
    offset: BASE + number * (HEADER + PAYLOAD),
    asked: null, block: 0, last: 0, credit: 0, held: null, start: 0, end: 0,
  }));
  let view = null;
  const region = () => {
    const memory = instance()?.exports.__spx_read_window;
    if (!(memory instanceof WebAssembly.Memory)) return null;
    // A module with texts grows its memory, and that detaches every earlier view.
    if (view?.buffer !== memory.buffer) view = new DataView(memory.buffer);
    return view;
  };
  const clear = slot => {
    if (slot.held === null) return;
    region().setBigInt64(slot.offset, 0n, true);
    region().setUint32(slot.offset + 12, 0, true);
    slot.held = null;
  };
  // Without an owner it forgets all of them.
  const forget = owner => {
    for (const slot of slots) {
      if (owner === undefined || slot.asked === owner) slot.asked = null;
      if (owner === undefined || slot.held === owner) clear(slot);
    }
  };
  // A first miss copies nothing. Misses that go through a sequence in order,
  // either way, double the window each time. Any other miss pays for a few
  // elements, and the whole block is copied once its misses have paid for it.
  // So no order of reads copies much more than it reads.
  const missed = (selector, owner, key, index, width, length, copy) => {
    if (region() === null) return;
    const most = PAYLOAD / width, at = Number(index), block = Math.floor(at / most);
    const slot = slots[(selector + block) & 3];
    if (slot.asked !== owner || slot.block !== block) {
      slot.asked = owner;
      slot.block = block;
      slot.last = at;
      slot.credit = 0;
      return;
    }
    slot.credit += CREDIT;
    let size = 1;
    if (slot.held === owner && (at === slot.end || at === slot.start - 1)) {
      size = Math.min(most, 2 * (slot.end - slot.start));
    } else if (Math.abs(at - slot.last) <= 1) size = 2;
    slot.last = at;
    if (slot.credit >= Math.min(most, length - block * most)) {
      size = most;
      slot.credit = 0;
    }
    if (size === 1) return;
    // A window near the end may have an odd size; its successor is aligned.
    size = 2 ** Math.ceil(Math.log2(size));
    const start = at - at % size, end = Math.min(length, start + size);
    clear(slot);
    for (let position = start; position < end; position++) {
      copy(slot.offset + HEADER + (position - start) * width, BigInt(position));
    }
    view.setUint32(slot.offset + 8, start, true);
    view.setUint32(slot.offset + 12, end - start, true);
    view.setUint32(slot.offset + 16, length, true);
    view.setBigInt64(slot.offset, key, true);
    slot.held = owner;
    slot.start = start;
    slot.end = end;
  };
  const vectorKey = (handle, tag) => BigInt.asIntN(64, handle ^ (BigInt(tag) << 56n));
  const wrapped = {
    spx_bytes_get: (carrier, index) => {
      const value = imports.spx_bytes_get(carrier, index);
      // Only a carrier with a token (its top bit) names bytes the host owns.
      // Guest memory can change without a host call.
      if (value >= 0 && carrier < 0n) {
        missed(Number((carrier >> 32n) & 3n), carrier, carrier, index, 1,
          Number(BigInt.asUintN(32, carrier)),
          (offset, position) => view.setUint8(offset, imports.spx_bytes_get(carrier, position)));
      }
      return value;
    },
  };
  for (const name of ["spx_vec_get", "spx_vec_get_v2"]) {
    const read = imports[name];
    if (read === undefined) continue;
    wrapped[name] = (handle, tag, index) => {
      const value = read(handle, tag, index);
      missed(Number(handle & 3n), handle, vectorKey(handle, tag), index, 8,
        Number(imports.spx_vec_len_v2(handle, tag)),
        (offset, position) => view.setBigInt64(offset, read(handle, tag, position), true));
      return value;
    };
  }
  // An operation that changes or ends a value takes it first. One that may also
  // end what a vector owns, or a vector inside a row, forgets every owner.
  const changes = /^spx_(bytes_(set\w*|drop)|vec_(clear|drop|reserve_exact|sort_v3|update_field_v1|unique_by_v1))$/;
  const ends = /^spx_vec_(\w+_v2|sort_by_v1|leaf_\w+)$/;
  const reads = /^spx_vec_(get|len|capacity|with_capacity|leaf_(field_read|row_len|cell|clone_at))(_v\d+)?$/;
  for (const [name, operation] of Object.entries(imports)) {
    if (reads.test(name) || !(changes.test(name) || ends.test(name))) continue;
    const every = ends.test(name);
    wrapped[name] = (owner, ...rest) => {
      forget(every ? undefined : owner);
      return operation(owner, ...rest);
    };
  }
  // Writing one element keeps the window: the element changes there too. The
  // key is absent while the host works, so a failed write leaves no window.
  if (imports.spx_bytes_set !== undefined) {
    wrapped.spx_bytes_set = (carrier, index, value) => {
      const block = Math.floor(Number(index) / PAYLOAD);
      const slot = slots[(Number((carrier >> 32n) & 3n) + block) & 3];
      if (slot.held !== carrier) return imports.spx_bytes_set(carrier, index, value);
      slot.held = null;
      region().setBigInt64(slot.offset, 0n, true);
      const result = imports.spx_bytes_set(carrier, index, value), at = Number(index);
      if (at >= slot.start && at < slot.end) view.setUint8(slot.offset + HEADER + at - slot.start, value);
      view.setBigInt64(slot.offset, carrier, true);
      slot.held = carrier;
      return result;
    };
  }
  // A written vector gets a new handle in the same slot. Zero wrote nothing.
  const written = (handle, tag, write, place) => {
    if (tag >= 9) {
      forget();
      return write();
    }
    const slot = slots[Number(handle & 3n)], held = slot.held === handle, asked = slot.asked === handle;
    if (!held && !asked) return write();
    if (asked) slot.asked = null;
    if (held) {
      region().setBigInt64(slot.offset, 0n, true);
      slot.held = null;
    }
    const result = write();
    if (result === 0n || (result & 3n) !== (handle & 3n)) return result;
    if (asked) slot.asked = result;
    if (held) {
      place(slot);
      view.setBigInt64(slot.offset, vectorKey(result, tag), true);
      slot.held = result;
    }
    return result;
  };
  const element = (slot, at) => slot.offset + HEADER + (at - slot.start) * 8;
  for (const version of ["", "_v2"]) {
    const set = imports[`spx_vec_set${version}`], push = imports[`spx_vec_push${version}`];
    if (set !== undefined) {
      wrapped[`spx_vec_set${version}`] = (handle, tag, index, word) =>
        written(handle, tag, () => set(handle, tag, index, word), slot => {
          const at = Number(index);
          if (at >= slot.start && at < slot.end) view.setBigInt64(element(slot, at), word, true);
        });
    }
    if (push !== undefined) {
      wrapped[`spx_vec_push${version}`] = (handle, tag, word) =>
        written(handle, tag, () => push(handle, tag, word), slot => {
          const length = view.getUint32(slot.offset + 16, true);
          view.setUint32(slot.offset + 16, length + 1, true);
          if (slot.end !== length || (length + 1 - slot.start) * 8 > PAYLOAD) return;
          view.setBigInt64(element(slot, length), word, true);
          view.setUint32(slot.offset + 12, length + 1 - slot.start, true);
          slot.end = length + 1;
        });
    }
  }
  return Object.freeze({ ...imports, ...wrapped });
}
