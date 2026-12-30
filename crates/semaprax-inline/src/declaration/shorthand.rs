//! Translate only the declaration envelope. The SDK parses, checks and
//! compiles the expression tokens as SEMAPRAX, with no Rust evaluation.
use super::{field, literal, Binding, Declaration, Owned, OwnedFn, Target, BODY};
use dispatch::Scope;
use proc_macro2::{Delimiter, Spacing, TokenStream, TokenTree};
use std::fmt::Write as _;
use syn::{braced, parenthesized, parse::ParseStream, Ident, Token};

pub(crate) mod dispatch;
#[cfg(test)]
mod dispatch_tests;

syn::custom_keyword!(bind);
syn::custom_keyword!(state);
syn::custom_keyword!(permit);
syn::custom_keyword!(owned);
syn::custom_keyword!(private);
syn::custom_keyword!(uses);
syn::custom_keyword!(unit);
syn::custom_keyword!(requires);
syn::custom_keyword!(ensures);

pub(super) fn starts_function(input: ParseStream<'_>) -> bool {
    input.peek(Token![fn]) || input.peek(private)
}

fn plain(name: &str) -> bool {
    name.len() <= 128
        && !matches!(name, "_" | "gen" | "ffi")
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

// Keep in step with public_sdk/package.rs::direct_name. The Rust parser
// already excludes keywords; main is reserved for our private entry point.
fn direct(name: &str) -> bool {
    plain(name)
        && !name.starts_with("spx_")
        && !matches!(
            name,
            "main"
                | "new"
                | "bridge"
                | "drop"
                | "union"
                | "macro_rules"
                | "raw"
                | "safe"
                | "auto"
                | "default"
        )
}

fn scalar(input: ParseStream<'_>) -> syn::Result<&'static str> {
    match input.parse::<Ident>()?.to_string().as_str() {
        "i64" => Ok("i64"),
        "bool" => Ok("bool"),
        _ => Err(input.error(BODY)),
    }
}

// Return the Rust wrapper type and the corresponding SEMAPRAX spelling.
// Only the explicit owned block admits borrowed inputs and owned results.
fn parameter_type(input: ParseStream<'_>, data: bool) -> syn::Result<(&'static str, &'static str)> {
    if data && input.peek(Token![&]) {
        input.parse::<Token![&]>()?;
        if input.peek(syn::token::Bracket) {
            let element;
            syn::bracketed!(element in input);
            field(&element, "u8")?;
            if !element.is_empty() {
                return Err(element.error(BODY));
            }
            return Ok(("&[u8]", "borrow Slice<u8>"));
        }
        field(input, "str")?;
        return Ok(("&str", "borrow str"));
    }
    let ty = scalar(input)?;
    Ok((ty, ty))
}

fn byte_vector(input: ParseStream<'_>) -> syn::Result<()> {
    field(input, "Vec")?;
    input.parse::<Token![<]>()?;
    field(input, "u8")?;
    input.parse::<Token![>]>()?;
    Ok(())
}

fn result_type(input: ParseStream<'_>, data: bool) -> syn::Result<(&'static str, &'static str)> {
    if data {
        let ident = input.fork().parse::<Ident>()?;
        if ident == "String" {
            input.parse::<Ident>()?;
            return Ok(("String", "string"));
        }
        if ident == "Vec" {
            byte_vector(input)?;
            return Ok(("Vec<u8>", "Bytes"));
        }
        if ident == "Option" || ident == "Result" {
            input.parse::<Ident>()?;
            input.parse::<Token![<]>()?;
            byte_vector(input)?;
            if ident == "Option" {
                input.parse::<Token![>]>()?;
                return Ok(("Option<Vec<u8>>", "Option<Bytes>"));
            }
            input.parse::<Token![,]>()?;
            field(input, "i64")?;
            input.parse::<Token![>]>()?;
            return Ok(("Result<Vec<u8>, i64>", "Result<Bytes, i64>"));
        }
        if ident == "u64" {
            input.parse::<Ident>()?;
            return Ok(("u64", "usize"));
        }
    }
    let ty = scalar(input)?;
    Ok((ty, ty))
}

fn parameters(input: ParseStream<'_>, data: bool) -> syn::Result<(String, Vec<&'static str>)> {
    let args;
    parenthesized!(args in input);
    let mut names = Vec::new();
    let mut fields = Vec::new();
    let mut types = Vec::new();
    while !args.is_empty() {
        let name = args.parse::<Ident>()?.to_string();
        if names.len() >= 8 || !plain(&name) || names.contains(&name) {
            return Err(args.error(BODY));
        }
        args.parse::<Token![:]>()?;
        let (ty, source) = parameter_type(&args, data)?;
        fields.push(format!("{name}: {source}"));
        types.push(ty);
        names.push(name);
        if !args.is_empty() {
            args.parse::<Token![,]>()?;
        }
    }
    Ok((fields.join(", "), types))
}

// Check the token alphabet before stringifying. In particular a dollar
// sign would turn a literal macro matcher into a new pattern. A lone bang
// is prefix negation only, never the tail of a Rust macro invocation.
fn permitted(tokens: TokenStream) -> bool {
    let mut tokens = tokens.into_iter().peekable();
    let mut operand = false;
    while let Some(token) = tokens.next() {
        operand = match token {
            TokenTree::Group(g) => {
                if !matches!(g.delimiter(), Delimiter::Parenthesis | Delimiter::Brace)
                    || !permitted(g.stream())
                {
                    return false;
                }
                true
            }
            TokenTree::Ident(id) => match id.to_string().as_str() {
                "if" | "else" => false,
                "true" | "false" => true,
                word if plain(word) && syn::parse_str::<Ident>(word).is_ok() => true,
                _ => return false,
            },
            TokenTree::Literal(lit) => {
                if !lit
                    .to_string()
                    .bytes()
                    .all(|b| b.is_ascii_digit() || b == b'_')
                {
                    return false;
                }
                true
            }
            TokenTree::Punct(p) => {
                let op = p.as_char();
                let next = match tokens.peek() {
                    Some(TokenTree::Punct(q)) if p.spacing() == Spacing::Joint => Some(q.as_char()),
                    _ => None,
                };
                let starts_operand = |token: Option<&TokenTree>| {
                    token.is_some_and(|t| match t {
                        TokenTree::Ident(_) | TokenTree::Literal(_) | TokenTree::Group(_) => true,
                        TokenTree::Punct(q) => matches!(q.as_char(), '-' | '!' | '~'),
                    })
                };
                match (op, next) {
                    ('<' | '>', Some(c)) if op == c => {
                        if !operand {
                            return false;
                        }
                        tokens.next(); // The second punctuation was joint. Reject = and further shifts below.
                        if !starts_operand(tokens.peek()) {
                            return false;
                        }
                    }
                    ('=' | '!' | '<' | '>', Some('=')) => {
                        tokens.next();
                    }
                    ('&' | '|' | '^', _) if operand => {
                        if matches!((op, next), ('&', Some('&')) | ('|', Some('|'))) {
                            tokens.next();
                        }
                        if !starts_operand(tokens.peek()) {
                            return false;
                        }
                    }
                    ('-', Some('>')) => return false,
                    ('~', _) if !operand => {
                        if !starts_operand(tokens.peek()) {
                            return false;
                        }
                    }
                    ('!', _) if !operand => {}
                    ('+' | '-' | '*' | '/' | '%' | '<' | '>' | ',', _) => {}
                    _ => return false,
                }
                false
            }
        };
    }
    true
}

// All three sets are explicit and strictly ordered. Only the module's
// permit set selects capabilities for the SDK, never a union inferred here.
fn effect_set(input: ParseStream<'_>, allowed: Option<&[String]>) -> syn::Result<Vec<String>> {
    let list;
    braced!(list in input);
    let mut effects = Vec::new();
    while !list.is_empty() {
        let mut path = String::new();
        loop {
            let component = list.parse::<Ident>()?.to_string();
            if !plain(&component) || path.len() + component.len() > 128 {
                return Err(list.error(BODY));
            }
            path.push_str(&component);
            if !list.peek(Token![.]) {
                break;
            }
            list.parse::<Token![.]>()?;
            path.push('.');
        }
        if effects.len() >= 64
            || effects.last().is_some_and(|last| last >= &path)
            || allowed.is_some_and(|set| set.binary_search(&path).is_err())
        {
            return Err(list.error(BODY));
        }
        effects.push(path);
        if !list.is_empty() {
            list.parse::<Token![,]>()?;
        }
    }
    if effects.is_empty() {
        return Err(list.error(BODY));
    }
    Ok(effects)
}

fn failure(input: ParseStream<'_>) -> syn::Result<String> {
    field(input, "failure")?;
    match input.parse::<Ident>()?.to_string().as_str() {
        "infallible" => Ok("infallible".into()),
        "status" => {
            let domain = literal(input)?.value();
            // The decoded value is inserted between SEMAPRAX quotes. Check
            // it after Rust escape processing, including for raw strings.
            if domain.len() > 128
                || domain.starts_with('-')
                || domain.split('.').any(|part| {
                    part.is_empty()
                        || !part.bytes().all(|b| {
                            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-')
                        })
                })
            {
                return Err(input.error(BODY));
            }
            Ok(format!("status \"{domain}\""))
        }
        _ => Err(input.error(BODY)),
    }
}

fn import_result(input: ParseStream<'_>) -> syn::Result<String> {
    if input.peek(syn::token::Paren) {
        let group;
        parenthesized!(group in input);
        if !group.is_empty() {
            return Err(group.error(BODY));
        }
    } else if input.peek(unit) {
        input.parse::<unit>()?;
    } else {
        return scalar(input).map(str::to_owned);
    }
    Ok("unit".into())
}

// A literal dollar can turn a token in the stale-declaration matcher
// into a metavariable, even inside a nested macro argument.
fn contains_dollar(tokens: TokenStream) -> bool {
    tokens.into_iter().any(|token| match token {
        TokenTree::Punct(p) => p.as_char() == '$',
        TokenTree::Group(g) => contains_dollar(g.stream()),
        _ => false,
    })
}

fn path_name(segment: &str) -> bool {
    plain(segment) && !matches!(segment, "union" | "macro_rules" | "raw" | "safe")
}

// Only a crate-local nominal type path. Never interpolate arbitrary Rust
// type syntax, generic arguments, or a reference lifetime into the wrapper.
fn receiver(input: ParseStream<'_>) -> syn::Result<String> {
    input.parse::<state>()?;
    input.parse::<Token![crate]>()?;
    let mut path = String::from("crate");
    for _ in 0..8 {
        input.parse::<Token![::]>()?;
        let name = input.parse::<Ident>()?.to_string();
        write!(path, "::{name}").unwrap();
        if input.peek(Token![;]) {
            if name.len() > 128
                || !name.starts_with(|c: char| c.is_ascii_uppercase())
                || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            {
                return Err(input.error(BODY));
            }
            input.parse::<Token![;]>()?;
            return Ok(path);
        }
        if !path_name(&name) {
            return Err(input.error(BODY));
        }
    }
    Err(input.error(BODY))
}

fn binding_target(input: ParseStream<'_>, host_type: Option<&str>) -> syn::Result<Target> {
    input.parse::<bind>()?;
    if input.peek(syn::token::Brace) {
        let group = input.parse::<proc_macro2::Group>()?;
        let body = group.stream();
        if contains_dollar(body.clone()) {
            return Err(input.error(BODY));
        }
        // Parse just one closure. rustc will check its signature and the
        // noncapturing coercion. No application macro runs in the helper.
        let closure = syn::parse2::<syn::ExprClosure>(body)?;
        if !closure.attrs.is_empty()
            || closure.asyncness.is_some()
            || closure.constness.is_some()
            || closure.movability.is_some()
        {
            return Err(input.error(BODY));
        }
        return Ok(Target::Closure(group));
    }
    // Paths are interpolated as code, so keep their grammar closed.
    input.parse::<Token![crate]>()?;
    let mut path = String::from("crate");
    for _ in 0..8 {
        input.parse::<Token![::]>()?;
        let segment = input.parse::<Ident>()?.to_string();
        // A method may name the exact declared host. Other paths keep
        // the existing function-only grammar and eight-segment bound.
        if !path_name(&segment) {
            write!(path, "::{segment}").unwrap();
            if Some(path.as_str()) != host_type {
                return Err(input.error(BODY));
            }
            input.parse::<Token![::]>()?;
            let method = input.parse::<Ident>()?.to_string();
            if !path_name(&method) {
                return Err(input.error(BODY));
            }
            return Ok(Target::Path(format!("{path}::{method}")));
        }
        path.push_str("::");
        path.push_str(&segment);
        if !input.peek(Token![::]) {
            return Ok(Target::Path(path));
        }
    }
    Err(input.error(BODY))
}

// Imports, exports and helpers share one direct-name namespace and scalar parameters.
#[derive(Clone, Copy, PartialEq)]
enum Profile {
    Scalar,
    Callbacks,
    Owned,
}

fn signature(
    input: ParseStream<'_>,
    module: &str,
    profile: Profile,
) -> syn::Result<(String, String, Vec<&'static str>)> {
    input.parse::<Token![fn]>()?;
    let function = input.parse::<Ident>()?.to_string();
    if !direct(&function)
        || module.len() + 1 + function.len() > 128
        || (profile == Profile::Callbacks && function == "host")
    {
        return Err(input.error(BODY));
    }
    let (params, types) = parameters(input, profile == Profile::Owned)?;
    input.parse::<Token![->]>()?;
    let sig = format!("fn {function}({params})");
    Ok((function, sig, types))
}

fn expression(group: ParseStream<'_>) -> syn::Result<TokenStream> {
    let tokens = group.parse::<TokenStream>()?;
    if tokens.is_empty() || !permitted(tokens.clone()) {
        return Err(group.error(BODY));
    }
    Ok(tokens)
}

// Constructors are whole tails, never arbitrary Rust expressions. Keep
// their payload in the same restricted token language as ordinary bodies.
// The SDK checks the value type and ownership at the constructed variant.
fn variant(input: ParseStream<'_>, result: &str) -> syn::Result<String> {
    let name = input.parse::<Ident>()?;
    let field = match (result, name.to_string().as_str()) {
        ("Option<Bytes>", "None") => return Ok("Option<Bytes>::None {}".into()),
        ("Option<Bytes>", "Some") | ("Result<Bytes, i64>", "Ok") => "value",
        ("Result<Bytes, i64>", "Err") => "error",
        _ => return Err(input.error(BODY)),
    };
    let args;
    parenthesized!(args in input);
    let value = expression(&args)?;
    if value
        .clone()
        .into_iter()
        .any(|t| matches!(t, TokenTree::Punct(p) if p.as_char() == ','))
    {
        return Err(input.error(BODY));
    }
    Ok(format!("{result}::{name} {{ {field}: {value} }}"))
}

// Keep the original token spelling on the expression-only path. When an
// arm contains statements, lower it in place, never before its condition.
// Parse else-if chains iteratively so only nested groups consume stack depth.
fn tail_expr(tokens: TokenStream, scope: &mut Scope<'_>, result: &str) -> syn::Result<String> {
    use syn::parse::Parser;

    if !tokens.is_empty() && permitted(tokens.clone()) {
        return Ok(tokens.to_string());
    }
    let conditional = |input: ParseStream<'_>| {
        if input.peek(Ident) {
            return variant(input, result);
        }
        let mut out = String::new();
        loop {
            input.parse::<Token![if]>()?;
            let mut condition = TokenStream::new();
            while !input.is_empty() && !input.peek(syn::token::Brace) {
                condition.extend([input.parse::<TokenTree>()?]);
            }
            if condition.is_empty() || !permitted(condition.clone()) {
                return Err(input.error(BODY));
            }
            let yes;
            braced!(yes in input);
            let arm = block(&yes, scope, result)?;
            input.parse::<Token![else]>()?;
            write!(out, "if {condition} {{ {arm} }} else ").unwrap();
            if !input.peek(Token![if]) {
                let no;
                braced!(no in input);
                write!(out, "{{ {} }}", block(&no, scope, result)?).unwrap();
                return Ok(out);
            }
        }
    };
    conditional.parse2(tokens)
}

// A statement is either an immutable binding or a complete direct call
// to a declared unit import. Leave argument types, arity and effects to
// the SDK. Both the function and each arm require a final expression.
fn block(input: ParseStream<'_>, scope: &mut Scope<'_>, result: &str) -> syn::Result<String> {
    let mut body = String::new();
    while input.peek(Token![let])
        || (input.peek(Ident) && input.peek2(syn::token::Paren) && input.peek3(Token![;]))
    {
        if !input.peek(Token![let]) {
            let name = input.parse::<Ident>()?.to_string();
            let args = input.parse::<TokenTree>()?;
            input.parse::<Token![;]>()?;
            if !scope.units.contains(&name) || !permitted(TokenStream::from(args.clone())) {
                return Err(input.error(BODY));
            }
            // Shorthand excludes "_" everywhere. SEMAPRAX gives repeated
            // ignored bindings fresh names, skipping all user identifiers.
            write!(body, "let _ = {name} {args}; ").unwrap();
            continue;
        }
        input.parse::<Token![let]>()?;
        let name = input.parse::<Ident>()?.to_string();
        if !plain(&name) || input.peek(Token![==]) || input.peek(Token![=>]) {
            return Err(input.error(BODY));
        }
        input.parse::<Token![=]>()?;
        let mut initializer = TokenStream::new();
        while !input.is_empty() && !input.peek(Token![;]) {
            initializer.extend([input.parse::<TokenTree>()?]);
        }
        input.parse::<Token![;]>()?;
        let value = tail_expr(initializer, scope, "")?;
        write!(body, "let {name} = {value}; ").unwrap();
    }
    if input.peek(Token![match]) {
        body.push_str(&dispatch::lower(input, scope, result)?);
    } else {
        body.push_str(&tail_expr(input.parse()?, scope, result)?);
    }
    Ok(body)
}

// Keep the delimiters in the generated source. They separate a predicate
// from the next clause and give diagnostics a group to map back to Rust.
fn predicate(input: ParseStream<'_>) -> syn::Result<TokenStream> {
    let group;
    parenthesized!(group in input);
    expression(&group)
}

const MAX_SOURCE: usize = 16_777_216;

// Match SEMAPRAX canonical_string. Rust's \0 and \xNN escapes are
// not valid SEMAPRAX string escapes. Keep the original token in the matcher.
fn string_body(input: ParseStream<'_>, remaining: usize) -> syn::Result<String> {
    let value = literal(input)?.value();
    if !input.is_empty() || value.len() > remaining {
        return Err(input.error(BODY));
    }
    let mut out = String::from("\"");
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\0'..='\x1f' | '\x7f' => write!(out, "\\u{{{:x}}}", ch as u32).unwrap(),
            _ => out.push(ch),
        }
        if out.len() >= remaining {
            return Err(input.error(BODY));
        }
    }
    out.push('"');
    Ok(out)
}

