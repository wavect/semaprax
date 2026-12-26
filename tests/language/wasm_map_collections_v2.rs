//! Checked Map host statuses and private arena settlement across repeated calls.
use super::owned_string_loops_v1::support::Fixture;
use semaprax::{parse, verify, wasm};
use std::path::Path;
use std::process::Command;
fn run(source: &str, expectation: &str) {
    run_with(source, expectation, 1, 8);
}
/// Run `expectation` repeatedly in one instance with room for `collections` and
/// for `entries` live strings.
pub(super) fn run_with(source: &str, expectation: &str, collections: usize, entries: usize) {
    let program = parse(source, Path::new("wasm-map-v2.spx")).unwrap();
    let diagnostics = verify::verify(&program);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let fixture = Fixture::new(source);
    let root = fixture.root.join("web");
    wasm::build_web(&program, &root).unwrap();
    let probe = format!(
        r#"import {{readFile}} from 'node:fs/promises';
import {{instantiateBytes,semanticStatus}} from './semaprax.js';
const bytes=await readFile('./app.wasm');
const {{instance}}=await instantiateBytes(bytes,{{maxOwnedCollections:{collections},maxOwnedByteEntries:{entries},maxOwnedCollectionBytes:1024}});
for(let i=0;i<12;i++){{ {expectation} }}
"#
    );
    std::fs::write(root.join("probe.mjs"), probe).unwrap();
    let output = Command::new("node")
        .arg(root.join("probe.mjs"))
        .current_dir(&root)
        .output()
        .expect("Node required for checked Map arena gate");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty());
    for name in [
        "app.wasm",
        "semaprax.js",
        "index.html",
        "package.json",
        "semaprax.manifest.json",
        "probe.mjs",
    ] {
        std::fs::remove_file(root.join(name)).unwrap();
    }
    std::fs::remove_dir(root).unwrap();
    fixture.cleanup();
}
#[test]
fn wasm_typed_map_string_values_and_record_transport_settle_each_invocation() {
    run(r#"module test.wasm_map;
@id("map.carrier") record Carrier {@id("map.carrier.words") words:Map<i64,string>,@id("map.carrier.name") name:string,}
@id("map.wrap") fn wrap(words:own Map<i64,string>)->Carrier {Carrier {words:words,name:"tag\u{0}"}}
@id("map.read") fn read(carrier:borrow Carrier)->i64 {string_len(map_get_or<i64,string>(carrier.words,-3,"missing"))+string_len(carrier.name)}
@id("map.main") fn main()->i64 {let mut words=map_new<i64,string>(2usize);words=map_set<i64,string>(words,9,"last");words=map_set<i64,string>(words,-3,"hello");let carrier=wrap(words);read(carrier)}"#,
        "if(instance.exports.semaprax_main()!==9n)throw Error('Map record transport value changed');");
}
#[test]
fn wasm_set_order_duplicates_and_missing_removal_are_deterministic() {
    run(
        r#"module test.wasm_set;
@id("set.main") fn main()->i64 {let mut keys=set_new<i64>(2usize);keys=set_insert<i64>(keys,7);keys=set_insert<i64>(keys,-2);keys=set_insert<i64>(keys,7);keys=set_remove<i64>(keys,99);if set_len<i64>(keys)==2usize && set_key_at<i64>(keys,0usize)==-2 && set_has<i64>(keys,7) {11}else{-1}}"#,
        "if(instance.exports.semaprax_main()!==11n)throw Error('Set order/duplicate changed');",
    );
}
#[test]
fn wasm_ordered_insert_replace_remove_and_refill() {
    run(
        r#"module test.ordered;
@id("map.pair") record Pair { @id("map.pair.middle") middle:string, @id("map.pair.last") last:string, }
@id("map.fill") fn fill()->Map<string,string> {
    let mut m=map_new<string,string>(3usize);
    m=map_set<string,string>(m,"a","first");
    m=map_set<string,string>(m,"a\u{0}","second");
    m=map_set<string,string>(m,"é","last");
    m
}
@id("map.update") fn update()->Map<string,string> {
    let mut m=fill();
    m=map_set<string,string>(m,"é","changed");
    m=map_remove<string,string>(m,"a\u{0}");
    m=map_set<string,string>(m,"e\u{301}","middle");
    m
}
@id("map.main") fn main()->i64 {
    let m=update();
    let pair=Pair {middle:map_value_at<string,string>(m,1usize),last:map_value_at<string,string>(m,2usize)};
    if map_len<string,string>(m)==3usize && string_compare(pair.middle,"middle")==0
        && string_compare(pair.last,"changed")==0 {17} else {-1}
}"#,
        "if(instance.exports.semaprax_main()!==17n)throw Error('ordered map replacement');",
    );
}

