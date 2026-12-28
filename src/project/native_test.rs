//! Explicit native execution artifacts for the declared test module of a library
//! or source-command Project. The ordinary Project interpreter remains
//! unavailable for source commands: this module never supplies argv or file-read
//! authority to it.

use std::path::Path;

use crate::diagnostic::Diagnostic;

use super::{execution, native_publication, ProjectProfile, ProjectSnapshot};

/// Explicit test admission. Existing v1 methods retain their original profile.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectNativeTestProfile {
    SourceCommandV1,
    CollectionRecordPureV1,
}

/// One authenticated, zero-argument `i64` root of the manifest-declared test
/// module. `main` is first; named cases follow in linked stable-identity order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectNativeTestRoot {
    stable_id: String,
    name: String,
    is_main: bool,
    result_is_exit_status: bool,
}

impl ProjectNativeTestRoot {
    pub fn stable_id(&self) -> &str {
        &self.stable_id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub const fn is_main(&self) -> bool {
        self.is_main
    }

    /// Effectful source-command tests return the check code as process status;
    /// pure native tests print the exact `i64` result to stdout.
    pub const fn result_is_exit_status(&self) -> bool {
        self.result_is_exit_status
    }
}

impl ProjectSnapshot {
    /// List only roots already selected by the manifest-declared test module.
    /// This is a description of the retained Project, with no build or process
    /// authority. Every effect remains bounded by the manifest and the same
    /// native source-command admission used for an ordinary Project build.
    pub fn native_test_roots(&self) -> Result<Vec<ProjectNativeTestRoot>, Vec<Diagnostic>> {
        self.native_test_roots_with_profile(ProjectNativeTestProfile::SourceCommandV1)
    }

    pub fn native_test_roots_with_profile(
        &self,
        profile: ProjectNativeTestProfile,
    ) -> Result<Vec<ProjectNativeTestRoot>, Vec<Diagnostic>> {
        let functions = self.native_test_functions(profile)?;
        let result_is_exit_status = !self.test_program().permits.is_empty();
        Ok(functions
            .enumerate()
            .map(|(index, function)| ProjectNativeTestRoot {
                stable_id: function.id.as_str().to_owned(),
                name: function.name.clone(),
                is_main: index == 0,
                result_is_exit_status,
            })
            .collect())
    }

    fn native_test_functions(
        &self,
        profile: ProjectNativeTestProfile,
    ) -> Result<impl Iterator<Item = &crate::hir::ResolvedFunction>, Vec<Diagnostic>> {
        require_native_test_profile(self, profile)?;
        let program = self.test_program();
        if profile == ProjectNativeTestProfile::CollectionRecordPureV1 {
            validate_collection_record_pure_test(program)?;
        }
        if program.module != self.manifest().test_module() {
            return Err(vec![Diagnostic::io(
                "SPX-G173",
                "authenticated native test closure disagrees with the manifest test module",
            )]);
        }
        let main = program
            .functions
            .iter()
            .find(|function| function.id == program.entrypoint)
            .ok_or_else(|| {
                vec![Diagnostic::io(
                    "SPX-G173",
                    "authenticated native test main is absent from the linked test closure",
                )]
            })?;
        if main.name != "main"
            || !main.params.is_empty()
            || main.return_type != crate::hir::ResolvedType::I64
        {
            return Err(vec![Diagnostic::io(
                "SPX-G173",
                "authenticated native test main has an invalid declaration shape",
            )]);
        }
        let cases = execution::cases::case_selection(
            &self.revision,
            program,
            self.manifest().test_module(),
        );
        Ok(std::iter::once(main).chain(cases))
    }

    /// Compile one exact root returned by `native_test_roots` into a fresh
    /// executable. The emitted HIR comes from `test_program`, never the command
    /// entry program. Effectful tests use the existing manifest-bounded native
    /// SourceCommand adapter; the interpreter gains no provider.
    pub fn build_native_test(
        &mut self,
        stable_id: &str,
        output: &Path,
    ) -> Result<(), Vec<Diagnostic>> {
        self.build_native_test_with_profile(
            stable_id,
            output,
            ProjectNativeTestProfile::SourceCommandV1,
        )
    }

