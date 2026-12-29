//! Deterministic generated-crate sources and SDK manifest replay.

use super::project::ProjectSdkSubject;
use super::*;

#[derive(Clone, Copy)]
pub(super) enum IndexedSources<'a> {
    Single(
        &'a semaprax::native_rust_binding::ScalarBindingPlan,
        &'a str,
    ),
    Multiple(
        &'a [semaprax::native_rust_binding::ScalarBindingPlan],
        &'a [&'a str],
        Option<ForeignReturnGuard<'a>>,
    ),
}

#[derive(Clone, Copy)]
pub(super) struct ForeignReturnGuard<'a> {
    pub import_id: &'a str,
    pub assumption_id: &'a str,
    pub proposition_digest: &'a str,
    pub minimum: i64,
    pub maximum: i64,
}

fn parameters(parameters: &[Parameter]) -> String {
    parameters
        .iter()
        .enumerate()
        .map(|(index, parameter)| format!("arg_{index}: {}", parameter.ty.rust()))
        .collect::<Vec<_>>()
        .join(", ")
}

fn arguments(parameters: &[Parameter]) -> String {
    (0..parameters.len())
        .map(|index| format!("arg_{index}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn cargo_features(features: &[String]) -> String {
    format!(
        "[{}]",
        features
            .iter()
            .map(|feature| format!("\"{feature}\""))
            .collect::<Vec<_>>()
            .join(", ")
    )
}

// No renaming or ordering tie-break. The bounded descriptor has at most
// 32 exports and 32 imports. Reserve the entire encoded method namespace.
fn direct_name<'a>(facts: &DescriptorFacts, id: &'a str) -> Option<&'a str> {
    let name = id.rsplit('.').next()?;
    if !validate_identifier(id)
        || id.split('.').any(str::is_empty)
        || name.starts_with("spx_")
        || matches!(
            name,
            "new"
                | "bridge"
                | "drop"
                | "union"
                | "macro_rules"
                | "raw"
                | "safe"
                | "auto"
                | "default"
        )
        || semaprax::native_rust_binding::rust_api_path_tokens(name).as_deref() != Some(name)
    {
        return None;
    }
    (selected_tails(facts).filter(|tail| *tail == name).count() == 1).then_some(name)
}

fn selected_tails(facts: &DescriptorFacts) -> impl Iterator<Item = &str> {
    facts
        .exports
        .iter()
        .map(|item| &item.id)
        .chain(facts.imports.iter().map(|item| &item.id))
        .filter_map(|id| id.rsplit('.').next())
}

// Appending the suffix is injective, but a direct tail takes precedence.
// In particular, "spx" alone would cross into the encoded namespace.
fn callback_signature(facts: &DescriptorFacts, name: &str, export: &Export) -> Option<String> {
    let adapter = format!("{name}_callback");
    if adapter.starts_with("spx_") || selected_tails(facts).any(|tail| tail == adapter) {
        return None;
    }
    Some(format!(
        "pub fn {adapter}(&mut self)->impl FnMut({})->Result<{},NativeRustSdkCallError> + '_",
        closure_parameters(&export.parameters),
        export.result.rust()
    ))
}

fn closure_parameters(params: &[Parameter]) -> String {
    let mut output = String::new();
    for parameter in params {
        output.push_str(parameter.ty.rust());
        output.push(',');
    }
    output
}

fn export_signature(export: &Export, direct: Option<&str>) -> String {
    let comma = if direct.is_some() || !export.parameters.is_empty() {
        ","
    } else {
        ""
    };
    format!(
        "pub fn {}(&mut self{comma}{})->Result<{},NativeRustSdkCallError>",
        direct.unwrap_or(&export.public_method),
        parameters(&export.parameters),
        export.result.rust()
    )
}

fn import_signature(import: &Import) -> String {
    format!(
        "fn {}(&mut self{}{})->NativeRustSdkImportResult<{}>;",
        import.public_method,
        if import.parameters.is_empty() {
            ""
        } else {
            ","
        },
        parameters(&import.parameters),
        import.result.rust()
    )
}

fn host_names(facts: &DescriptorFacts) -> Option<Vec<&str>> {
    facts
        .imports
        .iter()
        .map(|i| direct_name(facts, &i.id))
        .collect()
}

fn function_result(import: &Import) -> String {
    let result = import.result.rust();
    if import.failure_domain.is_some() {
        format!("Result<{result},ImportError>")
    } else {
        result.to_owned()
    }
}

fn host_bound(import: &Import, style: HostStyle) -> String {
    let result = import.result.rust();
    let mut args = closure_parameters(&import.parameters);
    if matches!(
        style,
        HostStyle::StatefulFunctions | HostStyle::StatefulCallbacks
    ) {
        args.insert_str(0, "&mut S,");
    }
    match style {
        HostStyle::Callbacks | HostStyle::StatefulCallbacks => {
            format!("FnMut({args})->NativeRustSdkImportResult<{result}>")
        }
        HostStyle::Functions | HostStyle::StatefulFunctions => {
            format!("FnMut({args})->{}", function_result(import))
        }
    }
}

// One concrete type parameter per field. Neither a boxed closure nor a
// 'static bound is needed. A partial set cannot implement the whole trait.
fn render_callbacks(output: &mut String, facts: &DescriptorFacts) {
    // If any short name is unavailable, use the checked method spelling
    // for every field in descriptor order. Never pick a collision winner.
    let (names, qualified) = match host_names(facts) {
        Some(names) => (names, false),
        None => (
            facts
                .imports
                .iter()
                .map(|i| i.public_method.as_str())
                .collect(),
            true,
        ),
    };
    let types = (0..names.len())
        .map(|i| format!("F{i}"))
        .collect::<Vec<_>>()
        .join(",");
    for style in [
        HostStyle::Callbacks,
        HostStyle::Functions,
        HostStyle::StatefulFunctions,
        HostStyle::StatefulCallbacks,
    ] {
        render_host(output, &facts.imports, &names, &types, style, qualified);
    }
    if !qualified && !names.is_empty() {
        render_borrowed_host(output, &facts.imports, &names);
    }
}

#[derive(Clone, Copy)]
enum HostStyle {
    Callbacks,
    Functions,
    StatefulFunctions,
    StatefulCallbacks,
}

