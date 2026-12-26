//! The hint for a `use` whose target module no listed source declares.
//!
//! The Workspace Semantic Graph reports `SPX-G172` "target module is missing
//! or equals the caller module" for an import it cannot resolve. Inside a
//! project the common cause is a new `.spx` file that was never added to
//! `sources` in `semaprax.toml`, and the graph cannot say so: it sees only the
//! listed files. This pass runs after a failed project build, re-reads the
//! importing file the diagnostic names, recovers the imported module from the
//! `use` at the diagnostic's span, and looks for an unlisted `.spx` file under
//! the project's source directories that declares that module. It only ever
//! adds `help` text; codes, messages, spans, and ordering are unchanged.
//!
//! Reading the project's own source directories for a hint grants nothing: the
//! scan is bounded, happens only after the build has already failed, and its
//! result is advisory text.

use std::collections::BTreeSet;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::ast::{ModuleUse, ModuleUseKind, Program};
use crate::diagnostic::Diagnostic;

const UNRESOLVED_USE_CODE: &str = "SPX-G172";
const UNRESOLVED_USE_MESSAGE: &str = "target module is missing or equals the caller module";
const MAX_HINT_FILE_BYTES: u64 = 1024 * 1024;
const MAX_SCANNED_FILES: usize = 512;
const MAX_DIRECTORY_ENTRIES: usize = MAX_SCANNED_FILES;
const MAX_SCAN_BYTES: usize = 4 * 1024 * 1024;

pub(super) fn hint_unlisted_module(
    errors: Vec<Diagnostic>,
    root: &Path,
    declared_sources: &[String],
) -> Vec<Diagnostic> {
    errors
        .into_iter()
        .map(|diagnostic| {
            if diagnostic.code != UNRESOLVED_USE_CODE
                || diagnostic.message != UNRESOLVED_USE_MESSAGE
                || diagnostic.help.is_some()
            {
                return diagnostic;
            }
            match unresolved_use_help(&diagnostic, root, declared_sources) {
                Some(help) => diagnostic.with_help(help),
                None => diagnostic,
            }
        })
        .collect()
}

/// A source without its header is parsed under its file name, so the graph only
/// says that it is not canonical. Name the missing line instead of `fmt`.
fn hint_missing_header(errors: Vec<Diagnostic>, root: &Path) -> Vec<Diagnostic> {
    errors
        .into_iter()
        .map(|diagnostic| {
            let missing = (diagnostic.code == "SPX-G170")
                .then(|| {
                    let path = diagnostic
                        .message
                        .strip_prefix("workspace semantic source `")?
                        .strip_suffix("` is not canonical")?;
                    crate::missing_module_header(&read_bounded(&root.join(path))?, path)
                })
                .flatten();
            match missing {
                Some(_) => diagnostic.with_help(
                    "a project source starts with `module dotted.name;`, the name under \
                     which `semaprax.toml` and other modules know it",
                ),
                None => diagnostic,
            }
        })
        .collect()
}

/// A source that prints and leaves the output effect out is not canonical:
/// the parser writes `permit` and `uses` (`parser::implied_output`), and a
/// Project admits the written form only. The graph says no more than "not
/// canonical"; name the lines that `fmt` writes, as `SPX-E102` named them.
fn hint_undeclared_output(errors: Vec<Diagnostic>, root: &Path) -> Vec<Diagnostic> {
    errors
        .into_iter()
        .map(|diagnostic| {
            let help = (diagnostic.code == "SPX-G170")
                .then(|| {
                    let path = diagnostic
                        .message
                        .strip_prefix("workspace semantic source `")?
                        .strip_suffix("` is not canonical")?;
                    undeclared_output(&read_bounded(&root.join(path))?, path)
                })
                .flatten();
            match help {
                Some(help) => diagnostic.with_help(help),
                None => diagnostic,
            }
        })
        .collect()
}

