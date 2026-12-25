//! Arguments and standard input of the default Web package.
//!
//! A module that reads them gets three more imports, and `instantiate` and
//! `instantiateBytes` take the options `args` and `stdin`. The host checks and
//! holds the bytes, with the limits and sentences of `semaprax run`, as only a
//! single file has this package. Packages that read neither keep their bytes.

use super::aggregate::web_input::{IMPORT_NAMES, NO_ARGUMENT_STATUS, SECOND_READ_STATUS};
use crate::command_io_ops::{ARG_INDEX_OUT_OF_BOUNDS, INPUT_STATUS_DOMAIN, STDIN_READ_FAILED};
use crate::source_command::{ARGUMENTS_REFUSAL, INPUT_BYTES, STDIN_REFUSAL};

const RUNTIME: &str = include_str!("input_runtime.js");

/// Where the loader hands out the instance, without and with program output.
const SILENT: (&str, &str) = (
    "    byteRuntime.bind(result.instance);\n    return Object.freeze(result);\n",
    "    byteRuntime.bind(result.instance);\n    return readingInstance(result, byteRuntime.programInput);\n",
);
const PRINTING: (&str, &str) = (
    "    return printingInstance(result, ",
    "    return printingInstance(readingInstance(result, byteRuntime.programInput), ",
);

/// Extends the runtime text after `printing_web`, which `prints` says it did, and
/// before the module texts.
pub(super) fn splice(runtime: &str, prints: bool) -> String {
    let [len, text, read] = IMPORT_NAMES;
    let failures = [
        (NO_ARGUMENT_STATUS, ARG_INDEX_OUT_OF_BOUNDS),
        (SECOND_READ_STATUS, STDIN_READ_FAILED),
    ]
    .map(|(status, code)| {
        format!("      if (code === {status}) throw new SpxSemanticFailure(\"{INPUT_STATUS_DOMAIN}\", {code}, \"SEMAPRAX program input failure\");\n")
    })
    .concat();
    let additions = [
        ("    spx_contract_fail: code => {\n", failures),
        (
            "    if (!decoded.tagged || decoded.token === 0) throw new Error(\"SEMAPRAX owned Bytes token invariant\");\n",
            "    const given = programInput.argument(decoded);\n    if (given !== undefined) return given;\n".to_owned(),
        ),
        (
            "    spx_format_step_v1: formatStep,\n",
            format!("    {len}: programInput.length,\n    {text}: programInput.carrier,\n    {read}: () => programInput.read(allocate),\n"),
        ),
        ("    imports: byteImports,\n", "    programInput,\n".to_owned()),
    ];
    let mut result = runtime.to_owned();
    for (marker, addition) in additions {
        replace(&mut result, marker, &format!("{marker}{addition}"));
    }
    let state = "  const byteImports = Object.freeze({\n";
    let input = "  const programInput = createProgramInput(options, encoder, () => nextToken++);\n";
    replace(&mut result, state, &format!("{input}{state}"));
    let (marker, replacement) = if prints { PRINTING } else { SILENT };
    replace(&mut result, marker, replacement);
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
    result.push('\n');
    result.push_str(
        &RUNTIME
            .replace("__SEMAPRAX_INPUT_LIMIT__", &INPUT_BYTES.to_string())
            .replace("__SEMAPRAX_ARGUMENTS_REFUSAL__", ARGUMENTS_REFUSAL)
            .replace("__SEMAPRAX_STDIN_REFUSAL__", STDIN_REFUSAL),
    );
    result
}

fn replace(text: &mut String, marker: &str, replacement: &str) {
    assert_eq!(text.matches(marker).count(), 1, "Web input marker moved");
    *text = text.replacen(marker, replacement, 1);
}