fn render_host(
    output: &mut String,
    imports: &[Import],
    names: &[&str],
    types: &str,
    style: HostStyle,
    qualified: bool,
) {
    let (callbacks, functions) = if qualified {
        ("QualifiedCallbacks", "QualifiedFunctions")
    } else {
        ("Callbacks", "Functions")
    };
    let host = match style {
        HostStyle::Callbacks => callbacks,
        HostStyle::Functions => functions,
        HostStyle::StatefulFunctions | HostStyle::StatefulCallbacks => {
            if names.is_empty() {
                return;
            }
            let fields = if matches!(style, HostStyle::StatefulCallbacks) {
                callbacks
            } else {
                functions
            };
            // Keep the receiver separate from every authored field, including
            // `state` or `with_state`. Rust method calls and field accesses differ.
            writeln!(
                output,
                "pub struct Stateful{fields}<'a,S,{types}>(&'a mut S,{fields}<{types}>);"
            )
            .expect("writing generated Rust cannot fail");
            writeln!(output, "impl<{types}> {fields}<{types}>{{pub fn with_state<S>(self,state:&mut S)->Stateful{fields}<'_,S,{types}>{{Stateful{fields}(state,self)}}}}")
            .expect("writing generated Rust cannot fail");
            write!(
                output,
                "impl<S,{types}> NativeRustSdkImports for Stateful{fields}<'_,S,{types}> where "
            )
            .expect("writing generated Rust cannot fail");
            render_host_methods(output, imports, names, style);
            return;
        }
    };
    if names.is_empty() {
        writeln!(
            output,
            "pub struct {host}{{}}impl NativeRustSdkImports for {host}{{}}"
        )
        .expect("writing generated Rust cannot fail");
        return;
    }
    if matches!(style, HostStyle::Functions) && imports.iter().any(|i| i.failure_domain.is_some()) {
        output.push_str("#[derive(Clone,Copy,Debug,Eq,PartialEq)]pub struct ImportError{pub code:NonZeroU32,pub retryable:bool}\n");
        output.push_str(
            r#"impl core::fmt::Display for ImportError{
fn fmt(&self,f:&mut core::fmt::Formatter<'_>)->core::fmt::Result{
write!(f,"import failed (code={}, retryable={})",self.code,self.retryable)
}}
impl std::error::Error for ImportError{}
"#,
        );
    }
    write!(output, "pub struct {host}<{types}>{{").expect("writing generated Rust cannot fail");
    for (i, name) in names.iter().enumerate() {
        write!(output, "pub {name}:F{i},").expect("writing generated Rust cannot fail");
    }
    write!(
        output,
        "}}impl<{types}> NativeRustSdkImports for {host}<{types}> where "
    )
    .expect("writing generated Rust cannot fail");
    render_host_methods(output, imports, names, style);
}

fn render_host_methods(output: &mut String, imports: &[Import], names: &[&str], style: HostStyle) {
    for (i, import) in imports.iter().enumerate() {
        write!(output, "F{i}:{},", host_bound(import, style))
            .expect("writing generated Rust cannot fail");
    }
    output.push('{');
    for (name, import) in names.iter().zip(imports) {
        let args = arguments(&import.parameters);
        let call = match style {
            HostStyle::StatefulFunctions | HostStyle::StatefulCallbacks => {
                format!("(self.1.{name})(&mut *self.0,{args})")
            }
            _ => format!("(self.{name})({args})"),
        };
        render_host_method(output, import, &call, style);
    }
    output.push_str("}\n");
}

fn render_host_method(output: &mut String, import: &Import, call: &str, style: HostStyle) {
    write!(
        output,
        "fn {}(&mut self,{})->NativeRustSdkImportResult<{}>{{",
        import.public_method,
        parameters(&import.parameters),
        import.result.rust()
    )
    .expect("writing generated Rust cannot fail");
    match (style, &import.failure_domain) {
        (HostStyle::Callbacks | HostStyle::StatefulCallbacks, _) => output.push_str(call),
        (HostStyle::Functions | HostStyle::StatefulFunctions, None) => {
            write!(output, "NativeRustSdkImportResult::Success({call})")
                .expect("writing generated Rust cannot fail");
        }
        (HostStyle::Functions | HostStyle::StatefulFunctions, Some(_)) => {
            output.push_str("match ");
            output.push_str(call);
            output.push_str("{Ok(value)=>NativeRustSdkImportResult::Success(value),Err(ImportError{code,retryable})=>NativeRustSdkImportResult::Status{code,class:NativeRustSdkStatusClass::Import,retryable}}");
        }
    }
    output.push('}');
}

// The trait and Functions share both the Rust result and its conversion to
// the encoded protocol. Use trait dispatch even if H has an inherent method
// of the same name. The adapter only reborrows the supplied host.
fn render_borrowed_host(output: &mut String, imports: &[Import], names: &[&str]) {
    output.push_str("pub trait RustHost{");
    for (import, name) in imports.iter().zip(names) {
        let comma = if import.parameters.is_empty() {
            ""
        } else {
            ","
        };
        write!(
            output,
            "fn {name}(&mut self{comma}{})->{};",
            parameters(&import.parameters),
            function_result(import)
        )
        .expect("writing generated Rust cannot fail");
    }
    output.push_str(
        r#"}
pub struct BoundHost<'a,H:?Sized>(&'a mut H);
pub fn bind_host<H:RustHost+?Sized>(host:&mut H)->BoundHost<'_,H>{BoundHost(host)}
impl<H:RustHost+?Sized> NativeRustSdkImports for BoundHost<'_,H>{
"#,
    );
    for (import, name) in imports.iter().zip(names) {
        let args = arguments(&import.parameters);
        let call = format!("RustHost::{name}(&mut *self.0,{args})");
        render_host_method(output, import, &call, HostStyle::Functions);
    }
    output.push_str("}\n");
}

// These functions use only already selected direct names. Keep the error
// type and host construction inside the module to leave the SDK API intact.
fn render_free_exports(output: &mut String, facts: &DescriptorFacts) {
    let mut eligible = facts
        .exports
        .iter()
        .filter_map(|export| direct_name(facts, &export.id).map(|name| (name, export)))
        .peekable();
    if eligible.peek().is_none() {
        return;
    }
    output.push_str(
        r#"pub mod exports{
use super::{Functions,NativeRustSdk,NativeRustSdkAdmissionError,NativeRustSdkCallError};
#[derive(Debug,Eq,PartialEq)]
pub enum Error{Admission(NativeRustSdkAdmissionError),Call(NativeRustSdkCallError)}
impl core::fmt::Display for Error{
fn fmt(&self,f:&mut core::fmt::Formatter<'_>)->core::fmt::Result{
match self{
Self::Admission(error)=>core::fmt::Display::fmt(error,f),
Self::Call(error)=>core::fmt::Display::fmt(error,f),
}
}}
impl std::error::Error for Error{
fn source(&self)->Option<&(dyn std::error::Error+'static)>{
match self{
Self::Admission(error)=>Some(error),
Self::Call(error)=>Some(error),
}
}}
"#,
    );
    for (name, export) in eligible {
        output.push_str("pub fn ");
        output.push_str(name);
        output.push('(');
        output.push_str(&parameters(&export.parameters));
        output.push_str(")->Result<");
        output.push_str(export.result.rust());
        output.push_str(",Error>{NativeRustSdk::new(Functions{},&[]).map_err(Error::Admission)?.");
        output.push_str(&export.public_method);
        output.push('(');
        output.push_str(&arguments(&export.parameters));
        output.push_str(").map_err(Error::Call)}\n");
    }
    output.push_str("}\n");
}

// Phase A saturates every bound above the bridge budget at this sentinel.
const INCONCLUSIVE: u16 = crate::implementation::MAX_CALLS_PER_BRIDGE as u16 + 1;

fn validate_bounds(facts: &DescriptorFacts, bounds: &[u16; MAX_EXPORTS]) -> Result<(), Diagnostic> {
    let count = facts.exports.len();
    if count == 0
        || count > MAX_EXPORTS
        || bounds[..count]
            .iter()
            .any(|n| !(1..=INCONCLUSIVE).contains(n))
        || bounds[count..].iter().any(|&n| n != 0)
    {
        return Err(sdk_error("Native Rust SDK call plan replay failed"));
    }
    Ok(())
}