#[test]
fn wasm_map_checked_failures_keep_domain_and_release_staged_owners() {
    for (body,domain,code) in [
        ("let mut m=map_new<i64,i64>(1usize);m=map_set<i64,i64>(m,-7,9223372036854775807);m=map_add<i64,i64>(m,-7,1);0","semaprax.map.v2",4),
        ("let mut m=map_new<i64,i64>(3usize);m=map_set<i64,i64>(m,3,3);m=map_set<i64,i64>(m,2,2);m=map_set<i64,i64>(m,1,1);m=map_set<i64,i64>(m,0,0);0","semaprax.map.v2",1),
        ("let mut m=map_new<i64,bool>(1usize);m=map_set<i64,bool>(m,1,true);m=map_set<i64,bool>(m,2,false);0","semaprax.map.v2",1),
        ("let m=map_new<i64,string>(1usize);let s=map_value_at<i64,string>(m,0usize);string_len(s)","semaprax.map.v2",2),
        ("let m=set_new<bool>(65537usize);0","semaprax.map.v2",3),
        ("let mut m=map_new(1usize);m=map_set(m,\"x\",9223372036854775807);m=map_add(m,\"x\",1);0","semaprax.map.v1",4),
    ] {
        let source=format!("module test.wasm_map_failure; @id(\"marker\") record Marker {{ @id(\"marker.code\") code:i64, }} @id(\"map.main\") fn main()->i64 {{{body}}}");
        run(&source,&format!("let failed=false;try{{instance.exports.semaprax_main();}}catch(error){{const status=semanticStatus(error);if(status===null||status.domain_id!=={domain:?}||status.code!=={code})throw error;failed=true;}}if(!failed)throw Error('Map checked failure missing');"));
    }
}
#[test]
fn wasm_map_floating_values_survive_storage() {
    run(
        r#"module test.wasm_map_float;
@id("map.main") fn main()->i64 {let mut m=map_new<bool,f64>(2usize);m=map_set<bool,f64>(m,false,-0.0);m=map_set<bool,f64>(m,true,3.5);if map_get_or<bool,f64>(m,true,0.0)==3.5 && map_value_at<bool,f64>(m,0usize)==-0.0 {17}else{-1}}"#,
        "if(instance.exports.semaprax_main()!==17n)throw Error('Map floating atom changed');",
    );
}

#[test]
fn wasm_set_and_string_record_fields_settle_together() {
    run(
        r#"module test.wasm_set_record;
@id("set.carrier") record Carrier {@id("set.carrier.keys") keys:Set<string>,@id("set.carrier.label") label:string,}
@id("set.read") fn read(carrier:borrow Carrier)->i64 {if set_has<string>(carrier.keys,"key\u{0}") {string_len(carrier.label)}else{-1}}
@id("set.main") fn main()->i64 {let mut keys=set_new<string>(1usize);keys=set_insert<string>(keys,"key\u{0}");let carrier=Carrier {keys:keys,label:"ready"};read(carrier)}"#,
        "if(instance.exports.semaprax_main()!==5n)throw Error('Set and String record changed');",
    );
}

