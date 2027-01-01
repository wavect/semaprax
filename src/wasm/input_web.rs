//! What the embedder of the default Web package gives to the program.
//!
//! A module that reads arguments, standard input, files, the environment, the
//! clock or host randomness (the option `random`) gets the imports of what it uses, and `instantiate` and `instantiateBytes`
//! take the options `args` and `stdin`, `files`, `env`, and `clockMs`. The host
//! checks and holds them, with the limits and sentences of `semaprax run` for a
//! single file. The command of a Project has the limit of its profile for the
//! arguments, and one that streams reads `stdin` in chunks. Packages of files without permits keep
//! their bytes.

use super::aggregate::stdin_stream::READ_FAILED_STATUS;
use super::aggregate::web_input::{
    Needs, CLOCK_IMPORT_NAME, ENVIRONMENT_IMPORT_NAMES, FILE_STATUS_IMPORT_NAME,
    INPUT_IMPORT_NAMES, NO_ARGUMENT_STATUS, NO_VARIABLE_STATUS, RANDOM_IMPORT_NAMES,
    RANDOM_STATUS_BASE, SECOND_READ_STATUS, STREAM_IMPORT_NAMES,
};
use super::printing_web::SILENT;
use crate::clock_ops;
use crate::command_io_ops::{
    ARG_INDEX_OUT_OF_BOUNDS, INPUT_STATUS_DOMAIN, MAX_INPUT_BYTES, STDIN_READ_FAILED,
};
use crate::environment_ops;
use crate::random_ops;
use crate::source_command::{ARGUMENTS_REFUSAL, INPUT_BYTES, STDIN_REFUSAL};

const INPUT_RUNTIME: &str = include_str!("input_runtime.js");
const ENVIRONMENT_RUNTIME: &str = include_str!("environment_runtime.js");
const FILES_RUNTIME: &str = include_str!("files_runtime.js");
const RANDOM_RUNTIME: &str = include_str!("random_runtime.js");
const STREAM_RUNTIME: &str = include_str!("stream_runtime.js");
/// The reader itself, as a module of its own for its tests.
const STREAM_PROVIDER: &str = include_str!("stdin_stream_provider.mjs");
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

/// Where the loader hands out the instance of a program that prints.
const PRINTING: &str = "    return printingInstance(result, ";

const FAILURES: &str = "    spx_contract_fail: code => {\n";
/// What the loader does first with a carrier that is no address.
const RESOLVE: &str = "    if (!decoded.tagged || decoded.token === 0) throw new Error(\"SEMAPRAX owned Bytes token invariant\");\n";
const IMPORTS: &str = "    spx_format_step_v1: formatStep,\n";
const RUNTIME_PARTS: &str = "    imports: byteImports,\n";
const STATE: &str = "  const byteImports = Object.freeze({\n";

