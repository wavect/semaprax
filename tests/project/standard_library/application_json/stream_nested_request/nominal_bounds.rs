//! Identical decision/encoder and escaped input at the admitted orders schema's nominal maximum.
use super::*;

const IMPORTS: &str = r#"
use type @id("orders.configuration") from orders.schema as Configuration;
use type @id("orders.line") from orders.schema as Line;
use type @id("orders.request") from orders.schema as OrderRequest;
use type @id("orders.request.json.nested.decode-result") from orders.schema as Outcome;
use type @id("orders.request.json.nested-response.encode-result") from orders.schema as Encoded;
use function @id("orders.request.json.nested-response.encode") from orders.schema as encode;
"#;

const DECIDE: &str = r#"
@id("orders.decide") fn decide(request:borrow OrderRequest)->Encoded {
    let count=vec_len<Line>(request.lines);
    let mut selected=vec_with_capacity<Line>(1usize);
    if count>0usize {
        let row=vec_clone_at<Line>(request.lines,count-1usize);
        selected=vec_push<Line>(selected,row);
        0
    } else {0};
    let report=OrderRequest{configuration:Configuration{label:"selected",retry:count},lines:selected,urgent:count==256usize && !request.urgent};
    encode(report,1024usize)
}
"#;

const COMMAND: &str = r#"
permit { process.args.read, process.stderr.write, process.stdin.read, process.stdout.write }
@id("orders.main") fn main()->i64 {0}
@id("orders.command") fn command()->i64 uses {process.stdin.read,process.stdout.write,process.stderr.write} {
    let decoded=receive();
    match own decoded {Outcome::Error{code,offset,field}=>2, Outcome::Ready{value:request}=>{
        let rendered=decide(request);
        match own rendered {Encoded::Refused{required}=>1, Encoded::Encoded{text}=>{
            let b=str_as_bytes(string_as_str(text));let written=stdout_write(b);if written==byte_len(b){0}else{1}
        },}
    },}
}
"#;

fn install_pair(
    example: &str,
    profile: project::JsonCodecProfile,
    receiver: &str,
    entry: &str,
) -> std::path::PathBuf {
    let root = super::super::super::temporary("nested-orders-full-bounds");
    std::fs::create_dir_all(root.join("src")).unwrap();
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(example);
    for path in [
        "semaprax.toml",
        "src/app.spx",
        "src/schema.spx",
        "src/tests.spx",
    ] {
        std::fs::copy(src.join(path), root.join(path)).unwrap();
    }
    for selector in [
        profile,
        project::JsonCodecProfile::NestedResponse {
            max_string_bytes: 64,
            max_array_items: 256,
        },
    ] {
        let generated =
            project::with_authenticated_project(&root.join("semaprax.toml"), |snapshot| {
                project::derive_json_codec_source_with_profile(
                    &snapshot.retain_revision(),
                    "src/schema.spx",
                    "orders.request",
                    selector,
                )
            })
            .unwrap();
        std::fs::write(root.join("src/schema.spx"), generated).unwrap();
    }
    let app=format!("module orders.app;\n{IMPORTS}use function @id(\"orders.request.json.nested.{receiver}\") from orders.schema as receive;\n{entry}\n{DECIDE}");
    std::fs::write(root.join("src/app.spx"), canonical(&app)).unwrap();
    root
}

fn portable(prefix: &str, repeated: &str, suffix: &str, length: usize, expected: &str) -> String {
    // Build the exact immutable input without putting the entire wire in the Wasm literal table.
    format!(
        r#"
@id("orders.append") fn append(out:own Bytes, start:usize, text:borrow str)->Bytes {{
    let src=str_as_bytes(text);let mut i=0usize;let mut data=out;
    while i<byte_len(src) {{let b=match byte_get(src,i){{Option::Some{{value}}=>value,Option::None{{}}=>0u8,}};data=bytes_set(data,start+i,b);i=i+1usize;i<byte_len(src)}}
    data
}}
@id("orders.equal") fn equal(actual:borrow str,expected:borrow str)->bool {{
    let a=str_as_bytes(actual);let b=str_as_bytes(expected);let mut at=0usize;let mut same=byte_len(a)==byte_len(b);
    while same && at<byte_len(b) {{
        let x=match byte_get(a,at){{Option::Some{{value}}=>value,Option::None{{}}=>0u8,}};
        let y=match byte_get(b,at){{Option::Some{{value}}=>value,Option::None{{}}=>0u8,}};
        same=x==y;at=at+1usize;same && at<byte_len(b)
    }} same
}}
@id("orders.read") fn read()->Outcome {{
    let prefix={prefix:?};let row={repeated:?};let suffix={suffix:?};
    let mut data=append(bytes_zeroed({length}usize),0usize,string_as_str(prefix));
    let mut cursor={start}usize;let mut idx=0usize;
    while idx<255usize {{data=append(data,cursor,string_as_str(row));cursor=cursor+{step}usize;idx=idx+1usize;idx<255usize}}
    data=append(data,cursor,string_as_str(suffix));
    receive(bytes_as_slice(data),{length}usize)
}}
@id("orders.main") fn main()->i64 {{
    let decoded=read();
    match own decoded {{Outcome::Error{{code,offset,field}}=>0, Outcome::Ready{{value:request}}=>{{
        let rendered=decide(request);
        match own rendered {{Encoded::Refused{{required}}=>0, Encoded::Encoded{{text}}=>{{
            let expected={expected:?};if equal(string_as_str(text),string_as_str(expected)){{729}}else{{0}}
        }},}}
    }},}}
}}
"#,
        start = prefix.len(),
        step = repeated.len()
    )
}

