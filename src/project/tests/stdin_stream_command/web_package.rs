//! A streaming command does the same as a native executable and as a Web package.
use super::*;
use std::fs::File;

/// The number of arguments selects what the command does.
const CASES: &str = r#"module cases.app;

permit { process.args.read, process.stderr.write, process.stdin.read, process.stdout.write }

@id("cases.app.main")
fn main() -> i64 { 0 }

@id("cases.nonzero")
fn nonzero(value: i64) -> i64
    requires value != 0
{ value }

@id("cases.first")
fn first(chunk: borrow Slice<u8>) -> i64 {
    match byte_get(chunk, 0usize) {
        Some(value) => i64_from_u8(value),
        None => 0,
    }
}

@id("cases.total")
fn total() -> i64 uses { process.stdin.read } {
    let mut reader = stdin_stream_open();
    let mut size = 0;
    let mut sum = 0;
    while !stdin_stream_eof(reader) {
        let step = {
            let chunk = stdin_stream_chunk(reader);
            sum = sum + first(chunk);
            i64_from_usize(byte_len(chunk))
        };
        size = size + step;
        reader = stdin_stream_next(reader);
        0
    }
    size * 1000 + sum
}

@id("cases.advance")
fn advance(reader: own StdinReader) -> StdinReader uses { process.stdin.read } {
    stdin_stream_next(reader)
}

@id("cases.long")
fn long(size: i64) -> string {
    let mut text = "0123456789abcdef";
    let mut held = 16;
    while held < size {
        let copy = { let view = string_as_str(text); string_from_str(view) };
        text = string_concat(text, copy);
        held = held * 2;
        0
    }
    text
}

@id("cases.command")
fn command() -> i64
    uses { process.args.read, process.stderr.write, process.stdin.read, process.stdout.write }
{
    let mode = args_len();
    if mode == 0usize {
        let text = string_from_i64(total());
        let view = string_as_str(text);
        let written = stdout_write(str_as_bytes(view));
        0
    } else if mode == 1usize {
        let reader = stdin_stream_open();
        let chunk = stdin_stream_chunk(reader);
        let written = stdout_write(chunk);
        if stdin_stream_eof(reader) { 4 } else { 3 }
    } else if mode == 2usize {
        let reader = stdin_stream_open();
        let chunk = stdin_stream_chunk(reader);
        nonzero(first(chunk) - 48)
    } else if mode == 3usize {
        let reader = stdin_stream_open();
        let text = long(131072);
        let view = string_as_str(text);
        let written = stdout_write(str_as_bytes(view));
        0
    } else if mode == 4usize {
        let text = long(65536);
        let view = string_as_str(text);
        let written = stdout_write(str_as_bytes(view));
        0
    } else if mode == 5usize {
        let opened = stdin_stream_open();
        let second = advance(opened);
        let chunk = stdin_stream_chunk(second);
        let told = stderr_write(chunk);
        first(chunk)
    } else {
        256
    }
}
"#;

/// Calls the loader directly: failures in the middle of the input, short reads, and
/// enough calls on one instance to notice a reader or a text that stays alive.
const LOADER: &str = r#"import {readFile} from 'node:fs/promises';
import {instantiateBytes,semanticStatus} from './semaprax.bindings.js';
const bytes=await readFile('./app.wasm');
const show=async(name,options)=>{
  const {instance,output}=await instantiateBytes(bytes,options);
  try{
    const value=instance.exports.semaprax_main(),{stdout,stderr}=output();
    console.log(name,String(value),new TextDecoder().decode(stdout),stderr.length);
  }catch(error){
    const status=semanticStatus(error);
    if(status===null)throw error;
    console.log(name,status.domain_id,Number(status.code),output().stdout.length+output().stderr.length);
  }
};
const reads=(...steps)=>buffer=>{
  const step=steps.length ? steps.shift() : 0;
  if(step===null)throw Error('device');
  return buffer.fill(49,0,step).length&&step;
};
await show('short',{stdin:reads(1,4096,2)});
await show('first',{stdin:reads(null)});
await show('middle',{stdin:reads(4096,null)});
await show('late',{stdin:reads(4096,1,null)});
await show('helper',{stdin:reads(5,null),args:Array(5).fill('a')});
await show('unread',{stdin:reads(5,null),args:['a']});
await show('contract',{stdin:'0',args:['a','b']});
const {instance}=await instantiateBytes(bytes,{stdin:new Uint8Array(9000).fill(49),args:['a']});
for(let call=0;call<200;call++)if(instance.exports.semaprax_main()!==3n)throw Error('repeated call');
const all=await instantiateBytes(bytes,{stdin:new Uint8Array(9000).fill(49)});
for(let call=0;call<200;call++){
  all.instance.exports.semaprax_main();
  if(new TextDecoder().decode(all.output().stdout)!=='9000147')throw Error('repeated read');
}
"#;

const LOADED: &str = "short 0 4099147 0
first semaprax.command-input.v1 3 0
middle semaprax.command-input.v1 3 0
late semaprax.command-input.v1 3 0
helper semaprax.command-input.v1 3 0
unread 3 11111 0
contract semaprax.contract.v1 1 0
";