/// Extends the runtime text after `printing_web`, which `prints` says took output, and
/// before the module texts.
pub(super) fn splice(runtime: &str, needs: Needs, prints: bool, command: bool) -> String {
    let mut result = runtime.to_owned();
    let mut instance = "result".to_owned();
    // The command of a Project has its arguments checked even if it reads none.
    if needs.input || command {
        input(&mut result, command);
        instance = format!("readingInstance({instance}, byteRuntime.programInput)");
    }
    if needs.files {
        files(&mut result, needs.file_status);
        instance = format!("readingInstance({instance}, byteRuntime.fileOperations)");
    }
    if needs.stream {
        stream(&mut result);
        instance = format!("readingInstance({instance}, byteRuntime.programStream)");
    }
    if needs.environment {
        environment(&mut result);
    }
    if needs.clock {
        clock(&mut result);
    }
    if needs.random {
        random(&mut result);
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

/// The options `args` and `stdin`. The `command` of a Project has no `stdin`, or
/// that of [`stream`].
fn input(runtime: &mut String, command: bool) {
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
        RESOLVE,
        "    const given = programInput.argument(decoded);\n    if (given !== undefined) return given;\n",
    );
    after(
        runtime,
        IMPORTS,
        &format!("    {len}: programInput.length,\n    {text}: programInput.carrier,\n    {read}: orNone(0n, () => programInput.read(allocate)),\n"),
    );
    after(runtime, RUNTIME_PARTS, "    programInput,\n");
    let given = if command {
        "{ args: options.args }"
    } else {
        "options"
    };
    before(
        runtime,
        STATE,
        &format!(
            "  const programInput = createProgramInput({given}, encoder, () => nextToken++);\n"
        ),
    );
    runtime.push('\n');
    let text = INPUT_RUNTIME
        .replace("__SEMAPRAX_ARGUMENTS_REFUSAL__", ARGUMENTS_REFUSAL)
        .replace("__SEMAPRAX_STDIN_REFUSAL__", STDIN_REFUSAL);
    let single = INPUT_BYTES.to_string();
    let text = if command {
        let limit = MAX_INPUT_BYTES.to_string();
        text.replace("single-file command", "Project command")
            .replace(&single, &limit)
            .replace("__SEMAPRAX_INPUT_LIMIT__", &limit)
    } else {
        text.replace("__SEMAPRAX_INPUT_LIMIT__", &single)
    };
    runtime.push_str(&text);
}

/// The option `stdin` of a streaming command.
fn stream(runtime: &mut String) {
    let [open, next, chunk, eof, drop] = STREAM_IMPORT_NAMES;
    after(
        runtime,
        FAILURES,
        &failure(READ_FAILED_STATUS, INPUT_STATUS_DOMAIN, STDIN_READ_FAILED),
    );
    after(
        runtime,
        RESOLVE,
        "    const chunk = programStream.chunk(decoded);\n    if (chunk !== undefined) return chunk;\n",
    );
    after(
        runtime,
        IMPORTS,
        &format!("    {open}: orNone(0n, programStream.open),\n    {next}: programStream.next,\n    {chunk}: programStream.view,\n    {eof}: programStream.eof,\n    {drop}: programStream.drop,\n"),
    );
    after(runtime, RUNTIME_PARTS, "    programStream,\n");
    before(
        runtime,
        STATE,
        "  const programStream = createProgramStream(options, encoder, () => nextToken++);\n",
    );
    runtime.push('\n');
    runtime.push_str(STREAM_RUNTIME);
    runtime.push('\n');
    runtime.push_str(&STREAM_PROVIDER.replace("\nexport ", "\n"));
}

/// The option `env`.
fn environment(runtime: &mut String) {
    let [len, name, value] = ENVIRONMENT_IMPORT_NAMES;
    after(
        runtime,
        FAILURES,
        &failure(
            NO_VARIABLE_STATUS,
            environment_ops::STATUS_DOMAIN,
            environment_ops::INDEX_OUT_OF_BOUNDS,
        ),
    );
    after(
        runtime,
        RESOLVE,
        "    const variable = programEnvironment.text(decoded);\n    if (variable !== undefined) return variable;\n",
    );
    after(
        runtime,
        IMPORTS,
        &format!("    {len}: programEnvironment.length,\n    {name}: programEnvironment.name,\n    {value}: programEnvironment.value,\n"),
    );
    before(
        runtime,
        STATE,
        "  const programEnvironment = createProgramEnvironment(options, encoder, () => nextToken++);\n",
    );
    runtime.push('\n');
    runtime.push_str(
        &ENVIRONMENT_RUNTIME
            .replace(
                "__SEMAPRAX_ENVIRONMENT_ENTRIES__",
                &environment_ops::MAX_ENTRIES.to_string(),
            )
            .replace(
                "__SEMAPRAX_ENVIRONMENT_BYTES__",
                &environment_ops::MAX_INPUT_BYTES.to_string(),
            ),
    );
}

/// The option `clockMs`: one time for the instance, which the program reads like an
/// argument. As in the other engines a program without a time does not start.
fn clock(runtime: &mut String) {
    let permits = [clock_ops::EFFECT.to_owned()];
    let missing = clock_ops::admit(&permits, None).expect_err("no time is supplied");
    let outside = clock_ops::bounded(-1).expect_err("the time is negative");
    let latest = clock_ops::MAX_MS;
    after(
        runtime,
        IMPORTS,
        &format!("    {CLOCK_IMPORT_NAME}: () => programTime,\n"),
    );
    before(
        runtime,
        STATE,
        &format!("  if (options.clockMs === undefined) throw new TypeError(\"SEMAPRAX option clockMs is absent: {missing}\");\n  if (!Number.isInteger(options.clockMs)) throw new TypeError(\"SEMAPRAX option clockMs is not an integer\");\n  if (options.clockMs < 0 || options.clockMs > {latest}) throw new RangeError(\"SEMAPRAX option clockMs: {outside}\");\n  const programTime = BigInt(options.clockMs);\n"),
    );
}

/// The option `random`: the budget of the instance and its source. A program without
/// the option does not start. The page of the package grants none.
fn random(runtime: &mut String) {
    let [bytes, uuid] = RANDOM_IMPORT_NAMES;
    let failures = [0, 1, 2, 3].map(|given| {
        // Zero is a result that the host could not hold.
        let code = if given == 0 {
            random_ops::PROVIDER_FAILED
        } else {
            given
        };
        failure(
            RANDOM_STATUS_BASE + given as i32,
            random_ops::STATUS_DOMAIN,
            code,
        )
    });
    after(runtime, FAILURES, &failures.concat());
    after(
        runtime,
        IMPORTS,
        &format!("    {bytes}: orNone(0n, count => programRandom.bytes(count, allocate)),\n    {uuid}: orNone(0n, () => programRandom.uuid(allocate)),\n"),
    );
    before(
        runtime,
        STATE,
        "  const programRandom = createProgramRandom(options, encoder);\n",
    );
    runtime.push('\n');
    runtime.push_str(
        &RANDOM_RUNTIME
            .replace("__SEMAPRAX_RANDOM_MISSING__", random_ops::MISSING)
            .replace(
                "__SEMAPRAX_RANDOM_BUDGET__",
                &random_ops::MAX_BUDGET_BYTES.to_string(),
            )
            .replace(
                "__SEMAPRAX_RANDOM_CALL__",
                &random_ops::MAX_CALL_BYTES.to_string(),
            ),
    );
}

/// The page is the host of its program, so it samples its own clock.
pub(super) fn page(html: &str) -> String {
    let mut text = html.to_owned();
    replace(
        &mut text,
        " = await instantiate();\n",
        " = await instantiate(undefined, { clockMs: Date.now() });\n",
    );
    text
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
            "  const fileStatus = carrier => {\n    const path = read(decode(carrier));\n    if (programFiles.provider === undefined) return 6n;\n    return ++fileOperations >= 64 ? 4n : orNone(5n, programFiles.status)(path);\n  };\n",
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