// Called only for a replayed, non-indexed descriptor with the corresponding
// Phase A counts in export order. Keep the checked methods as the only dispatch
// path and avoid any private helper names that could collide with an export.
pub(super) fn render_preflight(
    output: &mut String,
    facts: &DescriptorFacts,
    bounds: &[u16; MAX_EXPORTS],
) -> Result<(), Diagnostic> {
    validate_bounds(facts, bounds)?;
    let start = output.len();
    output.push_str(
        r#"/// Refuse before dispatch when the crossing budget cannot be confirmed.
/// A dispatched call can still fail after host effects. No operation retries.
pub mod preflight{
#![forbid(unsafe_code)]
#[derive(Debug,Eq,PartialEq)]
pub enum PreflightError{
Inconclusive,
Insufficient{required:u32,remaining:u32},
Call(super::NativeRustSdkCallError),
}
impl ::core::fmt::Display for PreflightError{
fn fmt(&self,f:&mut ::core::fmt::Formatter<'_>)->::core::fmt::Result{
match self{
Self::Inconclusive=>f.write_str("crossing estimate exceeds the SDK limit"),
Self::Insufficient{required,remaining}=>write!(f,"call may need {required} crossings, {remaining} remaining"),
Self::Call(error)=>::core::fmt::Display::fmt(error,f),
}
}}
impl ::std::error::Error for PreflightError{
fn source(&self)->Option<&(dyn ::std::error::Error+'static)>{
match self{Self::Call(error)=>Some(error),_=>None}
}}
"#,
    );
    for (export, &required) in facts.exports.iter().zip(bounds) {
        let method = &export.public_method;
        let args = arguments(&export.parameters);
        writeln!(
            output,
            "pub fn {method}<H:super::NativeRustSdkImports>(sdk:&mut super::NativeRustSdk<H>,{})->Result<{},PreflightError>{{",
            parameters(&export.parameters),
            export.result.rust(),
        )
        .expect("writing generated Rust cannot fail");
        if required == INCONCLUSIVE {
            writeln!(
                output,
                "let _=(sdk,{args});Err(PreflightError::Inconclusive)}}"
            )
            .expect("writing generated Rust cannot fail");
        } else {
            writeln!(
                output,
                "let remaining=super::remaining_crossings(sdk);if remaining<{required}{{return Err(PreflightError::Insufficient{{required:{required},remaining}})}}\nsdk.{method}({args}).map_err(PreflightError::Call)}}"
            )
            .expect("writing generated Rust cannot fail");
        }
        if let Some(name) = direct_name(facts, &export.id) {
            writeln!(output, "pub use self::{method} as {name};")
                .expect("writing generated Rust cannot fail");
        }
    }
    output.push_str("}\n");
    if output.len() > MAX_GENERATED_RUST_BYTES {
        output.truncate(start);
        return Err(sdk_error("Native Rust SDK facade exceeds its byte limit"));
    }
    Ok(())
}

// The escape namespace is disjoint from ordinary fields, including authored
// names that already look like encoded bytes. Never splice unchecked text.
fn named_field(name: &str) -> String {
    if name.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && !name.starts_with("spx_")
        && !matches!(
            name,
            "union" | "macro_rules" | "raw" | "safe" | "auto" | "default"
        )
        && semaprax::native_rust_binding::rust_api_path_tokens(name).as_deref() == Some(name)
    {
        return name.to_owned();
    }
    let mut field = String::from("spx_");
    for byte in name.bytes() {
        write!(field, "{byte:02x}").expect("writing generated Rust cannot fail");
    }
    field
}

// A direct export alias can itself be named i64, bool or core.
fn named_type(ty: Scalar) -> &'static str {
    match ty {
        Scalar::Unit => "()",
        Scalar::I64 => "::core::primitive::i64",
        Scalar::Bool => "::core::primitive::bool",
        Scalar::ResultI64I64 => {
            "::core::result::Result<::core::primitive::i64,::core::primitive::i64>"
        }
    }
}

fn valid_argument_fields(params: &[Parameter]) -> bool {
    params.len() <= 8
        && params.iter().enumerate().all(|(i, p)| {
            !p.name.is_empty()
                && p.name.len() <= MAX_IDENTIFIER_BYTES
                && matches!(p.ty, Scalar::I64 | Scalar::Bool)
                && !params[..i].iter().any(|q| q.name == p.name)
        })
}

fn validate_named(facts: &DescriptorFacts) -> Result<(), Diagnostic> {
    // Descriptor replay bounds this to 32 exports with eight parameters each.
    // Validate before appending. The two injective encodings and direct_name
    // then leave no order-dependent collision resolution to the Rust compiler.
    if facts.exports.is_empty() || facts.exports.len() > MAX_EXPORTS {
        return Err(sdk_error("Native Rust SDK named argument replay failed"));
    }
    let mut methods = BTreeSet::new();
    for export in &facts.exports {
        if export.public_method != encode_stable_id(&export.id)?
            || !methods.insert(&export.public_method)
            || !valid_argument_fields(&export.parameters)
        {
            return Err(sdk_error("Native Rust SDK named argument replay failed"));
        }
    }
    Ok(())
}

pub(super) fn render_named(output: &mut String, facts: &DescriptorFacts) -> Result<(), Diagnostic> {
    validate_named(facts)?;
    let start = output.len();
    output.push_str(
        "pub mod named{\n#![forbid(unsafe_code)]\n#![allow(non_camel_case_types,non_snake_case)]\n",
    );
    for export in &facts.exports {
        let method = &export.public_method;
        write!(output, "pub struct {method}{{").expect("writing generated Rust cannot fail");
        let mut args = String::new();
        for parameter in &export.parameters {
            let field = named_field(&parameter.name);
            write!(output, "pub {field}: {},", named_type(parameter.ty))
                .expect("writing generated Rust cannot fail");
            args.push_str(",self.");
            args.push_str(&field);
        }
        writeln!(
            output,
            "}}\nimpl {method}{{pub fn call<H:super::NativeRustSdkImports>(self,sdk:&mut super::NativeRustSdk<H>)->::core::result::Result<{},super::preflight::PreflightError>{{super::preflight::{method}(sdk{args})}}}}",
            named_type(export.result)
        )
        .expect("writing generated Rust cannot fail");
        if let Some(name) = direct_name(facts, &export.id) {
            writeln!(output, "pub use self::{method} as {name};")
                .expect("writing generated Rust cannot fail");
        }
    }
    output.push_str("}\n");
    finish_argument_module(output, start)
}

fn validate_callback_args(facts: &DescriptorFacts) -> Result<(), Diagnostic> {
    let invalid = || sdk_error("Native Rust SDK callback argument replay failed");
    if facts.imports.len() > MAX_IMPORTS {
        return Err(invalid());
    }
    let mut methods = BTreeSet::new();
    for import in &facts.imports {
        if import.public_method != encode_stable_id(&import.id)?
            || !methods.insert(&import.public_method)
            || !valid_argument_fields(&import.parameters)
        {
            return Err(invalid());
        }
    }
    Ok(())
}