/// The help for a source whose text lacks an output effect that its parsed
/// functions carry. The text of a function is searched for the effect name,
/// which is advisory: codes, messages and the refusal itself are unchanged.
fn undeclared_output(source: &str, path: &str) -> Option<String> {
    let program = crate::parse(source, Path::new(path)).ok()?;
    let mut written = Vec::new();
    let output = [
        crate::host_io_ops::STDOUT_WRITE_EFFECT,
        crate::command_io_ops::STDERR_WRITE_EFFECT,
    ];
    // The parser writes every other effect only where the module permits it.
    let others = program.permits.iter().map(String::as_str);
    let others = others.filter(|effect| !output.contains(effect));
    let mut subject = "writes output without declaring the effect";
    for effect in output.into_iter().chain(others) {
        let declared = |text: &str| text.contains(effect);
        let functions = (program.functions.iter())
            .filter(|function| function.effects.iter().any(|item| item == effect))
            .filter(|function| {
                let span = function.span;
                !source.get(span.start..span.end).is_some_and(declared)
            })
            .map(|function| format!("`{}`", function.name))
            .take(4)
            .collect::<Vec<_>>();
        if !functions.is_empty() && !output.contains(&effect) {
            subject = "leaves out the `uses` line of an effect";
        }
        let carried = (program.functions.iter())
            .any(|function| function.effects.iter().any(|item| item == effect));
        let permitted =
            (source.lines()).any(|line| line.trim_start().starts_with("permit") && declared(line));
        let permit = format!("`permit {{ {effect} }}` at module level");
        let uses = format!(
            "`uses {{ {effect} }}` between the signature and `{{` of {}",
            functions.join(", ")
        );
        match (carried && !permitted, functions.is_empty()) {
            (false, true) => {}
            (true, true) => written.push(permit),
            (false, false) => written.push(uses),
            (true, false) => written.push(format!("{permit} and {uses}")),
        }
    }
    (!written.is_empty()).then(|| {
        format!(
            "`{path}` {subject}, and a Project admits only \
             the written form: run `semaprax fmt <project-directory-or-manifest>`, which adds \
             {}; then retry",
            written.join(", and ")
        )
    })
}

/// `SPX-E101` raised on an imported function: the module that imports it is
/// verified with the import's signature, so the row names the import as if
/// the module declared it, at the position the function has in its own file.
/// Where another row of the same file already names the `permit` line, this
/// one repeats it and is dropped; otherwise it is told as what it is, at the
/// `use` line. The code and the help are unchanged.
fn settle_imported_permit(errors: Vec<Diagnostic>, root: &Path) -> Vec<Diagnostic> {
    let imported = |row: &Diagnostic| -> Option<(String, ModuleUse)> {
        let rest = (row.code == "SPX-E101")
            .then(|| row.message.strip_prefix("function `"))
            .flatten()?;
        let (name, rest) = rest.split_once("` uses `")?;
        let (effect, _) = rest.split_once("` but module `")?;
        let path = row.path.as_deref()?;
        let program = crate::parse(&read_bounded(&root.join(path))?, Path::new(path)).ok()?;
        if program
            .functions
            .iter()
            .any(|function| function.name == name)
        {
            return None;
        }
        let import = (program.module_uses.iter())
            .find(|item| item.kind == ModuleUseKind::Function && item.alias == name)?;
        Some((effect.to_owned(), import.clone()))
    };
    let found: Vec<Option<(String, ModuleUse)>> = errors.iter().map(imported).collect();
    let covered = |at: usize, effect: &str| {
        let quoted = format!("`{effect}`");
        errors.iter().enumerate().any(|(other, row)| {
            other != at
                && found[other].is_none()
                && row.path == errors[at].path
                && row.message.contains(&quoted)
                && match row.code {
                    "SPX-E101" => true,
                    "SPX-E102" => {
                        (row.help.as_deref()).is_some_and(|help| help.contains("`permit {"))
                    }
                    _ => false,
                }
        })
    };
    let keep: Vec<bool> = (0..errors.len())
        .map(|at| !matches!(&found[at], Some((effect, _)) if covered(at, effect)))
        .collect();
    (errors.into_iter().zip(found).zip(keep))
        .filter(|(_, keep)| *keep)
        .map(|((mut row, found), _)| {
            if let Some((effect, import)) = found {
                let module = (row.message.rsplit_once("` but module `"))
                    .and_then(|(_, rest)| rest.strip_suffix("` does not permit it"))
                    .map(str::to_owned);
                if let Some(module) = module {
                    row.message = format!(
                        "module `{module}` imports `{}` from `{}`, which uses `{effect}`, but does not permit it",
                        import.alias, import.target_module
                    )
                    .into();
                    row.span = Some(import.span);
                }
            }
            row
        })
        .collect()
}

