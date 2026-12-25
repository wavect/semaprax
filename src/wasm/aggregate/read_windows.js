// Host side of the read windows of `read_windows.rs`. A module that exports
// `__spx_read_window` answers byte reads from memory it reserved; this
// wrapper fills that memory. The ordinary imports perform every read here too,
// so a wrong carrier or index fails as it does without windows.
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
  const missed = (owner, index) => {
    if (region() === null) return;
    const length = Number(BigInt.asUintN(32, owner)), at = Number(index), block = Math.floor(at / PAYLOAD);
    const slot = slots[(Number((owner >> 32n) & 3n) + block) & 3];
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
      size = Math.min(PAYLOAD, 2 * (slot.end - slot.start));
    } else if (Math.abs(at - slot.last) <= 1) size = 2;
    slot.last = at;
    if (slot.credit >= Math.min(PAYLOAD, length - block * PAYLOAD)) {
      size = PAYLOAD;
      slot.credit = 0;
    }
    if (size === 1) return;
    // A window near the end may have an odd size; its successor is aligned.
    size = 2 ** Math.ceil(Math.log2(size));
    const start = at - at % size, end = Math.min(length, start + size);
    clear(slot);
    for (let position = start; position < end; position++) {
      view.setUint8(slot.offset + HEADER + position - start, imports.spx_bytes_get(owner, BigInt(position)));
    }
    view.setUint32(slot.offset + 8, start, true);
    view.setUint32(slot.offset + 12, end - start, true);
    view.setBigInt64(slot.offset, owner, true);
    slot.held = owner;
    slot.start = start;
    slot.end = end;
  };
  const wrapped = {
    spx_bytes_get: (carrier, index) => {
      const value = imports.spx_bytes_get(carrier, index);
      // Only a carrier with a token (its top bit) names bytes the host owns.
      // Guest memory can change without a host call.
      if (value >= 0 && carrier < 0n) missed(carrier, index);
      return value;
    },
  };
  // An operation that changes or ends bytes takes them first. One on a vector may
  // end bytes that it owns, unless its elements are scalars, so it forgets all.
  const reads = /^spx_vec_(get|len|capacity|with_capacity|leaf_(field_read|row_len|cell|clone_at))(_v\d+)?$/;
  for (const [name, operation] of Object.entries(imports)) {
    const vector = name.startsWith("spx_vec_");
    if (vector ? reads.test(name) : !/^spx_bytes_(set\w*|drop)$/.test(name)) continue;
    wrapped[name] = (owner, tag, ...rest) => {
      if (!vector) forget(owner);
      else if (typeof tag !== "number" || tag > 8) forget();
      return operation(owner, tag, ...rest);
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
  return Object.freeze({ ...imports, ...wrapped });
}
