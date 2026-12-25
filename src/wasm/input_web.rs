//! What the embedder of the default Web package gives to the program.
//!
//! A module that reads arguments, standard input or files gets the imports of what
//! it uses, and `instantiate` and `instantiateBytes` take the options `args` and
//! `stdin`, or `files`. The host checks and holds the bytes, with the limits and
//! sentences of `semaprax run`, as only a single file has this package. Packages
//! that read nothing keep their bytes.

use super::aggregate::web_input::{
    Needs, FILE_STATUS_IMPORT_NAME, INPUT_IMPORT_NAMES, NO_ARGUMENT_STATUS, SECOND_READ_STATUS,
};
use crate::command_io_ops::{ARG_INDEX_OUT_OF_BOUNDS, INPUT_STATUS_DOMAIN, STDIN_READ_FAILED};
use crate::source_command::{ARGUMENTS_REFUSAL, INPUT_BYTES, STDIN_REFUSAL};

const INPUT_RUNTIME: &str = include_str!("input_runtime.js");
const FILES_RUNTIME: &str = include_str!("files_runtime.js");
/// Every call of `semaprax_main` starts with all of its input unread.
const READING_RUNTIME: &str = r#"
function readingInstance(result, programInput) {
  const main = result.instance.exports.semaprax_main;
  const semaprax_main = () => {
    programInput.begin();
    return main();
  };
  const exports = Object.freeze({ ...result.instance.exports, semaprax_main });
  return Object.freeze({ ...result, instance: Object.freeze({ exports }) });
}
"#;

/// Where the loader hands out the instance, without and with program output.
const SILENT: &str = "    return Object.freeze(result);\n";
const PRINTING: &str = "    return printingInstance(result, ";

const FAILURES: &str = "    spx_contract_fail: code => {\n";
const IMPORTS: &str = "    spx_format_step_v1: formatStep,\n";
const RUNTIME_PARTS: &str = "    imports: byteImports,\n";
const STATE: &str = "  const byteImports = Object.freeze({\n";

/// Extends the runtime text after `printing_web`, which `prints` says it did, and
/// before the module texts.
pub(super) fn splice(runtime: &str, needs: Needs, prints: bool) -> String {
    let mut result = runtime.to_owned();
    let mut instance = "result".to_owned();
    if needs.input {
        input(&mut result);
        instance = format!("readingInstance({instance}, byteRuntime.programInput)");
    }
    if needs.files {
        files(&mut result, needs.file_status);
        instance = format!("readingInstance({instance}, byteRuntime.fileOperations)");
    }
    if instance != "result" {
        let marker = if prints { PRINTING } else { SILENT };
        replace(&mut result, marker, &marker.replace("result", &instance));
        result.push_str(READING_RUNTIME);
    }
    replace(
        &mut result,
        "export async function instantiate(url = new URL(\"./app.wasm\", import.meta.url)) {\n",
        "export async function instantiate(url = new URL(\"./app.wasm\", import.meta.url), options = {}) {\n",
    );
    replace(
        &mut result,
        "  return instantiateBytes(await response.arrayBuffer());\n",
        "  return instantiateBytes(await response.arrayBuffer(), options);\n",
    );
    result
}

/// The options `args` and `stdin`.
fn input(runtime: &mut String) {
    let [len, text, read] = INPUT_IMPORT_NAMES;
    let failures = [
        (NO_ARGUMENT_STATUS, ARG_INDEX_OUT_OF_BOUNDS),
        (SECOND_READ_STATUS, STDIN_READ_FAILED),
    ]
    .map(|(status, code)| failure(status, INPUT_STATUS_DOMAIN, code))
    .concat();
    after(runtime, FAILURES, &failures);
    after(
        runtime,
        "    if (!decoded.tagged || decoded.token === 0) throw new Error(\"SEMAPRAX owned Bytes token invariant\");\n",
        "    const given = programInput.argument(decoded);\n    if (given !== undefined) return given;\n",
    );
    after(
        runtime,
        IMPORTS,
        &format!("    {len}: programInput.length,\n    {text}: programInput.carrier,\n    {read}: () => programInput.read(allocate),\n"),
    );
    after(runtime, RUNTIME_PARTS, "    programInput,\n");
    before(
        runtime,
        STATE,
        "  const programInput = createProgramInput(options, encoder, () => nextToken++);\n",
    );
    runtime.push('\n');
    runtime.push_str(
        &INPUT_RUNTIME
            .replace("__SEMAPRAX_INPUT_LIMIT__", &INPUT_BYTES.to_string())
            .replace("__SEMAPRAX_ARGUMENTS_REFUSAL__", ARGUMENTS_REFUSAL)
            .replace("__SEMAPRAX_STDIN_REFUSAL__", STDIN_REFUSAL),
    );
}

/// The option `files`, in place of the provider that the loader takes otherwise.
fn files(runtime: &mut String, status: bool) {
    replace(
        runtime,
        "    const provider = options.fileReadText;\n",
        "    const provider = programFiles.provider;\n",
    );
    after(
        runtime,
        "  let fileOperations = 0;\n",
        "  const programFiles = createProgramFiles(options, encoder);\n",
    );
    after(
        runtime,
        RUNTIME_PARTS,
        "    fileOperations: Object.freeze({ begin() { fileOperations = 0; } }),\n",
    );
    if status {
        after(
            runtime,
            IMPORTS,
            &format!("    {FILE_STATUS_IMPORT_NAME}: fileStatus,\n"),
        );
        // It is an operation, and answers 4 when the read after it is one too many.
        before(
            runtime,
            STATE,
            "  const fileStatus = carrier => {\n    const path = read(decode(carrier));\n    if (programFiles.provider === undefined) return 6n;\n    return ++fileOperations >= 64 ? 4n : programFiles.status(path);\n  };\n",
        );
    }
    runtime.push('\n');
    runtime.push_str(FILES_RUNTIME);
}

fn failure(status: i32, domain: &str, code: u32) -> String {
    format!("      if (code === {status}) throw new SpxSemanticFailure(\"{domain}\", {code}, \"SEMAPRAX program input failure\");\n")
}

fn after(text: &mut String, marker: &str, addition: &str) {
    replace(text, marker, &format!("{marker}{addition}"));
}

fn before(text: &mut String, marker: &str, addition: &str) {
    replace(text, marker, &format!("{addition}{marker}"));
}

fn replace(text: &mut String, marker: &str, replacement: &str) {
    assert_eq!(text.matches(marker).count(), 1, "Web input marker moved");
    *text = text.replacen(marker, replacement, 1);
}