fn unresolved_use_help(
    diagnostic: &Diagnostic,
    root: &Path,
    declared_sources: &[String],
) -> Option<String> {
    let importer = diagnostic.path.as_deref()?;
    let span = diagnostic.span?;
    let source = read_bounded(&root.join(importer))?;
    let program = crate::parse(&source, Path::new(importer)).ok()?;
    let module_use = program
        .module_uses
        .iter()
        .find(|module_use| module_use.span == span)?;
    let name = module_use.target_module.as_str();
    let target = if name.len() > 128 {
        let mut end = 128;
        while !name.is_char_boundary(end) {
            end -= 1;
        }
        format!("{}…", &name[..end])
    } else {
        name.to_owned()
    };
    if name == program.module {
        return Some(format!(
            "module `{target}` imports from itself; import from the module that declares the target"
        ));
    }
    let declaring = unlisted_provider(root, declared_sources, module_use);
    Some(match declaring {
        Some(Provider::Unique(file)) => format!(
            "`{file}` declares module `{target}` but is not listed under `sources` in semaprax.toml; add it there"
        ),
        Some(Provider::Broken(file, code, line, column)) => format!(
            "unlisted `{file}` names module `{target}` but fails to parse ({code} at {line}:{column}). Fix that error before changing `sources`"
        ),
        Some(Provider::Mismatch(file)) => format!(
            "unlisted `{file}` declares module `{target}` but lacks a unique declaration with the requested explicit @id and kind. Check the provider before changing `sources`"
        ),
        Some(Provider::Ambiguous(first, second)) => format!(
            "multiple unlisted files name module `{target}`, including `{first}` and `{second}`. Resolve the duplicate providers before changing `sources`"
        ),
        None => format!(
            "the bounded search for unlisted providers of module `{target}` was incomplete. Check its declaration and `sources` in semaprax.toml"
        ),
        Some(Provider::Absent) => format!(
            "no file listed under `sources` in semaprax.toml declares module `{target}`; \
             declare it in a listed `.spx` file or add that file to `sources`"
        ),
    })
}

