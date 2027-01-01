use super::*;

fn facts(exports: &[&str], imports: &[&str]) -> DescriptorFacts {
    let params = || {
        vec![Parameter {
            name: "value".into(),
            ty: Scalar::I64,
        }]
    };
    DescriptorFacts {
        module: "test".into(),
        target: String::new(),
        source_revision: String::new(),
        exports: exports
            .iter()
            .map(|&id| Export {
                id: id.into(),
                public_method: encode_stable_id(id).unwrap(),
                inner_method: encode_stable_id(id).unwrap(),
                parameters: params(),
                result: Scalar::I64,
            })
            .collect(),
        imports: imports
            .iter()
            .map(|&id| Import {
                id: id.into(),
                public_method: encode_stable_id(id).unwrap(),
                inner_method: encode_stable_id(id).unwrap(),
                parameters: params(),
                result: Scalar::I64,
                failure_domain: None,
            })
            .collect(),
    }
}

fn assert_no_borrowed_host(lib: &str) {
    for item in [
        "pub trait RustHost",
        "pub struct BoundHost",
        "pub fn bind_host<",
    ] {
        assert!(!lib.contains(item), "unexpected {item}");
    }
}

#[test]
fn shared_status_conversions_stay_private_and_scale_to_selection_limits() {
    let exports: Vec<_> = (0..MAX_EXPORTS).map(|i| format!("app.run{i}")).collect();
    let imports: Vec<_> = (0..MAX_IMPORTS).map(|i| format!("host.call{i}")).collect();
    let exports: Vec<_> = exports.iter().map(String::as_str).collect();
    let imports: Vec<_> = imports.iter().map(String::as_str).collect();

    for selected in [&imports[..0], &imports[..1], &imports[..]] {
        let descriptor = facts(&exports, selected);
        // Exercise both render paths independently of indexed plan admission.
        for indexed in [None, Some(IndexedSources::Multiple(&[], &[], None))] {
            let lib = render_lib(&descriptor, &[], &[], indexed);
            let source: String = lib.split_whitespace().collect();
            let count = |needle: &str, expected| {
                assert_eq!(source.matches(needle).count(), expected, "{needle}");
            };
            let has_imports = usize::from(!selected.is_empty());
            count("fnfrom_inner(", 1);
            count("implNativeRustSdkCallError{fnfrom_inner(", 1);
            count(
                "Error::Semantic{domain_id,code,class,retryable}=>Self::Semantic",
                1,
            );
            count("fninto_inner(", has_imports);
            count(
                "impl<T>NativeRustSdkImportResult<T>{fninto_inner(",
                has_imports,
            );
            count("Self::Status{code,class,retryable}=>Status", has_imports);
            for variant in ["Semantic", "Contract", "Import", "Adapter"] {
                count(&format!("Class::{variant}=>{variant}"), 1);
                count(&format!("{variant}=>Class::{variant}"), has_imports);
            }

            count("NativeRustSdkCallError::from_inner", exports.len());
            count(".into_inner()", selected.len());
            for export in &descriptor.exports {
                let method = &export.inner_method;
                count(
                    &format!(
                        "self.bridge.{method}(arg_0).map_err(NativeRustSdkCallError::from_inner)"
                    ),
                    1,
                );
            }
            for import in &descriptor.imports {
                let method = &import.public_method;
                count(&format!("self.0.{method}(arg_0).into_inner()"), 1);
            }
        }
    }
}