#[test]
fn wasm_owned_record_match_extracts_map_set_and_legacy_map_results() {
    // One collection remains live across the unpack helper; its discarded
    // String companion must settle before result publication. The one-entry
    // collection quota and twelve reentries detect a retained old owner.
    for (ty, setup, value) in [
        ("Map<i64,string>", "let mut values=map_new<i64,string>(1usize);values=map_set<i64,string>(values,2,\"kept\");", "string_len(map_get_or<i64,string>(kept,2,\"\"))"),
        ("Set<i64>", "let mut values=set_new<i64>(1usize);values=set_insert<i64>(values,4);", "set_key_at<i64>(kept,0usize)"),
        ("Map<string,i64>", "let mut values=map_new(1usize);values=map_set(values,\"kept\",4);", "map_get_or(kept,\"kept\",0)"),
    ] {
        let source=format!(r#"module test.wasm_map_unpack;
@id("carrier") record Carrier {{ @id("carrier.values") values:{ty}, @id("carrier.label") label:string, }}
@id("unpack") fn unpack(carrier:own Carrier)->{ty} {{ match own carrier {{ Carrier {{values:values,label:label}} => values, }} }}
@id("app.main") fn main()->i64 {{ {setup} let kept=unpack(Carrier {{values:values,label:"discarded"}}); {value} }}"#);
        run(&source,"if(instance.exports.semaprax_main()!==4n)throw Error('owned record collection result changed');");
    }
}

#[test]
fn wasm_rotated_map_moves_only_growth_and_the_nearer_side() {
    // At 13 entries the head is at slot 8. Removing rank 5 shifts the
    // prefix across slot zero. Rank 10 exercises the shorter suffix.
    run(
        r#"module test.rotated;
@id("map.main") fn main()->i64 {
    let mut m=map_new<i64,i64>(13usize);
    let mut key=13;
    while key>0 {
        key=key - 1;
        m=map_set<i64,i64>(m,key,key);
        0
    }
    m=map_remove<i64,i64>(m,5);
    let after=map_key_at<i64,i64>(m,5usize);
    m=map_set<i64,i64>(m,5,55);
    m=map_add<i64,i64>(m,5,1);
    m=map_remove<i64,i64>(m,10);
    m=map_set<i64,i64>(m,10,100);
    m=map_remove<i64,i64>(m,0);
    m=map_remove<i64,i64>(m,12);
    m=map_remove<i64,i64>(m,99);
    m=map_set<i64,i64>(m,0,0);
    m=map_set<i64,i64>(m,12,12);
    let mut rank=0usize;
    let mut weight=1;
    let mut sum=0;
    while rank<map_len<i64,i64>(m) {
        sum=sum+weight*(map_key_at<i64,i64>(m,rank)+map_value_at<i64,i64>(m,rank));
        rank=rank+1usize;
        weight=weight+1;
        0
    }
    if after==6 && map_len<i64,i64>(m)==13usize && map_get_or<i64,i64>(m,5,-1)==56 {sum} else {-1}
}"#,
        r#"
const expected = Array.from({length:13}, (_,k) =>
  BigInt((k+1)*(k+(k===5 ? 56 : k===10 ? 100 : k)))).reduce((a,b)=>a+b);
if (instance.exports.semaprax_main() !== expected) throw Error('rotated map ranks');
if (i === 0) {
  const js = await readFile('./semaprax.js','utf8');
  const marker = 'const collectionShift = (map, to, from, count) => {';
  const grow = 'const collectionGrow = map => {';
  if (js.split(marker).length !== 2 || js.split(grow).length !== 2) throw Error('missing move counter site');
  // The unmodified module above owns its maps. Leave the arena unopened
  // on this second instance to measure the host fallback's actual moves.
  const open = /\n *texts\.open\(wasmInstance, [^\n]*/;
  if (js.split(open).length !== 2) throw Error('missing module arena initialization');
  const measured = 'export let growth=0, shifts=0;\n' +
    js.replace(open, '').replace(marker, marker+' shifts += count;').replace(grow, grow+' if (map.order !== null) growth += map.size;');
  const probe = await import('data:text/javascript;base64,'+Buffer.from(measured).toString('base64'));
  const check = await probe.instantiateBytes(bytes);
  if (check.instance.exports.semaprax_main() !== expected ||
      probe.growth !== 4+8 || probe.shifts !== 2*(5+2)) throw Error('rotated map movement');
}
"#,
    );
}

#[test]
fn wasm_rotated_strings_reclaim_exact_live_byte_budget() {
    run(
        r#"module test.rotated_strings;
@id("map.answer") record Answer { @id("map.answer.length") length:i64, }
@id("map.main") fn main()->i64 {
    let mut m=map_new<i64,string>(3usize);
    m=map_set<i64,string>(m,30,"aaaa");
    m=map_set<i64,string>(m,20,"bbb");
    m=map_set<i64,string>(m,10,"cc");
    m=map_set<i64,string>(m,10,"d");
    m=map_remove<i64,string>(m,20);
    m=map_set<i64,string>(m,21,"éé");
    let answer=Answer {length:string_len(map_value_at<i64,string>(m,1usize))};
    answer.length
}"#,
        r#"
if (instance.exports.semaprax_main() !== 4n) throw Error('rotated string read');
if (i === 0) {
  const exact = await instantiateBytes(bytes,{maxOwnedCollections:1,maxOwnedCollectionBytes:9});
  for (let j=0;j<12;j++)
    if (exact.instance.exports.semaprax_main() !== 4n) throw Error('string quota reuse');
  const small = await instantiateBytes(bytes,{maxOwnedCollectionBytes:8});
  let refused = false;
  try { small.instance.exports.semaprax_main(); }
  catch (error) {
    if (error.message !== 'SEMAPRAX collection byte arena exhausted') throw error;
    refused = true;
  }
  if (!refused) throw Error('missing collection byte limit');
}
"#,
    );
}

#[test]
fn wasm_rank_ring_uses_every_u16_slot_without_aliasing() {
    run(
        r#"module test.rank_limit;
@id("map.main") fn main()->i64 {
    let mut m=map_new<i64,i64>(65536usize);
    let mut i=65536;
    while i>0 {
        i=i - 1;
        m=map_set<i64,i64>(m,i,i);
        0
    }
    m=map_remove<i64,i64>(m,32766);
    m=map_remove<i64,i64>(m,32768);
    m=map_set<i64,i64>(m,32768,32768);
    m=map_set<i64,i64>(m,32766,32766);
    let mut ok=map_len<i64,i64>(m)==65536usize;
    let mut rank=0usize;
    while rank<65536usize {
        ok=ok && map_key_at<i64,i64>(m,rank)==i64_from_usize(rank)
            && map_value_at<i64,i64>(m,rank)==i64_from_usize(rank);
        rank=rank+1usize;
        0
    }
    if ok { 65536 } else { -1 }
}"#,
        "if (instance.exports.semaprax_main() !== 65536n) throw Error('rank slot alias');",
    );
}

/// The second instance leaves the module arena unopened, so the host holds the
/// map, in chunks of 16 entries instead of 4,096.
#[test]
fn wasm_map_chunks_split_and_join_in_module_memory_and_on_the_host() {
    run(
        super::map_collections_v2::CHUNKS,
        &r#"if (instance.exports.semaprax_main() !== ANSWERn) throw Error('map in module memory');
if (i === 0) {
  const js = await readFile('./semaprax.js','utf8');
  const open = /\n *texts\.open\(wasmInstance, [^\n]*/;
  const size = 'const collectionChunk = 4096;';
  if (js.split(open).length !== 2 || js.split(size).length !== 2) throw Error('missing storage site');
  const host = js.replace(open, '').replace(size, 'const collectionChunk = 16;');
  const probe = await import('data:text/javascript;base64,'+Buffer.from(host).toString('base64'));
  const check = await probe.instantiateBytes(bytes);
  if (check.instance.exports.semaprax_main() !== ANSWERn) throw Error('map chunks on the host');
}"#
        .replace("ANSWER", &super::map_collections_v2::CHUNKS_ANSWER.to_string()),
    );
}

/// Module memory numbers 65,536 entries; the host takes the map with the next
/// one and divides it into chunks.
#[test]
fn wasm_string_counts_grow_past_the_entries_of_module_memory() {
    run(
        r#"module test.counts_limit;
@id("map.main") fn main()->i64 {
    let mut m=map_new<string,i64>(1048576usize);
    let mut i=0;
    while i<70000 {
        m=map_add<string,i64>(m,string_from_i64(100000+(i*7919)%70000),i);
        i=i+1;
        0
    }
    m=map_remove<string,i64>(m,"134567");
    m=map_add<string,i64>(m,"134567",1);
    let mut ok=map_len<string,i64>(m)==70000usize && map_get_or<string,i64>(m,"134567",0)==1;
    let mut rank=0usize;
    while rank<70000usize {
        ok=ok && map_key_at<string,i64>(m,rank)==string_from_i64(100000+i64_from_usize(rank));
        rank=rank+1usize;
        0
    }
    if ok { 70000 } else { -1 }
}"#,
        r#"if (i === 0) {
  const wide = await instantiateBytes(bytes,{maxOwnedByteEntries:8});
  if (wide.instance.exports.semaprax_main() !== 70000n) throw Error('large counts');
  // A transferred map includes the first 65536 keys in its host charge.
  const js = await readFile('./semaprax.js', 'utf8');
  const end = 'collections.delete(token);';
  const adopt = 'const { kind, capacity, edge, bytes, rows } = taken;';
  if (js.split(end).length !== 2 || js.split(adopt).length !== 2) throw Error('missing host transfer or drop');
  const measured = js.replace(end, end + ' balance = collectionBytes;')
    .replace(adopt,adopt + ' transfers.push([rows.length,bytes]);')
    + '\nexport let balance; export const transfers = [];\n';
  const probe = await import('data:text/javascript;base64,' + Buffer.from(measured).toString('base64'));
  const exact = await probe.instantiateBytes(bytes,{maxOwnedCollectionBytes:420000});
  if (exact.instance.exports.semaprax_main() !== 70000n ||
      JSON.stringify(probe.transfers) !== '[[65536,393216]]' || probe.balance !== 0)
    throw Error('transferred map charge');
}"#,
    );
}

#[test]
fn wasm_dense_map_enters_rank_storage_on_first_interior_edit() {
    run(
        r#"module test.promote;
@id("map.main") fn main()->i64 {
    let mut m=map_new<i64,i64>(9usize);
    let mut i=0;
    while i<9 {
        m=map_set<i64,i64>(m,i,i);
        i=i+1;
        0
    }
    m=map_remove<i64,i64>(m,8);
    m=map_set<i64,i64>(m,8,88);
    m=map_set<i64,i64>(m,7,77);
    m=map_remove<i64,i64>(m,3);
    m=map_set<i64,i64>(m,-1,42);
    if map_len<i64,i64>(m)==9usize && map_value_at<i64,i64>(m,0usize)==42
        && map_key_at<i64,i64>(m,3usize)==2 && map_key_at<i64,i64>(m,4usize)==4
        && map_value_at<i64,i64>(m,7usize)==77 && map_value_at<i64,i64>(m,8usize)==88
        && !map_has<i64,i64>(m,3) { 99 } else { -1 }
}"#,
        "if (instance.exports.semaprax_main() !== 99n) throw Error('rank transition');",
    );
}

#[test]
fn wasm_host_drop_releases_only_successfully_charged_bytes_without_rank_reads() {
    // All seventeen numeric maps stay live until the sum. This selects the
    // loader that also tracks the number of entries across collections.
    let mut source = String::from("module test.drop_charge; @id(\"app.main\") fn main()->i64 {");
    for n in 0..17 {
        source.push_str(&format!(
            "let mut m{n}=map_new<i64,i64>(1usize); m{n}=map_set<i64,i64>(m{n},1,{n});\n"
        ));
    }
    source.push_str("let mut total=0;\n");
    for n in 0..17 {
        source.push_str(&format!("total+=map_get_or<i64,i64>(m{n},1,0);\n"));
    }
    source.push_str("total }");
    run_with(
        &source,
        r#"
if (instance.exports.semaprax_main() !== 136n) throw Error('numeric result');
if (i === 0) {
  const {default: assert} = await import('node:assert/strict');
  let js = await readFile('./semaprax.js', 'utf8');
  const edit = (from, to) => {
    assert.equal(js.split(from).length, 2, String(from));
    js = js.replace(from, () => to);
  };
  // Exercise the host fallback, including a failed mutation on a still-live
  // token. Only this test copy exposes the private arena and counters.
  if (js.includes('function createTextMemory('))
    edit(/\n *texts\.open\(wasmInstance, [^\n]*/, '');
  const at = 'const collectionAt = (map, rank) => {';
  const dropStart = 'const collectionDrop = token => {';
  const end = 'collections.delete(token);';
  edit(at, at + ' reads++;');
  edit(dropStart, dropStart + ' const before = reads;');
  edit(end, end + ' drops.push(reads - before);');
  const marker = 'const byteImports = Object.freeze({';
  edit(marker, `
    let reads = 0;
    const drops = [];
    inspect = {
      drops, drop: collectionDrop,
      counts: () => [collections.size, collectionEntries, collectionBytes],
      text: s => allocate(new TextEncoder().encode(s)),
      readText: carrier => new TextDecoder().decode(stringBytes(carrier)),
      call(op, token, key, value = 0n) {
        const status = collectionChecked(op, 257, token, key, value, 65536);
        if (status !== 0) throw Error('unexpected status ' + status);
        return new DataView(memory().buffer).getBigInt64(65536, true);
      }
    };
  ` + marker);
  const mod = await import('data:text/javascript;base64,' +
    Buffer.from(js + '\nexport let inspect;\n').toString('base64'));
  const check = await mod.instantiateBytes(bytes, {maxOwnedCollections:17, maxOwnedCollectionBytes:7});
  assert.equal(check.instance.exports.semaprax_main(), 136n);
  const {drops, counts, call, text, readText, drop} = mod.inspect;
  assert.deepEqual(drops, Array(17).fill(0));
  assert.deepEqual(counts(), [0,0,0]);
  const a = call(1,0n,2n), b = call(1,0n,1n);
  const k = text('é'), s = text('x'), t = text('abcd'), u = text('abcde');
  call(2,a,k,t);
  call(2,a,k,s);
  call(2,b,s,s);
  call(2,a,s,s);
  assert.deepEqual(counts(), [2,3,7]);
  const refused = () => assert.throws(() => call(2,a,k,t), /collection byte arena exhausted/);
  refused();
  assert.equal(readText(call(5,a,k,t)), 'x');
  assert.deepEqual(counts(), [2,3,7]);
  call(4,a,s);
  call(4,a,s);
  assert.deepEqual(counts(), [2,2,5]);
  refused();
  drop(b);
  assert.deepEqual(counts(), [1,1,3]);
  call(2,a,k,u);
  assert.deepEqual(counts(), [1,1,7]);
  drop(a);
  assert.deepEqual(counts(), [0,0,0]);
  assert.deepEqual(drops, Array(19).fill(0));
  assert.throws(() => drop(a), /stale collection token/);
}
"#,
        17,
        8,
    );
}