// The ordinary host still checks the closure result and borrows any shared
// state. Only the positional inputs become a named record, once per call.
pub(super) fn render_callback_args(
    output: &mut String,
    facts: &DescriptorFacts,
) -> Result<(), Diagnostic> {
    if facts.imports.is_empty() {
        return Ok(());
    }
    validate_callback_args(facts)?;
    let start = output.len();
    let aliases = host_names(facts);
    output.push_str(
        "pub mod callback_args{\n#![forbid(unsafe_code)]\n#![allow(non_camel_case_types,non_snake_case)]\n",
    );
    for (i, import) in facts.imports.iter().enumerate() {
        let method = &import.public_method;
        write!(output, "pub struct {method}{{").expect("writing generated Rust cannot fail");
        let mut types = String::new();
        let mut fields = String::new();
        for (index, parameter) in import.parameters.iter().enumerate() {
            let field = named_field(&parameter.name);
            let ty = named_type(parameter.ty);
            write!(output, "pub {field}: {ty},").expect("writing generated Rust cannot fail");
            write!(types, "{ty},").expect("writing generated Rust cannot fail");
            write!(fields, "{field}:arg_{index},").expect("writing generated Rust cannot fail");
        }
        let args = arguments(&import.parameters);
        writeln!(
            output,
            "}}\nimpl {method}{{\n\
             pub fn bind<R>(mut f:impl ::core::ops::FnMut(Self)->R)->impl ::core::ops::FnMut({types})->R{{move |{args}|f(Self{{{fields}}})}}\n\
             pub fn bind_with_state<S,R>(mut f:impl ::core::ops::FnMut(&mut S,Self)->R)->impl ::core::ops::FnMut(&mut S,{types})->R{{move |state:&mut S,{args}|f(state,Self{{{fields}}})}}\n}}"
        )
        .expect("writing generated Rust cannot fail");
        if let Some(names) = &aliases {
            writeln!(output, "pub use self::{method} as {};", names[i])
                .expect("writing generated Rust cannot fail");
        }
    }
    output.push_str("}\n");
    finish_argument_module(output, start)
}

// Each invocation fixes its own method, field order and held bound. There
// is no public constructor for a cheaper estimate or an unchecked dispatch.
pub(super) fn render_batch(
    output: &mut String,
    facts: &DescriptorFacts,
    bounds: &[u16; MAX_EXPORTS],
) -> Result<(), Diagnostic> {
    validate_bounds(facts, bounds)?;
    validate_named(facts)?;
    let start = output.len();
    // Both facades expand the same method, bound and alias inventory. The
    // macros have no value-level names that could shadow an export alias.
    output.push_str("macro_rules! spx_batch_exports {()=>{\n");
    for (export, &bound) in facts.exports.iter().zip(bounds) {
        let method = &export.public_method;
        let fields = export
            .parameters
            .iter()
            .map(|p| named_field(&p.name))
            .collect::<Vec<_>>()
            .join(",");
        let cost = if bound == INCONCLUSIVE {
            "None".to_owned()
        } else {
            format!("Some({bound})")
        };
        writeln!(
            output,
            "batch_call!({method},{},{cost};{fields});",
            named_type(export.result)
        )
        .expect("writing generated Rust cannot fail");
        if let Some(name) = direct_name(facts, &export.id) {
            writeln!(output, "pub use self::{method} as {name};")
                .expect("writing generated Rust cannot fail");
        }
    }
    output.push_str("}}\n");
    output.push_str(
        r#"macro_rules! spx_admit_batch {
($sdk:ident,$items:ident,$cost:expr)=>{
let cost:Option<u32>=$cost;
let Some(cost)=cost else{return Err(BatchError::Inconclusive)};
let maximum=super::remaining_crossings($sdk)/cost;
let requested=$items.len();
if requested>maximum as usize{return Err(BatchError::Insufficient{requested,maximum})}
}}
"#,
    );
    output.push_str(
        r#"/// Check the whole slice before entry. Host effects are never rolled back.
pub mod batch{
#![forbid(unsafe_code)]
#[derive(Debug,Eq,PartialEq)]
pub enum BatchError<T>{
Inconclusive,
Insufficient{requested:usize,maximum:u32},
Call{completed:Vec<T>,error:super::NativeRustSdkCallError},
}
impl<T> ::core::fmt::Display for BatchError<T>{
fn fmt(&self,f:&mut ::core::fmt::Formatter<'_>)->::core::fmt::Result{
match self{
Self::Inconclusive=>f.write_str("crossing estimate exceeds the SDK limit"),
Self::Insufficient{requested,maximum}=>write!(f,"requested {requested} calls, capacity covers {maximum}"),
Self::Call{completed,error}=>write!(f,"batch failed after {} completed calls ({error})",completed.len()),
}
}}
impl<T: ::core::fmt::Debug> ::std::error::Error for BatchError<T>{
fn source(&self)->Option<&(dyn ::std::error::Error+'static)>{
match self{Self::Call{error,..}=>Some(error),_=>None}
}}
macro_rules! batch_call {
($method:ident,$ty:ty,$cost:expr;$($field:ident),*)=>{
pub fn $method<H:super::NativeRustSdkImports>(
sdk:&mut super::NativeRustSdk<H>,items:&[super::named::$method]
)->Result<Vec<$ty>,BatchError<$ty>>{
if items.is_empty(){return Ok(Vec::new())}
spx_admit_batch!(sdk,items,$cost);
let mut completed=Vec::with_capacity(items.len());
for _item in items{
match sdk.$method($(_item.$field),*){
Ok(value)=>completed.push(value),
Err(error)=>return Err(BatchError::Call{completed,error}),
}
}
Ok(completed)
}
}}
spx_batch_exports!();
}
"#,
    );
    output.push_str(include_str!("package/batch_into.rs.in"));
    finish_argument_module(output, start)
}

fn finish_argument_module(output: &mut String, start: usize) -> Result<(), Diagnostic> {
    if output.len() > MAX_GENERATED_RUST_BYTES {
        output.truncate(start);
        return Err(sdk_error("Native Rust SDK facade exceeds its byte limit"));
    }
    Ok(())
}