pub(super) fn parse(
    input: ParseStream<'_>,
    name: String,
    visibility: &'static str,
) -> syn::Result<Declaration> {
    if !plain(&name) || name.len() + "inline.".len() > 128 {
        return Err(input.error(BODY));
    }
    let mut source = format!("module inline.{name};\n");
    let mut imports = Vec::new();
    let mut bindings = Vec::new();
    let mut host_type = None;
    let mut units = Vec::new();
    let mut capabilities = Vec::new();
    let profile = if input.peek(owned) {
        input.parse::<owned>()?;
        input.parse::<Token![;]>()?;
        Profile::Owned
    } else if input.peek(permit) {
        Profile::Callbacks
    } else {
        Profile::Scalar
    };
    let mut wrappers = (profile == Profile::Owned).then(Owned::default);
    if profile == Profile::Callbacks {
        input.parse::<permit>()?;
        capabilities = effect_set(input, None)?;
        if input.peek(state) {
            host_type = Some(receiver(input)?);
        }
        let permits = capabilities.join(", ");
        writeln!(
            source,
            "\npermit {{ {permits} }}\n\n@id(\"{name}.host\")\ninterface InlineHost permits {{ {permits} }} {{"
        )
        .unwrap();
        while !input.is_empty() && !starts_function(input) {
            field(input, "import")?;
            field(input, "rust")?;
            let (function, sig, parameters) = signature(input, &name, profile)?;
            let id = format!("{name}.{function}");
            let result = import_result(input)?;
            if result == "unit" {
                units.push(function.clone());
            }
            if imports.len() >= 32 || imports.contains(&id) {
                return Err(input.error(BODY));
            }
            field(input, "effects")?;
            let effects = effect_set(input, Some(&capabilities))?.join(", ");
            let policy = failure(input)?;
            if input.peek(bind) {
                bindings.push(Binding {
                    name: function,
                    target: binding_target(input, host_type.as_deref())?,
                    parameters: parameters.into_iter().map(str::to_owned).collect(),
                    result: result.clone(),
                    fallible: policy != "infallible",
                });
            }
            input.parse::<Token![;]>()?;
            writeln!(
                source,
                "    @id(\"{id}\")\n    import rust {sig} -> {result} effects {{ {effects} }} failure {policy};"
            )
            .unwrap();
            imports.push(id);
        }
        if imports.is_empty()
            || ((host_type.is_some() || !bindings.is_empty()) && bindings.len() != imports.len())
        {
            return Err(input.error(BODY));
        }
        source.push_str("}\n");
    }
    let mut exports = Vec::new();
    let mut helpers = Vec::new();
    let mut has_postcondition = false;
    let mut scope = Scope::new(&units, input.cursor());
    while !input.is_empty() {
        // Visibility affects only SDK selection. Emit the same declaration
        // and stable identity so transitive checking sees the entire body.
        let hidden = input.peek(private);
        if hidden {
            input.parse::<private>()?;
        }
        let (function, sig, params) = signature(input, &name, profile)?;
        let id = format!("{name}.{function}");
        let (rust_result, result) = result_type(input, profile == Profile::Owned)?;
        if exports.len() + helpers.len() >= 32
            || exports.contains(&id)
            || helpers.contains(&id)
            || imports.contains(&id)
        {
            return Err(input.error(BODY));
        }
        if profile == Profile::Owned && !input.peek(syn::token::Brace) {
            return Err(input.error(BODY));
        }
        let mut clauses = if input.peek(uses) {
            input.parse::<uses>()?;
            let effects = effect_set(input, Some(&capabilities))?.join(", ");
            format!(" uses {{ {effects} }}")
        } else {
            String::new()
        };
        while input.peek(requires) {
            input.parse::<requires>()?;
            write!(clauses, " requires ({})", predicate(input)?).unwrap();
        }
        while input.peek(ensures) {
            input.parse::<ensures>()?;
            has_postcondition = true;
            write!(clauses, " ensures ({})", predicate(input)?).unwrap();
        }
        let body;
        braced!(body in input);
        let tokens = if result == "string" && body.peek(syn::LitStr) {
            string_body(&body, MAX_SOURCE.saturating_sub(source.len()))?
        } else {
            block(&body, &mut scope, result)?
        };
        if let Some(data) = &mut wrappers {
            data.utf8 |= result == "string";
        }
        writeln!(
            source,
            "\n@id(\"{id}\")\n{sig} -> {result}{clauses} {{ {tokens} }}"
        )
        .unwrap();
        if hidden {
            helpers.push(id);
        } else {
            exports.push(id);
            if let Some(data) = &mut wrappers {
                data.functions.push(OwnedFn {
                    name: function,
                    params,
                    result: rust_result,
                });
            }
        }
    }
    let entry_contract = if profile == Profile::Scalar && has_postcondition {
        " ensures (result == 0)"
    } else {
        ""
    };
    writeln!(
        source,
        "\n@id(\"{name}.main\")\nfn main() -> i64{entry_contract} {{ 0 }}"
    )
    .unwrap();
    if exports.is_empty() || source.len() > MAX_SOURCE {
        return Err(input.error(BODY));
    }
    if wrappers.is_some() {
        // Only the owned descriptor selection is ordered by stable ID.
        exports.sort_unstable();
    }
    Ok(Declaration {
        owned: wrappers,
        shorthand: true,
        host_tokens: None,
        name,
        visibility,
        source,
        raw_start: None,
        exports,
        imports,
        bindings,
        host_type,
        capabilities,
        pattern: String::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::super::{parse, BODY};

    #[test]
    fn scalar_contract_entry_tracks_public_private_and_non_scalar_profiles() {
        let contracted = "fn main() -> i64 ensures (result == 0) { 0 }";
        let plain = "fn main() -> i64 { 0 }";
        for funcs in [
            "fn f() -> i64 ensures (result == 1) { 1 }",
            "private fn h() -> i64 ensures (result == 1) { 1 } fn f() -> i64 { 1 }",
        ] {
            let d = parse(&format!("semaprax! {{ mod math; {funcs} }}")).unwrap();
            assert!(d.source.contains(contracted));
        }
        for funcs in [
            "fn f() -> i64 { 1 }",
            "fn f(x: i64) -> i64 requires (x > 0) { x }",
        ] {
            let d = parse(&format!("semaprax! {{ mod math; {funcs} }}")).unwrap();
            assert!(d.source.contains(plain));
            assert!(!d.source.contains(contracted));
        }
        let callback = parse("semaprax! { mod math; permit { host.math } import rust fn value() -> i64 effects { host.math } failure infallible; fn f() -> i64 ensures (result == 1) { 1 } }").unwrap();
        assert!(callback.source.contains(plain));
        assert!(!callback.source.contains(contracted));
    }

    #[test]
    fn state_receiver_is_local_and_checked_in_the_stale_matcher() {
        let host = "semaprax! { mod math; permit { host.math }
            state crate::ledger::Host;
            import rust fn record(x: i64) -> () effects { host.math } failure infallible bind crate::ledger::Host::record;
            import rust fn value() -> i64 effects { host.math } failure infallible bind crate::read;
            fn run(x: i64) -> i64 uses { host.math } { record(x); value() }
        }";
        let d = parse(host).unwrap();
        assert_eq!(d.host_type.as_deref(), Some("crate::ledger::Host"));
        assert!(!d.source.contains("ledger"));
        let other = parse(&host.replace("Host", "Counter")).unwrap();
        assert_eq!(d.source, other.source);
        assert_ne!(d.pattern, other.pattern);
        let free = host.replace("crate::ledger::Host::record", "crate::record");
        let changed = parse(&free.replace("Host", "Other")).unwrap();
        assert_ne!(parse(&free).unwrap().pattern, changed.pattern);
        for bad in [
            "crate::lower",
            "crate::Bad::Host",
            "crate::T<'a>",
            "&mut crate::Host",
            "super::Host",
            "crate::r#Host",
            "crate::Host()",
            "crate::Host $x",
            "crate::雪",
            "crate::a::b::c::d::e::f::g::h::Host",
            "crate::Host; state crate::Host",
        ] {
            assert!(
                parse(&free.replace("crate::ledger::Host", bad)).is_err(),
                "{bad}"
            );
        }
        assert!(parse(&host.replacen("Host", "Other", 1)).is_err());
        assert!(parse(&host.replace("state crate::ledger::Host;", "")).is_err());
        assert!(parse(&host.replace(" bind crate::read", "")).is_err());
        assert!(parse(
            &free
                .replace(" bind crate::read", "")
                .replace(" bind crate::record", "")
        )
        .is_err());
    }

    #[test]
    fn owned_inline_preserves_source_and_wrapper_order_but_sorts_selection() {
        let host = r#"semaprax! {
            mod packet;
            owned;
            fn length(text: &str) -> i64 { let size = str_len_bytes(text); size }
            private fn size(data: &[u8]) -> u64 { byte_len(data) }
            fn copy(input: &[u8]) -> Vec<u8> { bytes_copy(input) }
            fn check(n: i64, valid: bool) -> bool { valid && n > 0 }
            fn count(input: &[u8]) -> u64 { size(input) }
        }"#;
        let d = parse(host).unwrap();
        assert_eq!(
            d.exports,
            [
                "packet.check",
                "packet.copy",
                "packet.count",
                "packet.length"
            ]
        );
        assert!(d
            .source
            .starts_with("module inline.packet;\n\n@id(\"packet.length\")"));
        assert!(d
            .source
            .contains("fn length(text: borrow str) -> i64 { let size = "));
        assert!(d
            .source
            .contains("fn size(data: borrow Slice<u8>) -> usize"));
        assert!(d
            .source
            .contains("fn copy(input: borrow Slice<u8>) -> Bytes"));
        assert!(d
            .source
            .ends_with("@id(\"packet.main\")\nfn main() -> i64 { 0 }\n"));
        assert_eq!(d.pattern, d.host_tokens.unwrap().to_string());
        assert_ne!(
            d.pattern,
            parse(&host.replace("byte_len", "other")).unwrap().pattern
        );
        let methods = d.owned.unwrap().functions;
        assert_eq!(methods.len(), 4);
        for (method, (name, params, result)) in methods.iter().zip([
            ("length", &["&str"][..], "i64"),
            ("copy", &["&[u8]"][..], "Vec<u8>"),
            ("check", &["i64", "bool"][..], "bool"),
            ("count", &["&[u8]"][..], "u64"),
        ]) {
            assert_eq!(method.name, name);
            assert_eq!(method.params, params);
            assert_eq!(method.result, result);
        }
        assert!(parse(&host.replace("owned;", "")).is_err());
    }

    #[test]
    fn owned_inline_variants_are_typed_and_only_admitted_as_complete_tails() {
        let host = "semaprax! { mod packet; owned;
            fn read(x: &[u8], keep: bool) -> Option<Vec<u8>> {
                if keep { Some(bytes_copy(x)) } else { None }
            }
            fn fail() -> Result<Vec<u8>, i64> { Err(-7) }
        }";
        let d = parse(host).unwrap();
        assert!(d.source.contains("Option<Bytes>::Some { value: bytes_copy"));
        assert!(d.source.contains("Option<Bytes>::None {}"));
        assert!(d.source.contains("Result<Bytes, i64>::Err { error:"));
        for bad in [
            "None()",
            "None + 1",
            "Some()",
            "Some(x, x)",
            "Some($x)",
            "Some(call!())",
            "Ok(x)",
            "let a = None; a",
        ] {
            assert!(parse(&host.replace("None", bad)).is_err(), "{bad}");
        }
        assert!(parse(&host.replace("owned;", "")).is_err());
        assert_ne!(d.pattern, parse(&host.replace("-7", "-8")).unwrap().pattern);
    }

    #[test]
    fn owned_inline_requires_closed_types_pure_bodies_and_public_exports() {
        for invalid in [
            "owned; fn f() -> i64 { 0 }",
            "permit { host.math } fn f() -> i64 { 0 }",
            "import rust fn f() -> i64 effects { host.math } failure infallible;",
            "fn f() -> bool requires (true) { true }",
            "fn f() -> bool ensures (result) { true }",
            "fn f() -> bool uses { host.math } { true }",
            "fn f(x: u64) -> u64 { x }",
            "fn f(x: &mut [u8]) -> i64 { 0 }",
            "fn f(x: &[u8; 2]) -> i64 { 0 }",
            "fn f(x: Vec<u8>) -> Vec<u8> { x }",
            "fn f(x: &str) -> &str { x }",
            "fn f() -> Vec<i64> { 0 }",
            "fn f() -> usize { 0 }",
            "fn f() -> i64 { other!() }",
            "fn f() -> i64 { $x }",
            "fn new() -> i64 { 0 }",
            "fn spx_hidden() -> i64 { 0 }",
            "private fn f() -> i64 { 0 }",
            "private fn f() -> i64 { 0 } fn f() -> i64 { 0 }",
        ] {
            let host = format!("semaprax! {{ mod packet; owned; {invalid} }}");
            assert_eq!(parse(&host).err().as_deref(), Some(BODY), "{invalid}");
        }
        let scalar = parse("semaprax! { mod packet; fn owned() -> i64 { 0 } }").unwrap();
        assert!(scalar.owned.is_none());
    }

    #[test]
    fn private_fn_changes_selection_and_matcher_only() {
        let host = r#"semaprax! {
            mod math;
            private fn twice(x: i64) -> i64 requires (x > 0) { let y = x + x; y }
            fn private(x: i64) -> i64 { twice(x) }
            private fn positive(x: i64) -> bool { x > 0 }
            fn check(x: i64) -> bool { positive(private(x)) }
        }"#;
        let d = parse(host).unwrap();
        assert_eq!(d.exports, ["math.private", "math.check"]);
        assert!(d.source.contains("@id(\"math.twice\")\nfn twice("));
        let public = parse(&host.replace("private fn", "fn")).unwrap();
        assert_eq!(public.source, d.source);
        assert_eq!(
            public.exports,
            ["math.twice", "math.private", "math.positive", "math.check"]
        );
        assert_ne!(d.pattern, public.pattern);
        let rebound = parse(&format!("semaprax! {{ {} }}", d.pattern)).unwrap();
        assert_eq!(rebound.exports, d.exports);
        assert_eq!(rebound.source, d.source);
    }

    #[test]
    fn private_fn_shares_limits_and_requires_an_export() {
        let block = |body: &str| format!("semaprax! {{ mod m; {body} }}");
        let helpers = (0..31)
            .map(|i| format!("private fn h{i}() -> i64 {{ 0 }} "))
            .collect::<String>();
        let full = format!("{helpers}fn run() -> i64 {{ h0() }}");
        assert_eq!(parse(&block(&full)).unwrap().exports, ["m.run"]);
        assert!(parse(&block(&format!("{full} private fn extra() -> i64 {{ 0 }}"))).is_err());
        for body in [
            "private fn h() -> i64 { 0 }",
            "private fn h() -> i64 { 0 } fn h() -> i64 { 1 }",
            "fn f() -> i64 { 0 } private fn f() -> i64 { 1 }",
            "private fn h() -> i64 { 0 } private fn h() -> i64 { 1 } fn f() -> i64 { 2 }",
            "private private fn h() -> i64 { 0 } fn f() -> i64 { 1 }",
            "private fn main() -> i64 { 0 } fn f() -> i64 { 1 }",
            "private fn h() -> unit { 0 } fn f() -> i64 { 1 }",
            "private fn h() -> i64 { run!() } fn f() -> i64 { 1 }",
            "fn f() -> i64 { 1 } private",
        ] {
            assert_eq!(parse(&block(body)).err().as_deref(), Some(BODY), "{body}");
        }
    }

    #[test]
    fn immutable_locals_preserve_order_and_bind_the_matcher() {
        let host = r#"semaprax! {
            mod math;
            fn twice(x: i64) -> i64 { x * 2 }
            fn apply(x: i64) -> i64 requires (x > 0) ensures (result > 0) {
                let first = twice(x);
                let next = first + first;
                if next > 0 { next } else { first }
            }
        }"#;
        let d = parse(host).unwrap();
        assert_eq!(d.exports, ["math.twice", "math.apply"]);
        assert!(d.source.contains(concat!(
            "fn apply(x: i64) -> i64 requires (x > 0) ensures (result > 0) { ",
            "let first = twice (x); let next = first + first; ",
            "if next > 0 { next } else { first } }",
        )));
        let rebound = parse(&format!("semaprax! {{ {} }}", d.pattern)).unwrap();
        assert_eq!(rebound.source, d.source);
        assert_eq!(rebound.pattern, d.pattern);
        let edited = parse(&host.replace("first + first", "first + x")).unwrap();
        assert_ne!(edited.pattern, d.pattern);
        assert!(parse("semaprax! { mod m; fn f(x: i64) -> i64 { let x = 0; x } }").is_ok());
    }

    #[test]
    fn branch_arm_lowering_preserves_the_matcher_and_branch_scopes() {
        let host = r#"semaprax! {
            mod events;
            permit { host.events }
            import rust fn notify(x: i64) -> () effects { host.events } failure infallible;
            fn apply(x: i64) -> i64 uses { host.events } {
                if x < 0 { let y = 0 - x; y }
                else if x == 0 { notify(0); 0 }
                else { let y = x + 1; notify(y); y }
            }
        }"#;
        let d = parse(host).unwrap();
        assert!(d.source.contains(concat!(
            "if x < 0 { let y = 0 - x; y } else if x == 0 { let _ = notify (0); 0 } ",
            "else { let y = x + 1; let _ = notify (y); y }"
        )));
        assert_eq!(d.source.matches("let _ =").count(), 2);
        let rebound = parse(&format!("semaprax! {{ {} }}", d.pattern)).unwrap();
        assert_eq!(rebound.source, d.source);
        assert_eq!(rebound.pattern, d.pattern);
        for bad in [
            "if x < 0 { let y = x; y }",
            "if x < 0 { let a = x; a } else { 0 } trailing",
            "if check!(x) { let a = x; a } else { 0 }",
            "if x < 0 { let a = x; a } else { let y = x; }",
        ] {
            let code = format!("semaprax! {{ mod m; fn f(x: i64) -> i64 {{ {bad} }} }}");
            assert!(parse(&code).is_err(), "{bad}");
        }
    }

    #[test]
    fn immutable_locals_require_a_scalar_initializer_and_tail() {
        for body in [
            "let mut y = x; y",
            "let y: i64 = x; y",
            "let (y) = x; y",
            "let r#y = x; y",
            "let y == x; y",
            "let y = ; y",
            "let y = x y",
            "let y = x;",
            "let y = x; y;",
            "let y = x; y = 0; y",
            "let y = x; x; y",
            "let y = x; return y",
            "let y = $value; y",
            "let y = run!(x); y",
            "let y = { let z = x; z }; y",
            "let y = if true { x; x } else { 0 }; y",
            "let y = x; fn other() -> i64 { 0 } y",
        ] {
            let host = format!("semaprax! {{ mod m; fn f(x: i64) -> i64 {{ {body} }} }}");
            assert_eq!(parse(&host).err().as_deref(), Some(BODY), "{body}");
        }
        for keyword in ["requires", "ensures"] {
            let host = format!(
                "semaprax! {{ mod m; fn f(x: i64) -> i64 {keyword} (let y = x; y > 0) {{ x }} }}"
            );
            assert_eq!(parse(&host).err().as_deref(), Some(BODY));
        }
    }

    #[test]
    fn contract_predicates_keep_their_order_and_matcher() {
        let host = r#"semaprax! {
            mod math;
            fn divide(x: i64, y: i64) -> i64
                requires (y != 0) requires (x > 0)
                ensures (result >= 0) ensures (result <= x)
            { x / y }
            fn zero() -> i64 ensures (result == 0) { 0 }
        }"#;
        let d = parse(host).unwrap();
        assert_eq!(d.exports, ["math.divide", "math.zero"]);
        assert!(d.source.contains(concat!(
            "fn divide(x: i64, y: i64) -> i64 requires (y != 0) requires (x > 0) ",
            "ensures (result >= 0) ensures (result <= x) { x / y }",
        )));
        assert!(d
            .source
            .contains("fn zero() -> i64 ensures (result == 0) { 0 }"));
        let rebound = parse(&format!("semaprax! {{ {} }}", d.pattern)).unwrap();
        assert_eq!(rebound.pattern, d.pattern);
        assert_eq!(rebound.source, d.source);
        let edited = parse(&host.replace("y != 0", "y > 0")).unwrap();
        assert_ne!(d.pattern, edited.pattern);
    }

    #[test]
    fn contract_predicates_require_ordered_nonempty_scalar_groups() {
        for clause in [
            "requires",
            "requires true",
            "ensures { true }",
            "requires ()",
            "ensures (/* empty */)",
            "ensures (true) requires (true)",
            "requires (true) uses { host.math }",
            "requires ($x:expr)",
            "ensures (check!(result))",
            "requires (x; true)",
            "ensures (\"true\")",
            "requires (x > 0);",
        ] {
            let host = format!("semaprax! {{ mod m; fn f(x: i64) -> i64 {clause} {{ x }} }}");
            assert_eq!(parse(&host).err().as_deref(), Some(BODY), "{clause}");
        }
    }

    #[test]
    fn scalar_block_preserves_the_literal_matcher_and_selection_order() {
        let host = r#"semaprax! {
            mod math;
            fn valid(x: i64, y: bool,) -> bool { if !y { false } else { add(x, 1) >= 0 && x != 0 } }
            fn add(a: i64, b: i64) -> i64 { a + b }
            fn zero() -> i64 { 0 }
        }"#;
        let d = parse(host).unwrap();
        assert!(d.shorthand);
        assert_eq!(d.exports, ["math.valid", "math.add", "math.zero"]);
        assert!(d.imports.is_empty() && d.capabilities.is_empty());
        assert_eq!(d.raw_start, None);
        assert!(d
            .source
            .starts_with("module inline.math;\n\n@id(\"math.valid\")\n"));
        assert!(d.source.ends_with(concat!(
            "\n@id(\"math.add\")\nfn add(a: i64, b: i64) -> i64 { a + b }\n",
            "\n@id(\"math.zero\")\nfn zero() -> i64 { 0 }\n",
            "\n@id(\"math.main\")\nfn main() -> i64 { 0 }\n",
        )));
        let rebound = parse(&format!("semaprax! {{ {} }}", d.pattern)).unwrap();
        assert_eq!(rebound.pattern, d.pattern);
        assert_eq!(rebound.source, d.source);
    }

    #[test]
    fn scalar_bitwise_operators_require_two_operands() {
        for body in ["x & y", "x | y", "x ^ y", "x & -1", "(x & y) ^ (x | y)"]
            .into_iter()
            .chain(["x << y", "x >> y", "~x", "x << ~y", "x < y"])
        {
            let host = format!("semaprax! {{ mod m; fn f(x: i64, y: i64) -> i64 {{ {body} }} }}");
            assert!(parse(&host).is_ok(), "{body}");
        }
        let logical = "semaprax! { mod m; fn f(x: bool, y: bool) -> bool { x && y || !x } }";
        assert!(parse(logical).is_ok());
        for body in [
            "&x", "|x| x", "|| x", "x &", "x |", "x ^", "x & | y", "x &= y", "x |= y", "x ^= y",
            "<< y", "x <<", "x >>", "x <<= y", "x >>= y", "x >>> y", "~", "x ~ y", "x $ y",
        ] {
            let host = format!("semaprax! {{ mod m; fn f(x: i64, y: i64) -> i64 {{ {body} }} }}");
            assert_eq!(parse(&host).err().as_deref(), Some(BODY), "{body}");
        }
    }

    #[test]
    fn scalar_block_refuses_metavariables_macros_and_non_scalar_tokens() {
        for body in [
            "$x:tt",
            "$($x:tt)*",
            "do_it!()",
            "env!(\"SECRET\")",
            "a::f()",
            "unsafe { x }",
            "[x]",
            "let mut x = 0; x",
            "x = 0",
            "x as i64",
            "x.0",
            "1u8",
            "1.0",
            "'x'",
            "#[a] x",
            "ffi(x)",
            "r#match",
            "x << = 1",
            "x -> y",
        ] {
            let host = format!("semaprax! {{ mod m; fn f(x: i64) -> i64 {{ {body} }} }}");
            assert_eq!(parse(&host).err().as_deref(), Some(BODY), "{body}");
        }
    }

    #[test]
    fn scalar_block_bounds_exports_and_argument_names() {
        let block = |n| {
            let functions = (0..n)
                .map(|i| format!("fn f{i}() -> i64 {{ 0 }}"))
                .collect::<String>();
            format!("semaprax! {{ mod m; {functions} }}")
        };
        assert_eq!(parse(&block(32)).unwrap().exports.len(), 32);
        for n in [0, 33] {
            assert!(parse(&block(n)).is_err());
        }
        let params = (0..8).map(|i| format!("x{i}: i64,")).collect::<String>();
        let host = format!("semaprax! {{ mod m; fn f({params}) -> i64 {{ 0 }} }}");
        assert!(parse(&host).is_ok());
        assert!(parse(&host.replace(") ->", "x8: i64) ->")).is_err());
        assert!(parse(&host.replace("x1", "x0")).is_err());
        for name in [
            "main", "new", "bridge", "drop", "spx_add", "gen", "union", "F", "r#f",
        ] {
            assert!(parse(&host.replace("fn f", &format!("fn {name}"))).is_err());
        }
    }
}