enum Provider {
    Absent,
    Unique(String),
    Broken(String, &'static str, usize, usize),
    Mismatch(String),
    Ambiguous(String, String),
}

fn declares_import(program: &Program, requested: &ModuleUse) -> bool {
    let matches = |id: &str, explicit: bool| explicit && id == requested.persistent_id;
    match requested.kind {
        ModuleUseKind::Function => {
            program
                .functions
                .iter()
                .filter(|item| matches(&item.stable_id, item.explicit_id))
                .count()
                == 1
        }
        ModuleUseKind::Type => {
            program
                .types
                .iter()
                .filter(|item| matches(&item.stable_id, item.explicit_id))
                .count()
                == 1
        }
        ModuleUseKind::Protocol => {
            program
                .protocols
                .iter()
                .filter(|item| matches(&item.stable_id, item.explicit_id))
                .count()
                == 1
        }
    }
}

/// Never act on a directory's enumeration order or a partial inventory.
/// Only inspect siblings of listed sources and retain portable paths.
fn unlisted_provider(
    root: &Path,
    declared_sources: &[String],
    requested: &ModuleUse,
) -> Option<Provider> {
    let listed = declared_sources
        .iter()
        .map(|source| normalize(Path::new(source)))
        .collect::<BTreeSet<_>>();
    let directories = declared_sources
        .iter()
        .map(|source| {
            Path::new(source)
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_default()
        })
        .collect::<BTreeSet<PathBuf>>();
    let mut entries_left = MAX_DIRECTORY_ENTRIES;
    let mut candidates = BTreeSet::new();
    for directory in directories {
        let mut parent = root.to_path_buf();
        for component in directory.components() {
            parent.push(component);
            if !std::fs::symlink_metadata(&parent).ok()?.is_dir() {
                return None;
            }
        }
        for entry in std::fs::read_dir(root.join(&directory)).ok()? {
            entries_left = entries_left.checked_sub(1)?;
            let name = entry.ok()?.file_name();
            if !Path::new(&name).extension().is_some_and(|ext| ext == "spx") {
                continue;
            }
            let relative = normalize(&directory.join(&name));
            if !listed.contains(&relative)
                && !relative.bytes().any(|b| b.is_ascii_uppercase())
                && crate::workspace::evidence_path_is_valid(&relative)
            {
                candidates.insert(relative);
            }
        }
    }
    let mut bytes_left = MAX_SCAN_BYTES;
    let mut found = Provider::Absent;
    for file in candidates {
        let source = read_limited(
            &root.join(&file),
            MAX_HINT_FILE_BYTES.min(bytes_left as u64),
        )?;
        bytes_left = bytes_left.checked_sub(source.len())?;
        let candidate = match crate::parse(&source, Path::new(&file)) {
            Ok(program) if program.module != requested.target_module => continue,
            Ok(program) if declares_import(&program, requested) => Provider::Unique(file.clone()),
            Ok(_) => Provider::Mismatch(file.clone()),
            Err(error) => {
                if declared_module(&source)? != requested.target_module {
                    continue;
                }
                let span = error.span?;
                Provider::Broken(file.clone(), error.code, span.line, span.column)
            }
        };
        match found {
            Provider::Absent => found = candidate,
            Provider::Unique(first) | Provider::Mismatch(first) | Provider::Broken(first, ..) => {
                return Some(Provider::Ambiguous(first, file));
            }
            Provider::Ambiguous(..) => unreachable!(),
        }
    }
    Some(found)
}

/// `unknown function `name`` inside a project, where another listed module
/// declares `name` under an explicit `@id`: prefer that exact project match
/// over a generic or standard-library suggestion, so the agent does not
/// have to search the project for the declaring module and its identity.
pub(super) fn hint_importable_function(
    errors: Vec<Diagnostic>,
    root: &Path,
    declared_sources: &[String],
) -> Vec<Diagnostic> {
    let mut declarations: Option<Vec<Declared>> = None;
    hint_missing_header(hint_undeclared_output(settle_imported_permit(errors, root), root), root)
        .into_iter()
        .map(|diagnostic| {
            let Some(name) = unknown_function_name(&diagnostic) else {
                return diagnostic;
            };
            let declarations =
                declarations.get_or_insert_with(|| declared_functions(root, declared_sources));
            let importer = diagnostic
                .path
                .as_deref()
                .and_then(|path| read_bounded(&root.join(path)))
                .and_then(|source| declared_module(&source).map(str::to_owned));
            let mut matches = declarations.iter().filter(|(module, function, _, _)| {
                function == name && Some(module) != importer.as_ref()
            });
            match (matches.next(), matches.next()) {
                (Some((module, _, id, signature)), None) => {
                    let help = format!(
                        "`{name}` is declared in module `{module}`; import it directly after the \
                         `module` line: `use function @id(\"{id}\") from {module} as {name};`\n    \
                         function {signature}"
                    );
                    diagnostic.with_help(help)
                }
                // Keep a concrete unique library route when project providers
                // tie. Replace a generic or speculative fallback with owners.
                (Some(first), Some(second)) if !crate::source_verify::has_unique_library_function(name) => {
                    let mut owners = BTreeSet::new();
                    let mut total = 0;
                    for (module, _, id, _) in [first, second].into_iter().chain(matches) {
                        total += 1;
                        if module.len() + id.len() <= 160 {
                            owners.insert((module, id));
                            if owners.len() > 4 {
                                owners.pop_last();
                            }
                        }
                    }
                    let mut help = format!("{total} matching project declarations. Choose a module and stable ID before importing");
                    for (module, id) in owners {
                        help.push_str(&format!(". `{id}` in `{module}`"));
                    }
                    diagnostic.with_help(help)
                }
                (None, _) => near_project_function(diagnostic, declarations, importer.as_ref()),
                _ => diagnostic,
            }
        })
        .collect()
}

/// `(module, function name, stable id, signature)` of one project function.
type Declared = (String, String, String, String);

/// No module declares the unknown name and the verifier found nothing near
/// it in the importing module or the standard library: suggest the one
/// project function whose name ranks nearest, with its import and signature.
fn near_project_function(
    diagnostic: Diagnostic,
    declarations: &[Declared],
    importer: Option<&String>,
) -> Diagnostic {
    let generic = diagnostic
        .help
        .as_deref()
        .is_some_and(|help| help.starts_with("declare `"));
    let Some(name) = unknown_function_name(&diagnostic).filter(|_| generic) else {
        return diagnostic;
    };
    let others = || {
        declarations
            .iter()
            .filter(|(module, _, _, _)| Some(module) != importer)
    };
    let crate::name_suggestions::Nearest::Unique(candidate) =
        crate::name_suggestions::nearest(name, others().map(|(_, function, _, _)| function))
    else {
        return diagnostic;
    };
    let Some((module, _, id, signature)) =
        others().find(|(_, function, _, _)| *function == candidate)
    else {
        return diagnostic;
    };
    let help = format!(
        "did you mean `{candidate}` in module `{module}`? Import it directly after the `module` \
         line: `use function @id(\"{id}\") from {module} as {candidate};`\n    function {signature}"
    );
    diagnostic.with_help(help)
}

pub(super) fn unknown_function_name(diagnostic: &Diagnostic) -> Option<&str> {
    if diagnostic.code != "SPX-T203" {
        return None;
    }
    let name = diagnostic
        .message
        .strip_prefix("unknown function `")?
        .strip_suffix('`')?;
    Some(name)
}

/// One [`Declared`] row for every explicitly identified
/// function in the listed sources, bounded like the unlisted-module scan.
fn declared_functions(root: &Path, declared_sources: &[String]) -> Vec<Declared> {
    declared_sources
        .iter()
        .take(MAX_SCANNED_FILES)
        .filter_map(|source| {
            let text = read_bounded(&root.join(source))?;
            crate::parse(&text, Path::new(source)).ok()
        })
        .flat_map(|program| {
            program
                .functions
                .iter()
                .filter(|function| function.explicit_id)
                .map(|function| {
                    (
                        program.module.clone(),
                        function.name.clone(),
                        function.stable_id.clone(),
                        crate::typed_holes::signature(function),
                    )
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The module a source file declares: its first line that is neither blank nor a
/// `//` comment must be `module <name>;`.
pub(super) fn declared_module(source: &str) -> Option<&str> {
    let header = source
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with("//"))?;
    let name = header.strip_prefix("module ")?.strip_suffix(';')?.trim();
    (!name.is_empty()
        && name.split('.').all(|segment| {
            !segment.is_empty() && segment.chars().all(|c| c.is_alphanumeric() || c == '_')
        }))
    .then_some(name)
}

fn normalize(path: &Path) -> String {
    path.components()
        .filter(|component| !matches!(component, std::path::Component::CurDir))
        .map(|component| component.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

pub(super) fn read_bounded(path: &Path) -> Option<String> {
    read_limited(path, MAX_HINT_FILE_BYTES)
}

fn read_limited(path: &Path, limit: u64) -> Option<String> {
    let metadata = std::fs::symlink_metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > limit {
        return None;
    }
    let mut source = String::new();
    std::fs::File::open(path)
        .ok()?
        .take(limit + 1)
        .read_to_string(&mut source)
        .ok()?;
    (source.len() as u64 <= limit).then_some(source)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_project_import_outranks_catalog_but_ambiguity_preserves_it() {
        let root = std::env::temp_dir().join(format!(
            "semaprax-project-import-hint-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let source = "module app; @id(\"app.main\") fn main() -> i64 { divide(4, 2) }";
        std::fs::write(root.join("app.spx"), source).unwrap();
        let program = crate::parse(source, Path::new("app.spx")).unwrap();
        let diagnostic = crate::verify::verify(&program)
            .into_iter()
            .find(|item| item.code == "SPX-T203")
            .unwrap();
        assert!(diagnostic
            .help
            .as_deref()
            .unwrap()
            .contains("std.int.decimal"));
        let declared = vec!["app.spx".to_owned(), "provider.spx".to_owned()];
        let missing = hint_importable_function(vec![diagnostic.clone()], &root, &declared);
        assert_eq!(missing[0].help, diagnostic.help);
        std::fs::write(
            root.join("provider.spx"),
            "module provider; @id(\"provider.divide\") fn divide(a: i64, b: i64) -> i64 { a / b }",
        )
        .unwrap();
        let exact = hint_importable_function(vec![diagnostic.clone()], &root, &declared);
        assert_eq!(exact[0].code, diagnostic.code);
        assert_eq!(exact[0].message, diagnostic.message);
        assert_eq!(exact[0].span, diagnostic.span);
        assert_eq!(exact[0].path, diagnostic.path);
        assert!(exact[0]
            .help
            .as_deref()
            .unwrap()
            .contains("use function @id(\"provider.divide\") from provider as divide;"));
        std::fs::write(
            root.join("other.spx"),
            "module other; @id(\"other.divide\") fn divide(a: i64, b: i64) -> i64 { a / b }",
        )
        .unwrap();
        let ambiguous = hint_importable_function(
            vec![diagnostic.clone()],
            &root,
            &[declared, vec!["other.spx".to_owned()]].concat(),
        );
        assert_eq!(ambiguous[0].help, diagnostic.help);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// A module that prints without the declaration is "not canonical" for
    /// the graph; the help names what `fmt` writes (#3029).
    #[test]
    fn a_source_that_prints_undeclared_is_told_the_lines_that_fmt_writes() {
        let root =
            std::env::temp_dir().join(format!("semaprax-output-hint-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("src")).unwrap();
        let refusal = |file: &str| {
            Diagnostic::io(
                "SPX-G170",
                format!("workspace semantic source `{file}` is not canonical"),
            )
            .with_help("Run `semaprax fmt`.")
        };
        std::fs::write(
            root.join("src/core.spx"),
            "module demo.core;\n\n@id(\"demo.score\")\nfn score(limit: i64) -> i64\n{\n    println(\"x\");\n    limit\n}\n",
        )
        .unwrap();
        std::fs::write(
            root.join("src/spaced.spx"),
            "module demo.spaced;\n\npermit { process.stdout.write }\n\n@id(\"demo.say\")\nfn say() -> i64\n    uses { process.stdout.write }\n{\n    println(\"x\");\n    1   +   1\n}\n",
        )
        .unwrap();
        let hinted = hint_undeclared_output(
            vec![refusal("src/core.spx"), refusal("src/spaced.spx")],
            &root,
        );
        assert_eq!(
            hinted[0].help.as_deref(),
            Some("`src/core.spx` writes output without declaring the effect, and a Project admits only the written form: run `semaprax fmt <project-directory-or-manifest>`, which adds `permit { process.stdout.write }` at module level and `uses { process.stdout.write }` between the signature and `{` of `score`; then retry")
        );
        // A source that declares its output keeps the general help.
        assert_eq!(hinted[1].help.as_deref(), Some("Run `semaprax fmt`."));
        // The effect written in `uses` alone: `fmt` adds the permit.
        std::fs::write(
            root.join("src/half.spx"),
            "module demo.half;\n\n@id(\"demo.say\")\nfn say() -> i64\n    uses { process.stderr.write }\n{\n    eprintln(\"x\");\n    1\n}\n",
        )
        .unwrap();
        let hinted = hint_undeclared_output(vec![refusal("src/half.spx")], &root);
        assert_eq!(
            hinted[0].help.as_deref(),
            Some("`src/half.spx` writes output without declaring the effect, and a Project admits only the written form: run `semaprax fmt <project-directory-or-manifest>`, which adds `permit { process.stderr.write }` at module level; then retry")
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A module that calls an imported printing function is told both lines
    /// once, by `SPX-E102`; the `SPX-E101` raised on the import itself named
    /// the import as the module's own function, at a position of the other
    /// file.
    #[test]
    fn an_imported_function_is_not_refused_as_the_modules_own() {
        let root =
            std::env::temp_dir().join(format!("semaprax-import-permit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("src")).unwrap();
        let app = "module demo.app;\nuse function @id(\"demo.score\") from demo.core as score;\n\n@id(\"demo.app.main\")\nfn main() -> i64\n{\n    score(4)\n}\n";
        std::fs::write(root.join("src/app.spx"), app).unwrap();
        let span = crate::ast::Span {
            start: 77,
            end: 81,
            line: 6,
            column: 1,
        };
        let own = Diagnostic::error(
            "SPX-E102",
            "call to `score` requires effect `process.stdout.write`; add it to `main`",
            span,
        )
        .at_path("src/app.spx")
        .with_help("add `uses { process.stdout.write }` on its own line between the signature and `{`, and add `permit { process.stdout.write }` at module level, below the `module` line");
        let import = Diagnostic::error(
            "SPX-E101",
            "function `score` uses `process.stdout.write` but module `demo.app` does not permit it",
            span,
        )
        .at_path("src/app.spx")
        .with_help(
            "add `permit { process.stdout.write }` at module level, below the `module` line",
        );
        let settled = settle_imported_permit(vec![own.clone(), import.clone()], &root);
        assert_eq!(settled.len(), 1);
        assert_eq!(settled[0].code, "SPX-E102");
        // Alone, it names the import and its module, at the `use` line.
        let settled = settle_imported_permit(vec![import.clone()], &root);
        assert_eq!(
            settled[0].message,
            "module `demo.app` imports `score` from `demo.core`, which uses `process.stdout.write`, but does not permit it"
        );
        assert_eq!(settled[0].span.map(|span| span.line), Some(2));
        assert_eq!(settled[0].help, import.help);
        // A function that the module declares keeps its row.
        let mut declared = import.clone();
        declared.message = declared.message.replace("`score`", "`main`").into();
        let settled = settle_imported_permit(vec![own, declared.clone()], &root);
        assert_eq!(settled.len(), 2);
        assert_eq!(settled[1].message, declared.message);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn module_header_scan_accepts_comments_and_rejects_other_shapes() {
        assert_eq!(declared_module("module app.util;\n"), Some("app.util"));
        assert_eq!(
            declared_module("// leading comment\n\n  module app.util;  \nfn x() {}\n"),
            Some("app.util")
        );
        assert_eq!(declared_module("modules app.util;\n"), None);
        assert_eq!(declared_module("module app..util;\n"), None);
        assert_eq!(declared_module("module ;\n"), None);
        assert_eq!(
            declared_module("fn main() -> i64 { 0 }\nmodule app;\n"),
            None
        );
        assert_eq!(declared_module(""), None);
    }

    #[test]
    fn only_the_unresolved_use_diagnostic_without_help_is_considered() {
        let root =
            std::env::temp_dir().join(format!("semaprax-source-hint-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(
            root.join("src/app.spx"),
            "module app.main;\nuse function @id(\"app.util.double\") from app.util as double;\n\n@id(\"app.main.main\")\nfn main() -> i64\n{\n    double(21)\n}\n",
        )
        .unwrap();
        std::fs::write(
            root.join("src/util.spx"),
            "module app.util;\n\n@id(\"app.util.double\")\nfn double(value: i64) -> i64\n{\n    value * 2\n}\n",
        )
        .unwrap();
        let program = crate::parse(
            &std::fs::read_to_string(root.join("src/app.spx")).unwrap(),
            Path::new("src/app.spx"),
        )
        .unwrap();
        let span = program.module_uses[0].span;
        let unresolved = Diagnostic::error(UNRESOLVED_USE_CODE, UNRESOLVED_USE_MESSAGE, span)
            .at_path("src/app.spx");
        let declared = vec!["src/app.spx".to_owned()];

        let hinted = hint_unlisted_module(
            vec![
                unresolved.clone(),
                Diagnostic::io(UNRESOLVED_USE_CODE, "another G172 message"),
                unresolved.clone().with_help("already explained"),
            ],
            &root,
            &declared,
        );
        assert_eq!(
            hinted[0].help.as_deref(),
            Some("`src/util.spx` declares module `app.util` but is not listed under `sources` in semaprax.toml; add it there")
        );
        assert_eq!(hinted[1].help, None);
        assert_eq!(hinted[2].help.as_deref(), Some("already explained"));

        std::fs::remove_file(root.join("src/util.spx")).unwrap();
        let hinted = hint_unlisted_module(vec![unresolved.clone()], &root, &declared);
        assert_eq!(
            hinted[0].help.as_deref(),
            Some("no file listed under `sources` in semaprax.toml declares module `app.util`; declare it in a listed `.spx` file or add that file to `sources`")
        );

        // A listed file that declares the module is not reported as unlisted:
        // the graph then owns the diagnosis and the generic hint stands.
        std::fs::write(root.join("src/util.spx"), "module app.util;\n").unwrap();
        let hinted = hint_unlisted_module(
            vec![unresolved],
            &root,
            &["src/app.spx".to_owned(), "src/util.spx".to_owned()],
        );
        assert!(hinted[0]
            .help
            .as_deref()
            .unwrap()
            .starts_with("no file listed under `sources`"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