fn render_lib(
    facts: &DescriptorFacts,
    capabilities: &[String],
    rust_dependencies: &[semaprax::project::RustDependency],
    indexed: Option<IndexedSources<'_>>,
) -> String {
    let mut output = String::with_capacity(65_536);
    output.push_str("#[path=\"semaprax_native_rust_interop.rs\"]mod inner;\nmod public_api{#![forbid(unsafe_code)]\nuse super::inner;\nuse core::num::NonZeroU32;\n#[repr(u8)]#[derive(Clone,Copy,Debug,Eq,PartialEq)]pub enum NativeRustSdkStatusClass{Semantic=1,Contract=2,Import=3,Adapter=4}\n#[derive(Debug,Eq,PartialEq)]pub enum NativeRustSdkImportResult<T>{Success(T),Status{code:NonZeroU32,class:NativeRustSdkStatusClass,retryable:bool},HostFailure}\n#[derive(Debug,Eq,PartialEq)]pub enum NativeRustSdkCallError{Semantic{domain_id:&'static str,code:NonZeroU32,class:NativeRustSdkStatusClass,retryable:bool},HostFailed,HostPanicked,AdapterRejected}\n#[derive(Clone,Copy,Debug,Eq,PartialEq)]pub struct NativeRustSdkAdmissionError;\n");
    output.push_str(r#"impl core::fmt::Display for NativeRustSdkAdmissionError{
fn fmt(&self,f:&mut core::fmt::Formatter<'_>)->core::fmt::Result{
f.write_str("native SDK capabilities rejected")
}}
impl std::error::Error for NativeRustSdkAdmissionError{}
impl core::fmt::Display for NativeRustSdkCallError{
fn fmt(&self,f:&mut core::fmt::Formatter<'_>)->core::fmt::Result{
match self{
Self::Semantic{domain_id,code,class,retryable}=>{
let name=match class{
NativeRustSdkStatusClass::Semantic=>"Semantic",
NativeRustSdkStatusClass::Contract=>"Contract",
NativeRustSdkStatusClass::Import=>"Import",
NativeRustSdkStatusClass::Adapter=>"Adapter",
};
write!(f,"native call failed (domain={domain_id}, class={name}, code={code}, retryable={retryable})")
}
Self::HostFailed=>f.write_str("native host failed"),
Self::HostPanicked=>f.write_str("native host panicked"),
Self::AdapterRejected=>f.write_str("native adapter rejected call"),
}
}}
impl std::error::Error for NativeRustSdkCallError{}
"#);
    output.push_str("pub trait NativeRustSdkImports{");
    for import in &facts.imports {
        output.push_str(&import_signature(import));
    }
    output.push_str("}\nstruct HostAdapter<H>(H);\nimpl<H:NativeRustSdkImports>inner::NativeRustImports for HostAdapter<H>{");
    for import in &facts.imports {
        let args = arguments(&import.parameters);
        write!(
            output,
            "fn {}(&mut self{}{})->inner::NativeRustImportResult<{}>{{match self.0.{}({}){{NativeRustSdkImportResult::Success(value)=>inner::NativeRustImportResult::Success(value),NativeRustSdkImportResult::Status{{code,class,retryable}}=>inner::NativeRustImportResult::Status{{code,class:match class{{NativeRustSdkStatusClass::Semantic=>inner::NativeRustStatusClass::Semantic,NativeRustSdkStatusClass::Contract=>inner::NativeRustStatusClass::Contract,NativeRustSdkStatusClass::Import=>inner::NativeRustStatusClass::Import,NativeRustSdkStatusClass::Adapter=>inner::NativeRustStatusClass::Adapter}},retryable}},NativeRustSdkImportResult::HostFailure=>inner::NativeRustImportResult::HostFailure}}}}",
            import.inner_method,
            if import.parameters.is_empty() { "" } else { "," },
            parameters(&import.parameters),
            import.result.rust(),
            import.public_method,
            args,
        )
        .expect("writing generated Rust cannot fail");
    }
    output.push_str("}\npub struct NativeRustSdk<H:NativeRustSdkImports>{bridge:inner::NativeRustBridge<HostAdapter<H>>}\nimpl<H:NativeRustSdkImports>NativeRustSdk<H>{pub fn new(host:H,capabilities:&[&str])->Result<Self,NativeRustSdkAdmissionError>{let capabilities=inner::NativeRustCapabilities::new(capabilities).map_err(|_|NativeRustSdkAdmissionError)?;Ok(Self{bridge:inner::NativeRustBridge::new(HostAdapter(host),capabilities)})}\n");
    for export in &facts.exports {
        let args = arguments(&export.parameters);
        write!(
            output,
            "{}{{self.bridge.{}({}).map_err(|error|match error{{inner::NativeRustCallError::Semantic{{domain_id,code,class,retryable}}=>NativeRustSdkCallError::Semantic{{domain_id,code,class:match class{{inner::NativeRustStatusClass::Semantic=>NativeRustSdkStatusClass::Semantic,inner::NativeRustStatusClass::Contract=>NativeRustSdkStatusClass::Contract,inner::NativeRustStatusClass::Import=>NativeRustSdkStatusClass::Import,inner::NativeRustStatusClass::Adapter=>NativeRustSdkStatusClass::Adapter}},retryable}},inner::NativeRustCallError::HostFailed=>NativeRustSdkCallError::HostFailed,inner::NativeRustCallError::HostPanicked=>NativeRustSdkCallError::HostPanicked,inner::NativeRustCallError::AdapterRejected=>NativeRustSdkCallError::AdapterRejected}})}}",
            export_signature(export, None),
            export.inner_method,
            args,
        )
        .expect("writing generated Rust cannot fail");
        if indexed.is_none() {
            if let Some(name) = direct_name(facts, &export.id) {
                writeln!(
                    output,
                    "{}{{self.{}({args})}}",
                    export_signature(export, Some(name)),
                    export.public_method
                )
                .expect("writing generated Rust cannot fail");
                if let Some(signature) = callback_signature(facts, name, export) {
                    writeln!(output, "{signature}{{move |{args}|self.{name}({args})}}")
                        .expect("writing generated Rust cannot fail");
                }
            }
        }
    }
    output.push_str("}\n");
    // A package function leaves same-named export methods and callbacks intact.
    output.push_str("/// Remaining entries and callbacks on this SDK. This observation reserves no calls.\npub fn remaining_crossings<H:NativeRustSdkImports>(sdk:&NativeRustSdk<H>)->u32{sdk.bridge.remaining_crossings()}\n");
    if indexed.is_none() {
        render_callbacks(&mut output, facts);
        if facts.imports.is_empty() && capabilities.is_empty() {
            render_free_exports(&mut output, facts);
        }
    }
    output.push_str("pub const SEMAPRAX_NATIVE_RUST_SDK_CAPABILITIES:&[&str]=&[");
    for (index, capability) in capabilities.iter().enumerate() {
        if index != 0 {
            output.push(',');
        }
        json_string(&mut output, capability);
    }
    output.push_str("];\n");
    if let Some(IndexedSources::Single(plan, package_source)) = indexed {
        let cargo_alias = semaprax::native_rust_binding::rust_api_path_tokens(&plan.cargo_alias)
            .expect("checked indexed Cargo alias");
        let rust_path = semaprax::native_rust_binding::rust_api_path_tokens(&plan.rust_path)
            .expect("checked indexed Rust path");
        let import = &facts.imports[0];
        let parameter_types = import
            .parameters
            .iter()
            .map(|parameter| parameter.ty.rust())
            .collect::<Vec<_>>()
            .join(",");
        let arguments = arguments(&import.parameters);
        let declarations = parameters(&import.parameters);
        if plan.receiver == "shared" {
            let receiver_type = rust_path.rsplit_once("::").expect("checked method path").0;
            let method_types = import.parameters[1..]
                .iter()
                .map(|parameter| parameter.ty.rust())
                .collect::<Vec<_>>()
                .join(",");
            let method_arguments = (1..import.parameters.len())
                .map(|index| format!("arg_{index}"))
                .collect::<Vec<_>>()
                .join(",");
            write!(
                output,
                "pub const SEMAPRAX_INDEXED_SCALAR_PROFILE:&str=\"semaprax.native-rust-indexed-scalar.v1\";\npub const SEMAPRAX_RUST_API_INDEX_DIGEST:&str={:?};\npub const SEMAPRAX_RUST_API_PACKAGE_SOURCE_DIGEST:&str={:?};\nmod {}{{\n{}\n}}\npub struct IndexedScalarHost;\nimpl NativeRustSdkImports for IndexedScalarHost{{fn {}(&mut self,{})->NativeRustSdkImportResult<{}>{{let receiver:{receiver_type}=<{receiver_type} as core::convert::From<i64>>::from(arg_0);let target:fn(&{receiver_type}{}{})->{}={};NativeRustSdkImportResult::Success(target(&receiver{}{}))}}}}\npub fn indexed_scalar_sdk(capabilities:&[&str])->Result<NativeRustSdk<IndexedScalarHost>,NativeRustSdkAdmissionError>{{NativeRustSdk::new(IndexedScalarHost,capabilities)}}\n",
                plan.index_digest,
                plan.package_source_sha256,
                cargo_alias,
                package_source,
                import.public_method,
                declarations,
                import.result.rust(),
                if method_types.is_empty() { "" } else { "," },
                method_types,
                import.result.rust(),
                rust_path,
                if method_arguments.is_empty() { "" } else { "," },
                method_arguments,
            )
            .expect("writing indexed Rust method source cannot fail");
        } else {
            write!(
            output,
            "pub const SEMAPRAX_INDEXED_SCALAR_PROFILE:&str=\"semaprax.native-rust-indexed-scalar.v1\";\npub const SEMAPRAX_RUST_API_INDEX_DIGEST:&str={:?};\npub const SEMAPRAX_RUST_API_PACKAGE_SOURCE_DIGEST:&str={:?};\nmod {}{{\n{}\n}}\npub struct IndexedScalarHost;\nimpl NativeRustSdkImports for IndexedScalarHost{{fn {}(&mut self{}{})->NativeRustSdkImportResult<{}>{{let target:fn({})->{}={};NativeRustSdkImportResult::Success(target({}))}}}}\npub fn indexed_scalar_sdk(capabilities:&[&str])->Result<NativeRustSdk<IndexedScalarHost>,NativeRustSdkAdmissionError>{{NativeRustSdk::new(IndexedScalarHost,capabilities)}}\n",
            plan.index_digest,
            plan.package_source_sha256,
            cargo_alias,
            package_source,
            import.public_method,
            if declarations.is_empty() { "" } else { "," },
            declarations,
            import.result.rust(),
            parameter_types,
            import.result.rust(),
            rust_path,
            arguments,
        )
        .expect("writing indexed Rust source cannot fail");
        }
    }
    if let Some(IndexedSources::Multiple(plans, sources, guard)) = indexed {
        render_indexed_multiple(&mut output, facts, plans, sources, guard);
    }
    output.push_str("}\npub use public_api::*;\n");
    for (index, dependency) in rust_dependencies.iter().enumerate() {
        let ident = dependency.crate_ident();
        writeln!(
            output,
            "pub use ::spx_rust_dependency_{index} as rust_dependency_{ident};"
        )
        .expect("writing generated Rust cannot fail");
    }
    output
}