#[cfg(test)]
mod callbacks {
    use super::super::{parse, BODY};

    const BLOCK: &str = r#"
        semaprax! {
            mod math;
            permit { host.flag, host.math }
            import rust fn twice(x: i64) -> i64 effects { host.math } failure infallible;
            import rust fn flag() -> bool effects { host.flag } failure status "host.flag.v1";
            fn apply(x: i64) -> i64 uses { host.flag, host.math } { if flag() { twice(x) } else { x } }
            fn zero() -> i64 { 0 }
        }
    "#;

    #[test]
    fn private_fn_after_imports_retains_effect_checks_and_name_reservations() {
        let host = BLOCK.replace("fn apply", "private fn apply").replace(
            "fn zero() -> i64 { 0 }",
            "fn zero() -> i64 uses { host.flag, host.math } { apply(0) }",
        );
        let d = parse(&host).unwrap();
        assert_eq!(d.exports, ["math.zero"]);
        assert_eq!(d.imports, ["math.twice", "math.flag"]);
        assert_eq!(
            d.source,
            parse(&host.replace("private fn", "fn")).unwrap().source
        );
        for (old, new) in [
            ("fn apply", "fn twice"),
            ("fn apply", "fn host"),
            ("uses { host.flag, host.math }", "uses { other }"),
            ("import rust fn twice", "import rust private fn twice"),
        ] {
            assert_eq!(
                parse(&host.replacen(old, new, 1)).err().as_deref(),
                Some(BODY)
            );
        }
    }

