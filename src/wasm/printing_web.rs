//! Program output of the default Web package.
//!
//! A module that prints gets one more import, which stages the bytes of the
//! running call. The loader hands them out after a successful call, and the
//! page shows them. Packages that print nothing keep their bytes.

use super::aggregate::text_output::WEB_IMPORT_NAME;

const RUNTIME: &str = include_str!("printing_runtime.js");

/// `(marker, replacement)` pairs; each marker occurs once in the runtime.
///
/// The last three let a text grow past the output budget, so that writing it
/// ends with a status. `live_entries` bounds what all texts hold together, and
/// the module bounds a copy into `Bytes`.
const EDITS: [(&str, &str); 7] = [
    (
        "    spx_contract_fail: code => {\n",
        "    spx_contract_fail: code => {\n      if (code === 72) throw new SpxSemanticFailure(\"semaprax.command-output.v1\", 1, \"SEMAPRAX program output exceeds its budget\");\n",
    ),
    (
        "    spx_format_step_v1: formatStep,\n",
        "    spx_format_step_v1: formatStep,\n    @IMPORT@: (carrier, flags) => programOutput.write(read(decode(carrier)), flags),\n",
    ),
    (
        "    imports: byteImports,\n",
        "    imports: byteImports,\n    programOutput,\n",
    ),
    (
        "    byteRuntime.bind(result.instance);\n    return Object.freeze(result);\n",
        "    byteRuntime.bind(result.instance);\n    return printingInstance(result, byteRuntime.programOutput);\n",
    ),
    (
        "=== 0 ? 65536 : 131072;\n",
        "=== 0 ? 65536 : 16777216;\n",
    ),
    (
        "    if (!(bytes instanceof Uint8Array) || bytes.byteLength > 131072) {\n",
        "    if (!(bytes instanceof Uint8Array) || bytes.byteLength > 16777216) {\n",
    ),
    (
        "      if (leftBytes.byteLength > 65536 - rightBytes.byteLength) {\n",
        "      if (leftBytes.byteLength > 16777216 - rightBytes.byteLength) {\n",
    ),
];
const STATE: (&str, &str) = (
    "  const byteImports = Object.freeze({\n",
    "  const programOutput = createProgramOutput();\n  const byteImports = Object.freeze({\n",
);

pub(super) fn splice(runtime: &str) -> String {
    let mut text = runtime.to_owned();
    for (marker, replacement) in EDITS.into_iter().chain([STATE]) {
        replace(
            &mut text,
            marker,
            &replacement.replace("@IMPORT@", WEB_IMPORT_NAME),
        );
    }
    text.push('\n');
    text.push_str(RUNTIME);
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
        "const { instance, output } = await instantiate();\n      const value = instance.exports.semaprax_main().toString();\n      const { stdout, stderr } = output();\n      const text = bytes => new TextDecoder(\"utf-8\", { ignoreBOM: true }).decode(bytes);\n",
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
