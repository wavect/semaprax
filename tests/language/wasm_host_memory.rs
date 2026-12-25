//! A Web program for whose values the JavaScript engine has no memory (#3037).
//!
//! Each allocation of a call fails once. The call then ends with the status of the
//! native backend, neither the module nor its host holds a value of it, and the next
//! call on the same instance returns the normal result.
use super::owned_string_loops_v1::support::Fixture;
use crate::backend_tools::command_available;
use semaprax::wasm;
use std::path::Path;
use std::process::Command;

/// Name, effect and body of `main`, and the statuses that its failed
/// allocations give besides `semaprax.allocation.v1` code 1.
const PROGRAMS: [(&str, &str, &str, &[&str]); 9] = [
    (
        "texts",
        "",
        r#"    let base = "  hello world ";
    let trimmed = string_trim(base);
    let part = tail(string_as_str(trimmed));
    let joined = part + string_from_char('x') + string_from_usize(12usize);
    let kept = string_len(joined);
    kept + string_len(joined + "!")
"#,
        &[],
    ),
    (
        "buffers",
        "",
        r#"    let mut held = bytes_zeroed(4321usize);
    held = bytes_set(held, 3usize, 9u8);
    let copied = bytes_copy(bytes_as_slice(held));
    held = bytes_set(held, 4usize, 8u8);
    sum(bytes_as_slice(held)) * 100 + sum(bytes_as_slice(copied))
"#,
        &[],
    ),
    (
        "maps",
        "",
        r#"    let mut m: Map<string, string> = map_new<string, string>(64usize);
    m["a"] = "1";
    m["b"] = "22";
    m["a"] = "333";
    let absent = map_get_or(m, "z", "none");
    let present = map_get_or(m, "a", "none");
    m = map_remove(m, "b");
    let mut n = string_len(absent) + string_len(present);
    for (k, v) in m { n = n + string_len(k) + string_len(v); }
    n
"#,
        &[],
    ),
    // Enough entries for several chunks, which split and join.
    (
        "large_map",
        "",
        r#"    let mut m: Map<string, i64> = map_new<string, i64>(1024usize);
    for i in 0..400 { m[string_from_i64(i * 7919 % 100003)] = i; }
    for i in 0..390 { m = map_remove(m, string_from_i64(i * 7919 % 100003)); }
    let mut n = 0;
    for (k, v) in m { n = n + v + string_len(k); }
    n
"#,
        &[],
    ),
    (
        "vectors",
        "",
        r#"    let mut words: Vec<string> = ["alpha", "beta"];
    words.push("gamma");
    let first = words[1];
    let mut n = string_len(first);
    for word in words { n = n + string_len(word); }
    n
"#,
        &["semaprax.vec.v1 3"],
    ),
    (
        "records",
        "",
        r#"    let mut ps: Vec<Pair> = [];
    ps.push(Pair { a: "alpha", b: "beta", n: 1 });
    ps.push(Pair { a: "gamma", b: "delta", n: 2 });
    let q = vec_clone_at<Pair>(ps, 1usize);
    let r = vec_clone_at<Pair>(ps, 0usize);
    string_len(q.a) + string_len(r.b) + q.n
"#,
        &["semaprax.vec.v1 3"],
    ),
    (
        "formats",
        "",
        r#"    let number = string_from_i64(12);
    let text = string_format("a{}b{}", number, string_len(tail("  hello")));
    string_len(text)
"#,
        &["semaprax.string-format.v1 1"],
    ),
    (
        "prints",
        "process.stdout.write",
        r#"    let name = "world " + string_from_i64(7);
    println("hello " + string_from_str(string_as_str(name)));
    let mut i = 0;
    while i < 300 { println("line " + string_from_i64(i)); i = i + 1; }
    string_len(name)
"#,
        &[],
    ),
    (
        "input",
        "process.stdin.read",
        r#"    let bytes = stdin_read();
    sum(bytes_as_slice(bytes))
"#,
        &["semaprax.command-input.v1 3"],
    ),
];

const HELPERS: &str = r#"
@id("pair")
record Pair { @id("pair.a") a: string, @id("pair.b") b: string, @id("pair.n") n: i64, }