    const NOTIFY: &str = r#"
        semaprax! {
            mod events;
            permit { host.log }
            import rust fn notify(value: i64) -> () effects { host.log } failure status "host.log.v1";
            import rust fn flush() -> unit effects { host.log } failure infallible;
            import rust fn read() -> i64 effects { host.log } failure infallible;
            fn apply(_if1: i64) -> i64 uses { host.log } {
                notify(_if1);
                let _if2 = read();
                flush();
                notify(_if2 + _if1);
                _if2
            }
        }
    "#;

    #[test]
    fn bindings_are_typed_in_order_and_only_change_the_rust_matcher() {
        let host = NOTIFY
            .replace("value: i64", "value: i64, urgent: bool")
            .replace("notify(_if1)", "notify(_if1, true)")
            .replace("notify(_if2 + _if1)", "notify(_if2 + _if1, false)");
        let unbound = parse(&host).unwrap();
        assert!(unbound.bindings.is_empty());
        let bound = host
            .replace("log.v1\";", "log.v1\" bind crate :: logger :: record;")
            .replacen("infallible;", "infallible bind crate::flush;", 1)
            .replace("infallible;", "infallible bind crate::logger::get;");
        let d = parse(&bound).unwrap();
        assert_eq!(d.source, unbound.source);
        assert_eq!(d.imports, unbound.imports);
        assert_eq!(d.bindings.len(), 3);
        let first = &d.bindings[0];
        assert_eq!(first.name, "notify");
        assert_eq!(first.path(), Some("crate::logger::record"));
        assert_eq!(first.parameters, ["i64", "bool"]);
        assert_eq!(first.result, "unit");
        assert!(first.fallible);
        assert_eq!(d.bindings[1].path(), Some("crate::flush"));
        assert!(!d.bindings[1].fallible);
        assert!(d.bindings[1].parameters.is_empty());
        assert_eq!(d.bindings[2].name, "read");
        assert_eq!(d.bindings[2].result, "i64");
        let edited = parse(&bound.replace("record", "other")).unwrap();
        assert_eq!(edited.source, d.source);
        assert_ne!(edited.pattern, d.pattern);
        let rebound = parse(&format!("semaprax! {{ {} }}", d.pattern)).unwrap();
        assert_eq!(rebound.bindings[0].path(), first.path());
    }

