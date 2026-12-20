'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const { decode, select, rename } = require('../semantic-sites');
const { hash } = require('../editor-buffer');
const text = '// 😀 helper\r\nfn helper() {}\r\nfn main() { helper(); helper(); }\r\n';
const bytes = Buffer.from(text);
const off = (search, from = 0) => Buffer.byteLength(text.slice(0, text.indexOf(search, from)));
const helper = text.indexOf('helper', text.indexOf('fn helper'));
const main = text.indexOf('main()');
const first = text.indexOf('helper()', main), second = text.indexOf('helper()', first + 1);
const def = off('helper', helper), firstByte = off('helper', first), secondByte = off('helper', second);
const raw = { functions: [{ id:'demo.helper', name:'helper', start:def, end:def+6 }, { id:'app.main', name:'main', start:off('main()', main), end:off('main()', main)+4 }],
  calls: [{ caller:'app.main', target:'demo.helper', start:firstByte, end:firstByte+6 }, { caller:'app.main', target:'demo.helper', start:secondByte, end:secondByte+6 }] };

test('sites resolve checked identities and UTF-16 positions without comment matches', () => {
  const sites = decode(raw, bytes); assert.ok(sites);
  assert.equal(select(sites, { line:0, character:6 }), null);
  assert.equal(select(sites, { line:2, character:13 }).target.id, 'demo.helper');
  assert.equal(select(sites, { line:1, character:3 }).target.id, 'demo.helper');
  assert.equal(sites.calls.length, 2);
});
test('hostile, ambiguous, overlapping and unbound sites fail closed', () => {
  for (const bad of [
    { ...raw, extra: true },
    { ...raw, calls: [...raw.calls].reverse() },
    { ...raw, calls: [{ ...raw.calls[0], target:'unknown' }] },
    { ...raw, calls: [{ ...raw.calls[0], start:def, end:def+6 }] },
    { ...raw, functions: [{ ...raw.functions[0], start:4 }, raw.functions[1]] },
    { ...raw, functions: [raw.functions[0], { ...raw.functions[1], id:'demo.helper' }] }
  ]) assert.equal(decode(bad, bytes), null);
});
test('rename admits only all exact semantic sites and a matching candidate digest', () => {
  const sites = decode(raw, bytes), target = sites.byId.get('demo.helper');
  const edits = [target, ...sites.calls].map(({ start, end }) => ({ start, end }));
  const candidate = text.slice(0, helper) + text.slice(helper).replaceAll('helper', 'compute');
  const projection = { target:'demo.helper', name:'helper', replacement:'compute', edits, candidate_sha256:hash(Buffer.from(candidate)) };
  assert.equal(rename(projection, sites, bytes, target, 'compute').length, 3);
  assert.equal(rename({ ...projection, edits: edits.slice(0,2) }, sites, bytes, target, 'compute'), null);
  assert.equal(rename({ ...projection, edits: [...edits].reverse() }, sites, bytes, target, 'compute'), null);
  assert.equal(rename({ ...projection, candidate_sha256:hash(bytes) }, sites, bytes, target, 'compute'), null);
  assert.equal(rename({ ...projection, name:'main' }, sites, bytes, target, 'compute'), null);
});

test('compact cursor lookup binds UTF-16 position, exact names and selected span', () => {
  const { byteOffset, decodeAt } = require('../semantic-sites');
  const position = { line: 2, character: 13 };
  assert.equal(byteOffset(bytes, position), firstByte + 1);
  assert.equal(byteOffset(bytes, { line: 0, character: 4 }), null, 'half of astral scalar is invalid');
  assert.equal(byteOffset(bytes, { line: 9, character: 0 }), null);
  assert.equal(byteOffset(bytes, { line: 1, character: 100 }), null);
  const value = { match: { function: raw.functions[0], call: raw.calls[0], uses: 2 } };
  const selected = decodeAt(value, bytes, firstByte + 1);
  assert.equal(selected.target.id, 'demo.helper');
  assert.equal(selected.uses, 2);
  assert.equal(selected.isCall, true);
  assert.equal(decodeAt({ match: null }, bytes, firstByte), null);
  for (const bad of [
    { match: { ...value.match, uses: 0 } },
    { match: { ...value.match, uses: true } },
    { match: { ...value.match, call: { ...raw.calls[0], target: 'other' } } },
    { match: { ...value.match, call: { ...raw.calls[0], start: def, end: def + 6 } } },
    { match: { ...value.match, function: { ...raw.functions[0], name: 'wrong' } } },
    { match: { ...value.match, extra: true } }
  ]) assert.equal(decodeAt(bad, bytes, firstByte), null);
  assert.equal(decodeAt(value, bytes, secondByte), null, 'reply must cover the selected offset');
  const declaration = decodeAt({ match: { function: raw.functions[0], call: null, uses: 2 } }, bytes, def);
  assert.equal(declaration.isCall, false);
});
