import fs from 'node:fs';
if (process.argv[2] === 'ai') {
  const { WASI } = await import('node:wasi');
  const wasi = new WASI({ version: 'preview1', args: ['aivm', 'aibc-stdin'], env: {}, preopens: {}, returnOnExit: true });
  const result = await WebAssembly.instantiate(fs.readFileSync("ai.wasm"), wasi.getImportObject());
  process.exitCode = wasi.start(result.instance);
} else if (process.argv[2] === 'browser') {
  const {default: Module} = await import('./aivm.mjs');
  const runtime = await Module({
    instantiateWasm(imports, receive) {
      const module = new WebAssembly.Module(fs.readFileSync("browser.wasm"));
      receive(new WebAssembly.Instance(module, imports));
    },
  });
  runtime.FS.writeFile('/app.aibc1', fs.readFileSync("app.aibc1"));
  const value = await runtime.ccall("aivm_web_run_app", "number", [], [], { async: true });
  if (!Number.isSafeInteger(value)) throw Error('expected integer');
  process.exitCode = value;
} else if (process.argv[2] === 'spx') {
  const { instantiateBytes } = await import('./web/semaprax.js');
  const { instance } = await instantiateBytes(fs.readFileSync('web/app.wasm'));
  const value = instance.exports.semaprax_main();
  if (typeof value !== "bigint") throw Error("not i64");
  console.log(value.toString());
} else throw Error('unknown runtime');
