// Alternate original and candidate calls inside one Node process.
import { readFileSync } from 'node:fs';
import { createHash } from 'node:crypto';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

const [before, after, capture] = process.argv.slice(2);
const receipt = JSON.parse(readFileSync(capture, 'utf8'));
const trials = {};
for (const order of ['ordered', 'reverse', 'mixed']) {
  const subject = receipt.cases[order + ':10000'];
  const functions = {};
  for (const [label, base] of [['before', before], ['after', after]]) {
    const dir = resolve(base, order, 'web');
    const read = name => {
      const file = readFileSync(resolve(dir, name));
      const hash = createHash('sha256').update(file).digest('hex');
      if (hash !== subject[label].artifacts['web/' + name].sha256) throw Error('artifact drift');
      return file;
    };
    read('semaprax.js');
    const host = await import(pathToFileURL(resolve(dir, 'semaprax.js')));
    const { instance } = await host.instantiateBytes(read('app.wasm'));
    functions[label] = instance.exports.semaprax_main;
  }
  const ns = { before: [], after: [] };
  for (let round = -10; round < 40; ++round) {
    for (const label of round % 2 ? ['after', 'before'] : ['before', 'after']) {
      const call = functions[label];
      const start = process.hrtime.bigint();
      const answer = call();
      const elapsed = Number(process.hrtime.bigint() - start);
      if (answer !== 99979996n) throw Error('wrong value');
      if (round >= 0) ns[label].push(elapsed);
    }
  }
  trials[order] = ns;
}
console.log(JSON.stringify({ node: process.version, unit: 'ns', warmup: 10, trials }));