#[test]
fn direct_sdk_zero_single_and_multiple_callbacks_forward_exact_signatures() {
    let mut empty = facts(&["app.answer"], &[]);
    empty.exports[0].parameters.clear();
    let lib = render_lib(&empty, &[], &[], None);
    assert_no_borrowed_host(&lib);
    assert!(lib.contains("impl std::error::Error for NativeRustSdkAdmissionError{}"));
    assert!(lib.contains("impl std::error::Error for NativeRustSdkCallError{}"));
    assert!(!lib.contains("for ImportError"));
    assert!(!lib.contains("StatefulFunctions"));
    assert!(!lib.contains("StatefulCallbacks"));
    assert!(lib.contains("pub struct Functions{}impl NativeRustSdkImports for Functions{}"));
    assert!(lib.contains("pub struct Callbacks{}impl NativeRustSdkImports for Callbacks{}"));
    assert!(lib.contains(
        "pub fn answer(&mut self,)->Result<i64,NativeRustSdkCallError>{self.spx_app_dot_answer()}"
    ));

    assert!(lib.contains("pub fn answer_callback(&mut self)->impl FnMut()->Result<i64,NativeRustSdkCallError> + '_{move ||self.answer()}"));

    let (_, free) = lib.split_once("pub mod exports{").unwrap();
    assert!(free.contains("pub fn answer()->Result<i64,Error>{NativeRustSdk::new(Functions{},&[]).map_err(Error::Admission)?.spx_app_dot_answer().map_err(Error::Call)}"));
    assert!(free.contains("impl std::error::Error for Error"));
    assert!(!free.contains("unwrap"));
    assert!(!free.contains("unsafe"));
    let granted = render_lib(&empty, &["host.math".into()], &[], None);
    assert!(!granted.contains("pub mod exports"));
    assert!(granted.contains("pub fn answer(&mut self,"));
    // Isolate the renderer selector, even without the imports that an
    // admitted index normally provides.
    let indexed = render_lib(
        &empty,
        &[],
        &[],
        Some(IndexedSources::Multiple(&[], &[], None)),
    );
    assert!(indexed.contains("pub struct IndexedScalarHost"));
    assert!(!indexed.contains("pub mod exports"));
    let mut plain = facts(&["app.first", "app.next"], &[]);
    plain.exports[1].parameters.push(Parameter {
        name: "ok".into(),
        ty: Scalar::Bool,
    });
    plain.exports[1].result = Scalar::Unit;
    let lib = render_lib(&plain, &[], &[], None);
    let (_, free) = lib.split_once("pub mod exports{").unwrap();
    assert!(free.contains("pub fn first(arg_0: i64)->Result<i64,Error>"));
    assert!(free.contains("pub fn next(arg_0: i64, arg_1: bool)->Result<(),Error>{NativeRustSdk::new(Functions{},&[]).map_err(Error::Admission)?.spx_app_dot_next(arg_0, arg_1).map_err(Error::Call)}"));

    let single = facts(&["app.apply"], &["host.adjust"]);
    let lib = render_lib(&single, &[], &[], None);
    assert_eq!(lib, render_lib(&single, &[], &[], None));
    assert!(!lib.contains("pub mod exports"));
    assert!(lib.contains("pub fn apply(&mut self,arg_0: i64)->Result<i64,NativeRustSdkCallError>{self.spx_app_dot_apply(arg_0)}"));
    assert!(lib.contains("pub trait RustHost{fn adjust(&mut self,arg_0: i64)->i64;}"));
    assert!(lib.contains("pub struct BoundHost<'a,H:?Sized>(&'a mut H);"));
    assert!(lib.contains(
        "pub fn bind_host<H:RustHost+?Sized>(host:&mut H)->BoundHost<'_,H>{BoundHost(host)}"
    ));
    assert!(lib.contains("impl<H:RustHost+?Sized> NativeRustSdkImports for BoundHost<'_,H>{"));
    assert!(lib.contains("fn spx_host_dot_adjust(&mut self,arg_0: i64)->NativeRustSdkImportResult<i64>{NativeRustSdkImportResult::Success(RustHost::adjust(&mut *self.0,arg_0))}"));
    // Isolate indexed rendering from the full plan-admission path.
    let indexed = render_lib(
        &single,
        &[],
        &[],
        Some(IndexedSources::Multiple(&[], &[], None)),
    );
    assert_no_borrowed_host(&indexed);
    assert!(lib.contains("pub struct Functions<F0>{pub adjust:F0,}"));
    assert!(lib.contains("F0:FnMut(i64,)->i64,"));
    assert!(lib.contains("pub fn with_state<S>(self,state:&mut S)->StatefulFunctions<'_,S,F0>"));
    assert!(lib.contains("F0:FnMut(&mut S,i64,)->i64,"));
    assert!(lib.contains("NativeRustSdkImportResult::Success((self.1.adjust)(&mut *self.0,arg_0))"));
    let fields = render_lib(
        &facts(&["app.apply"], &["a.state", "b.with_state"]),
        &[],
        &[],
        None,
    );
    assert!(fields.contains("RustHost::with_state(&mut *self.0,arg_0)"));
    let same_name = render_lib(&facts(&["app.apply"], &["host.bind_host"]), &[], &[], None);
    assert!(same_name.contains("fn bind_host(&mut self,arg_0: i64)->i64;"));
    assert!(same_name.contains("RustHost::bind_host(&mut *self.0,arg_0)"));
    assert!(fields.contains("pub struct Functions<F0,F1>{pub state:F0,pub with_state:F1,}"));
    assert!(fields.contains("(self.1.with_state)(&mut *self.0,arg_0)"));
    assert!(fields.contains("pub struct Callbacks<F0,F1>{pub state:F0,pub with_state:F1,}"));
    assert!(
        fields.contains("NativeRustSdkImportResult<i64>{(self.1.with_state)(&mut *self.0,arg_0)}")
    );
    assert!(lib.contains("NativeRustSdkImportResult::Success((self.adjust)(arg_0))"));
    assert!(!lib.contains("pub struct ImportError"));
    assert!(!lib.contains("for ImportError"));
    assert!(lib.contains("pub struct Callbacks<F0>{pub adjust:F0,}"));
    assert!(lib.contains("impl<F0> Callbacks<F0>{pub fn with_state<S>(self,state:&mut S)->StatefulCallbacks<'_,S,F0>{StatefulCallbacks(state,self)}}"));
    assert!(lib.contains("F0:FnMut(i64,)->NativeRustSdkImportResult<i64>"));
    assert!(lib.contains("fn spx_host_dot_adjust(&mut self,arg_0: i64)->NativeRustSdkImportResult<i64>{(self.adjust)(arg_0)}"));

    assert!(lib.contains("pub fn apply_callback(&mut self)->impl FnMut(i64,)->Result<i64,NativeRustSdkCallError> + '_{move |arg_0|self.apply(arg_0)}"));

    let mut multiple = facts(&["app.apply"], &["a.notify", "b.test_2"]);
    multiple.imports[0].parameters.clear();
    multiple.imports[0].result = Scalar::Unit;
    multiple.imports[1].parameters.push(Parameter {
        name: "enabled".into(),
        ty: Scalar::Bool,
    });
    multiple.imports[1].result = Scalar::Bool;
    multiple.imports[1].failure_domain = Some("host.test.v1".into());
    multiple.exports[0].parameters = multiple.imports[1].parameters.clone();
    multiple.exports[0].result = Scalar::Unit;
    let lib = render_lib(&multiple, &[], &[], None);
    assert_eq!(
        lib.matches("impl std::error::Error for ImportError{}")
            .count(),
        1
    );
    assert!(lib.contains("pub trait RustHost{fn notify(&mut self)->();fn test_2(&mut self,arg_0: i64, arg_1: bool)->Result<bool,ImportError>;}"));
    assert!(lib.contains("NativeRustSdkImportResult::Success(RustHost::notify(&mut *self.0,))"));
    assert!(lib.contains("match RustHost::test_2(&mut *self.0,arg_0, arg_1){Ok(value)=>NativeRustSdkImportResult::Success(value),Err(ImportError{code,retryable})=>NativeRustSdkImportResult::Status{code,class:NativeRustSdkStatusClass::Import,retryable}}"));
    assert_eq!(lib.matches("RustHost::test_2(").count(), 1);
    assert_eq!(lib.matches("RustHost::notify(").count(), 1);
    assert!(lib.len() <= MAX_GENERATED_RUST_BYTES);
    assert!(
        lib.contains("F0:FnMut(&mut S,)->(),F1:FnMut(&mut S,i64,bool,)->Result<bool,ImportError>")
    );
    assert!(lib.contains("NativeRustSdkImportResult::Success((self.1.notify)(&mut *self.0,))"));
    assert!(lib.contains("match (self.1.test_2)(&mut *self.0,arg_0, arg_1){Ok(value)=>NativeRustSdkImportResult::Success(value),Err(ImportError{code,retryable})=>NativeRustSdkImportResult::Status{code,class:NativeRustSdkStatusClass::Import,retryable}}"));
    assert!(lib.contains("pub struct Functions<F0,F1>{pub notify:F0,pub test_2:F1,}"));
    assert!(lib.contains("F0:FnMut()->(),F1:FnMut(i64,bool,)->Result<bool,ImportError>"));
    assert!(lib.contains("pub struct ImportError{pub code:NonZeroU32,pub retryable:bool}"));
    assert!(lib.contains("match (self.test_2)(arg_0, arg_1){Ok(value)=>NativeRustSdkImportResult::Success(value),Err(ImportError{code,retryable})=>NativeRustSdkImportResult::Status{code,class:NativeRustSdkStatusClass::Import,retryable}}"));
    assert!(lib.contains("pub struct Callbacks<F0,F1>{pub notify:F0,pub test_2:F1,}"));
    assert!(lib.contains("pub struct StatefulCallbacks<'a,S,F0,F1>(&'a mut S,Callbacks<F0,F1>);"));
    assert!(lib.contains("impl<S,F0,F1> NativeRustSdkImports for StatefulCallbacks<'_,S,F0,F1> where F0:FnMut(&mut S,)->NativeRustSdkImportResult<()>,F1:FnMut(&mut S,i64,bool,)->NativeRustSdkImportResult<bool>,"));
    assert!(lib.contains("NativeRustSdkImportResult<()>{(self.1.notify)(&mut *self.0,)}"));
    assert!(
        lib.contains("NativeRustSdkImportResult<bool>{(self.1.test_2)(&mut *self.0,arg_0, arg_1)}")
    );
    assert!(lib.contains("F0:FnMut()->NativeRustSdkImportResult<()>,F1:FnMut(i64,bool,)->NativeRustSdkImportResult<bool>"));
    assert!(lib.contains("pub fn apply_callback(&mut self)->impl FnMut(i64,bool,)->Result<(),NativeRustSdkCallError> + '_{move |arg_0, arg_1|self.apply(arg_0, arg_1)}"));
    assert!(lib.contains("(self.notify)()"));
    assert!(lib.contains("(self.test_2)(arg_0, arg_1)"));
}