    #[test]
    fn closure_bindings_accept_one_synchronous_closure_only() {
        let host = BLOCK
            .replace("infallible;", "infallible bind crate::double;")
            .replace("flag.v1\";", "flag.v1\" bind { CALLBACK };");
        let d = parse(&host.replace("CALLBACK", "|| Ok(crate::flag())")).unwrap();
        assert_eq!(d.source, parse(BLOCK).unwrap().source);
        assert!(d.bindings[1].path().is_none());
        assert!(d.pattern.contains("callback1") && !d.pattern.contains("Ok"));
        for body in [
            "",
            "crate::flag",
            "async || true",
            "#[allow(unused)] || true",
            "|| true; || false",
            "let x = true; || x",
            "|| m!({$name:tt})",
        ] {
            assert_eq!(
                parse(&host.replace("CALLBACK", body)).err().as_deref(),
                Some(BODY),
                "{body}"
            );
        }
    }

    #[test]
    fn bindings_require_complete_local_paths_on_every_import() {
        let host = BLOCK
            .replace("infallible;", "infallible bind crate::double;")
            .replace("flag.v1\";", "flag.v1\" bind crate::is_set;");
        let d = parse(&host).unwrap();
        assert_eq!(d.bindings[1].result, "bool");
        for clause in [" bind crate::double", " bind crate::is_set"] {
            assert_eq!(
                parse(&host.replace(clause, "")).err().as_deref(),
                Some(BODY)
            );
        }
        let with_path = |path: &str| parse(&host.replace("crate::double", path));
        assert!(with_path("crate::a::b::c::d::e::f::g::h").is_ok());
        assert!(with_path(&format!("crate::{}", "x".repeat(128))).is_ok());
        assert!(with_path(&format!("crate::{}", "x".repeat(129))).is_err());
        for path in [
            "",
            "crate",
            "crate::",
            "double",
            "::crate::double",
            "self::double",
            "crate::a::b::c::d::e::f::g::h::i",
            "crate::A",
            "crate::r#fn",
            "crate::unsafe",
            "crate::super::f",
            "crate::gen",
            "crate::ffi",
            "crate::_",
            "crate::f()",
            "crate::f!()",
            "crate::f::<i64>",
            "crate::$f",
            "$crate::f",
            "crate::f bind crate::g",
            "crate::f; let x = 0",
            "crate::f + 1",
        ] {
            assert_eq!(with_path(path).err().as_deref(), Some(BODY), "{path}");
        }
    }

