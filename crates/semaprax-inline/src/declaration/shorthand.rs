//! Translate only the declaration envelope. The SDK parses, checks and
//! compiles the expression tokens as SEMAPRAX, with no Rust evaluation.
use super::{Declaration, BODY};
use proc_macro2::{Delimiter, Spacing, TokenStream, TokenTree};
use std::fmt::Write as _;
use syn::{braced, parenthesized, parse::ParseStream, Ident, Token};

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

pub(super) fn parse(input: ParseStream<'_>, name: String) -> syn::Result<Declaration> {
    if !plain(&name) || name.len() + "inline.".len() > 128 {
        return Err(input.error(BODY));
    }
    let mut source = format!("module inline.{name};\n");
    let mut exports = Vec::new();
    while !input.is_empty() {
        input.parse::<Token![fn]>()?;
        let function = input.parse::<Ident>()?.to_string();
        let id = format!("{name}.{function}");
        if !direct(&function) || id.len() > 128 || exports.len() >= 32 || exports.contains(&id) {
            return Err(input.error(BODY));
        }
        let params = parameters(input)?;
        input.parse::<Token![->]>()?;
        let result = scalar(input)?;
        let body;
        braced!(body in input);
        let tokens = body.parse::<TokenStream>()?;
        if tokens.is_empty() || !permitted(tokens.clone()) {
            return Err(body.error(BODY));
        }
        writeln!(
            source,
            "\n@id(\"{id}\")\nfn {function}({params}) -> {result} {{ {tokens} }}"
        )
        .unwrap();
        exports.push(id);
    }
    writeln!(source, "\n@id(\"{name}.main\")\nfn main() -> i64 {{ 0 }}").unwrap();
    if source.len() > 16_777_216 {
        return Err(input.error(BODY));
    }
    Ok(Declaration {
        shorthand: true,
        host_tokens: None,
        name,
        source,
        raw_start: None,
        exports,
        imports: Vec::new(),
        capabilities: Vec::new(),
        pattern: String::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::super::{parse, BODY};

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
            "let x = 0; x",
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