#[test]
fn direct_sdk_unsafe_or_ambiguous_names_keep_encoded_api_only() {
    // A checked internal word has no direct or encoded scalar SDK export.
    let program = semaprax::check(
        r#"module sdk.words;
@id("words.high") fn high() -> u32 { 4294967295u32 }
@id("words.test") fn above(value: u32) -> bool { value > 2147483647u32 }
@id("words.main") fn main() -> i64 { 0 }
"#,
        std::path::Path::new("words.spx"),
    )
    .unwrap();
    let canonical = semaprax::format::canonical(&program);
    let revision = domain_digest(SOURCE_DOMAIN, canonical.as_bytes());
    for id in ["words.high", "words.test"] {
        let options = NativeRustSdkOptions {
            exports: vec![id.into()],
            imports: vec![],
            capabilities: vec![],
        };
        let spec = super::super::descriptor::canonical_spec(
            &program.module,
            &revision,
            target_triple().unwrap(),
            &options,
        )
        .unwrap();
        let errors = crate::implementation::prepare_native_rust_interop(&program, spec.as_bytes())
            .err()
            .expect("u32 export must be refused");
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].code, "SPX-B107");
        assert!(errors[0]
            .message
            .contains("scalar value signature required"));
    }

    for id in [
        "a.new",
        "a.bridge",
        "a.drop",
        "a._",
        "a.self",
        "a.super",
        "a.crate",
        "a.type",
        "a.gen",
        "a.union",
        "a.async",
        "a.try",
        "a.3d",
        "a.x-y",
        "a.",
        "a..bad",
        ".empty",
        "a.spx_app_dot_apply",
    ] {
        let lone = render_lib(&facts(&[id], &[]), &[], &[], None);
        assert!(!lone.contains("pub mod exports"), "{id}");
        assert!(lone.contains(&format!("pub fn {}(", encode_stable_id(id).unwrap())));
        let selection = facts(&["app.apply", id], &["host.adjust"]);
        assert!(direct_name(&selection, id).is_none(), "{id}");
        let lib = render_lib(&selection, &[], &[], None);
        assert!(lib.contains(&format!("pub fn {}(", encode_stable_id(id).unwrap())));
        assert_eq!(lib.matches("pub fn spx_app_dot_apply(").count(), 1);
        let selection = facts(&["app.apply"], &["host.adjust", id]);
        let lib = render_lib(&selection, &[], &[], None);
        assert_no_borrowed_host(&lib);
        assert!(!lib.contains("pub struct Callbacks"), "{id}");
        assert!(!lib.contains("pub struct Functions"), "{id}");
        assert!(!lib.contains("StatefulFunctions"), "{id}");
        assert!(!lib.contains("StatefulCallbacks"), "{id}");
        assert!(lib.contains("fn spx_host_dot_adjust("));
        assert!(lib.contains("pub fn apply("));
    }
    for selection in [
        facts(&["a.call", "b.call"], &["x.adjust"]),
        facts(&["b.call", "a.call"], &["x.adjust"]),
        facts(&["a.call"], &["x.call"]),
        facts(&["a.other"], &["x.call", "y.call"]),
    ] {
        let lib = render_lib(&selection, &[], &[], None);
        assert_eq!(
            lib.contains("pub struct Functions"),
            lib.contains("pub struct Callbacks")
        );
        assert_eq!(
            lib.contains("pub struct StatefulCallbacks"),
            lib.contains("pub struct Callbacks")
        );
        assert!(!lib.contains("pub fn call("));
        assert!(!lib.contains("pub fn call_callback("));
        assert_eq!(
            lib.contains("pub struct Callbacks"),
            selection.imports[0].id == "x.adjust"
        );
        if selection.imports[0].id == "x.adjust" {
            assert!(lib.contains("pub trait RustHost{fn adjust(&mut self,arg_0: i64)->i64;}"));
        } else {
            assert_no_borrowed_host(&lib);
        }
        for export in &selection.exports {
            assert!(lib.contains(&format!("pub fn {}(", export.public_method)));
        }
        for import in &selection.imports {
            assert!(lib.contains(&format!("fn {}(", import.public_method)));
        }
    }

    let lib = render_lib(
        &facts(&["a.call", "b.call", "a.other"], &[]),
        &[],
        &[],
        None,
    );
    let (methods, free) = lib.split_once("pub mod exports{").unwrap();
    assert!(methods.contains("pub fn spx_a_dot_call("));
    assert!(methods.contains("pub fn spx_b_dot_call("));
    assert!(!lib.contains("pub fn call("));
    assert!(free.contains("pub fn other(arg_0: i64)"));

    for ids in [
        ["a.apply", "b.apply_callback"],
        ["b.apply_callback", "a.apply"],
    ] {
        let lib = render_lib(&facts(&ids, &[]), &[], &[], None);
        assert!(lib.contains("pub fn apply_callback(&mut self,arg_0: i64)"));
        let (methods, free) = lib.split_once("pub mod exports{").unwrap();
        assert_eq!(methods.matches("pub fn apply_callback(").count(), 1);
        assert_eq!(free.matches("pub fn apply_callback(").count(), 1);
        assert!(free.contains("pub fn apply_callback(arg_0: i64)->Result<i64,Error>"));
        assert!(lib.contains("pub fn apply_callback_callback(&mut self)->impl FnMut("));
    }
    let lib = render_lib(
        &facts(&["apply", "spx", "callback"], &["a.apply_callback"]),
        &[],
        &[],
        None,
    );
    assert!(!lib.contains("pub fn apply_callback("));
    assert!(lib.contains("pub apply_callback:F0"));
    assert_eq!(lib.matches("pub fn spx_callback(").count(), 1);
    assert!(!lib.contains("pub fn spx_callback(&mut self)->impl FnMut("));
}

