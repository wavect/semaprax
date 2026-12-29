//! Translate only the declaration envelope. The SDK parses, checks and
//! compiles the expression tokens as SEMAPRAX, with no Rust evaluation.
use super::{field, literal, Declaration, BODY};
use proc_macro2::{Delimiter, Spacing, TokenStream, TokenTree};
use std::fmt::Write as _;
use syn::{braced, parenthesized, parse::ParseStream, Ident, Token};

syn::custom_keyword!(permit);
syn::custom_keyword!(uses);
syn::custom_keyword!(requires);
syn::custom_keyword!(ensures);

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

fn scalar(input: ParseStream<'_>) -> syn::Result<String> {
    let ty = input.parse::<Ident>()?.to_string();
    if !matches!(ty.as_str(), "i64" | "bool") {
        return Err(input.error(BODY));
    }
    Ok(ty)
}

fn parameters(input: ParseStream<'_>) -> syn::Result<String> {
    let args;
    parenthesized!(args in input);
    let mut names = Vec::new();
    let mut fields = Vec::new();
    while !args.is_empty() {
        let name = args.parse::<Ident>()?.to_string();
        if names.len() >= 8 || !plain(&name) || names.contains(&name) {
            return Err(args.error(BODY));
        }
        args.parse::<Token![:]>()?;
        fields.push(format!("{name}: {}", scalar(&args)?));
        names.push(name);
        if !args.is_empty() {
            args.parse::<Token![,]>()?;
        }
    }
    Ok(fields.join(", "))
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
                match (op, next) {
                    ('=' | '!' | '<' | '>', Some('=')) | ('&', Some('&')) | ('|', Some('|')) => {
                        tokens.next();
                    }
                    ('-', Some('>')) | ('<', Some('<')) | ('>', Some('>')) => return false,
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

// Imports and exports share one direct-name namespace and scalar signature.
fn signature(
    input: ParseStream<'_>,
    module: &str,
    callbacks: bool,
) -> syn::Result<(String, String)> {
    input.parse::<Token![fn]>()?;
    let function = input.parse::<Ident>()?.to_string();
    let id = format!("{module}.{function}");
    if !direct(&function) || id.len() > 128 || (callbacks && function == "host") {
        return Err(input.error(BODY));
    }
    let params = parameters(input)?;
    input.parse::<Token![->]>()?;
    let result = scalar(input)?;
    Ok((id, format!("fn {function}({params}) -> {result}")))
}

fn expression(group: ParseStream<'_>) -> syn::Result<TokenStream> {
    let tokens = group.parse::<TokenStream>()?;
    if tokens.is_empty() || !permitted(tokens.clone()) {
        return Err(group.error(BODY));
    }
    Ok(tokens)
}

// A semicolon can end only a leading, immutable binding. Nested groups
// stay intact, so the scalar token checks still reject statements inside
// initializers, conditions, branches and contract predicates.
fn export_body(input: ParseStream<'_>) -> syn::Result<String> {
    let mut body = String::new();
    while input.peek(Token![let]) {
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
        if initializer.is_empty() || !permitted(initializer.clone()) {
            return Err(input.error(BODY));
        }
        write!(body, "let {name} = {initializer}; ").unwrap();
    }
    write!(body, "{}", expression(input)?).unwrap();
    Ok(body)
}

// Keep the delimiters in the generated source. They separate a predicate
// from the next clause and give diagnostics a group to map back to Rust.
fn predicate(input: ParseStream<'_>) -> syn::Result<TokenStream> {
    let group;
    parenthesized!(group in input);
    expression(&group)
}

pub(super) fn parse(input: ParseStream<'_>, name: String) -> syn::Result<Declaration> {
    if !plain(&name) || name.len() + "inline.".len() > 128 {
        return Err(input.error(BODY));
    }
    let mut source = format!("module inline.{name};\n");
    let mut imports = Vec::new();
    let mut capabilities = Vec::new();
    if input.peek(permit) {
        input.parse::<permit>()?;
        capabilities = effect_set(input, None)?;
        let permits = capabilities.join(", ");
        writeln!(
            source,
            "\npermit {{ {permits} }}\n\n@id(\"{name}.host\")\ninterface InlineHost permits {{ {permits} }} {{"
        )
        .unwrap();
        while !input.is_empty() && !input.peek(Token![fn]) {
            field(input, "import")?;
            field(input, "rust")?;
            let (id, sig) = signature(input, &name, true)?;
            if imports.len() >= 32 || imports.contains(&id) {
                return Err(input.error(BODY));
            }
            field(input, "effects")?;
            let effects = effect_set(input, Some(&capabilities))?.join(", ");
            let policy = failure(input)?;
            input.parse::<Token![;]>()?;
            writeln!(
                source,
                "    @id(\"{id}\")\n    import rust {sig} effects {{ {effects} }} failure {policy};"
            )
            .unwrap();
            imports.push(id);
        }
        if imports.is_empty() {
            return Err(input.error(BODY));
        }
        source.push_str("}\n");
    }
    let mut exports = Vec::new();
    while !input.is_empty() {
        let (id, sig) = signature(input, &name, !imports.is_empty())?;
        if exports.len() >= 32 || exports.contains(&id) || imports.contains(&id) {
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
            write!(clauses, " ensures ({})", predicate(input)?).unwrap();
        }
        let body;
        braced!(body in input);
        let tokens = export_body(&body)?;
        writeln!(source, "\n@id(\"{id}\")\n{sig}{clauses} {{ {tokens} }}").unwrap();
        exports.push(id);
    }
    writeln!(source, "\n@id(\"{name}.main\")\nfn main() -> i64 {{ 0 }}").unwrap();
    if exports.is_empty() || source.len() > 16_777_216 {
        return Err(input.error(BODY));
    }
    Ok(Declaration {
        shorthand: true,
        host_tokens: None,
        name,
        source,
        raw_start: None,
        exports,
        imports,
        capabilities,
        pattern: String::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::super::{parse, BODY};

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
            "x << 1",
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
