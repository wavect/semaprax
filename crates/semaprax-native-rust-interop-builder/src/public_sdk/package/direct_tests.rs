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

#[test]
fn direct_sdk_zero_single_and_multiple_callbacks_forward_exact_signatures() {
    let mut empty = facts(&["app.answer"], &[]);
    empty.exports[0].parameters.clear();
    let lib = render_lib(&empty, &[], &[], None);
    assert!(lib.contains("pub struct Callbacks{}impl NativeRustSdkImports for Callbacks{}"));
    assert!(lib.contains(
        "pub fn answer(&mut self,)->Result<i64,NativeRustSdkCallError>{self.spx_app_dot_answer()}"
    ));

    let single = facts(&["app.apply"], &["host.adjust"]);
    let lib = render_lib(&single, &[], &[], None);
    assert_eq!(lib, render_lib(&single, &[], &[], None));
    assert!(lib.contains("pub fn apply(&mut self,arg_0: i64)->Result<i64,NativeRustSdkCallError>{self.spx_app_dot_apply(arg_0)}"));
    assert!(lib.contains("pub struct Callbacks<F0>{pub adjust:F0,}"));
    assert!(lib.contains("F0:FnMut(i64,)->NativeRustSdkImportResult<i64>"));
    assert!(lib.contains("fn spx_host_dot_adjust(&mut self,arg_0: i64)->NativeRustSdkImportResult<i64>{(self.adjust)(arg_0)}"));

    let mut multiple = facts(&["app.apply"], &["a.notify", "b.test_2"]);
    multiple.imports[0].parameters.clear();
    multiple.imports[0].result = Scalar::Unit;
    multiple.imports[1].parameters.push(Parameter {
        name: "enabled".into(),
        ty: Scalar::Bool,
    });
    multiple.imports[1].result = Scalar::Bool;
    let lib = render_lib(&multiple, &[], &[], None);
    assert!(lib.contains("pub struct Callbacks<F0,F1>{pub notify:F0,pub test_2:F1,}"));
    assert!(lib.contains("F0:FnMut()->NativeRustSdkImportResult<()>,F1:FnMut(i64,bool,)->NativeRustSdkImportResult<bool>"));
    assert!(lib.contains("(self.notify)()"));
    assert!(lib.contains("(self.test_2)(arg_0, arg_1)"));
}

#[test]
fn direct_sdk_unsafe_or_ambiguous_names_keep_encoded_api_only() {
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
        let selection = facts(&["app.apply", id], &["host.adjust"]);
        assert!(direct_name(&selection, id).is_none(), "{id}");
        let lib = render_lib(&selection, &[], &[], None);
        assert!(lib.contains(&format!("pub fn {}(", encode_stable_id(id).unwrap())));
        assert_eq!(lib.matches("pub fn spx_app_dot_apply(").count(), 1);
        let selection = facts(&["app.apply"], &["host.adjust", id]);
        let lib = render_lib(&selection, &[], &[], None);
        assert!(!lib.contains("pub struct Callbacks"), "{id}");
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
        assert!(!lib.contains("pub fn call("));
        assert_eq!(
            lib.contains("pub struct Callbacks"),
            selection.imports[0].id == "x.adjust"
        );
        for export in &selection.exports {
            assert!(lib.contains(&format!("pub fn {}(", export.public_method)));
        }
        for import in &selection.imports {
            assert!(lib.contains(&format!("fn {}(", import.public_method)));
        }
    }
}