#[test]
fn direct_sdk_budget_does_not_shadow_an_export() {
    let descriptor = facts(&["app.remaining_crossings"], &[]);
    let lib = render_lib(&descriptor, &[], &[], None);
    assert!(lib.contains("pub fn remaining_crossings<H:NativeRustSdkImports>(sdk:&NativeRustSdk<H>)->u32{sdk.bridge.remaining_crossings()}"));
    assert!(lib.contains("pub fn remaining_crossings(&mut self,"));
    let (_, free) = lib.split_once("pub mod exports{").unwrap();
    assert!(free.contains("pub fn remaining_crossings(arg_0: i64)"));
}

#[test]
fn preflight_sdk_wraps_each_encoded_export_and_preserves_direct_names() {
    let mut descriptor = facts(
        &["app.apply", "app.remaining_crossings", "app.unbounded"],
        &["host.adjust"],
    );
    descriptor.exports[0].parameters.push(Parameter {
        name: "enabled".into(),
        ty: Scalar::Bool,
    });
    descriptor.exports[0].result = Scalar::Unit;
    descriptor.exports[1].parameters.clear();
    let mut bounds = [0; MAX_EXPORTS];
    bounds[..3].copy_from_slice(&[3, 4096, 4097]);
    let raw = render_lib(&descriptor, &[], &[], None);
    assert!(!raw.contains("pub mod preflight"));
    let mut output = raw.clone();
    render_preflight(&mut output, &descriptor, &bounds).unwrap();
    let plan = output.strip_prefix(&raw).unwrap();
    assert!(plan.contains("pub mod preflight{\n#![forbid(unsafe_code)]"));
    assert!(plan.contains("impl ::std::error::Error for PreflightError"));
    assert!(plan.contains("Self::Call(error)=>Some(error)"));
    assert_eq!(plan.matches("super::remaining_crossings(sdk)").count(), 2);
    assert!(plan.contains("arg_0: i64, arg_1: bool)->Result<(),PreflightError>"));
    assert!(plan.contains("if remaining<3{return Err(PreflightError::Insufficient{required:3,remaining})}\nsdk.spx_app_dot_apply(arg_0, arg_1).map_err(PreflightError::Call)"));
    assert!(plan.contains("if remaining<4096{return Err(PreflightError::Insufficient{required:4096,remaining})}\nsdk.spx_app_dot_remaining_underscore_crossings().map_err(PreflightError::Call)"));
    assert!(plan.contains("Err(PreflightError::Inconclusive)"));
    assert!(!plan.contains("sdk.spx_app_dot_unbounded("));
    for export in &descriptor.exports {
        let direct = export.id.strip_prefix("app.").unwrap();
        assert!(plan.contains(&format!(
            "pub use self::{} as {direct};",
            export.public_method
        )));
    }
}

