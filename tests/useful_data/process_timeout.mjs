// Callback fixture only: no physical process runs here.
import fs from 'node:fs';
import assert from 'node:assert/strict';
const module=new WebAssembly.Module(fs.readFileSync(process.argv[2]));
const provider=environmentProvider(module);
const zeroed=provider.imports.env.spx_bytes_zeroed;
// The highest token, which the counting arena never reaches here.
const FORGED=(0xffffffffn<<32n)|34n;
let instance,scenario,trace=[],runs=0,settlements=0,awaitingEmpty=false,empties=0;
const memory=()=>instance.exports.memory??instance.exports.__spx_byte_memory;
const out=(pointer,value)=>new DataView(memory().buffer).setBigInt64(pointer,BigInt.asIntN(64,value),true);
function wire({length=34,version=1,termination=28,stdout=1,stderr=1}={}){
 const bytes=new Uint8Array(length);
 if(length>=32){bytes[0]=version;bytes[8]=termination;bytes[16]=stdout;bytes[24]=stderr;}
 if(length>=34){bytes[32]=65;bytes[33]=33;}
 const owner=zeroed(BigInt(length));
 bytes.forEach((value,index)=>provider.imports.env.spx_bytes_set(owner,BigInt(index),value));
 return owner;
}
Object.assign(provider.imports.env,{
 spx_bytes_zeroed:size=>{
  if(!awaitingEmpty)return zeroed(size);
  awaitingEmpty=false;empties++;assert.equal(size,0n);
  return scenario.empty?scenario.empty():zeroed(size);
 },
 spx_process_run_v1:(tool,argv,argc,stdin,inputLength,timeout,maxout,maxerr,pointer)=>{
  const step=scenario.runs[runs++];trace.push(`run${tool}`);
  assert.ok(step,'unexpected extra run');
  assert.equal(argc,4n);assert.equal(inputLength,0n);
  assert.equal(timeout,100n);assert.equal(maxout,2n);assert.equal(maxerr,2n);
  for(let i=0n;i<4n;i++)assert.equal(provider.imports.env.spx_bytes_get(argv,i),0);
  if(step.raw!==undefined)out(pointer,step.raw);
  if(step.wire)out(pointer,wire(step.wire));
  return step.status??0;
 },
 spx_process_settle_v1:()=>{
  const status=scenario.settles[settlements++];trace.push('settle');
  assert.notEqual(status,undefined,'unexpected extra settlement');
  // A successful settlement directly after a timeout must produce the empty owner.
  awaitingEmpty=status===0&&trace.at(-2)?.startsWith('run')===true&&scenario.runs[runs-1].status===4;
  return status;
 },
});
instance=new WebAssembly.Instance(module,provider.imports);provider.attach(instance);
const run=instance.exports['spx_data_'+Buffer.from('process.run').toString('hex')];
function transcript(channel){const base=Number(instance.exports[`__spx_${channel}_base_v1`].value),length=Number(instance.exports[`__spx_${channel}_length_v1`].value);return [...new Uint8Array(memory().buffer,base,length)];}
function invoke(selected){
 scenario=selected;trace=[];runs=0;settlements=0;awaitingEmpty=false;empties=0;
 const {name,status=0,result=0}=selected;
 assert.equal(run(),result,name);
 assert.deepEqual(trace,selected.trace,name);
 assert.equal(runs,selected.runs.length,`${name}: runs`);
 assert.equal(settlements,selected.settles.length,`${name}: settlements`);
 assert.equal(empties,selected.empties??0,`${name}: empty owners`);
 assert.equal(Number(instance.exports.__spx_data_status_v1.value),status,name);
 assert.equal(Number(instance.exports.__spx_process_status_v1.value),Math.max(status,0),name);
 const published=status===0?[0,0,0,0]:[];
 assert.deepEqual(transcript('stdout'),published,name);
 assert.deepEqual(transcript('stderr'),published,name);
 provider.settled();
}
const valid={wire:{}},timeout={status:4};
const ONE=['run7','settle'],STOPPED=['run7','settle','settle'];
const TWO=['run7','settle','run8','settle'],TWICE=['run7','settle','run8','settle','settle'];
const recovered={name:'confirmed timeout continues',runs:[timeout,valid],settles:[0,0],trace:TWO,empties:1,result:1};
const scenarios=[
 recovered,
 {name:'timeout out-slot is ignored',runs:[{status:4,raw:FORGED},valid],settles:[0,0],trace:TWO,empties:1,result:1},
 {name:'first success is not a timeout',runs:[valid],settles:[0],trace:ONE},
 // Immediate settlement decides recovery; the outer settlement still runs.
 {name:'immediate settlement fails',runs:[timeout],settles:[7,0],trace:STOPPED,status:4},
 {name:'both settlements fail',runs:[timeout],settles:[7,7],trace:STOPPED,status:4},
 {name:'immediate settlement is unknown',runs:[timeout],settles:[99,0],trace:STOPPED,status:-1},
 {name:'immediate settlement returns a run status',runs:[timeout],settles:[4,0],trace:STOPPED,status:-1},
 // The empty owner comes from the host and is checked like any other carrier.
 {name:'empty owner is zero',runs:[timeout],settles:[0,0],trace:STOPPED,empties:1,empty:()=>0n,status:-1},
 {name:'empty owner is forged',runs:[timeout],settles:[0,0],trace:STOPPED,empties:1,empty:()=>BigInt.asIntN(64,0xffffffffn<<32n),status:-1},
 {name:'empty owner has bytes',runs:[timeout],settles:[0,0],trace:STOPPED,empties:1,empty:()=>zeroed(1n),status:-1},
 // No other failure is recoverable, and none settles early.
 ...[1,2,3,5,6,7].map(status=>({name:`run status ${status}`,runs:[{status}],settles:[0],trace:ONE,status})),
 {name:'unknown run status',runs:[{status:99}],settles:[0],trace:ONE,status:-1},
 // Status zero still needs the complete v1 wire.
 {name:'missing output',runs:[{}],settles:[0],trace:ONE,status:-1},
 {name:'forged output',runs:[{raw:FORGED}],settles:[0],trace:ONE,status:-1},
 {name:'provider cannot report a timeout as empty output',runs:[{wire:{length:0}}],settles:[0],trace:ONE,status:6},
 {name:'short header',runs:[{wire:{length:31}}],settles:[0],trace:ONE,status:6},
 {name:'wrong version',runs:[{wire:{version:2}}],settles:[0],trace:ONE,status:6},
 {name:'output above capacity',runs:[{wire:{length:37}}],settles:[0],trace:ONE,status:5},
 {name:'stdout above bound',runs:[{wire:{length:35,stdout:3,stderr:0}}],settles:[0],trace:ONE,status:5},
 // Final settlement can replace success, recovered or not.
 {name:'final settlement fails after success',runs:[valid],settles:[7],trace:ONE,status:7},
 {name:'final settlement fails after recovery',runs:[timeout,valid],settles:[0,7],trace:TWO,empties:1,status:7},
 {name:'final settlement is unknown after recovery',runs:[timeout,valid],settles:[0,99],trace:TWO,empties:1,status:-1},
 // The second call has the same rules while the first result is live.
 {name:'second run fails',runs:[timeout,{status:3}],settles:[0,0],trace:TWO,empties:1,status:3},
 {name:'second output is invalid',runs:[timeout,{wire:{version:2}}],settles:[0,0],trace:TWO,empties:1,status:6},
 {name:'second timeout is no exit',runs:[timeout,timeout],settles:[0,0,0],trace:TWICE,empties:2},
 {name:'second timeout is unsettled',runs:[timeout,timeout],settles:[0,7,0],trace:TWICE,empties:1,status:4},
];
for(let repeat=0;repeat<2;repeat++)for(const selected of scenarios){invoke(selected);invoke(recovered);}
console.log('checked process timeout callbacks verified');