@id("tail")
fn tail(text: borrow str) -> string
{
    let copied = bytes_copy(str_as_bytes(text));
    let owned = string_from_str(text);
    let part = string_slice(owned, 2, 5);
    part + string_from_i64(sum(bytes_as_slice(copied)))
}

@id("sum")
fn sum(bytes: borrow Slice<u8>) -> i64
{
    let mut n = 0;
    for byte in bytes { n = n + i64_from_u8(byte); }
    n
}
"#;

fn source(effect: &str, body: &str) -> String {
    let (permit, uses) = if effect.is_empty() {
        (String::new(), String::new())
    } else {
        (
            format!("permit {{ {effect} }}\n"),
            format!("    uses {{ {effect} }}\n"),
        )
    };
    format!("module test.host_memory;\n{permit}{HELPERS}\n@id(\"app.main\")\nfn main() -> i64\n{uses}{{\n{body}}}\n")
}

/// Fails each allocation of a call once. With `module` the values live in the module
/// as usual, with `host` all of them with the host, and with a number the module has
/// that many unused bytes and cannot grow. Prints the outcome of an undisturbed call,
/// then each kind of outcome of the others.
const FAIL_EACH: &str = r#"import {readFile} from 'node:fs/promises';
import {webcrypto} from 'node:crypto';
if(globalThis.crypto===undefined)Object.defineProperty(globalThis,'crypto',{value:webcrypto});
let armed=false,count=0,wanted=0;
const allocates=()=>{if(armed&&++count===wanted)throw new RangeError('Array buffer allocation failed')};
const size=value=>typeof value==='number'?value:value?.byteLength??value?.length??0;
for(const name of ['ArrayBuffer','Uint8Array','Uint16Array','Uint32Array','Float64Array','BigInt64Array','BigUint64Array']){
  globalThis[name]=new Proxy(globalThis[name],{construct(target,values){
    const view=name!=='ArrayBuffer'&&values[0] instanceof ArrayBuffer;
    if(!view&&size(values[0])>0)allocates();
    return Reflect.construct(target,values,target);
  }});
}
const arrays=Object.getPrototypeOf(Uint8Array.prototype),slice=arrays.slice;
arrays.slice=function(...range){if(this.length>0)allocates();return slice.apply(this,range)};
const encode=TextEncoder.prototype.encode;
TextEncoder.prototype.encode=function(text){if(text!=='')allocates();return encode.call(this,text)};
const {instantiateBytes,semanticStatus}=await import('./semaprax.js');
const base=Number(/const BASE = (\d+);/.exec(await readFile('./semaprax.js','utf8'))[1]);
for(const mode of process.argv.slice(2)){
  const {instance,output}=await instantiateBytes(await readFile('./app.wasm'),{stdin:'abc'});
  const memory=instance.exports.__spx_byte_memory,words=()=>new DataView(memory.buffer);
  // The words of text_memory.txt: the most texts, the first unused byte, the most pages.
  if(mode==='host')words().setUint32(base,0,true);
  else if(mode!=='module'){
    const end=memory.buffer.byteLength;
    words().setUint32(base+28,end-Number(mode),true);
    words().setUint32(base+188,end/65536,true);
  }
  // Texts, their bytes and maps, of the module and of the host, then vectors.
  const live=()=>{
    const held=[8,12,16,20,148,160].map(at=>words().getUint32(base+at,true));
    let vectors=0;
    for(let index=0;index<4096;index++)if(words().getUint32(base+4720+index*16+8,true)!==0)vectors++;
    return [...held,vectors].join(' ');
  };
  const call=()=>{
    count=0;armed=true;
    try{
      const value=instance.exports.semaprax_main();
      armed=false;
      const written=output===undefined?0:output().stdout.length;
      return `returned ${value} ${written} ${live()}`;
    }catch(error){
      armed=false;
      const status=semanticStatus(error);
      if(status===null)throw error;
      return `${status.domain_id} ${status.code} ${live()}`;
    }
  };
  const normal=call(),total=count,seen=new Set();
  if(!normal.endsWith(' 0 0 0 0 0 0 0'))throw Error(`values are left: ${normal}`);
  for(let index=1;index<=total;index++){
    wanted=index;
    const failed=call();
    wanted=0;
    const again=call();
    if(again!==normal)throw Error(`${mode}, allocation ${index}: ${failed}, then ${again}`);
    // The module had room by then, or a map keeps two chunks that it would join.
    if(failed===normal)continue;
    if(!failed.endsWith(' 0 0 0 0 0 0 0'))throw Error(`${mode}, allocation ${index}: ${failed}`);
    seen.add(failed.split(' ').slice(0,2).join(' '));
  }
  console.log(JSON.stringify([mode,normal.split(' ')[1],total,[...seen].sort()]));
}
"#;

