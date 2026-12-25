//! Import-inventory admission for legacy scalar Web packages.
//!
//! The generated browser loader links a fixed host object: without owned
//! exports it instantiates with `{ env: { ...imports.env, ...byteRuntime.imports } }`,
//! and with owned exports it also spreads `runtime.linkImports.env`
//! (`browser_runtime.js`, `instantiateBytes`). A legacy package whose module
//! imports anything outside the inventory of the selected branch cannot be
//! instantiated by its own loader, so `build_web` refuses it with SPX-W131
//! before it creates the output directory.
//!
//! The check reads import headers only; it is not a full module validation.
//! Signature compatibility is not checked because the loader supplies plain
//! JavaScript functions.

use wasmparser::{Parser, Payload, TypeRef};

use crate::diagnostic::Diagnostic;

/// Keys of `imports.env` followed by the keys of `byteImports`, in the order
/// the generated browser runtime declares them.
const LOADER_BASE_IMPORTS: [&str; 35] = [
    // imports.env
    "spx_add",
    "spx_sub",
    "spx_mul",
    "spx_div",
    "spx_rem",
    "spx_neg",
    "spx_contract_fail",
    // byteImports
    "spx_format_step_v1",
    "spx_collection_checked_v2",
    "spx_collection_drop_v2",
    "spx_bytes_copy",
    "spx_bytes_zeroed",
    "spx_bytes_set",
    "spx_bytes_set5",
    "spx_bytes_set1_or5",
    "spx_bytes_set1_or6_or48",
    "spx_bytes_get",
    "spx_bytes_drop",
    "spx_bytes_as_slice",
    "spx_string_slice_v2",
    "spx_string_find_v2",
    "spx_string_to_i64_v2",
    "spx_string_trim_v2",
    "spx_string_byte_at_v2",
    "spx_string_from_utf8_v1",
    "spx_string_from_str_v2",
    "spx_file_read_text_v2",
    "spx_string_concat_v1",
    "spx_string_from_char_v1",
    "spx_string_len_chars_v1",
    "spx_string_from_i64_v1",
    "spx_string_from_usize_v1",
    "spx_string_starts_with_v1",
    "spx_string_contains_v1",
    "spx_string_compare_v2",
];

const LOADER_MODULE: &str = "env";

/// Admit `bytes` for the legacy Web package only when every import is an
/// `env` function the generated loader supplies on the branch it will take.
///
/// `owned_branch` is true exactly when the package carries owned exports,
/// which is when the loader also links the owned-ABI imports. The result is
/// true when the package needs the runtime text of [`super::owned_vec_web::splice`].
pub(super) fn admit(bytes: &[u8], owned_branch: bool) -> Result<bool, Diagnostic> {
    let mut uses_owned_vec = false;
    for payload in Parser::new(0).parse_all(bytes) {
        let payload = payload.map_err(malformed)?;
        let Payload::ImportSection(section) = payload else {
            continue;
        };
        for import in section.into_imports() {
            let import = import.map_err(malformed)?;
            let owned_vec = super::owned_vec_web::IMPORT_NAMES.contains(&import.name)
                || super::owned_vec_web::OWNER_IMPORT_NAMES.contains(&import.name);
            uses_owned_vec |= owned_vec;
            let supplied = import.module == LOADER_MODULE
                && matches!(import.ty, TypeRef::Func(_))
                && (owned_vec
                    || super::owned_vec_web::BOX_IMPORT_NAMES.contains(&import.name)
                    || LOADER_BASE_IMPORTS.contains(&import.name)
                    || import.name == super::aggregate::text_output::WEB_IMPORT_NAME
                    || super::aggregate::web_input::is_import(import.name)
                    || (owned_branch && super::owned::IMPORT_NAMES.contains(&import.name)));
            if !supplied {
                return Err(unsupported(import.module, import.name, import.ty));
            }
        }
    }
    Ok(uses_owned_vec)
}

/// Whether `bytes`, which [`admit`] accepted, imports a `Box` of one scalar
/// and so needs the runtime text of [`super::owned_vec_web::splice_box`].
pub(super) fn uses_box(bytes: &[u8]) -> bool {
    imports_any(bytes, &super::owned_vec_web::BOX_IMPORT_NAMES)
}

/// The same for the text of [`super::owned_vec_web::splice_owners`].
pub(super) fn uses_owners(bytes: &[u8]) -> bool {
    imports_any(bytes, &super::owned_vec_web::OWNER_IMPORT_NAMES)
}

fn imports_any(bytes: &[u8], names: &[&str]) -> bool {
    Parser::new(0)
        .parse_all(bytes)
        .filter_map(Result::ok)
        .filter_map(|payload| match payload {
            Payload::ImportSection(section) => Some(section),
            _ => None,
        })
        .flat_map(|section| section.into_imports())
        .filter_map(Result::ok)
        .any(|import| names.contains(&import.name))
}

fn kind(ty: TypeRef) -> &'static str {
    match ty {
        TypeRef::Func(_) => "function",
        TypeRef::FuncExact(_) => "exact function",
        TypeRef::Table(_) => "table",
        TypeRef::Memory(_) => "memory",
        TypeRef::Global(_) => "global",
        TypeRef::Tag(_) => "tag",
    }
}

