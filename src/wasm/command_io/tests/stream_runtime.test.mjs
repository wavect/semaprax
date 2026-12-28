import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';

const text = name => readFile(new URL(`../../${name}`, import.meta.url), 'utf8');
// One module, as `input_web.rs` writes it into a loader.
const loader = [
  await text('stream_runtime.js'),
  (await text('stdin_stream_provider.mjs')).replaceAll('\nexport ', '\n'),
  'export { createProgramStream };',
].join('\n');
const { createProgramStream } = await import(`data:text/javascript,${encodeURIComponent(loader)}`);

function stream(options) {
  let next = 1;
  const result = createProgramStream(options, new TextEncoder(), () => next++);
  result.begin();
  return result;
}
const bytes = (input, carrier) => {
  const word = BigInt.asUintN(64, carrier);
  return input.chunk({ token: Number(word >> 32n) & 0x7fffffff, length: Number(word & 0xffffffffn) });
};
function drain(input) {
  const sizes = [];
  let reader = input.open();
  while (input.eof(reader) === 0n) {
    sizes.push(bytes(input, input.view(reader)).length);
    reader = input.next(reader);
  }
  assert.equal(bytes(input, input.view(reader)).length, 0);
  assert.equal(input.next(reader), reader);
  assert.equal(input.drop(reader), 0n);
  return sizes;
}

test('the whole input comes in chunks, and again for each call', () => {
  const input = stream({ stdin: new Uint8Array(70_000) });
  assert.deepEqual(drain(input), [...Array(17).fill(4096), 368]);
  input.begin();
  assert.equal(drain(input).length, 18);
  assert.deepEqual(drain(stream({})), []);
  assert.deepEqual(drain(stream({ stdin: 'h\u00e9' })), [3]);
});

test('a function may read short, and goes on where it was', () => {
  const sizes = [3, 4096, 1, 0, 2, 0];
  const input = stream({ stdin: () => sizes.shift() });
  assert.deepEqual(drain(input), [3, 4096, 1]);
  input.begin();
  assert.deepEqual(drain(input), [2]);
});

test('a chunk is a view of its own read only', () => {
  const input = stream({ stdin: buffer => buffer.fill(7).length });
  const reader = input.open();
  const first = input.view(reader);
  assert.equal(input.view(reader), first);
  assert.equal(bytes(input, first)[4095], 7);
  input.next(reader);
  assert.equal(bytes(input, first), undefined);
  assert.notEqual(input.view(reader), first);
  input.drop(reader);
  assert.throws(() => input.view(reader), /stdin reader invariant/);
  assert.throws(() => input.drop(reader), /stdin reader invariant/);
});

test('a failed read is no handle, and leaves the reader to its drop', () => {
  const fails = at => {
    let call = 0;
    return () => {
      if (++call === at) throw new Error('device');
      return 1;
    };
  };
  assert.equal(stream({ stdin: fails(1) }).open(), 0n);
  const input = stream({ stdin: fails(2) });
  const reader = input.open();
  assert.equal(input.next(reader), 0n);
  assert.throws(() => input.view(reader), /stdin reader invariant/);
  assert.equal(input.drop(reader), 0n);
});

test('a wrong count, a second reader and a call from the function are refused', () => {
  for (const count of [-1, 4097, 1.5, undefined, '1']) {
    assert.throws(() => stream({ stdin: () => count }).open(), /provider guard/);
  }
  const twice = stream({});
  twice.open();
  assert.throws(() => twice.open(), /provider guard/);
  const input = stream({
    stdin() {
      assert.throws(() => input.begin(), /must not call the program/);
      return 0;
    },
  });
  assert.equal(input.open(), 0n);
  assert.throws(() => stream({ stdin: 5 }), /option stdin/);
  assert.throws(() => stream({ stdin: '\ud800' }), /well-formed Unicode/);
});