#[test]
fn preflight_sdk_requires_exact_bounds_and_omits_ambiguous_aliases() {
    let descriptor = facts(&["a.check", "b.check", "c.new", "d.tell"], &["host.tell"]);
    let mut bounds = [0; MAX_EXPORTS];
    bounds[..4].fill(1);
    let mut plan = String::new();
    render_preflight(&mut plan, &descriptor, &bounds).unwrap();
    assert!(!plan.contains("pub use "));
    for export in &descriptor.exports {
        assert!(plan.contains(&format!("pub fn {}<", export.public_method)));
        assert!(plan.contains(&format!("sdk.{}(arg_0)", export.public_method)));
    }
    for (index, bad) in [(0, 0), (3, 4098), (2, u16::MAX), (4, 1)] {
        let mut invalid = bounds;
        invalid[index] = bad;
        let mut output = String::from("unchanged");
        assert!(render_preflight(&mut output, &descriptor, &invalid).is_err());
        assert_eq!(output, "unchanged");
    }
}

#[test]
fn direct_sdk_qualified_hosts_use_every_encoded_field_only_when_needed() {
    for mut selection in [
        facts(&["app.apply"], &["a.call", "b.call", "c.notify"]),
        facts(&["app.call"], &["a.call", "c.notify"]),
        facts(&["app.apply"], &["a.type", "c.notify"]),
    ] {
        // Even the unrelated, unambiguous import must use its encoded name.
        selection.imports.last_mut().unwrap().failure_domain = Some("host.test.v1".into());
        assert_eq!(direct_name(&selection, "c.notify"), Some("notify"));
        assert!(host_names(&selection).is_none());
        let lib = render_lib(&selection, &[], &[], None);
        assert_no_borrowed_host(&lib);
        assert!(lib.len() <= MAX_GENERATED_RUST_BYTES);
        for name in ["notify", "call", "type"] {
            assert!(!lib.contains(&format!("pub {name}:F")));
            assert!(!lib.contains(&format!("pub fn {name}(")));
            assert!(!lib.contains(&format!("pub fn {name}_callback(")));
        }
        let types = if selection.imports.len() == 3 {
            "F0,F1,F2"
        } else {
            "F0,F1"
        };
        let mut fields = String::new();
        for (i, import) in selection.imports.iter().enumerate() {
            let name = &import.public_method;
            fields.push_str(&format!("pub {name}:F{i},"));
            let method =
                format!("fn {name}(&mut self,arg_0: i64)->NativeRustSdkImportResult<i64>{{");
            for call in [
                format!("(self.{name})(arg_0)"),
                format!("(self.1.{name})(&mut *self.0,arg_0)"),
            ] {
                assert!(lib.contains(&format!("{method}{call}}}")));
                if import.failure_domain.is_some() {
                    assert!(lib.contains(&format!("{method}match {call}{{Ok(value)=>NativeRustSdkImportResult::Success(value),Err(ImportError{{code,retryable}})=>NativeRustSdkImportResult::Status{{code,class:NativeRustSdkStatusClass::Import,retryable}}}}}}")));
                } else {
                    assert!(lib.contains(&format!(
                        "{method}NativeRustSdkImportResult::Success({call})}}"
                    )));
                }
            }
        }
        for kind in ["Functions", "Callbacks"] {
            assert!(!lib.contains(&format!("pub struct {kind}")));
            assert!(!lib.contains(&format!("pub struct Stateful{kind}")));
            let host = format!("Qualified{kind}");
            assert!(lib.contains(&format!("pub struct {host}<{types}>{{{fields}}}")));
            assert!(lib.contains(&format!(
                "pub struct Stateful{host}<'a,S,{types}>(&'a mut S,{host}<{types}>);"
            )));
            assert!(lib.contains(&format!("impl<{types}> {host}<{types}>{{pub fn with_state<S>(self,state:&mut S)->Stateful{host}<'_,S,{types}>{{Stateful{host}(state,self)}}")));
            assert!(lib.contains(&format!(
                "impl<S,{types}> NativeRustSdkImports for Stateful{host}<'_,S,{types}> where "
            )));
        }
        let indexed = render_lib(
            &selection,
            &[],
            &[],
            Some(IndexedSources::Multiple(&[], &[], None)),
        );
        assert!(indexed.contains("pub struct IndexedScalarHost"));
        assert!(!indexed.contains("QualifiedFunctions"));
        assert!(!indexed.contains("QualifiedCallbacks"));
    }

    // Export-only ambiguity does not remove a unique import's direct host.
    for exports in [&["app.apply"][..], &["a.apply", "b.apply"][..]] {
        let selection = facts(exports, &["c.notify"]);
        assert_eq!(host_names(&selection), Some(vec!["notify"]));
        let lib = render_lib(&selection, &[], &[], None);
        assert!(lib.contains("pub trait RustHost{fn notify(&mut self,arg_0: i64)->i64;}"));
        for kind in ["Functions", "Callbacks"] {
            assert!(lib.contains(&format!("pub struct {kind}<F0>{{pub notify:F0,}}")));
            assert!(!lib.contains(&format!("Qualified{kind}")));
        }
    }
}

