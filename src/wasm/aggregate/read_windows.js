// Host side of the read windows of `read_windows.rs`. A module that exports
// `__spx_read_window` answers element reads from memory it reserved; this
// wrapper fills that memory. The ordinary imports perform every read here too,
// so a wrong handle, tag or index fails as it does without windows.
function createReadWindows(imports, instance) {
  const BASE = 131072, HEADER = 24, TEXT_MEMORY = 262144;
  // `asked` is the owner of the last miss, `size` its window size and `start`
  // to `end` what that miss made readable; `held` is the owner whose elements
  // are in memory at `offset`.
  const slots = Array.from({ length: 4 }, () => ({ asked: null, size: 0, start: 0, end: 0, held: null, offset: 0 }));
  const region = () => {
    const memory = instance()?.exports.__spx_read_window;
    return memory instanceof WebAssembly.Memory ? memory.buffer : null;
  };
  const clear = slot => {
    if (slot.held === null) return;
    new Uint8Array(region(), slot.offset, HEADER).fill(0);
    slot.held = null;
  };
  // Without an owner it forgets all of them.
  const forget = owner => {
    for (const slot of slots) {
      if (owner === undefined || slot.asked === owner) slot.asked = null;
      if (owner === undefined || slot.held === owner) clear(slot);
    }
  };
  // One read copies nothing. Each further miss of the same owner doubles the
  // window until it holds the whole sequence, which copies about twice its
  // length. A sequence longer than a window must be read in order for that:
  // a miss elsewhere starts again with one element.
  const missed = (selector, owner, key, index, width, total, copy) => {
    const buffer = region();
    if (buffer === null) return;
    const text = buffer.byteLength === TEXT_MEMORY;
    const number = selector & (text ? 1 : 3), stride = text ? 32768 : HEADER + 65536;
    const slot = slots[number];
    const at = Number(index), length = total(), most = Math.floor((stride - HEADER) / width);
    if (slot.asked !== owner || (length > most && at !== slot.end && at !== slot.start - 1)) {
      slot.asked = owner;
      slot.size = 1;
      slot.start = at;
      slot.end = at + 1;
      return;
    }
    slot.size = Math.min(slot.size * 2, most);
    const start = at - at % slot.size, end = Math.min(length, start + slot.size);
    slot.start = start;
    slot.end = end;
    clear(slot);
    slot.offset = BASE + number * stride;
    const view = new DataView(buffer, slot.offset, stride);
    for (let position = start; position < end; position++) {
      copy(view, HEADER + (position - start) * width, BigInt(position));
    }
    view.setUint32(8, start, true);
    view.setUint32(12, end - start, true);
    view.setUint32(16, length, true);
    view.setBigInt64(0, BigInt.asIntN(64, key), true);
    slot.held = owner;
  };
  const wrapped = {
    spx_bytes_get: (carrier, index) => {
      const value = imports.spx_bytes_get(carrier, index);
      // Only a carrier with a token (its top bit) names bytes the host owns.
      // Guest memory can change without a host call.
      const owner = BigInt.asIntN(64, carrier);
      if (value >= 0 && owner < 0n) {
        missed(Number((owner >> 32n) & 3n), owner, owner, index, 1,
          () => Number(BigInt.asUintN(32, owner)),
          (view, offset, position) => view.setUint8(offset, imports.spx_bytes_get(carrier, position)));
      }
      return value;
    },
  };
  for (const name of ["spx_vec_get", "spx_vec_get_v2"]) {
    const read = imports[name];
    if (read === undefined) continue;
    wrapped[name] = (handle, tag, index) => {
      const value = read(handle, tag, index);
      missed(Number(handle & 3n), handle, handle ^ (BigInt(tag) << 56n), index, 8,
        () => Number(imports.spx_vec_len_v2(handle, tag)),
        (view, offset, position) => view.setBigInt64(offset, BigInt.asIntN(64, read(handle, tag, position)), true));
      return value;
    };
  }
  // An operation that changes or ends a value takes it first. One that may also
  // end what a vector owns, or a vector inside a row, forgets every owner.
  const changes = /^spx_(bytes_(set\w*|drop)|vec_(push|set|clear|drop|reserve_exact|sort_v3|update_field_v1|unique_by_v1))$/;
  const ends = /^spx_vec_(\w+_v2|sort_by_v1|leaf_\w+)$/;
  const reads = /^spx_vec_(get|len|capacity|with_capacity|leaf_(field_read|row_len|cell|clone_at))(_v\d+)?$/;
  for (const [name, operation] of Object.entries(imports)) {
    if (reads.test(name) || !(changes.test(name) || ends.test(name))) continue;
    const every = ends.test(name);
    wrapped[name] = (owner, ...rest) => {
      forget(every ? undefined : BigInt.asIntN(64, owner));
      return operation(owner, ...rest);
    };
  }
  return Object.freeze({ ...imports, ...wrapped });
}
