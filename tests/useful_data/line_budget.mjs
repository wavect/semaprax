import assert from 'node:assert/strict';
import fs from 'node:fs';
const [file, ...codes] = process.argv.slice(1);
const inputs = [Buffer.from('x'), Buffer.from('yz')];
let input, held, argsCalls, reads;
const carrier = () => BigInt.asIntN(64, (0x80000001n << 32n) | BigInt(input.length));
function validate(c) {
  assert.ok(held);
  if (c === carrier()) return;
  // This fixture takes exactly the full stdin range at offset zero.
  const h = Number(BigInt.asUintN(64, c) >> 32n);
  assert.equal((h & 0xc0000000) >>> 0, 0x40000000);
  const p = (h & 0xffff) * 8, id = (h >>> 16) & 0x1fff;
  const view = new DataView(exports.memory.buffer);
  assert.ok(id && p <= view.byteLength - 32);
  assert.equal(view.getUint32(p, true), id);
  assert.equal(view.getUint32(p + 4, true), p);
  assert.equal(view.getBigInt64(p + 8, true), carrier());
  assert.equal(view.getBigUint64(p + 16, true), 0n);
  assert.equal(view.getBigUint64(p + 24, true), BigInt(input.length));
  assert.equal(c & 0xffffffffn, BigInt(input.length));
}
const unexpected = () => { throw Error('unexpected operation'); };
const env = {
  spx_add: unexpected, spx_sub: unexpected, spx_mul: unexpected,
  spx_div: unexpected, spx_rem: unexpected, spx_neg: unexpected,
  spx_contract_fail: unexpected, spx_bytes_copy: unexpected,
  spx_bytes_get(c, index) { validate(c); return input[Number(index)] ?? -1; },
  spx_bytes_drop(c) { assert.equal(c, carrier()); validate(c); held = false; },
  spx_bytes_as_slice(c) { validate(c); return c; },
  spx_command_args_len_v1() { ++argsCalls; return 0n; },
  spx_command_arg_utf8_v1: unexpected,
  spx_command_stdin_read_v1(p) {
    ++reads;
    assert.ok(!held);
    held = true;
    new DataView(exports.memory.buffer).setBigInt64(p, carrier(), true);
    return 0;
  },
  spx_command_owned_bytes_validate_v1(c) { return held && c === carrier() ? 0 : 1; },
};
const { instance: { exports } } = await WebAssembly.instantiate(fs.readFileSync(file), { env });
const run = exports['spx_data_' + Buffer.from('line.run').toString('hex')];
// Reuse one instance across successes and refusals to detect leaked state.
for (const index of [0, 1, 0, 1]) {
  held = false;
  argsCalls = reads = 0;
  input = inputs[index];
  const code = Number(codes[index]);
  assert.ok(Number.isInteger(code) && code >= 0 && code <= 13);
  const result = run();
  assert.equal(exports.__spx_command_budget_status_v1.value, code);
  assert.equal(exports.__spx_data_status_v1.value, code ? -1 : 0);
  assert.equal(exports.__spx_command_input_status_v1.value, 0);
  assert.equal(exports.__spx_command_output_status_v1.value, 0);
  assert.equal(result, code ? 0 : 1);
  assert.equal(argsCalls, code === 1 ? 0 : 1);
  assert.equal(reads, code === 1 || code === 2 ? 0 : 1);
  assert.ok(!held);
  const stdout = code ? '' : index ? 'yzyz' : 'x';
  const stderr = code ? '' : input.toString();
  const memory = Buffer.from(exports.memory.buffer);
  for (const [channel, base, expected] of [['stdout',131072,stdout],['stderr',196608,stderr]]) {
    assert.equal(exports['__spx_' + channel + '_length_v1'].value, expected.length);
    assert.equal(memory.toString('utf8',base,base + expected.length), expected);
  }
  if (code) assert.ok(!memory.subarray(131072,393216).some(x => x !== 0));
}
console.log('checked');