fn render_named(output: &mut String, descriptor: &DescriptorFacts) -> Result<(), Diagnostic> {
    let mut bounds = [0; MAX_EXPORTS];
    bounds[..descriptor.exports.len()].fill(1);
    render_calls(output, descriptor, &bounds)
}

#[test]
fn named_sdk_forwards_declared_fields_in_order_only_through_preflight() {
    let mut descriptor = facts(&["app.divide", "app.flush"], &["host.adjust"]);
    descriptor.exports[0].parameters = [
        ("left", Scalar::I64),
        ("right", Scalar::I64),
        ("enabled", Scalar::Bool),
    ]
    .map(|(name, ty)| Parameter {
        name: name.into(),
        ty,
    })
    .to_vec();
    descriptor.exports[1].parameters.clear();
    descriptor.exports[1].result = Scalar::Unit;
    let mut output = String::new();
    render_named(&mut output, &descriptor).unwrap();
    let mut replay = String::new();
    render_named(&mut replay, &descriptor).unwrap();
    assert_eq!(output, replay);
    assert_eq!(output.matches("pub mod named").count(), 1);
    assert!(output.contains(concat!(
        "spx_export!(spx_app_dot_divide,::core::primitive::i64,Some(1);",
        "a0 left: ::core::primitive::i64,a1 right: ::core::primitive::i64,a2 enabled: ::core::primitive::bool);"
    )));
    assert!(output.contains("spx_export!(spx_app_dot_flush,(),Some(1););"));
    let (named, rest) = output.split_once("pub mod checked_callback{").unwrap();
    assert!(named.contains("pub struct $method{$(pub $field:$input,)*}"));
    assert!(named.contains(concat!(
        "impl $method{\npub fn call<H:super::NativeRustSdkImports>",
        "(self,sdk:&mut super::NativeRustSdk<H>)\n->::core::result::Result<",
        "$ty,super::preflight::PreflightError>{\n",
        "super::preflight::$method(sdk,$(self.$field),*)"
    )));
    let (callback, _) = rest.split_once("macro_rules! spx_admit_batch").unwrap();
    assert!(callback.contains("#![forbid(unsafe_code)]"));
    assert!(callback.contains(concat!(
        "pub fn $method<H:super::NativeRustSdkImports>(sdk:&mut super::NativeRustSdk<H>)\n",
        "->impl ::core::ops::FnMut($($input),*)->::core::result::Result<",
        "$ty,super::preflight::PreflightError> + '_{\n",
        "move |$($arg),*|super::preflight::$method(sdk,$($arg),*)"
    )));
    for module in [named, callback] {
        assert_eq!(module.matches("spx_scalar_exports!();").count(), 1);
        assert!(!module.contains("sdk."));
    }
    assert!(output.contains("pub use self::spx_app_dot_divide as divide;"));
    assert!(output.contains("pub use self::spx_app_dot_flush as flush;"));
    assert!(!output.contains("spx_host_dot_adjust"));
}

