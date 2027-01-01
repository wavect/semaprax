import fs from 'node:fs';
const [path,symbol]=process.argv.slice(2),wasm=fs.readFileSync(path);let instance,next=1;const owned=new Map(),files=new Map();
const memoryExport=()=>instance.exports.memory??instance.exports.__spx_byte_memory;
const memory=()=>new Uint8Array(memoryExport().buffer),view=()=>new DataView(memoryExport().buffer);
const carrier=(root,length)=>BigInt.asIntN(64,(BigInt(root>>>0)<<32n)|BigInt(length>>>0));
const split=value=>{const word=BigInt.asUintN(64,value);return [Number((word>>32n)&0xffffffffn),Number(word&0xffffffffn)]};
const bytes=value=>{const [root,length]=split(value);if(root&0x80000000){const value=owned.get(root&0x7fffffff);if(!value||value.length!==length)throw Error('owned');return value}return memory().slice(root,root+length)};
const allocate=value=>{const id=next++;owned.set(id,new Uint8Array(value));return carrier(0x80000000|id,value.length)};
const out=(pointer,value)=>view().setBigInt64(pointer,BigInt(value),true);
const prefix=(root,carrierLength,logicalLength)=>bytes(carrier(root,carrierLength)).slice(0,logicalLength);
const key=(root,carrierLength,logicalLength)=>Buffer.from(prefix(root,carrierLength,logicalLength)).toString('hex');
const scenario=process.argv[4],directories=new Set(); let calls=0,faultMode=0;
const seed=()=>{files.clear();directories.clear();calls=0;files.set('63',new Uint8Array([66]))};
const setBytes=(value,index,values)=>{const [root]=split(value),target=bytes(value);if(!(root&0x80000000)||typeof index!=='bigint'||index<0n||index>BigInt(target.length)||BigInt(target.length)-index<BigInt(values.length)||!values.every(byte=>Number.isInteger(byte)&&byte>=0&&byte<=255))throw Error('set-bounds');target.set(values,Number(index));return value};
const setChoice=(value,index,one,sourceValue,selector,copyWidth,extended)=>{if(typeof selector!=='bigint'||!Number.isInteger(one)||one<0||one>255)throw Error('set-choice');const bits=BigInt.asUintN(64,selector),copy=(bits&(1n<<63n))!==0n,wide=extended&&(bits&(1n<<62n))!==0n,start=bits&((1n<<(extended?62n:63n))-1n),source=bytes(sourceValue),width=copy?(wide?48:copyWidth):1;const values=copy?Array.from({length:width},(_,offset)=>{const at=start+BigInt(offset);return at<BigInt(source.length)?source[Number(at)]:0}):[one];return setBytes(value,index,values)};
const env={
 spx_bytes_set5:(value,index,a,b,c,d,e)=>setBytes(value,index,[a,b,c,d,e]),
 spx_bytes_set1_or5:(value,index,one,source,selector)=>setChoice(value,index,one,source,selector,5,false),
 spx_bytes_set1_or6_or48:(value,index,one,source,selector)=>setChoice(value,index,one,source,selector,6,true),

 spx_bytes_zeroed:count=>allocate(new Uint8Array(Number(count))),spx_bytes_set:(value,index,byte)=>{const data=bytes(value);if(Number(index)>=data.length)throw Error('set-bounds');data[Number(index)]=byte;return value},
 spx_filesystem_stat_v2:(r,c,l,p)=>{calls++;const k=key(r,c,l);if(k===''){out(p,2n);return 0}const data=files.get(k);if(!data)return 2;out(p,BigInt(data.length)*4n+1n);return 0},
 spx_filesystem_list_v2:(r,c,l,max,p)=>{calls++;const k=key(r,c,l);let data;if(k==='64'&&directories.has(k)&&files.has('642f61')){if(files.get('642f61')[0]!==255)throw Error('replace');data=new Uint8Array([97,0])}else return 2;if(data.length>max)return 4;out(p,allocate(data));return 0},
 spx_filesystem_create_dir_v2:(r,c,l,p)=>{calls++;const k=key(r,c,l);if(k!=='64')throw Error('directory');if(directories.has(k))return 3;directories.add(k);out(p,0n);return 0},
 spx_filesystem_remove_v2:(r,c,l,p)=>{calls++;const k=key(r,c,l);if(files.has(k))files.delete(k);else if(directories.has(k)&&files.size===0)directories.delete(k);else return 2;out(p,0n);return 0},
 spx_filesystem_write_atomic_v2:(r,c,l,dr,dc,dl,p)=>{calls++;const k=key(r,c,l),data=prefix(dr,dc,dl);if(k!=='642f61'||!directories.has('64')||dl!==1||data[0]!== (files.has(k)?255:65))throw Error('atomic');files.set(k,new Uint8Array(data));out(p,BigInt(dl));return 0},
 spx_filesystem_write_atomic_checked_v3:(r,c,l,dr,dc,dl,p)=>{calls++;const k=key(r,c,l),data=prefix(dr,dc,dl);if(dl!==1||data[0]!==65||k!==(scenario==='not-published'?'642f61':'63'))throw Error('checked args');const code=faultMode===1?3:scenario==='published'||scenario==='example'?0:scenario==='not-published'?1:2;if(faultMode===2)return 0;if(faultMode===3)return 6;if(faultMode===4)return 42;if(code===0||code===2)files.set(k,new Uint8Array(data));out(p,BigInt(code));return 0},
 spx_add:(a,b)=>a+b,spx_sub:(a,b)=>a-b,spx_mul:(a,b)=>a*b,spx_div:(a,b)=>a/b,spx_rem:(a,b)=>a%b,spx_neg:a=>-a,spx_contract_fail:()=>{throw Error('contract')},
 spx_bytes_copy:value=>allocate(bytes(value)),spx_bytes_get:(value,index)=>{const data=bytes(value);return Number(index)<data.length?data[Number(index)]:-1},spx_bytes_drop:value=>{const [root]=split(value);if(!owned.delete(root&0x7fffffff))throw Error('drop')},spx_bytes_as_slice:value=>value,
 spx_command_args_len_v1:()=>0n,spx_command_arg_utf8_v1:()=>1,spx_command_stdin_read_v1:()=>3,spx_command_owned_bytes_validate_v1:value=>{try{bytes(value);return 0}catch{return 1}},
 spx_filesystem_write_new_v1:(pathRoot,pathCarrier,pathLength,dataRoot,dataCarrier,dataLength,pointer)=>{const name=key(pathRoot,pathCarrier,pathLength);if(files.has(name))return 3;files.set(name,prefix(dataRoot,dataCarrier,dataLength));out(pointer,BigInt(dataLength));return 0},
 spx_filesystem_read_v1:(pathRoot,pathCarrier,pathLength,max,pointer)=>{const data=files.get(key(pathRoot,pathCarrier,pathLength));if(!data)return 2;if(data.length>max)return 4;out(pointer,allocate(data));return 0},
};
if (scenario === 'discovery') {
  env.spx_filesystem_list_checked_v3 = (r,c,l,max,p) => {
    const name=key(r,c,l);
    if (name !== ['6d','65','64'][calls++] || max !== (name==='64'?2:0)) throw Error('call order');
    if (name==='6d') {
      if (faultMode===1) return 6;
      if (faultMode===2) { out(p,1n); return 8; }
      if (faultMode===3) return 9;
      if (faultMode===4) return 2;
      if (faultMode===5) return 4;
      return 8;
    }
    const data=name==='65'?[]:faultMode===6?[0]:faultMode===7?[97,98,0]:[255,0];
    out(p,allocate(data));
    return 0;
  };
}
if(!WebAssembly.validate(wasm))throw Error('invalid wasm');
const result=await WebAssembly.instantiate(wasm,{env});instance=result.instance;
if (scenario === 'discovery') {
  // The bundled command selects the text pool after six command pages.
  if (memory().length !== 7 * 65536) throw Error('command memory layout');
  for (const [mode,expected] of [[0,0],[1,6],[2,5],[3,5],[4,2],[5,4],[6,5],[7,4],[0,0]]) {
    seed();
    faultMode=mode;
    const value=instance.exports[symbol]();
    const status=instance.exports.__spx_filesystem_status_v3.value;
    if (instance.exports.__spx_stdout_length_v1.value !== 0 ||
        instance.exports.__spx_stderr_length_v1.value !== 0 ||
        memory().subarray(131072,393216).some(byte => byte !== 0))
      throw Error('unexpected command output or dirty staging memory');
    if (status!==expected || calls!==(mode===0||mode>=6?3:1) || owned.size!==0 ||
        (expected===0 && (value!==1 || instance.exports.__spx_data_status_v1.value!==0)))
      throw Error(JSON.stringify({mode,value,status,calls,owned:[...owned]}));
  }
} else {
for(let i=0;i<2;i++){seed();const value=instance.exports[symbol]();if(value!==1||instance.exports.__spx_data_status_v1.value!==0||instance.exports.__spx_filesystem_status_v3.value!==0||calls!==(scenario==='invalid-path'?0:1)||owned.size!==0)throw Error('result '+JSON.stringify({value,data:instance.exports.__spx_data_status_v1.value,fs:instance.exports.__spx_filesystem_status_v3.value,calls,owned:[...owned]}));const expected=scenario==='not-published'||scenario==='invalid-path'?66:65;if(files.get('63')?.[0]!==expected||files.size!==1)throw Error('publication');}
for(const mode of (scenario==='invalid-path'?[]:[1,2,3,4])){seed();faultMode=mode;instance.exports[symbol]();const status=instance.exports.__spx_filesystem_status_v3.value;if(status!==(mode===3?6:5)||files.get('63')?.[0]!==66||calls!==1)throw Error('invalid callback '+mode+' status '+status)}
}
console.log('ok');