    pub fn build_native_test_with_profile(
        &mut self,
        stable_id: &str,
        output: &Path,
        profile: ProjectNativeTestProfile,
    ) -> Result<(), Vec<Diagnostic>> {
        let selected = self
            .native_test_functions(profile)?
            .find(|function| function.id.as_str() == stable_id)
            .ok_or_else(|| {
                vec![Diagnostic::io(
                    "SPX-G172",
                    "native test root is not main or a named case in the manifest test module",
                )]
            })?;
        let mut program = std::borrow::Cow::Borrowed(self.test_program());
        if program
            .permits
            .iter()
            .any(|effect| !self.manifest().capabilities().contains(effect))
        {
            return Err(vec![Diagnostic::io(
                "SPX-J131",
                "native test closure requires a capability outside the exact manifest grant",
            )]);
        }
        if selected.id != program.entrypoint {
            program.to_mut().entrypoint = selected.id.clone();
        }
        let prepared = match self.manifest().project_profile() {
            ProjectProfile::SourceCommandSelectedFileV1 if !program.permits.is_empty() => {
                crate::codegen::emit_hir_c_with_selected_file_command(&program)
            }
            ProjectProfile::SourceCommandSelectedFileResourceV1 if !program.permits.is_empty() => {
                crate::codegen::emit_hir_c_with_selected_file_resource_command(&program)
            }
            ProjectProfile::SourceCommandV1 if !program.permits.is_empty() => {
                crate::codegen::emit_hir_c_with_source_command(&program)
            }
            ProjectProfile::SourceCommandResourceOutputV1 if !program.permits.is_empty() => {
                crate::codegen::emit_hir_c_with_source_resource_command(&program)
            }
            _ => {
                if program
                    .functions
                    .iter()
                    .any(|function| !function.effects.is_empty())
                {
                    return Err(vec![Diagnostic::io(
                        "SPX-J131",
                        "native test closure has effects without declared module permits",
                    )]);
                }
                crate::codegen::emit_hir_c(&program)
            }
        }
        .map_err(|error| vec![error])?;
        self.recheck()?;
        let mut destination =
            native_publication::NativeOutput::prepare(output).map_err(|error| vec![error])?;
        crate::codegen::compile_native_executable_into(&prepared, destination.file())
            .map_err(|error| vec![error])?;
        destination.retain().map_err(|error| vec![error])?;
        self.published_subject = Some("native test executable");
        self.recheck()
            .map_err(|drift| self.publication_uncertainty(drift))
    }
}

fn require_native_test_profile(
    snapshot: &ProjectSnapshot,
    profile: ProjectNativeTestProfile,
) -> Result<(), Vec<Diagnostic>> {
    let admitted = match profile {
        ProjectNativeTestProfile::SourceCommandV1 => {
            let selected = snapshot.manifest().project_profile();
            selected.is_source_command() || selected.is_library()
        }
        ProjectNativeTestProfile::CollectionRecordPureV1 => {
            snapshot.manifest().project_profile()
                == ProjectProfile::StdinStreamCollectionRecordCommandIoV1
        }
    };
    if admitted {
        Ok(())
    } else {
        Err(vec![Diagnostic::io(
            "SPX-B104",
            match profile {
                ProjectNativeTestProfile::SourceCommandV1 => {
                    "native tests are admitted only for library and source-command Project profiles"
                }
                ProjectNativeTestProfile::CollectionRecordPureV1 => {
                    "collection-record-pure.v1 native tests require exact Project v31"
                }
            },
        )])
    }
}

fn validate_collection_record_pure_test(
    program: &crate::hir::ResolvedProgram,
) -> Result<(), Vec<Diagnostic>> {
    crate::hir::validate_stream_collection_record_program(program, None).map_err(|e| vec![e])?;
    if !program.permits.is_empty() {
        return Err(vec![Diagnostic::io(
            "SPX-J131",
            "collection-record-pure.v1 requires a pure declared test closure",
        )]);
    }
    Ok(())
}

#[cfg(test)]
mod collection_record_pure_tests {
    use super::*;
    fn typed_program() -> crate::hir::ResolvedProgram {
        let source = include_str!("../../tests/fixtures/nested-collection-string-record.spx");
        crate::hir::resolve(&crate::check(source, "pure-native-test.spx").unwrap()).unwrap()
    }
    #[test]
    fn pure_typed_selector_owner_admits_complete_small_record_closure() {
        let program = typed_program();
        validate_collection_record_pure_test(&program).unwrap();
        assert!(program
            .functions
            .iter()
            .any(|f| f.id.as_str() == "collection.inspect_borrow"));
    }
    #[test]
    fn pure_typed_selector_owner_refuses_module_permits_and_function_effects() {
        // An actually checked effectful source is refused by the selected
        // pure boundary; the mutations below independently cover hostile HIR.
        let source = include_str!("../../tests/fixtures/nested-collection-string-record.spx")
            .replace("module test.nested_collection_string_record;", "module test.nested_collection_string_record;\npermit { process.stderr.write }")
            .replace("@id(\"app.main\") fn main()->i64 {", "@id(\"app.main\") fn main()->i64 uses { process.stderr.write } { let message=\"blocked\"; let ignored=stderr_write(str_as_bytes(string_as_str(message))); ");
        let checked =
            crate::hir::resolve(&crate::check(&source, "effectful-native-test.spx").unwrap())
                .unwrap();
        assert!(validate_collection_record_pure_test(&checked).is_err());
        let mut permitted = typed_program();
        permitted.permits.push("process.stderr.write".to_owned());
        assert!(validate_collection_record_pure_test(&permitted).is_err());
        let mut effectful = typed_program();
        effectful
            .functions
            .iter_mut()
            .find(|f| f.id.as_str() == "collection.inspect_borrow")
            .unwrap()
            .effects
            .push("process.stderr.write".to_owned());
        assert!(validate_collection_record_pure_test(&effectful).is_err());
    }
}