fn render_indexed_multiple(
    output: &mut String,
    facts: &DescriptorFacts,
    plans: &[semaprax::native_rust_binding::ScalarBindingPlan],
    sources: &[&str],
    guard: Option<ForeignReturnGuard<'_>>,
) {
    output.push_str("pub const SEMAPRAX_INDEXED_SCALAR_PROFILE:&str=\"semaprax.native-rust-indexed-scalars.v1\";\npub const SEMAPRAX_RUST_API_SELECTIONS:&[(&str,&str,&str,&str)]=&[");
    for plan in plans {
        write!(
            output,
            "({:?},{:?},{:?},{:?}),",
            plan.import_id, plan.index_digest, plan.package_source_sha256, plan.physical_symbol
        )
        .expect("writing indexed identities cannot fail");
    }
    output.push_str("];\n");
    let mut aliases = BTreeSet::new();
    let mut methods = String::new();
    for (plan, source) in plans.iter().zip(sources) {
        let alias = semaprax::native_rust_binding::rust_api_path_tokens(&plan.cargo_alias)
            .expect("checked indexed Cargo alias");
        let path = semaprax::native_rust_binding::rust_api_path_tokens(&plan.rust_path)
            .expect("checked indexed Rust path");
        if aliases.insert(&plan.cargo_alias) {
            writeln!(output, "mod {alias}{{\n{source}\n}}")
                .expect("writing indexed source cannot fail");
        }
        let import = facts
            .imports
            .iter()
            .find(|import| import.id == plan.import_id)
            .expect("replayed indexed import");
        let declarations = parameters(&import.parameters);
        let result = import.result.rust();
        if plan.receiver == "shared" {
            let receiver_type = path.rsplit_once("::").expect("checked method path").0;
            let types = import.parameters[1..]
                .iter()
                .map(|parameter| parameter.ty.rust())
                .collect::<Vec<_>>()
                .join(",");
            let args = (1..import.parameters.len())
                .map(|index| format!("arg_{index}"))
                .collect::<Vec<_>>()
                .join(",");
            writeln!(output,
                "fn {}({declarations})->{result}{{let receiver:{receiver_type}=<{receiver_type} as core::convert::From<i64>>::from(arg_0);let target:fn(&{receiver_type}{}{})->{result}={path};target(&receiver{}{})}}",
                plan.physical_symbol, if types.is_empty() { "" } else { "," }, types, if args.is_empty() { "" } else { "," }, args)
                .expect("writing indexed method cannot fail");
        } else {
            let types = import
                .parameters
                .iter()
                .map(|parameter| parameter.ty.rust())
                .collect::<Vec<_>>()
                .join(",");
            writeln!(output, "fn {}({declarations})->{result}{{let target:fn({types})->{result}={path};target({})}}", plan.physical_symbol, arguments(&import.parameters))
                .expect("writing indexed function cannot fail");
        }
        if let Some(guard) = guard.filter(|guard| guard.import_id == plan.import_id) {
            assert_eq!(result, "i64", "checked foreign return guard requires i64");
            write!(methods, "fn {}(&mut self{}{})->NativeRustSdkImportResult<{result}>{{let value={}({});if value<{}||value>{}{{return NativeRustSdkImportResult::Status{{code:NonZeroU32::new(40909).unwrap(),class:NativeRustSdkStatusClass::Import,retryable:false}}}}NativeRustSdkImportResult::Success(value)}}",
                import.public_method, if declarations.is_empty() { "" } else { "," }, declarations, plan.physical_symbol, arguments(&import.parameters), guard.minimum, guard.maximum)
                .expect("writing guarded indexed adapter cannot fail");
        } else {
            write!(methods, "fn {}(&mut self{}{})->NativeRustSdkImportResult<{result}>{{NativeRustSdkImportResult::Success({}({}))}}",
                import.public_method, if declarations.is_empty() { "" } else { "," }, declarations, plan.physical_symbol, arguments(&import.parameters))
                .expect("writing indexed adapter cannot fail");
        }
    }
    if let Some(guard) = guard {
        writeln!(output, "pub const SEMAPRAX_FOREIGN_RETURN_GUARD:(&str,&str,&str,i64,i64)=({:?},{:?},{:?},{},{});",
            guard.import_id, guard.assumption_id, guard.proposition_digest, guard.minimum, guard.maximum)
            .expect("writing guarded identity cannot fail");
    }
    write!(output, "pub struct IndexedScalarHost;\nimpl NativeRustSdkImports for IndexedScalarHost{{{methods}}}\npub fn indexed_scalar_sdk(capabilities:&[&str])->Result<NativeRustSdk<IndexedScalarHost>,NativeRustSdkAdmissionError>{{NativeRustSdk::new(IndexedScalarHost,capabilities)}}\n")
        .expect("writing indexed host cannot fail");
}