fn package<T>(source: &str, check: impl FnOnce(&Path) -> T) -> T {
    let fixture = Fixture::new(source);
    let output = fixture.root.join("web");
    let program = semaprax::parse(source, Path::new("memory.spx")).unwrap();
    wasm::build_web(&program, &output).unwrap_or_else(|error| panic!("{error:?}\n{source}"));
    let result = check(&output);
    std::fs::remove_dir_all(&output).unwrap();
    fixture.cleanup();
    result
}

fn node(directory: &Path, script: &str, arguments: &[&str]) -> String {
    std::fs::write(directory.join("probe.mjs"), script).unwrap();
    let output = Command::new("node")
        .current_dir(directory)
        .arg("probe.mjs")
        .args(arguments)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn every_failed_host_allocation_releases_the_call_and_keeps_the_instance() {
    if !command_available("node") {
        return;
    }
    const MODES: [&str; 6] = ["module", "host", "64", "1024", "4096", "8192"];
    for (name, effect, body, others) in PROGRAMS {
        let lines = package(&source(effect, body), |web| node(web, FAIL_EACH, &MODES));
        let mut values = std::collections::BTreeSet::new();
        for line in lines.lines() {
            let (mode, value, total, statuses): (String, String, usize, Vec<String>) =
                serde_json::from_str(line).unwrap();
            values.insert(value);
            for status in &statuses {
                assert!(
                    status == "semaprax.allocation.v1 1" || others.contains(&status.as_str()),
                    "{name} {line}"
                );
            }
            if mode == "host" {
                assert!(total > 0 && !statuses.is_empty(), "{name} {line}");
                if name != "input" {
                    assert!(
                        statuses.contains(&"semaprax.allocation.v1 1".to_owned()),
                        "{name} {line}"
                    );
                }
            }
        }
        assert_eq!(lines.lines().count(), MODES.len(), "{name}");
        assert_eq!(values.len(), 1, "{name}\n{lines}");
    }
}

/// Renames the custom section as if an older compiler had made the module, with the
/// digest that the loader then has.
const OLD_MODULE: &str = r#"import {readFile,writeFile} from 'node:fs/promises';
import {createHash,webcrypto} from 'node:crypto';
if(globalThis.crypto===undefined)Object.defineProperty(globalThis,'crypto',{value:webcrypto});
const digest=bytes=>createHash('sha256').update(bytes).digest('hex');
const bytes=await readFile('./app.wasm'),name='semaprax.host-memory.v1',at=bytes.indexOf(name);
const marked=WebAssembly.Module.customSections(await WebAssembly.compile(bytes),name).length;
const loader=await readFile('./semaprax.js','utf8'),old=digest(bytes);
let outcome='unmarked';
if(at>=0){
  bytes[at+name.length-1]=0x30;
  await writeFile('./old.mjs',loader.replace(old,digest(bytes)));
  const {instantiateBytes}=await import('./old.mjs');
  outcome=await instantiateBytes(bytes).then(()=>'accepted',error=>error.message);
}
console.log(`${marked} ${outcome}`);
"#;

#[test]
fn the_loader_refuses_a_module_that_does_not_check_its_host() {
    if !command_available("node") {
        return;
    }
    let source = source("", PROGRAMS[0].2);
    assert_eq!(
        package(&source, |web| node(web, OLD_MODULE, &[])),
        "1 SEMAPRAX module lacks the section semaprax.host-memory.v1: an older compiler made it, and this loader cannot run it\n"
    );
    // Without texts, bytes and maps the module takes no value from its host.
    let scalar =
        "module test.host_memory;\n\n@id(\"app.main\")\nfn main() -> i64\n{\n    40 + 2\n}\n";
    assert_eq!(
        package(scalar, |web| node(web, OLD_MODULE, &[])),
        "0 unmarked\n"
    );
}