#[test]
fn named_sdk_escapes_colliding_fields_and_omits_ambiguous_aliases() {
    let mut descriptor = facts(
        &["a.apply", "b.apply", "c.new", "d.tell", "e.spx_a_dot_apply"],
        &["host.tell"],
    );
    descriptor.exports[0].parameters = ["dyn", "spx_64796e", "_x", "雪", "plain_2"]
        .map(|name| Parameter {
            name: name.into(),
            ty: Scalar::I64,
        })
        .to_vec();
    let mut output = String::new();
    render_named(&mut output, &descriptor).unwrap();
    assert!(!output.contains("pub use "));
    for export in &descriptor.exports {
        let method = &export.public_method;
        assert_eq!(output.matches(&format!("spx_export!({method},")).count(), 1);
    }
    assert_eq!(output.matches("super::preflight::$method(sdk,").count(), 2);
    let names = [
        "spx_64796e",
        "spx_7370785f363437393665",
        "spx_5f78",
        "spx_e99baa",
        "plain_2",
    ];
    let fields = names
        .into_iter()
        .enumerate()
        .map(|(i, name)| format!("a{i} {name}: ::core::primitive::i64"))
        .collect::<Vec<_>>()
        .join(",");
    assert!(output.contains(&format!(
        "spx_export!(spx_a_dot_apply,::core::primitive::i64,Some(1);{fields});"
    )));
    assert!(!output.contains("dyn:"));
    assert!(!output.contains("_x:"));
}

#[test]
fn named_sdk_refuses_repeated_fields_and_rolls_back_one_byte_over_limit() {
    let mut descriptor = facts(&["app.first", "app.second"], &[]);
    let mut body = String::new();
    render_named(&mut body, &descriptor).unwrap();
    let prefix = MAX_GENERATED_RUST_BYTES - body.len();
    let mut output = "x".repeat(prefix);
    render_named(&mut output, &descriptor).unwrap();
    assert_eq!(output.len(), MAX_GENERATED_RUST_BYTES);
    assert!(output.ends_with(&body));
    output.truncate(prefix);
    output.push('y');
    let err = render_named(&mut output, &descriptor).unwrap_err();
    assert_eq!(err.code, "SPX-B112");
    assert_eq!(err.message, "Native Rust SDK facade exceeds its byte limit");
    assert_eq!(output.len(), prefix + 1);
    assert_eq!(output.pop(), Some('y'));
    assert!(output.bytes().all(|b| b == b'x'));

    let params = &mut descriptor.exports[1].parameters;
    params.push(params[0].clone());
    let mut output = String::from("unchanged");
    assert!(render_named(&mut output, &descriptor).is_err());
    assert_eq!(output, "unchanged");
}

#[test]
fn callback_args_sdk_binds_each_import_in_descriptor_order_with_and_without_state() {
    let mut output = String::new();
    render_callback_args(&mut output, &facts(&["app.apply"], &[])).unwrap();
    assert!(output.is_empty());

    let mut descriptor = facts(&["app.apply"], &["host.adjust", "host.flush"]);
    descriptor.imports[0].parameters = [
        ("left", Scalar::I64),
        ("right", Scalar::I64),
        ("enabled", Scalar::Bool),
    ]
    .map(|(name, ty)| Parameter {
        name: name.into(),
        ty,
    })
    .to_vec();
    descriptor.imports[1].parameters.clear();
    descriptor.imports[1].result = Scalar::Unit;
    render_callback_args(&mut output, &descriptor).unwrap();
    let mut replay = String::new();
    render_callback_args(&mut replay, &descriptor).unwrap();
    assert_eq!(output, replay);
    assert_eq!(output.matches("pub mod callback_args{").count(), 1);
    assert!(!output.contains("spx_app_dot_apply"));
    let (adjust, flush) = output
        .split_once("pub struct spx_host_dot_flush{}")
        .unwrap();
    assert!(adjust.contains(concat!(
        "pub struct spx_host_dot_adjust{pub left: ::core::primitive::i64,",
        "pub right: ::core::primitive::i64,pub enabled: ::core::primitive::bool,}"
    )));
    for (part, section, record) in [
        (
            "adjust",
            adjust,
            "Self{left:arg_0,right:arg_1,enabled:arg_2,}",
        ),
        ("flush", flush, "Self{}"),
    ] {
        assert!(section.contains("pub fn bind<"));
        assert!(section.contains("pub fn bind_with_state<"));
        assert_eq!(section.matches(record).count(), 2);
        assert!(output.contains(&format!("pub use self::spx_host_dot_{part} as {part};")));
    }
}

#[test]
fn callback_args_sdk_escapes_fields_and_never_grants_partial_aliases() {
    for mut descriptor in [
        facts(&["app.apply"], &["a.tell", "b.tell", "host.adjust"]),
        facts(&["app.tell"], &["a.tell", "host.adjust"]),
        facts(&["app.apply"], &["a.type", "host.adjust"]),
    ] {
        descriptor.imports[0].parameters = ["dyn", "spx_64796e", "_x", "雪"]
            .map(|name| Parameter {
                name: name.into(),
                ty: Scalar::I64,
            })
            .to_vec();
        let mut output = String::new();
        render_callback_args(&mut output, &descriptor).unwrap();
        assert!(!output.contains("pub use "));
        assert!(
            output.contains("pub struct spx_host_dot_adjust{pub value: ::core::primitive::i64,}")
        );
        for import in &descriptor.imports {
            let method = &import.public_method;
            assert_eq!(output.matches(&format!("pub struct {method}{{")).count(), 1);
        }
        let fields = [
            "spx_64796e",
            "spx_7370785f363437393665",
            "spx_5f78",
            "spx_e99baa",
        ];
        for (index, field) in fields.iter().enumerate() {
            assert!(output.contains(&format!("pub {field}: ::core::primitive::i64,")));
            assert_eq!(output.matches(&format!("{field}:arg_{index},")).count(), 2);
        }
    }
}