fn orders_wire_parts() -> (String, String, String) {
    let (prefix, last, suffix) = maximal_spelling_parts(64);
    let repeated = format!("{},", last.replace(":255}", ":254}"));
    let suffix = format!("{last}{suffix}");
    (prefix, repeated, suffix)
}

fn expected_response(count: usize) -> String {
    format!(
        r#"{{"configuration":{{"label":"selected","retry":{count}}},"lines":[{{"sku":"{}","quantity":255}}],"urgent":{}}}"#,
        "\\u0000".repeat(64),
        count == 256
    )
}

fn install_direct(prefix: &str, repeated: &str, suffix: &str, length: usize) -> std::path::PathBuf {
    let app = portable(prefix, repeated, suffix, length, &expected_response(256));
    install_pair(
        "examples/nested-order-json-project",
        project::JsonCodecProfile::NestedRequest {
            max_string_bytes: 64,
            max_array_items: 256,
        },
        "decode",
        &app,
    )
}

#[test]
fn full_spelling_and_detached_decision_encode_on_all_backends() {
    let (prefix, repeated, suffix) = orders_wire_parts();
    let input = |count: usize| format!("{prefix}{}{suffix}", repeated.repeat(count - 1));
    let full = input(256);
    assert_eq!(full.len(), 119_678);
    let direct = install_direct(&prefix, &repeated, &suffix, full.len());
    super::super::nested_request::qualify(&direct);
    std::fs::remove_dir_all(direct).unwrap();

    let streamed = install_pair(
        EXAMPLE,
        project::JsonCodecProfile::StreamNestedRequest {
            max_string_bytes: 64,
            max_array_items: 256,
        },
        "stream-decode",
        COMMAND,
    );
    let c = source(&streamed);
    let padded = [vec![b' '; 70_000], full.as_bytes().to_vec()].concat();
    for optimization in ["-O0", "-O2"] {
        let binary = compile(&c, &streamed, optimization, optimization);
        assert_output(
            &execute(&binary, full.as_bytes()),
            0,
            expected_response(256).as_bytes(),
            b"",
        );
        assert_output(
            &execute(&binary, &padded),
            0,
            expected_response(256).as_bytes(),
            b"",
        );
        assert_output(
            &execute(&binary, input(255).as_bytes()),
            0,
            expected_response(255).as_bytes(),
            b"",
        );
        assert_output(&execute(&binary, input(257).as_bytes()), 2, b"", b"");
    }
    std::fs::remove_dir_all(streamed).unwrap();
}

#[test]
fn nested_orders_ordinary_native_output_bytes_refusal_ends_with_a_status() {
    let (prefix, repeated, suffix) = orders_wire_parts();
    let length = prefix.len() + 255 * repeated.len() + suffix.len();
    assert_eq!(length, 119_678);
    let output_bytes = expected_response(256).len();
    assert_eq!(output_bytes, 484);
    let direct = install_direct(&prefix, &repeated, &suffix, length);
    let c = project::with_authenticated_project(&direct.join("semaprax.toml"), |snapshot| {
        semaprax::codegen::emit_hir_c(snapshot.entry_program()).map_err(|error| vec![error])
    })
    .unwrap();
    let probe = format!(
        "#define PROBE_OUTPUT_BYTES {output_bytes}\n{}\n#define main probe_generated_main\n{c}\n#undef main\n{}",
        include_str!("../../../../support/native_bytes_fault.c"),
        r#"
int main(int argc, char **argv) {
    assert(argc == 2);
    probe_disable_core_dump();
    probe_refuse_output_bytes = strcmp(argv[1], "refuse") == 0;
    const int status = probe_generated_main();
    assert(probe_output_bytes_attempts == 1);
    return status;
}
"#,
    );
    for optimization in ["-O0", "-O2"] {
        let binary = compile(&probe, &direct, optimization, optimization);
        let success = Command::new(&binary).arg("success").output().unwrap();
        assert!(success.status.success(), "{success:?}");
        assert_eq!(String::from_utf8_lossy(&success.stdout).trim(), "729");
        assert!(success.stderr.is_empty());
        let refused = Command::new(&binary).arg("refuse").output().unwrap();
        assert_eq!(refused.status.code(), Some(73));
        assert!(refused.stdout.is_empty());
        assert_eq!(
            String::from_utf8_lossy(&refused.stderr)
                .lines()
                .collect::<Vec<_>>(),
            [
                "refused exact output Bytes request",
                "error: the host has no memory for a value",
                "SEMAPRAX operation failure: semaprax.allocation.v1/1",
            ],
        );
    }
    std::fs::remove_dir_all(direct).unwrap();
}