/// The source shape that needs an import the loader lacks, and its rewrite.
fn shape(name: &str) -> Option<(&'static str, &'static str)> {
    if name.starts_with("spx_box_") {
        Some((
            "a `Box<T>` that owns `Bytes` needs it",
            "keep the `Bytes` in a local, a parameter or a record field instead of a `Box<T>`; a `Box` of one scalar builds for the Web",
        ))
    } else if name == "spx_vec_record_push_v2" || name.starts_with("spx_iter_record_") {
        Some((
            "a vector of records with two `Bytes` fields and one scalar field needs it",
            "store the text in `string` fields; a `Vec` of such records builds for the Web",
        ))
    } else {
        None
    }
}

fn unsupported(module: &str, name: &str, ty: TypeRef) -> Diagnostic {
    let kind = kind(ty);
    if let Some((shape, rewrite)) = shape(name).filter(|_| module == LOADER_MODULE) {
        return Diagnostic::io(
            "SPX-W131",
            format!(
                "legacy scalar Web packages do not supply the required runtime import {module}.{name} ({kind}); {shape}"
            ),
        )
        .with_help(format!(
            "{rewrite}, or run the program with `semaprax run` or build a native target"
        ));
    }
    Diagnostic::io(
        "SPX-W131",
        format!(
            "legacy scalar Web packages do not supply the required runtime import {module}.{name} ({kind})"
        ),
    )
    .with_help(
        "the generated browser loader supplies only a fixed inventory of checked-arithmetic, byte and String-toolkit, collection-check, owned-ABI and Vec imports; imports outside it are refused on this route; run the program with `semaprax run` or build a native target instead",
    )
}

fn malformed(error: wasmparser::BinaryReaderError) -> Diagnostic {
    Diagnostic::io(
        "SPX-W100",
        format!("internal error: emitted Wasm import section is unreadable: {error}"),
    )
}

#[cfg(test)]
mod tests {
    use super::{admit, LOADER_BASE_IMPORTS};
    use std::collections::BTreeSet;
    use wasm_encoder::{EntityType, ImportSection, MemoryType, Module, TypeSection, ValType};

    /// Keys of the JavaScript object literal that starts at the unique
    /// `marker` line, read at the object's own four-space key indentation.
    fn object_keys(marker: &str) -> BTreeSet<String> {
        let runtime = super::super::browser_runtime();
        assert_eq!(runtime.matches(marker).count(), 1, "{marker}");
        let body = &runtime[runtime.find(marker).unwrap() + marker.len()..];
        let mut keys = BTreeSet::new();
        for line in body.lines() {
            if line.starts_with("  }") {
                break;
            }
            let Some(rest) = line.strip_prefix("    spx_") else {
                continue;
            };
            let end = rest
                .find(|character: char| {
                    !(character.is_ascii_lowercase()
                        || character.is_ascii_digit()
                        || character == '_')
                })
                .unwrap();
            if matches!(rest.as_bytes()[end], b':' | b'(') {
                assert!(keys.insert(format!("spx_{}", &rest[..end])), "{line}");
            }
        }
        keys
    }

