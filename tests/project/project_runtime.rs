//! Native and internal Wasm execution shared by project and standard-library tests.
use std::path::Path;
use std::process::Command;

pub(super) fn compile_and_run_c(source: &str, root: &Path, optimization: &str, expected: &str) {
    let source_path = root.join(format!("entry-{optimization}.c"));
    let binary = root.join(format!("entry-{optimization}"));
    std::fs::write(&source_path, source).unwrap();
    let output = Command::new("clang")
        .args(["-std=c11", "-Wall", "-Wextra", "-Werror", optimization])
        .arg(&source_path)
        .arg("-o")
        .arg(&binary)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let output = Command::new(binary).output().unwrap();
    assert!(
        output.status.success(),
        "native execution failed: status {}; stderr (first 4096 bytes): {}",
        output.status,
        String::from_utf8_lossy(&output.stderr[..output.stderr.len().min(4096)])
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), expected);
}

pub(super) fn run_internal_wasm(bytes: &[u8], root: &Path, expected: i64) {
    let wasm = root.join("entry.wasm");
    std::fs::write(&wasm, bytes).unwrap();
    let script = r#"const fs=require('fs');const bytes=fs.readFileSync(process.argv[1]);const expected=BigInt(process.argv[2]);let next=1n;const entries=new Map();const key=v=>{if(typeof v!=='bigint'||v===0n)throw Error('carrier');return v.toString()};const read=(v,t)=>{const e=entries.get(key(v));if(!e||e.tag!==t)throw Error('stale-or-type');return e};const alloc=(tag,capacity,values=[])=>{const token=next++;entries.set(key(token),{tag,capacity,values});return token};const sortKey=(tag,b)=>{b=BigInt.asUintN(64,b);if(tag===1)return b^0x8000000000000000n;if(tag===2)return (b&0xffffffffn)^0x80000000n;if(tag===6){b&=0xffffffffn;return b&0x80000000n?(~b&0xffffffffn):(b^0x80000000n)}if(tag===7)return b&0x8000000000000000n?BigInt.asUintN(64,~b):b^0x8000000000000000n;return b};const env={
// Static UTF-8 modules import the byte ABI but these probes only read
// scalar text lengths. Any access to host-owned bytes is unexpected.
...Object.fromEntries(["copy","get","drop","as_slice"].map(op =>
  ["spx_bytes_"+op, () => { throw Error("unexpected byte operation: "+op); }])),
spx_add:(a,b)=>a+b,spx_sub:(a,b)=>a-b,spx_mul:(a,b)=>a*b,spx_div:(a,b)=>a/b,spx_rem:(a,b)=>a%b,spx_neg:a=>-a,spx_contract_fail:c=>{throw Error('status:'+c)},spx_vec_with_capacity:(tag,capacity)=>{const n=Number(capacity);return Number.isSafeInteger(n)&&n>=0&&n<=8192?alloc(tag,n):0n},spx_vec_push:(source,tag,bits)=>{const old=read(source,tag);if(old.values.length>=old.capacity)return 0n;entries.delete(key(source));return alloc(tag,old.capacity,old.values.concat([bits]))},spx_vec_len:(source,tag)=>BigInt(read(source,tag).values.length),spx_vec_capacity:(source,tag)=>BigInt(read(source,tag).capacity),spx_vec_get:(source,tag,index)=>{const e=read(source,tag),n=Number(index);if(!Number.isSafeInteger(n)||n<0||n>=e.values.length)throw Error('oob');return e.values[n]},spx_vec_drop:source=>{if(!entries.delete(key(source)))throw Error('double-drop')},spx_vec_reserve_exact:(source,tag,additional)=>{const old=read(source,tag),n=Number(additional),capacity=Math.max(old.capacity,old.values.length+n);if(!Number.isSafeInteger(n)||n<0||capacity>8192)return 0n;entries.delete(key(source));return alloc(tag,capacity,old.values.slice())},spx_vec_set:(source,tag,index,bits)=>{const old=read(source,tag),n=Number(index);if(!Number.isSafeInteger(n)||n<0||n>=old.values.length)return 0n;const values=old.values.slice();values[n]=bits;entries.delete(key(source));return alloc(tag,old.capacity,values)},spx_vec_sort_v3:(source,tag)=>{if(tag<1||tag>8)throw Error("owned payload sort");const old=read(source,tag),values=old.values.slice();values.sort((a,b)=>sortKey(tag,a)<sortKey(tag,b)?-1:sortKey(tag,a)>sortKey(tag,b)?1:0);entries.delete(key(source));return alloc(tag,old.capacity,values)},spx_vec_clear:(source,tag)=>{const old=read(source,tag);entries.delete(key(source));return alloc(tag,old.capacity,[])}};WebAssembly.instantiate(bytes,{env}).then(({instance})=>{for(let i=0;i<4;i++){const value=instance.exports.semaprax_main();if(value!==expected||entries.size!==0)throw Error('result-or-leak:'+value+':'+entries.size)}}).catch(error=>{console.error(error);process.exit(2)});"#;
    let output = Command::new("node")
        .arg("-e")
        .arg(script)
        .arg(&wasm)
        .arg(expected.to_string())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
