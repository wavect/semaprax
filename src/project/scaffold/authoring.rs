//! Capsule v8 updates documentation only. Capsule v9 also makes the calculator
//! test call the project's own function and adds `.gitignore`. Earlier
//! derivations remain byte-identical.
use super::*;

pub(super) const DIGEST_DOMAIN_V8: &[u8] = b"semaprax.project-scaffold.digest.v8\0";
pub(super) const DIGEST_DOMAIN: &[u8] = b"semaprax.project-scaffold.digest.v9\0";

/// The build outputs the generated guides name.
const GITIGNORE: &str = "/app\n/dist/\n/web/\n";

const fn with_ignore<const N: usize, const M: usize>(base: [&'static str; N]) -> [&'static str; M] {
    let mut paths = [".gitignore"; M];
    let mut index = 0;
    while index < N {
        paths[index] = base[index];
        index += 1;
    }
    paths
}

macro_rules! current_inventory {
    ($base:ident) => {{
        const PATHS: [&str; $base.len() + 1] = with_ignore($base);
        &PATHS
    }};
}

/// The v9 inventory of one template: its table inventory and `.gitignore`.
pub(super) fn inventory(template: &str) -> &'static [&'static str] {
    match template {
        PROJECT_SCAFFOLD_TEMPLATE_LIBRARY => current_inventory!(PROJECT_SCAFFOLD_LIBRARY_INVENTORY),
        PROJECT_SCAFFOLD_TEMPLATE_SERVICE => current_inventory!(PROJECT_SCAFFOLD_SERVICE_INVENTORY),
        PROJECT_SCAFFOLD_TEMPLATE_STDIN_STREAM_TEXT => {
            current_inventory!(PROJECT_SCAFFOLD_STDIN_STREAM_TEXT_INVENTORY)
        }
        PROJECT_SCAFFOLD_TEMPLATE_STDIN_STREAM_DATA => {
            current_inventory!(PROJECT_SCAFFOLD_STDIN_STREAM_DATA_INVENTORY)
        }
        collection_records::TEMPLATE => {
            current_inventory!(PROJECT_SCAFFOLD_STDIN_STREAM_COLLECTION_RECORD_INVENTORY)
        }
        PROJECT_SCAFFOLD_TEMPLATE_SOURCE_COMMAND_FILE_TEXT => {
            current_inventory!(PROJECT_SCAFFOLD_SOURCE_COMMAND_FILE_TEXT_INVENTORY)
        }
        _ => current_inventory!(PROJECT_SCAFFOLD_TABLES_INVENTORY),
    }
}

pub(super) fn derive(
    name: &str,
    template: &str,
    layout: ScaffoldLayout,
) -> Result<ProjectScaffoldV1, Vec<Diagnostic>> {
    let mut artifact =
        derive_project_scaffold_v1_with_layout(name, template, ScaffoldLayout::Tables)?;
    let guide = artifact
        .files
        .iter_mut()
        .find(|file| file.path == "AGENTS.md")
        .expect("every scaffold has an agent guide");
    let mut current = guide.utf8()
        .replace("Before writing source, list\nthe language topics with `semaprax help language topics` and read only the one\nyou need with `semaprax help language <topic>`.",
                 "Start with `semaprax help language author:routes`, then select the route for\nyour project's profile and target. `semaprax help language topics` lists exact\nsections; `semaprax help library <module|name|stable-id>` gives dependency and\nprofile prerequisites. Read one bounded card before requesting the full reference.")
        .replace("A function body is statements followed by exactly one tail expression. There",
                 "A function body ends with a value expression or an admitted terminal return. There")
        .replace("is no `return`, `break`, range `for`, `else if`, cast, tuple, or unit value.",
                 "is no range `for`, cast, tuple, or unit value. For the admitted statement-tail\n  `return`, `break`, and `continue` profile, read `semaprax help language author:lexical-exits`.")
        .replace("is no `return`, `break`, range `for`, cast, tuple, or unit value.",
                 "is no range `for`, cast, tuple, or unit value. For the admitted statement-tail\n  `return`, `break`, and `continue` profile, read `semaprax help language author:lexical-exits`.")
        .replace("- `if` always has `else`; a `while` body ends with the bool that decides\n  whether to loop again.",
                 "- Value `if` requires `else`; statement `if` permits an omitted `else` and `else if`.\n  A `while` condition decides whether to loop; its body ends with a tail expression.");
    if layout == ScaffoldLayout::Current {
        current = current
            .replace("- A function body ends with a value expression or an admitted terminal return. There\n  is no range `for`, cast, tuple, or unit value. For the admitted statement-tail\n  `return`, `break`, and `continue` profile, read `semaprax help language author:lexical-exits`.",
                     "- A function body ends with a value expression or an admitted terminal return;\n  `fn log(n: i64) { ... }` declares no result. There is no tuple or unit value.\n  For the admitted statement-tail `return`, `break`, and `continue` profile,\n  read `semaprax help language author:lexical-exits`.\n- Short spellings work and `semaprax fmt` prints the explicit form: `for i in a..b`\n  and `a..=b`, `x += 1`, `n as f64`, `\"a\" + \"b\"`, `Some(v)`, `Ok(v)`, `[1, 2]`,\n  `v[i]` and `const`. Each keeps the profile rules of its explicit form.")
            .replace("A `while` condition decides whether to loop; its body ends with a tail expression.",
                     "A `while` condition decides whether to loop; a `while` or `for` body may\n  end without a value.");
    }
    guide.bytes = current.into_bytes();
    guide.sha256 = ordinary_sha256(&guide.bytes);
    if layout == ScaffoldLayout::Current {
        if artifact.template == PROJECT_SCAFFOLD_TEMPLATE_CALCULATOR {
            call_project_add(&mut artifact);
        }
        artifact.files.push(ProjectScaffoldFileV1 {
            path: ".gitignore",
            sha256: ordinary_sha256(GITIGNORE.as_bytes()),
            bytes: GITIGNORE.as_bytes().to_vec(),
        });
        validate_rendered_project(artifact.template, &artifact.files)?;
    }
    artifact.layout = layout;
    artifact.schema = layout.schema();
    artifact.digest = artifact_digest(
        artifact.template,
        artifact.layout,
        &render_descriptor_without_digest(&artifact),
    );
    if artifact.canonical_bytes().len() > MAX_PROJECT_SCAFFOLD_DESCRIPTOR_BYTES {
        return Err(capacity(
            "project scaffold descriptor exceeds its exact byte limit",
        ));
    }
    Ok(artifact)
}

/// The calculator test compared two literals, so breaking `add` passed it.
fn call_project_add(artifact: &mut ProjectScaffoldV1) {
    let module = artifact.project_name.replace('-', "_");
    let name = &artifact.project_name;
    let tests = artifact
        .files
        .iter_mut()
        .find(|file| file.path == "src/tests.spx")
        .expect("the calculator scaffold has a test module");
    let header = format!("module {module}.tests;\n");
    let called = tests
        .utf8()
        .replace(
            &header,
            &format!("{header}use function @id(\"{name}.add\") from {module}.core as add;\n"),
        )
        .replace("19 + 23 == 42", "add(19, 23) == 42");
    tests.bytes = called.into_bytes();
    tests.sha256 = ordinary_sha256(&tests.bytes);
}