    #[test]
    fn unit_statements_preserve_order_and_both_result_spellings() {
        let d = parse(NOTIFY).unwrap();
        assert_eq!(d.imports, ["events.notify", "events.flush", "events.read"]);
        assert!(d
            .source
            .contains("import rust fn notify(value: i64) -> unit effects"));
        assert!(d.source.contains(concat!(
            "{ let _ = notify (_if1); let _if2 = read (); ",
            "let _ = flush (); let _ = notify (_if2 + _if1); _if2 }",
        )));
        assert_eq!(d.source.matches("notify (").count(), 2);
        let rebound = parse(&format!("semaprax! {{ {} }}", d.pattern)).unwrap();
        assert_eq!(rebound.source, d.source);
        let named = parse(&NOTIFY.replace("-> ()", "-> unit")).unwrap();
        assert_eq!(named.source, d.source);
        assert_ne!(named.pattern, d.pattern);
    }

    #[test]
    fn only_direct_unit_import_calls_are_statements() {
        for replacement in [
            "read();",
            "apply(_if1);",
            "other();",
            "notify!(_if1);",
            "notify($x);",
            "notify({ read(); 1 });",
            "notify(unsafe { 1 });",
            "notify(_);",
            "let _ = notify(_if1);",
            "host::notify(_if1);",
            "(notify(_if1));",
            "1 + notify(_if1);",
            "if true { flush(); };",
            "notify(_if1);;",
        ] {
            let input = NOTIFY.replace("notify(_if1);", replacement);
            assert_eq!(parse(&input).err().as_deref(), Some(BODY), "{replacement}");
        }
        for (old, new) in [
            ("value: i64", "value: ()"),
            ("value: i64", "value: unit"),
            ("_if1: i64", "_if1: unit"),
            ("-> i64 uses", "-> () uses"),
            ("-> i64 uses", "-> unit uses"),
            ("-> ()", "-> (i64)"),
            ("-> ()", "-> (,)"),
            ("notify(_if2 + _if1);\n                _if2", "flush();"),
        ] {
            let input = NOTIFY.replace(old, new);
            assert_eq!(parse(&input).err().as_deref(), Some(BODY), "{new}");
        }
    }

