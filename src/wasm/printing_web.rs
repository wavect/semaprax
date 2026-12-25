//! Program output of the default Web package.
//!
//! A module that prints gets one more import, which stages the bytes of the
//! running call. The module gathers short writes in its memory first, and `texts`,
//! which `text_memory.rs` adds, reads them there. The loader hands them out after a successful call, and the
//! page shows them. A program that may write but does not gets `output` too, which
//! gives nothing. Packages of files without permits keep their bytes.
//!
//! The host holds the bytes, so the limit is a number of the runtime text and no
//! part of the module or its memory. It is the limit of `semaprax run` for a single
//! file, and that of the profile for a streaming Project command.

use super::aggregate::text_output::WEB_IMPORT_NAME;
use crate::source_command::{OUTPUT_BYTES, OUTPUT_MEANING};

const RUNTIME: &str = include_str!("printing_runtime.js");
/// What the runtime of a package that prints contains.
pub(super) const RUNTIME_START: &str = "function createProgramOutput(";

/// Where the loader of a silent program hands out the instance.
pub(super) const SILENT: &str = "    return silentInstance(result);\n";
const SILENT_RUNTIME: &str = r#"
// A program that writes nothing has the `output` of a failed call.
function silentInstance(result) {
  const output = () => Object.freeze({ stdout: new Uint8Array(0), stderr: new Uint8Array(0) });
  return Object.freeze({ ...result, output });
}
"#;

/// `(marker, replacement)` pairs; each marker occurs once in the runtime.
const EDITS: [(&str, &str); 4] = [
    (
        "    spx_contract_fail: code => {\n",
        "    spx_contract_fail: code => {\n      if (code === 72) throw new SpxSemanticFailure(\"semaprax.command-output.v1\", 1, \"@MEANING@\");\n",
    ),
    (
        "    spx_format_step_v1: formatStep,\n",
        "    spx_format_step_v1: formatStep,\n    @IMPORT@: orNone(38, (carrier, flags) => programOutput.write(read(decode(carrier)), flags)),\n",
    ),
    (
        "    imports: byteImports,\n",
        "    imports: byteImports,\n    programOutput,\n",
    ),
    (
        "    byteRuntime.bind(result.instance);\n    return Object.freeze(result);\n",
        "    byteRuntime.bind(result.instance);\n    return printingInstance(result, byteRuntime.programOutput);\n",
    ),
];
const STATE: (&str, &str) = (
    "  const byteImports = Object.freeze({\n",
    "  const programOutput = createProgramOutput(texts, orNone);\n  const byteImports = Object.freeze({\n",
);

pub(super) fn splice(runtime: &str, limit: usize) -> String {
    let [single, limit] = [OUTPUT_BYTES, limit].map(|bytes| bytes.to_string());
    let meaning = OUTPUT_MEANING.replace(&single, &limit);
    let mut text = runtime.to_owned();
    for (marker, replacement) in EDITS.into_iter().chain([STATE]) {
        replace(
            &mut text,
            marker,
            &replacement
                .replace("@IMPORT@", WEB_IMPORT_NAME)
                .replace("@MEANING@", &meaning),
        );
    }
    text.push('\n');
    text.push_str(RUNTIME);
    replace(&mut text, "__SEMAPRAX_OUTPUT_LIMIT__", &limit);
    text
}

/// The runtime of a program that has permits and writes nothing.
pub(super) fn silent(runtime: &str) -> String {
    let mut text = runtime.to_owned();
    replace(&mut text, "    return Object.freeze(result);\n", SILENT);
    text.push_str(SILENT_RUNTIME);
    text
}

/// The page shows stderr, stdout and then the value, as a terminal does.
pub(super) fn page(html: &str) -> String {
    let mut text = html.to_owned();
    replace(
        &mut text,
        "<output id=\"result\" aria-live=\"polite\">",
        "<output id=\"result\" aria-live=\"polite\" style=\"white-space: pre-wrap\">",
    );
    replace(
        &mut text,
        "const { instance } = await instantiate();\n",
        "const { instance, output } = await instantiate();\n        const value = instance.exports.semaprax_main().toString();\n        const { stdout, stderr } = output();\n        const text = bytes => new TextDecoder(\"utf-8\", { ignoreBOM: true }).decode(bytes);\n",
    );
    replace(
        &mut text,
        ".value = instance.exports.semaprax_main().toString();",
        ".value = text(stderr) + text(stdout) + value;",
    );
    text
}

fn replace(text: &mut String, marker: &str, replacement: &str) {
    assert_eq!(text.matches(marker).count(), 1, "Web text marker moved");
    *text = text.replacen(marker, replacement, 1);
}
