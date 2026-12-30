//! Read a single inline declaration without expanding macros or following modules.
use proc_macro2::{TokenStream, TokenTree};
use syn::{
    bracketed,
    parse::{ParseStream, Parser},
    Ident, Item, LitStr, MacroDelimiter, Token,
};

mod shorthand;
pub(crate) use shorthand::dispatch::{parse_dispatch, Pattern, Selector};
pub(crate) use shorthand::methods::lower as lower_methods;

pub(super) enum Target {
    Path(String),
    Closure(proc_macro2::Group),
}

/// Rust-only wiring in import declaration order. The SDK sees no host code.
pub(super) struct Binding {
    pub(super) name: String,
    pub(super) target: Target,
    pub(super) parameters: Vec<String>,
    pub(super) result: String,
    pub(super) fallible: bool,
}

impl Binding {
    pub(super) fn path(&self) -> Option<&str> {
        match &self.target {
            Target::Path(path) => Some(path),
            Target::Closure(_) => None,
        }
    }
}

pub(crate) struct OwnedFn {
    pub name: String,
    pub params: Vec<&'static str>,
    pub result: &'static str,
}

#[derive(Default)]
pub(super) struct Owned {
    pub functions: Vec<OwnedFn>,
    /// Private declarations also participate in SDK profile selection.
    pub utf8: bool,
}

pub(super) struct Declaration {
    pub(super) owned: Option<Owned>,
    pub(super) shorthand: bool,
    pub(super) host_tokens: Option<TokenStream>,
    pub(super) name: String,
    /// Fixed Rust spelling only. Visibility never changes SDK selections.
    pub(super) visibility: &'static str,
    pub(super) source: String,
    /// One-based Rust line and scalar column immediately after the opening quote.
    pub(super) raw_start: Option<(usize, usize)>,
    pub(super) exports: Vec<String>,
    pub(super) imports: Vec<String>,
    pub(super) bindings: Vec<Binding>,
    /// Rust-only receiver for every bound import, absent from the SDK ABI.
    pub(super) host_type: Option<String>,
    pub(super) capabilities: Vec<String>,
    pub(super) pattern: String,
}

const INVALID: &str = "expected one unconditional top-level semaprax! { ... } declaration";
const BODY: &str = "expected optional pub or pub(crate), then mod followed by scalar functions with optional permit and Rust imports, an owned block, or literal exports, imports, capabilities and source in order, with valid SDK selections";
const COMPLEX: &str = "Rust input exceeds inline syntax limits";

// Bound recursion before asking syn to build a Rust AST. A group limit alone
// misses long unparenthesized operator chains and nested generic arguments.
fn budget(
    tokens: TokenStream,
    depth: usize,
    inherited: usize,
    remaining: &mut usize,
) -> Result<(), String> {
    if depth > 64 {
        return Err(COMPLEX.into());
    }
    let mut run = inherited;
    for token in tokens {
        *remaining = remaining.checked_sub(1).ok_or(COMPLEX)?;
        match token {
            TokenTree::Punct(p) if p.as_char() == ';' => {
                run = inherited;
                continue;
            }
            TokenTree::Group(g) => budget(g.stream(), depth + 1, run, remaining)?,
            _ => {}
        }
        run += 1;
        if run > 512 {
            return Err(COMPLEX.into());
        }
    }
    Ok(())
}

pub(super) fn parse(text: &str) -> Result<Declaration, String> {
    parse_with_module(text, None)
}

