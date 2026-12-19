import { instantiateBytes } from './web/semaprax.bindings.js';
import { readFileSync } from 'node:fs';
const runtime = await instantiateBytes(readFileSync('web/app.wasm'));
const results = JSON.parse(process.argv[2]).map(pair => {
  const x = runtime.call('app.t.shifted', ...pair.map(BigInt));
  return x.ok ? String(x.value) : [x.status.domain_id, x.status.code];
});
console.log(JSON.stringify(results));