    #[test]
    fn selections_bind_the_declared_interface_and_failure_policies() {
        let d = parse(BLOCK).unwrap();
        assert_eq!(d.capabilities, ["host.flag", "host.math"]);
        assert_eq!(d.imports, ["math.twice", "math.flag"]);
        assert_eq!(d.exports, ["math.apply", "math.zero"]);
        assert!(d.source.contains(concat!(
            "@id(\"math.host\")\ninterface InlineHost permits { host.flag, host.math } {\n",
            "    @id(\"math.twice\")\n",
            "    import rust fn twice(x: i64) -> i64 effects { host.math } failure infallible;\n",
            "    @id(\"math.flag\")\n",
            "    import rust fn flag() -> bool effects { host.flag } failure status \"host.flag.v1\";\n",
            "}\n\n@id(\"math.apply\")\nfn apply(x: i64) -> i64 uses { host.flag, host.math } {",
        )));
        let rebound = parse(&format!("semaprax! {{ {} }}", d.pattern)).unwrap();
        assert_eq!(rebound.source, d.source);
        assert_eq!(rebound.pattern, d.pattern);
    }

    #[test]
    fn refuse_ambiguous_names_undeclared_effects_and_domain_injection() {
        for (old, new) in [
            ("permit { host.flag, host.math }", "permit {}"),
            ("host.flag, host.math", "host.math, host.flag"),
            ("host.flag, host.math", "host.flag, host.flag"),
            ("effects { host.flag }", "effects { other }"),
            ("effects { host.math }", "effects {}"),
            ("uses { host.flag, host.math }", "uses { other }"),
            ("failure infallible", ""),
            ("fn twice", "fn flag"),
            ("fn twice", "fn host"),
            ("fn apply", "fn host"),
            ("fn apply", "fn twice"),
            ("host.flag.v1", "host..flag"),
            ("host.flag.v1", "host\\x22"),
            ("host.flag.v1", "host\\n"),
            ("host.flag.v1", "$bad"),
        ] {
            let input = BLOCK.replace(old, new);
            assert_eq!(parse(&input).err().as_deref(), Some(BODY), "{new}");
        }
    }

    #[test]
    fn require_both_sides_and_bound_import_count() {
        let block = |n| {
            let imports = (0..n)
                .map(|i| {
                    format!("import rust fn f{i}() -> bool effects {{ a }} failure infallible;")
                })
                .collect::<String>();
            format!("semaprax! {{ mod m; permit {{ a }} {imports} fn g() -> bool {{ true }} }}")
        };
        assert_eq!(parse(&block(32)).unwrap().imports.len(), 32);
        assert!(parse(&block(33)).is_err());
        assert!(parse(&block(0)).is_err());
        assert!(parse(&block(1).replace("fn g() -> bool { true }", "")).is_err());
    }
}