pub(super) fn parse_with_module(text: &str, module: Option<&str>) -> Result<Declaration, String> {
    let syntax = "invalid Rust in inline host";
    budget(text.parse().map_err(|_| syntax)?, 0, 0, &mut 65_536)?;
    let file = syn::parse_file(text).map_err(|_| syntax)?;
    let mut declarations = file.items.iter().filter_map(|item| match item {
        Item::Macro(m) if m.mac.path.is_ident("semaprax") => Some(m),
        _ => None,
    });
    let item = declarations.next().ok_or(INVALID)?;
    if declarations.next().is_some()
        || !item.attrs.is_empty()
        || item.ident.is_some()
        || !matches!(item.mac.delimiter, MacroDelimiter::Brace(_))
    {
        return Err(INVALID.into());
    }
    let mut declaration = (|input: ParseStream<'_>| parse_declaration(input, module))
        .parse2(item.mac.tokens.clone())
        .map_err(|_| BODY)?;
    // Only validated closure groups become captures. Their literal tokens
    // are checked in separate matcher arms before use in the connector.
    declaration.pattern = matcher(item.mac.tokens.clone(), &declaration.bindings)?;
    if declaration.shorthand {
        declaration.host_tokens = Some(item.mac.tokens.clone());
    }
    Ok(declaration)
}

fn matcher(tokens: TokenStream, bindings: &[Binding]) -> Result<String, String> {
    let mut closures = bindings
        .iter()
        .enumerate()
        .filter_map(|(i, binding)| match &binding.target {
            Target::Closure(group) => Some((i, group.span().byte_range())),
            Target::Path(_) => None,
        })
        .peekable();
    if closures.peek().is_none() {
        return Ok(tokens.to_string());
    }
    let mut pattern = TokenStream::new();
    for token in tokens {
        if let Some((i, span)) = closures.peek() {
            if token.span().byte_range() == *span {
                let capture = format!("$callback{i}:tt").parse::<TokenStream>().unwrap();
                pattern.extend(capture);
                closures.next();
                continue;
            }
        }
        pattern.extend([token]);
    }
    if closures.next().is_some() {
        return Err(BODY.into());
    }
    Ok(pattern.to_string())
}

fn literal(input: ParseStream<'_>) -> syn::Result<LitStr> {
    let value: LitStr = input.parse()?;
    if !value.suffix().is_empty() {
        return Err(input.error(BODY));
    }
    Ok(value)
}

// Only map a raw literal whose exact token body agrees with the SDK input.
// syn strips the file BOM before lexing. Span columns count Unicode scalars
// from zero, and every character of the opening delimiter is ASCII.
fn raw_start(literal: &LitStr, source: &str) -> Option<(usize, usize)> {
    let span = literal.span();
    let token = span.source_text()?;
    let (hashes, rest) = token.strip_prefix('r')?.split_once('"')?;
    if !hashes.bytes().all(|b| b == b'#') || rest.strip_suffix(hashes)?.strip_suffix('"')? != source
    {
        return None;
    }
    let start = span.start();
    (start.line != 0).then_some((start.line, start.column + hashes.len() + 3))
}

fn field(input: ParseStream<'_>, expected: &str) -> syn::Result<()> {
    if input.parse::<Ident>()? != expected {
        return Err(input.error(BODY));
    }
    Ok(())
}

fn selection(input: ParseStream<'_>, key: &str, limit: usize) -> syn::Result<Vec<String>> {
    field(input, key)?;
    let list;
    bracketed!(list in input);
    let mut values = Vec::new();
    while !list.is_empty() {
        let id = literal(&list)?.value();
        if values.len() >= limit
            || id.is_empty()
            || id.starts_with('-')
            || id.len() > 128
            || !id.bytes().all(|b| {
                b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'.' | b'-')
            })
            || values.contains(&id)
        {
            return Err(list.error(BODY));
        }
        values.push(id);
        if !list.is_empty() {
            list.parse::<Token![,]>()?;
        }
    }
    input.parse::<Token![;]>()?;
    Ok(values)
}