fn cases_fixture() -> PathBuf {
    let root = fixture();
    let manifest = stream_manifest()
        .replace(PROJECT_SCHEMA_V23, PROJECT_SCHEMA_V25)
        .replace(
            PROJECT_PROFILE_STDIN_STREAM_COMMAND_IO_V1,
            PROJECT_PROFILE_STDIN_STREAM_TEXT_COMMAND_IO_V1,
        )
        .replace("stream.app", "cases.app")
        .replace("stream.command", "cases.command")
        .replace("\"b/input.spx\", ", "");
    std::fs::write(root.join(MANIFEST_FILE), manifest).unwrap();
    std::fs::write(root.join("a/app.spx"), canonical_source("a/app.spx", CASES)).unwrap();
    std::fs::remove_file(root.join("b/input.spx")).unwrap();
    root
}

fn has_node() -> bool {
    Command::new("node").arg("--version").output().is_ok()
}

fn outcome(mut command: Command, arguments: usize, stdin: &Path) -> (i32, Vec<u8>, Vec<u8>) {
    let result = command
        .args(vec!["a"; arguments])
        .stdin(File::open(stdin).unwrap())
        .output()
        .unwrap();
    (result.status.code().unwrap(), result.stdout, result.stderr)
}

fn published(root: &Path, web: &str, npm: &str) {
    with_authenticated_project(&root.join(MANIFEST_FILE), |snapshot| {
        snapshot.build_web(&root.join(web))
    })
    .unwrap();
    with_authenticated_project(&root.join(MANIFEST_FILE), |snapshot| {
        snapshot.build_npm(&root.join(npm))
    })
    .unwrap();
}

#[test]
fn a_streaming_command_is_the_same_program_natively_and_in_its_package() {
    let root = cases_fixture();
    published(&root, "web", "npm");
    let mut names = Vec::new();
    for entry in std::fs::read_dir(root.join("web")).unwrap() {
        let name = entry.unwrap().file_name();
        assert_eq!(
            std::fs::read(root.join("web").join(&name)).unwrap(),
            std::fs::read(root.join("npm").join(&name)).unwrap()
        );
        names.push(name.into_string().unwrap());
    }
    names.sort();
    assert_eq!(
        names,
        [
            "app.wasm",
            "package.json",
            "semaprax.bindings.d.ts",
            "semaprax.bindings.js",
            "semaprax.command.js",
            "semaprax.command.json",
            "semaprax.js"
        ]
    );
    let metadata: serde_json::Value =
        serde_json::from_slice(&std::fs::read(root.join("web/semaprax.command.json")).unwrap())
            .unwrap();
    assert_eq!(metadata["schema"], "semaprax.stdin-stream-command.v1");
    assert_eq!(metadata["command"], "cases.command");
    assert_eq!(metadata["input_bounds"]["stdin_chunk_bytes"], 4096);
    if !has_node() {
        let _ = std::fs::remove_dir_all(root);
        return;
    }
    let native = root.join("native-command");
    with_authenticated_project(&root.join(MANIFEST_FILE), |snapshot| {
        snapshot.build_native(&native)
    })
    .unwrap();
    let digits: Vec<u8> = (0..200_000u32)
        .map(|index| b'1' + (index % 3) as u8)
        .collect();
    // Exit statuses by number of arguments.
    let inputs: [(&str, &[u8], [i32; 7]); 4] = [
        ("empty", b"", [0, 4, 2, 2, 0, 0, 2]),
        ("zero", b"0abc", [0, 3, 2, 2, 0, 0, 2]),
        ("two-chunks", &digits[..4097], [0, 3, 1, 2, 0, 50, 2]),
        ("long", &digits, [0, 3, 1, 2, 0, 50, 2]),
    ];
    for (name, bytes, statuses) in inputs {
        let input = root.join(name);
        std::fs::write(&input, bytes).unwrap();
        for (arguments, status) in statuses.into_iter().enumerate() {
            let expected = outcome(Command::new(&native), arguments, &input);
            assert_eq!(expected.0, status, "{name} {arguments}");
            let mut package = Command::new("node");
            package
                .current_dir(root.join("web"))
                .arg("semaprax.command.js");
            let actual = outcome(package, arguments, &input);
            assert_eq!(actual, expected, "{name} {arguments}");
        }
    }
    // Reading a directory fails.
    #[cfg(unix)]
    for arguments in [0, 1] {
        let expected = outcome(Command::new(&native), arguments, &root);
        let failure = b"SEMAPRAX language command failed\n  language status semaprax.status.v1/semaprax.command-input.v1/3\n".to_vec();
        assert_eq!(expected, (2, Vec::new(), failure));
        let mut package = Command::new("node");
        package
            .current_dir(root.join("web"))
            .arg("semaprax.command.js");
        assert_eq!(outcome(package, arguments, &root), expected);
    }
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_failed_read_ends_the_command_and_its_reader_in_the_loader() {
    if !has_node() {
        return;
    }
    let root = cases_fixture();
    published(&root, "web", "npm");
    std::fs::write(root.join("web/probe.mjs"), LOADER).unwrap();
    let result = Command::new("node")
        .current_dir(root.join("web"))
        .arg("probe.mjs")
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(String::from_utf8(result.stdout).unwrap(), LOADED);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_bool_command_exits_with_zero_for_true() {
    let root = fixture();
    published(&root, "web", "npm");
    if has_node() {
        for (bytes, status) in [(b"x".as_slice(), 0), (b"".as_slice(), 1)] {
            let input = root.join("input");
            std::fs::write(&input, bytes).unwrap();
            let mut package = Command::new("node");
            package
                .current_dir(root.join("npm"))
                .arg("semaprax.command.js");
            assert_eq!(
                outcome(package, 0, &input),
                (status, Vec::new(), Vec::new())
            );
        }
    }
    let _ = std::fs::remove_dir_all(root);
}