#[test]
fn callback_args_sdk_rolls_back_invalid_imports_and_byte_overflow() {
    let mut descriptor = facts(&["app.apply"], &["host.adjust", "host.flush"]);
    let mut body = String::new();
    render_callback_args(&mut body, &descriptor).unwrap();
    let prefix = MAX_GENERATED_RUST_BYTES - body.len();
    let mut output = "x".repeat(prefix);
    render_callback_args(&mut output, &descriptor).unwrap();
    assert_eq!(output.len(), MAX_GENERATED_RUST_BYTES);
    assert!(output.ends_with(&body));
    output.truncate(prefix);
    output.push('y');
    let err = render_callback_args(&mut output, &descriptor).unwrap_err();
    assert_eq!(err.code, "SPX-B112");
    assert_eq!(err.message, "Native Rust SDK facade exceeds its byte limit");
    assert_eq!(output.len(), prefix + 1);
    assert_eq!(output.pop(), Some('y'));
    assert!(output.bytes().all(|b| b == b'x'));

    let mut output = String::from("unchanged");
    let params = &mut descriptor.imports[1].parameters;
    params.push(params[0].clone());
    assert!(render_callback_args(&mut output, &descriptor).is_err());
    assert_eq!(output, "unchanged");
    descriptor.imports[1].parameters.pop();
    descriptor.imports[1].public_method = encode_stable_id("host.other").unwrap();
    assert!(render_callback_args(&mut output, &descriptor).is_err());
    assert_eq!(output, "unchanged");
}

#[test]
fn preflight_sdk_batch_replays_bounds_fields_and_rollback() {
    let mut descriptor = facts(
        &["app.core", "app.flush", "left.check", "right.check"],
        &["host.flush"],
    );
    descriptor.exports[0].parameters.push(Parameter {
        name: "dyn".into(),
        ty: Scalar::Bool,
    });
    descriptor.exports[1].parameters.clear();
    descriptor.exports[1].result = Scalar::Unit;
    let mut bounds = [0; MAX_EXPORTS];
    bounds[..4].copy_from_slice(&[3, 4096, 4097, 1]);
    let mut body = String::new();
    render_calls(&mut body, &descriptor, &bounds).unwrap();
    assert!(body.contains("pub mod batch{\n#![forbid(unsafe_code)]"));
    let (_, into) = body
        .split_once("pub mod batch_into{\n#![forbid(unsafe_code)]")
        .unwrap();
    assert_eq!(body.matches("spx_scalar_exports!();").count(), 4);
    assert_eq!(
        body.matches("spx_admit_batch!(sdk,items,$cost);").count(),
        2
    );
    assert!(into.contains("output:&mut [$ty]"));
    assert!(!into.contains("Vec"));
    assert!(into.contains("Ok(value)=>*slot=value"));
    assert!(body.contains(
        "spx_export!(spx_app_dot_core,::core::primitive::i64,Some(3);a0 value: ::core::primitive::i64,a1 spx_64796e: ::core::primitive::bool);"
    ));
    assert!(body.contains("spx_export!(spx_app_dot_flush,(),Some(4096););"));
    assert!(body.contains("spx_export!(spx_left_dot_check,::core::primitive::i64,None;a0 value: ::core::primitive::i64);"));
    assert!(body.contains("spx_export!(spx_right_dot_check,::core::primitive::i64,Some(1);a0 value: ::core::primitive::i64);"));
    assert_eq!(body.matches("pub use self::").count(), 1);
    assert!(body.contains("pub use self::spx_app_dot_core as core;"));

    let prefix = MAX_GENERATED_RUST_BYTES - body.len();
    let mut text = "x".repeat(prefix);
    render_calls(&mut text, &descriptor, &bounds).unwrap();
    assert!(text.ends_with(&body));
    assert_eq!(text.len(), MAX_GENERATED_RUST_BYTES);
    text.truncate(prefix);
    text.push('y');
    let err = render_calls(&mut text, &descriptor, &bounds).unwrap_err();
    assert_eq!(err.code, "SPX-B112");
    assert_eq!(text, format!("{}y", "x".repeat(prefix)));

    let mut text = String::from("unchanged");
    for (index, bad) in [(0, 0), (3, 4098), (4, 1)] {
        let mut invalid = bounds;
        invalid[index] = bad;
        assert!(render_calls(&mut text, &descriptor, &invalid).is_err());
        assert_eq!(text, "unchanged");
    }
    descriptor.exports[0].parameters[1].name = "value".into();
    assert!(render_calls(&mut text, &descriptor, &bounds).is_err());
    assert_eq!(text, "unchanged");
}