    fn set(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn loader_inventory_matches_browser_runtime_object_keys() {
        let env = object_keys("export const imports = {");
        let bytes = object_keys("const byteImports = Object.freeze({");
        let owned = object_keys("const ownedImports = {");
        assert_eq!(env.len(), 7);
        assert_eq!(bytes.len(), 28);
        let mut base = env.clone();
        base.extend(bytes);
        assert_eq!(base, set(&LOADER_BASE_IMPORTS));
        assert_eq!(base.len(), LOADER_BASE_IMPORTS.len());
        assert_eq!(owned, set(&super::super::owned::IMPORT_NAMES));
    }

    fn module_with(imports: &[(&str, &str, bool)]) -> Vec<u8> {
        let mut types = TypeSection::new();
        types.ty().function([ValType::I64], [ValType::I64]);
        let mut section = ImportSection::new();
        for (module, name, function) in imports {
            let ty = if *function {
                EntityType::Function(0)
            } else {
                EntityType::Memory(MemoryType {
                    minimum: 1,
                    maximum: None,
                    memory64: false,
                    shared: false,
                    page_size_log2: None,
                })
            };
            section.import(module, name, ty);
        }
        let mut module = Module::new();
        module.section(&types);
        if !imports.is_empty() {
            module.section(&section);
        }
        module.finish()
    }

    fn refusal(bytes: &[u8], owned: bool) -> crate::diagnostic::Diagnostic {
        admit(bytes, owned).unwrap_err()
    }

    #[test]
    fn base_env_function_imports_are_admitted_on_both_branches() {
        let bytes = module_with(&[
            ("env", "spx_add", true),
            ("env", "spx_contract_fail", true),
            ("env", "spx_string_compare_v2", true),
        ]);
        admit(&bytes, false).unwrap();
        admit(&bytes, true).unwrap();
        admit(&module_with(&[]), false).unwrap();
    }

    #[test]
    fn box_import_is_refused_with_its_name_shape_and_rewrite() {
        let bytes = module_with(&[("env", "spx_add", true), ("env", "spx_box_new_v2", true)]);
        for owned in [false, true] {
            let error = refusal(&bytes, owned);
            assert_eq!(error.code, "SPX-W131");
            assert!(
                error
                    .message
                    .contains("env.spx_box_new_v2 (function); a `Box<T>` that owns `Bytes` needs it"),
                "{}",
                error.message
            );
            assert!(error.help.unwrap().contains("instead of a `Box<T>`"));
        }
    }

    #[test]
    fn scalar_box_imports_are_admitted_and_select_their_runtime() {
        let names = super::super::owned_vec_web::BOX_IMPORT_NAMES;
        let listed = names.map(|name| ("env", name, true));
        let bytes = module_with(&listed);
        for owned in [false, true] {
            assert!(!admit(&bytes, owned).unwrap());
        }
        assert!(super::uses_box(&bytes));
        assert!(!super::uses_box(&module_with(&[("env", "spx_add", true)])));
        let runtime = include_str!("browser_runtime.js");
        let spliced = super::super::owned_vec_web::splice_box(runtime);
        let both = super::super::owned_vec_web::splice_box(&super::super::owned_vec_web::splice(runtime));
        for text in [spliced, both] {
            for name in names {
                assert_eq!(text.matches(&format!("    {name}: ")).count(), 1, "{name}");
            }
            assert!(text.contains("\"semaprax.box.v1\", 1"));
        }
    }

    #[test]
    fn vec_imports_select_the_spliced_runtime() {
        for name in ["spx_vec_leaf_push_v1", "spx_vec_push", "spx_vec_sort_by_v1"] {
            assert!(admit(&module_with(&[("env", name, true)]), false).unwrap());
        }
        assert!(!admit(&module_with(&[("env", "spx_add", true)]), false).unwrap());
        let foreign = module_with(&[("host", "spx_vec_leaf_push_v1", true)]);
        assert_eq!(refusal(&foreign, false).code, "SPX-W131");
        for refused in ["spx_vec_record_push_v2", "spx_iter_record_into_v3"] {
            let bytes = module_with(&[("env", refused, true)]);
            assert_eq!(refusal(&bytes, false).code, "SPX-W131");
        }
    }

    #[test]
    fn owner_imports_select_both_runtime_texts() {
        let names = super::super::owned_vec_web::OWNER_IMPORT_NAMES;
        for name in names {
            let bytes = module_with(&[("env", name, true)]);
            assert!(admit(&bytes, false).unwrap());
            assert!(super::uses_owners(&bytes));
        }
        assert!(!super::uses_owners(&module_with(&[(
            "env",
            "spx_vec_push_v2",
            true
        )])));
        let runtime = super::super::owned_vec_web::splice(include_str!("browser_runtime.js"));
        let linked = super::super::owned_vec_web::splice_owners(&runtime);
        for name in names {
            let supplied = format!("    {name}: ");
            assert_eq!(linked.matches(&supplied).count(), 1, "{name}");
        }
    }

    #[test]
    fn owned_abi_imports_are_admitted_only_on_the_owned_branch() {
        let bytes = module_with(&[("env", "spx_owned_begin", true)]);
        let error = refusal(&bytes, false);
        assert_eq!(error.code, "SPX-W131");
        assert!(error.message.contains("env.spx_owned_begin"));
        admit(&bytes, true).unwrap();
    }

    #[test]
    fn foreign_module_and_non_function_imports_are_refused() {
        let foreign = refusal(&module_with(&[("host", "spx_add", true)]), true);
        assert_eq!(foreign.code, "SPX-W131");
        assert!(foreign.message.contains("host.spx_add (function)"));
        let memory = refusal(&module_with(&[("env", "spx_add", false)]), true);
        assert_eq!(memory.code, "SPX-W131");
        assert!(memory.message.contains("env.spx_add (memory)"));
    }

    #[test]
    fn first_unsupported_import_in_section_order_is_reported() {
        let bytes = module_with(&[
            ("env", "spx_box_get_v2", true),
            ("env", "spx_box_new_v2", true),
        ]);
        let error = refusal(&bytes, false);
        assert!(
            error.message.contains("env.spx_box_get_v2"),
            "{}",
            error.message
        );
        assert!(!error.message.contains("spx_box_new"));
    }

    #[test]
    fn unreadable_import_sections_are_internal_errors_not_admissions() {
        let bytes = module_with(&[("env", "spx_vec_with_capacity", true)]);
        // A section whose declared size runs past the end of the input.
        let truncated = &bytes[..bytes.len() - 3];
        assert_eq!(refusal(truncated, false).code, "SPX-W100");
        // A complete section whose import count promises more entries than
        // its bytes hold: the per-entry reader fails, not the payload.
        let valid = module_with(&[("env", "spx_add", true)]);
        let mut lying = valid.clone();
        let count = lying.len() - (1 + "env".len() + 1 + "spx_add".len() + 2) - 1;
        assert_eq!(lying[count], 1);
        lying[count] = 2;
        assert_eq!(refusal(&lying, false).code, "SPX-W100");
    }
}
