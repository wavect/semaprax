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