fn parse_declaration(input: ParseStream<'_>, module: Option<&str>) -> syn::Result<Declaration> {
    let visibility = if !input.peek(Token![pub]) {
        ""
    } else {
        input.parse::<Token![pub]>()?;
        if input.peek(syn::token::Paren) {
            let scope;
            syn::parenthesized!(scope in input);
            scope.parse::<Token![crate]>()?;
            if !scope.is_empty() {
                return Err(scope.error(BODY));
            }
            "pub(crate) "
        } else {
            "pub "
        }
    };
    input.parse::<Token![mod]>()?;
    let name = input.parse::<Ident>()?.to_string();
    if !name.is_ascii() || name.starts_with("r#") || name.len() > 128 {
        return Err(input.error(BODY));
    }
    input.parse::<Token![;]>()?;
    if shorthand::starts_function(input)
        || input.peek(shorthand::permit)
        || input.peek(shorthand::owned)
    {
        if module.is_some() {
            return Err(input.error(BODY));
        }
        return shorthand::parse(input, name, visibility);
    }
    let exports = selection(input, "exports", 32)?;
    let imports = selection(input, "imports", 32)?;
    let capabilities = selection(input, "capabilities", 64)?;
    if exports.is_empty() || exports.iter().any(|id| imports.contains(id)) {
        return Err(input.error(BODY));
    }
    field(input, "source")?;
    let (source, raw_start) = if input.peek(LitStr) {
        if module.is_some() {
            return Err(input.error(BODY));
        }
        let token = literal(input)?;
        let source = token.value();
        let start = raw_start(&token, &source);
        (source, start)
    } else {
        field(input, "file")?;
        (module.ok_or_else(|| input.error(BODY))?.to_owned(), None)
    };
    input.parse::<Token![;]>()?;
    if source.len() > 16_777_216 || source.trim().is_empty() {
        return Err(input.error(BODY));
    }
    Ok(Declaration {
        owned: None,
        shorthand: false,
        host_tokens: None,
        name,
        visibility,
        raw_start,
        source,
        exports,
        imports,
        bindings: Vec::new(),
        host_type: None,
        capabilities,
        pattern: String::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOST: &str = r##"
        // semaprax! { bogus }
        const TEXT: &str = "semaprax! { bogus }";
        semaprax! {
            mod math;
            exports ["math.apply",];
            imports ["host.double"];
            capabilities ["host.math"];
            source r#"a "quoted" } $name:tt"#;
        }
        fn main() { println!("{}", TEXT); }
    "##;

    #[test]
    fn shared_module_exact_source_and_matcher() {
        let host = HOST.replace(r###"source r#"a "quoted" } $name:tt"#;"###, "source file;");
        let module = "module math;\r\n\n";
        let declaration = parse_with_module(&host, Some(module)).unwrap();
        assert_eq!(declaration.source, module);
        assert_eq!(declaration.raw_start, None);
        assert_eq!(declaration.exports, ["math.apply"]);
        assert!(declaration.pattern.contains("source file"));
        let replay = parse_with_module(
            &format!("semaprax! {{ {} }}", declaration.pattern),
            Some(module),
        )
        .unwrap();
        assert_eq!(replay.pattern, declaration.pattern);
        assert_eq!(replay.source, module);
    }

    #[test]
    fn shared_module_refuses_missing_invalid_or_unexpected_input() {
        let host = "semaprax! { mod math; exports [\"math.apply\"]; imports []; capabilities []; source file; }";
        assert_eq!(parse(host).err().as_deref(), Some(BODY));
        for module in ["", "  \n", &"x".repeat(16_777_217)] {
            assert_eq!(
                parse_with_module(host, Some(module)).err().as_deref(),
                Some(BODY)
            );
        }
        assert_eq!(
            parse_with_module(HOST, Some("module math;"))
                .err()
                .as_deref(),
            Some(BODY)
        );
        assert_eq!(
            parse_with_module(
                "semaprax! { mod math; fn f() -> i64 { 1 } }",
                Some("module math;")
            )
            .err()
            .as_deref(),
            Some(BODY)
        );
        for bad in [
            "file(\"x.spx\")",
            "file::path",
            "file.foo",
            "\"x.spx\" file",
        ] {
            assert_eq!(
                parse_with_module(
                    &host.replace("source file", &format!("source {bad}")),
                    Some("module math;")
                )
                .err()
                .as_deref(),
                Some(BODY)
            );
        }
    }

    #[test]
    fn inline_visibility_is_rust_only_but_matches_the_exact_invocation() {
        for host in [
            HOST,
            "semaprax! { mod math; fn value() -> i64 { 42 } }",
            "semaprax! { mod math; owned; fn copy(x: &[u8]) -> Vec<u8> { bytes_copy(x) } }",
            "semaprax! { mod math; permit { host.math }
                import rust fn twice(x: i64) -> i64 effects { host.math }
                    failure infallible bind { |x| x * 2 };
                fn run(x: i64) -> i64 uses { host.math } { twice(x) }
            }",
        ] {
            let private = parse(host).unwrap();
            assert_eq!(private.visibility, "");
            for prefix in ["pub ", "pub(crate) "] {
                let changed = host.replace("mod math", &format!("{prefix}mod math"));
                let exposed = parse(&changed).unwrap();
                assert_eq!(exposed.visibility, prefix);
                assert_ne!(exposed.pattern, private.pattern);
                assert_eq!(exposed.source, private.source);
                assert_eq!(exposed.exports, private.exports);
                assert_eq!(exposed.imports, private.imports);
                assert_eq!(exposed.capabilities, private.capabilities);
            }
        }
        for bad in [
            "pub()",
            "pub(self)",
            "pub(super)",
            "pub(in crate)",
            "pub(crate x)",
            "pub pub",
        ] {
            let host = HOST.replace("mod math", &format!("{bad} mod math"));
            assert_eq!(parse(&host).err().as_deref(), Some(BODY));
        }
    }

    #[test]
    fn only_a_direct_declaration_supplies_the_matcher() {
        let d = parse(HOST).unwrap();
        assert!(!d.shorthand);
        assert_eq!(d.name, "math");
        assert_eq!(d.exports, ["math.apply"]);
        assert_eq!(d.imports, ["host.double"]);
        assert!(d.bindings.is_empty());
        assert_eq!(d.capabilities, ["host.math"]);
        assert_eq!(d.source, r#"a "quoted" } $name:tt"#);
        let rebound = parse(&format!("semaprax! {{ {} }}", d.pattern)).unwrap();
        assert_eq!(rebound.source, d.source);
        assert_eq!(rebound.pattern, d.pattern);
        for bad in [
            HOST.repeat(2),
            format!("mod nested {{ {HOST} }}"),
            HOST.replace("semaprax!", "#[cfg(unix)] semaprax!"),
            HOST.replace("semaprax!", "other::semaprax!"),
        ] {
            assert_eq!(parse(&bad).err().as_deref(), Some(INVALID));
        }
    }

    #[test]
    fn refuses_expressions_extra_tokens_and_invalid_selections_without_echoing_input() {
        for (old, new) in [
            ("mod math;", "mod $x:ident;"),
            ("mod math;", "mod r#type;"),
            ("source", "extra; source"),
            ("source", "source env!(\"SECRET\"); source"),
            ("capabilities", "imports"),
            ("\"host.math\"", "\"host.math\"suffix"),
            ("\"host.math\"", "\"host.math\", \"host.math\""),
            ("\"math.apply\",", ""),
            ("host.double", "math.apply"),
            ("host.double", "BAD"),
            ("host.double", "-host.double"),
            ("host.math", "--help"),
            ("math.apply", "-math.apply"),
            ("host.double", ""),
            ("a \"quoted\" } $name:tt", " "),
            ("$name:tt\"#;", "$name:tt\"#; $rest:tt;"),
        ] {
            assert_eq!(parse(&HOST.replace(old, new)).err().as_deref(), Some(BODY));
        }
    }

    #[test]
    fn raw_origin_tracks_the_selected_token_across_unicode_and_crlf() {
        let host = concat!(
            "const OTHER: &str = r###\"\r\nα\"###;\r\n",
            "semaprax! { mod math; exports [\"math.apply\"]; imports []; capabilities [];\r\n",
            "/*🦀é*/ source r###\"\r\nα\"###; }",
        );
        let declaration = parse(host).unwrap();
        assert_eq!(declaration.source, "\r\nα");
        assert_eq!(declaration.raw_start, Some((4, 20)));
    }

    #[test]
    fn raw_origin_counts_delimiters_and_excludes_the_file_bom() {
        let prefix = "semaprax! { mod m; exports [\"a-b\"]; imports []; capabilities []; source ";
        for hashes in ["", "#", "##"] {
            let text = format!("\u{feff}{prefix}r{hashes}\"x\"{hashes}; }}");
            assert_eq!(
                parse(&text).unwrap().raw_start,
                Some((1, prefix.len() + hashes.len() + 3))
            );
        }
        let cooked = format!("{prefix}\"x\\n\"; }}");
        assert_eq!(parse(&cooked).unwrap().raw_start, None);
    }

    #[test]
    fn bounds_explicit_selections() {
        let ids = (0..33).map(|i| format!(r#""id.{i}","#)).collect::<String>();
        assert_eq!(
            parse(&HOST.replace("\"math.apply\",", &ids))
                .err()
                .as_deref(),
            Some(BODY)
        );
        assert_eq!(
            parse(&HOST.replace("host.math", &"x".repeat(129)))
                .err()
                .as_deref(),
            Some(BODY)
        );
        assert!(parse(
            &HOST
                .replace("\"host.double\"", "")
                .replace("\"host.math\"", "")
        )
        .is_ok());
    }

    #[test]
    fn bounds_rust_before_recursive_parsing() {
        for expression in ["(".repeat(2000) + &")".repeat(2000), "!".repeat(2000)] {
            let text = format!("fn f() {{ {expression}true }}");
            assert_eq!(parse(&text).err().as_deref(), Some(COMPLEX));
        }
    }
}