pub(super) fn render_package_sources(
    facts: &DescriptorFacts,
    capabilities: &[String],
    rust_dependencies: &[semaprax::project::RustDependency],
    indexed: Option<IndexedSources<'_>>,
) -> PackageSources {
    let mut cargo_toml = format!(
        "[package]\nname = \"{CRATE_NAME}\"\nversion = \"{CRATE_VERSION}\"\nedition = \"2021\"\nrust-version = \"1.85\"\npublish = false\nbuild = \"build.rs\"\n\n[lib]\npath = \"src/lib.rs\"\n\n[workspace]\n"
    );
    if !rust_dependencies.is_empty() {
        cargo_toml.push_str("\n[dependencies]\n");
        for (index, dependency) in rust_dependencies.iter().enumerate() {
            write!(
                cargo_toml,
                "spx_rust_dependency_{index} = {{ package = \"{}\", version = \"{}\"",
                dependency.name(),
                dependency.version()
            )
            .expect("writing generated Cargo manifest cannot fail");
            if !dependency.features().is_empty() {
                write!(
                    cargo_toml,
                    ", features = {}",
                    cargo_features(dependency.features())
                )
                .expect("writing generated Cargo manifest cannot fail");
            }
            cargo_toml.push_str(" }\n");
        }
    }
    let archive = if cfg!(windows) {
        "semaprax_native_rust_sdk.lib"
    } else {
        "libsemaprax_native_rust_sdk.a"
    };
    let build_rs = format!(
        "#![forbid(unsafe_code)]\nfn main(){{let target=std::env::var(\"TARGET\").unwrap_or_default();if target!={:?}{{panic!(\"generated SEMAPRAX SDK target mismatch\")}}let root=std::env::var_os(\"CARGO_MANIFEST_DIR\").expect(\"Cargo must set CARGO_MANIFEST_DIR\");let native=std::path::PathBuf::from(root).join(\"native\");let native=native.to_str().filter(|path|!path.contains(['\\r','\\n'])).expect(\"generated SDK package path must be Unicode without CR/LF\");println!(\"cargo:rerun-if-changed=native/{archive}\");println!(\"cargo:rustc-link-search=native={{native}}\");println!(\"cargo:rustc-link-lib=static=semaprax_native_rust_sdk\");}}\n",
        facts.target,
    );
    PackageSources {
        cargo_toml,
        build_rs,
        lib_rs: render_lib(facts, capabilities, rust_dependencies, indexed),
    }
}

fn file_row(output: &mut String, path: &str, bytes: &[u8]) {
    output.push_str("{\"path\":");
    json_string(output, path);
    write!(output, ",\"bytes\":{},\"sha256\":", bytes.len()).expect("writing manifest cannot fail");
    json_string(output, &raw_digest(bytes));
    output.push('}');
}

fn signature(output: &mut String, parameters: &[Parameter], result: Scalar) {
    output.push_str("\"parameters\":[");
    for (index, parameter) in parameters.iter().enumerate() {
        if index != 0 {
            output.push(',');
        }
        output.push_str("{\"name\":");
        json_string(output, &parameter.name);
        output.push_str(",\"type\":");
        json_string(output, parameter.ty.wire());
        output.push('}');
    }
    output.push_str("],\"result\":");
    json_string(output, result.wire());
}

#[derive(Clone, Copy)]
pub(super) struct SdkManifestInputs<'a> {
    pub(super) facts: &'a DescriptorFacts,
    pub(super) options: &'a NativeRustSdkOptions,
    pub(super) descriptor: &'a [u8],
    pub(super) inner_manifest: &'a [u8],
    pub(super) sources: &'a PackageSources,
    pub(super) safe_inner: &'a [u8],
    pub(super) ffi_inner: &'a [u8],
    pub(super) archive: &'a [u8],
}

#[derive(Clone, Copy)]
pub(super) enum SdkManifestSubject<'a> {
    Source,
    Project(&'a ProjectSdkSubject),
}

impl<'a> SdkManifestSubject<'a> {
    const fn project(self) -> Option<&'a ProjectSdkSubject> {
        match self {
            Self::Source => None,
            Self::Project(project) => Some(project),
        }
    }
}

pub(super) fn render_sdk_manifest(
    inputs: SdkManifestInputs<'_>,
    subject: SdkManifestSubject<'_>,
) -> Result<String, Diagnostic> {
    let SdkManifestInputs {
        facts,
        options,
        descriptor,
        inner_manifest,
        sources,
        safe_inner,
        ffi_inner,
        archive,
    } = inputs;
    let project = subject.project();
    let archive_path = if cfg!(windows) {
        "native/semaprax_native_rust_sdk.lib"
    } else {
        "native/libsemaprax_native_rust_sdk.a"
    };
    let mut files = [
        ("Cargo.toml", sources.cargo_toml.as_bytes()),
        ("build.rs", sources.build_rs.as_bytes()),
        ("native/descriptor.json", descriptor),
        (archive_path, archive),
        ("native/semaprax.native-rust-interop.json", inner_manifest),
        ("src/lib.rs", sources.lib_rs.as_bytes()),
        ("src/semaprax_native_rust_interop.rs", safe_inner),
        ("src/semaprax_native_rust_interop_ffi.rs", ffi_inner),
    ];
    files.sort_by_key(|(path, _)| path.as_bytes());
    let mut output = String::with_capacity(65_536);
    output.push_str("{\"schema\":");
    json_string(
        &mut output,
        if project.is_some() {
            PROJECT_NATIVE_RUST_SDK_SCHEMA
        } else {
            SDK_SCHEMA
        },
    );
    output.push_str(",\"crate\":{\"name\":");
    json_string(&mut output, CRATE_NAME);
    output.push_str(",\"version\":");
    json_string(&mut output, CRATE_VERSION);
    output.push_str(",\"target\":");
    json_string(&mut output, &facts.target);
    if let Some(project) = project {
        output.push_str("},\"project_subject\":");
        output.push_str(project.canonical.trim_end_matches('\n'));
    } else {
        output.push_str("},\"source\":{\"module\":");
        json_string(&mut output, &facts.module);
        output.push_str(",\"revision\":");
        json_string(&mut output, &facts.source_revision);
        output.push('}');
    }
    output.push_str(",\"inner\":{\"descriptor_digest\":");
    json_string(
        &mut output,
        &domain_digest(
            if project.is_some() {
                PROJECT_DESCRIPTOR_DOMAIN
            } else {
                DESCRIPTOR_DOMAIN
            },
            descriptor,
        ),
    );
    output.push_str(",\"bundle_digest\":");
    json_string(
        &mut output,
        &domain_digest(
            if project.is_some() {
                PROJECT_INNER_BUNDLE_DOMAIN
            } else {
                INNER_BUNDLE_DOMAIN
            },
            inner_manifest,
        ),
    );
    output.push_str("},\"files\":[");
    for (index, (path, bytes)) in files.iter().enumerate() {
        if index != 0 {
            output.push(',');
        }
        file_row(&mut output, path, bytes);
    }
    output.push_str("],\"exports\":[");
    for (index, export) in facts.exports.iter().enumerate() {
        if index != 0 {
            output.push(',');
        }
        output.push_str("{\"id\":");
        json_string(&mut output, &export.id);
        output.push_str(",\"method\":");
        json_string(&mut output, &export.public_method);
        output.push_str(",\"inner_method\":");
        json_string(&mut output, &export.inner_method);
        output.push(',');
        signature(&mut output, &export.parameters, export.result);
        output.push('}');
    }
    output.push_str("],\"imports\":[");
    for (index, import) in facts.imports.iter().enumerate() {
        if index != 0 {
            output.push(',');
        }
        output.push_str("{\"id\":");
        json_string(&mut output, &import.id);
        output.push_str(",\"method\":");
        json_string(&mut output, &import.public_method);
        output.push_str(",\"inner_method\":");
        json_string(&mut output, &import.inner_method);
        output.push(',');
        signature(&mut output, &import.parameters, import.result);
        output.push_str(",\"failure\":{\"kind\":");
        if let Some(domain) = &import.failure_domain {
            json_string(&mut output, "status");
            output.push_str(",\"domain_id\":");
            json_string(&mut output, domain);
        } else {
            json_string(&mut output, "infallible");
        }
        output.push('}');
        output.push('}');
    }
    output.push_str("],\"capabilities\":");
    string_array(&mut output, &options.capabilities);
    output.push_str(",\"limits\":");
    output.push_str(SDK_LIMITS_JSON);
    output.push_str(",\"nonclaims\":[");
    for (index, value) in SDK_NONCLAIMS.iter().enumerate() {
        if index != 0 {
            output.push(',');
        }
        json_string(&mut output, value);
    }
    output.push_str("]}\n");
    if output.len() > MAX_SDK_MANIFEST_BYTES {
        return Err(sdk_error("Native Rust SDK manifest exceeds its bound"));
    }
    Ok(output)
}

struct ManifestReplay<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> ManifestReplay<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }

    fn text(&mut self, expected: &str) -> Result<(), Diagnostic> {
        let end = self
            .offset
            .checked_add(expected.len())
            .ok_or_else(|| sdk_error("Native Rust SDK manifest replay failed"))?;
        if self.bytes.get(self.offset..end) != Some(expected.as_bytes()) {
            return Err(sdk_error("Native Rust SDK manifest replay failed"));
        }
        self.offset = end;
        Ok(())
    }

    fn json(&mut self, expected: &str) -> Result<(), Diagnostic> {
        let encoded = serde_json::to_string(expected)
            .map_err(|_| sdk_error("Native Rust SDK manifest replay failed"))?;
        self.text(&encoded)
    }

    fn number(&mut self, value: usize) -> Result<(), Diagnostic> {
        self.text(&value.to_string())
    }

    fn finish(self) -> Result<(), Diagnostic> {
        if self.offset == self.bytes.len() {
            Ok(())
        } else {
            Err(sdk_error("Native Rust SDK manifest replay failed"))
        }
    }
}

fn replay_file(
    replay: &mut ManifestReplay<'_>,
    path: &str,
    bytes: &[u8],
) -> Result<(), Diagnostic> {
    replay.text("{\"path\":")?;
    replay.json(path)?;
    replay.text(",\"bytes\":")?;
    replay.number(bytes.len())?;
    replay.text(",\"sha256\":")?;
    replay.json(&raw_digest(bytes))?;
    replay.text("}")
}

fn replay_signature(
    replay: &mut ManifestReplay<'_>,
    parameters: &[Parameter],
    result: Scalar,
) -> Result<(), Diagnostic> {
    replay.text("\"parameters\":[")?;
    for (index, parameter) in parameters.iter().enumerate() {
        if index != 0 {
            replay.text(",")?;
        }
        replay.text("{\"name\":")?;
        replay.json(&parameter.name)?;
        replay.text(",\"type\":")?;
        replay.json(parameter.ty.wire())?;
        replay.text("}")?;
    }
    replay.text("],\"result\":")?;
    replay.json(result.wire())
}

pub(super) fn verify_sdk_manifest(
    manifest: &[u8],
    inputs: SdkManifestInputs<'_>,
    subject: SdkManifestSubject<'_>,
) -> Result<(), Diagnostic> {
    let SdkManifestInputs {
        facts,
        options,
        descriptor,
        inner_manifest,
        sources,
        safe_inner,
        ffi_inner,
        archive,
    } = inputs;
    let project = subject.project();
    if manifest.len() > MAX_SDK_MANIFEST_BYTES || !manifest.ends_with(b"\n") {
        return Err(sdk_error("Native Rust SDK manifest replay failed"));
    }
    let archive_path = if cfg!(windows) {
        "native/semaprax_native_rust_sdk.lib"
    } else {
        "native/libsemaprax_native_rust_sdk.a"
    };
    let mut files = [
        ("Cargo.toml", sources.cargo_toml.as_bytes()),
        ("build.rs", sources.build_rs.as_bytes()),
        ("native/descriptor.json", descriptor),
        (archive_path, archive),
        ("native/semaprax.native-rust-interop.json", inner_manifest),
        ("src/lib.rs", sources.lib_rs.as_bytes()),
        ("src/semaprax_native_rust_interop.rs", safe_inner),
        ("src/semaprax_native_rust_interop_ffi.rs", ffi_inner),
    ];
    files.sort_by_key(|(path, _)| path.as_bytes());
    let mut replay = ManifestReplay::new(manifest);
    replay.text("{\"schema\":")?;
    replay.json(if project.is_some() {
        PROJECT_NATIVE_RUST_SDK_SCHEMA
    } else {
        SDK_SCHEMA
    })?;
    replay.text(",\"crate\":{\"name\":")?;
    replay.json(CRATE_NAME)?;
    replay.text(",\"version\":")?;
    replay.json(CRATE_VERSION)?;
    replay.text(",\"target\":")?;
    replay.json(&facts.target)?;
    if let Some(project) = project {
        replay.text("},\"project_subject\":")?;
        replay.text(project.canonical.trim_end_matches('\n'))?;
    } else {
        replay.text("},\"source\":{\"module\":")?;
        replay.json(&facts.module)?;
        replay.text(",\"revision\":")?;
        replay.json(&facts.source_revision)?;
        replay.text("}")?;
    }
    replay.text(",\"inner\":{\"descriptor_digest\":")?;
    replay.json(&domain_digest(
        if project.is_some() {
            PROJECT_DESCRIPTOR_DOMAIN
        } else {
            DESCRIPTOR_DOMAIN
        },
        descriptor,
    ))?;
    replay.text(",\"bundle_digest\":")?;
    replay.json(&domain_digest(
        if project.is_some() {
            PROJECT_INNER_BUNDLE_DOMAIN
        } else {
            INNER_BUNDLE_DOMAIN
        },
        inner_manifest,
    ))?;
    replay.text("},\"files\":[")?;
    for (index, (path, bytes)) in files.iter().enumerate() {
        if index != 0 {
            replay.text(",")?;
        }
        replay_file(&mut replay, path, bytes)?;
    }
    replay.text("],\"exports\":[")?;
    for (index, export) in facts.exports.iter().enumerate() {
        if index != 0 {
            replay.text(",")?;
        }
        replay.text("{\"id\":")?;
        replay.json(&export.id)?;
        replay.text(",\"method\":")?;
        replay.json(&export.public_method)?;
        replay.text(",\"inner_method\":")?;
        replay.json(&export.inner_method)?;
        replay.text(",")?;
        replay_signature(&mut replay, &export.parameters, export.result)?;
        replay.text("}")?;
    }
    replay.text("],\"imports\":[")?;
    for (index, import) in facts.imports.iter().enumerate() {
        if index != 0 {
            replay.text(",")?;
        }
        replay.text("{\"id\":")?;
        replay.json(&import.id)?;
        replay.text(",\"method\":")?;
        replay.json(&import.public_method)?;
        replay.text(",\"inner_method\":")?;
        replay.json(&import.inner_method)?;
        replay.text(",")?;
        replay_signature(&mut replay, &import.parameters, import.result)?;
        replay.text(",\"failure\":{\"kind\":")?;
        if let Some(domain) = &import.failure_domain {
            replay.json("status")?;
            replay.text(",\"domain_id\":")?;
            replay.json(domain)?;
        } else {
            replay.json("infallible")?;
        }
        replay.text("}")?;
        replay.text("}")?;
    }
    replay.text("],\"capabilities\":[")?;
    for (index, capability) in options.capabilities.iter().enumerate() {
        if index != 0 {
            replay.text(",")?;
        }
        replay.json(capability)?;
    }
    replay.text("],\"limits\":")?;
    replay.text(SDK_LIMITS_JSON)?;
    replay.text(",\"nonclaims\":[")?;
    for (index, nonclaim) in SDK_NONCLAIMS.iter().enumerate() {
        if index != 0 {
            replay.text(",")?;
        }
        replay.json(nonclaim)?;
    }
    replay.text("]}\n")?;
    replay.finish()
}

#[cfg(test)]
mod direct_tests;

pub(super) mod preview;
