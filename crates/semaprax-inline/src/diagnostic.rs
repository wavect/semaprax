//! Translate only a closed, redacted failure record. Child output must
//! never be replayed as Cargo directives or printed as a source excerpt.
use serde_json::Value;

use proc_macro2::{Delimiter, Group, TokenStream, TokenTree};

#[cfg(test)]
mod guard_tests;

pub(super) const MAX_RECORD: usize = 256;

// Only map positions in the user's contracts and bodies. The adapter supplies
// a module, IDs and an entry, and normalizes whitespace and parameter lists.
// Pair the expression groups in declaration order, then match the exact
// nested token at the diagnostic's first byte. Never guess across a rewrite.
fn expression_location(source: &str, host: &TokenStream, offset: usize) -> Option<(usize, usize)> {
    fn expressions(tokens: TokenStream) -> impl Iterator<Item = Group> {
        // Imported signatures are top-level in the host but nested in the
        // generated interface. Skip capability sets and Rust callback bodies.
        let mut in_function = false;
        let mut saw_parameters = false;
        let mut skip_group = false;
        tokens.into_iter().filter_map(move |token| {
            let skip_brace = skip_group;
            skip_group = false;
            match token {
                TokenTree::Ident(id) if id == "fn" => {
                    in_function = true;
                    saw_parameters = false;
                }
                // The first group holds parameters. A later empty group
                // is a Rust unit result. Contract predicates are nonempty.
                TokenTree::Group(g) if in_function && g.delimiter() == Delimiter::Parenthesis => {
                    if saw_parameters && !g.stream().is_empty() {
                        return Some(g);
                    }
                    saw_parameters = true;
                }
                TokenTree::Ident(id) if id == "uses" || id == "effects" || id == "bind" => {
                    skip_group = true
                }
                TokenTree::Punct(p) if p.as_char() == ';' => in_function = false,
                TokenTree::Group(g)
                    if g.delimiter() == Delimiter::Brace && in_function && !skip_brace =>
                {
                    in_function = false;
                    return Some(g);
                }
                _ => {}
            }
            None
        })
    }
    fn locate(spx: Group, rust: Group, offset: usize) -> Option<proc_macro2::Span> {
        if spx.delimiter() != rust.delimiter() {
            return None;
        }
        // A synthesized membership group has no authored delimiters.
        // Validate its whole expansion before locating any inner token.
        if rust.span().byte_range().is_empty() {
            return pair_arm(spx.stream(), rust.stream(), offset)?;
        }
        if spx.span_open().byte_range().start == offset {
            return Some(rust.span_open());
        }
        if spx.span_close().byte_range().start == offset {
            return Some(rust.span_close());
        }
        locate_tokens(spx.stream(), rust.stream(), offset)
    }

    // A constructor occupies the entire tail of its block. Verify the
    // generated type, variant and field before pairing payload tokens.
    // The injected type path, field label and braces have no Rust span.
    fn locate_variant(
        ty: proc_macro2::Ident,
        mut generated: impl Iterator<Item = TokenTree>,
        name: proc_macro2::Ident,
        mut authored: impl Iterator<Item = TokenTree>,
        offset: usize,
    ) -> Option<proc_macro2::Span> {
        let (prefix, field) = match (ty.to_string().as_str(), name.to_string().as_str()) {
            ("Option", "None") => ("<Bytes>::", None),
            ("Option", "Some") => ("<Bytes>::", Some("value")),
            ("Result", "Ok") => ("<Bytes, i64>::", Some("value")),
            ("Result", "Err") => ("<Bytes, i64>::", Some("error")),
            _ => return None,
        };
        for part in prefix.parse::<TokenStream>().ok()? {
            if generated.next()?.to_string() != part.to_string() {
                return None;
            }
        }
        let TokenTree::Ident(variant) = generated.next()? else {
            return None;
        };
        let TokenTree::Group(fields) = generated.next()? else {
            return None;
        };
        if variant != name || fields.delimiter() != Delimiter::Brace || generated.next().is_some() {
            return None;
        }
        let mut parts = fields.stream().into_iter();
        if let Some(label) = field {
            let TokenTree::Group(args) = authored.next()? else {
                return None;
            };
            if args.delimiter() != Delimiter::Parenthesis
                || authored.next().is_some()
                || !matches!(parts.next()?, TokenTree::Ident(id) if id == label)
                || !matches!(parts.next()?, TokenTree::Punct(p) if p.as_char() == ':')
            {
                return None;
            }
            if fields.span().byte_range().contains(&offset) {
                return locate_tokens(parts.collect(), args.stream(), offset);
            }
        } else if parts.next().is_some() || authored.next().is_some() {
            return None;
        }
        (variant.span().byte_range().start == offset).then(|| name.span())
    }

    // Validate the entire correspondence before returning a position.
    // None means a mismatch, Some(None) means a valid rewrite with no
    // authored token at this offset (for instance the injected equality).
    fn locate_match(
        first: TokenTree,
        generated: impl Iterator<Item = TokenTree>,
        authored: impl Iterator<Item = TokenTree>,
        offset: usize,
    ) -> Option<Option<proc_macro2::Span>> {
        use crate::declaration::{parse_dispatch, Selector};
        use syn::parse::Parser;
        let (selector, parsed) = parse_dispatch.parse2(authored.collect()).ok()?;
        let mut spx = std::iter::once(first).chain(generated);
        let mut mapped = None;
        let (selector, authored_selector) = match selector {
            Selector::Named(id) => (id.clone(), Some(id)),
            Selector::Computed(expr) => {
                if !matches!(spx.next()?, TokenTree::Ident(id) if id == "let") {
                    return None;
                }
                let TokenTree::Ident(id) = spx.next()? else {
                    return None;
                };
                let name = id.to_string();
                let suffix = name.strip_prefix("spx_match_")?;
                if suffix.is_empty() || !suffix.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                if !matches!(spx.next()?, TokenTree::Punct(p) if p.as_char() == '=') {
                    return None;
                }
                let mut value = TokenStream::new();
                loop {
                    let token = spx.next()?;
                    if matches!(&token, TokenTree::Punct(p) if p.as_char() == ';') {
                        break;
                    }
                    value.extend([token]);
                }
                mapped = pair_arm(value, expr, offset)?;
                (id, None)
            }
        };
        for arm in parsed {
            let fallback = arm.patterns.is_empty() && arm.guard.is_none();
            if !fallback && !matches!(spx.next()?, TokenTree::Ident(id) if id == "if") {
                return None;
            }
            if !arm.patterns.is_empty() {
                let position = if arm.guard.is_some() {
                    let mut group = parentheses(spx.next()?)?.into_iter();
                    let found = pair_patterns(
                        &mut group,
                        &selector,
                        authored_selector.as_ref(),
                        &arm.patterns,
                        offset,
                    )?;
                    if group.next().is_some() {
                        return None;
                    }
                    operator(&mut spx, '&')?;
                    found
                } else {
                    pair_patterns(
                        &mut spx,
                        &selector,
                        authored_selector.as_ref(),
                        &arm.patterns,
                        offset,
                    )?
                };
                mapped = mapped.or(position);
            }
            if let Some(guard) = arm.guard {
                let condition = parentheses(spx.next()?)?;
                mapped = mapped.or(pair_arm(condition, guard, offset)?);
            }
            let TokenTree::Group(group) = spx.next()? else {
                return None;
            };
            if group.delimiter() != Delimiter::Brace {
                return None;
            }
            mapped = mapped.or(pair_arm(group.stream(), arm.body, offset)?);
            if !fallback && !matches!(spx.next()?, TokenTree::Ident(id) if id == "else") {
                return None;
            }
        }
        if spx.next().is_some() {
            return None;
        }
        Some(mapped)
    }

    fn parentheses(token: TokenTree) -> Option<TokenStream> {
        match token {
            TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis => Some(g.stream()),
            _ => None,
        }
    }

    fn operator(tokens: &mut dyn Iterator<Item = TokenTree>, op: char) -> Option<()> {
        for spacing in [proc_macro2::Spacing::Joint, proc_macro2::Spacing::Alone] {
            if !matches!(tokens.next()?, TokenTree::Punct(p) if p.as_char() == op && p.spacing() == spacing)
            {
                return None;
            }
        }
        Some(())
    }

    fn pair_patterns(
        tokens: &mut dyn Iterator<Item = TokenTree>,
        selector: &proc_macro2::Ident,
        authored_selector: Option<&proc_macro2::Ident>,
        patterns: &[crate::declaration::Pattern],
        offset: usize,
    ) -> Option<Option<proc_macro2::Span>> {
        fn comparison(
            tokens: &mut dyn Iterator<Item = TokenTree>,
            first: char,
            equal: bool,
        ) -> Option<()> {
            let spacing = if equal {
                proc_macro2::Spacing::Joint
            } else {
                proc_macro2::Spacing::Alone
            };
            if !matches!(tokens.next()?, TokenTree::Punct(p) if p.as_char() == first && p.spacing() == spacing)
            {
                return None;
            }
            if equal
                && !matches!(tokens.next()?, TokenTree::Punct(p) if p.as_char() == '=' && p.spacing() == proc_macro2::Spacing::Alone)
            {
                return None;
            }
            Some(())
        }
        fn endpoint(
            tokens: &mut dyn Iterator<Item = TokenTree>,
            original: &[TokenTree],
            offset: usize,
        ) -> Option<Option<proc_macro2::Span>> {
            let mut mapped = None;
            for authored in original {
                let token = tokens.next()?;
                if token.to_string() != authored.to_string() {
                    return None;
                }
                if token.span().byte_range().start == offset {
                    mapped = Some(authored.span());
                }
            }
            Some(mapped)
        }
        let mut mapped = None;
        for (index, pattern) in patterns.iter().enumerate() {
            if index != 0 {
                operator(tokens, '|')?;
            }
            for (part, (op, bound)) in pattern.comparisons().enumerate() {
                if part != 0 {
                    operator(tokens, '&')?;
                }
                let TokenTree::Ident(name) = tokens.next()? else {
                    return None;
                };
                if &name != selector {
                    return None;
                }
                if index == 0 && part == 0 && name.span().byte_range().start == offset {
                    mapped = authored_selector.map(|id| id.span());
                }
                match op {
                    "==" => operator(tokens, '=')?,
                    ">=" => comparison(tokens, '>', true)?,
                    "<=" => comparison(tokens, '<', true)?,
                    "<" => comparison(tokens, '<', false)?,
                    _ => return None,
                }
                mapped = mapped.or(endpoint(tokens, bound, offset)?);
            }
        }
        Some(mapped)
    }

    // A computed match emits its selector before the authored binding.
    // Present the selector and conditional together to the existing match
    // checker. Consume exactly one authored statement, even inside an arm.
    fn pair_local(
        mut keyword: TokenTree,
        generated: &mut dyn Iterator<Item = TokenTree>,
        original: TokenTree,
        authored: &mut dyn Iterator<Item = TokenTree>,
        offset: usize,
    ) -> Option<Option<proc_macro2::Span>> {
        fn statement(
            tokens: &mut dyn Iterator<Item = TokenTree>,
        ) -> Option<(TokenStream, TokenTree)> {
            let mut value = TokenStream::new();
            loop {
                let t = tokens.next()?;
                if matches!(&t, TokenTree::Punct(p) if p.as_char() == ';') {
                    return Some((value, t));
                }
                value.extend([t]);
            }
        }

        let name = authored.next()?;
        let eq = authored.next()?;
        let (rhs, end) = statement(authored)?;
        let mut target = generated.next()?;
        let mut value = TokenStream::new();
        if target.to_string() != name.to_string() {
            if !matches!(rhs.clone().into_iter().next(), Some(TokenTree::Ident(id)) if id == "match")
            {
                return None;
            }
            let (selector, semi) = statement(generated)?;
            value.extend([keyword, target]);
            value.extend(selector);
            value.extend([semi]);
            keyword = generated.next()?;
            target = generated.next()?;
        }
        let equal = generated.next()?;
        let (body, semi) = statement(generated)?;
        value.extend(body);
        let mut mapped = pair_arm(value, rhs, offset)?;
        for (generated, authored) in [
            (keyword, original),
            (target, name),
            (equal, eq),
            (semi, end),
        ] {
            if generated.to_string() != authored.to_string() {
                return None;
            }
            if generated.span().byte_range().start == offset {
                mapped = Some(authored.span());
            }
        }
        Some(mapped)
    }

    fn pair_arm(
        spx: TokenStream,
        rust: TokenStream,
        offset: usize,
    ) -> Option<Option<proc_macro2::Span>> {
        let mut generated = spx.into_iter().peekable();
        let mut authored = crate::declaration::lower_methods(rust).ok()?.into_iter();
        let mut mapped = None;
        while let Some(token) = generated.next() {
            if matches!(&token, TokenTree::Ident(id) if id == "let")
                && matches!(generated.peek(), Some(TokenTree::Ident(id)) if id == "_")
            {
                generated.next();
                if !matches!(generated.next()?, TokenTree::Punct(p) if p.as_char() == '=') {
                    return None;
                }
                continue;
            }
            let original = authored.next()?;
            if matches!(&original, TokenTree::Ident(id) if id == "let") {
                let position = pair_local(token, &mut generated, original, &mut authored, offset)?;
                mapped = mapped.or(position);
                continue;
            }
            if matches!(&original, TokenTree::Ident(id) if id == "match") {
                return Some(locate_match(token, generated, authored, offset)?.or(mapped));
            }
            match (&token, &original) {
                (TokenTree::Group(a), TokenTree::Group(b)) if a.delimiter() == b.delimiter() => {
                    let inner = pair_arm(a.stream(), b.stream(), offset)?;
                    if a.span().byte_range().contains(&offset) {
                        mapped = inner.or_else(|| {
                            if a.span_open().byte_range().start == offset {
                                Some(b.span_open())
                            } else if a.span_close().byte_range().start == offset {
                                Some(b.span_close())
                            } else {
                                None
                            }
                        });
                    }
                }
                (TokenTree::Group(_), _) | (_, TokenTree::Group(_)) => return None,
                _ if token.to_string() != original.to_string() => return None,
                _ if token.span().byte_range().start == offset => mapped = Some(original.span()),
                _ => {}
            }
        }
        authored.next().is_none().then_some(mapped)
    }

    fn locate_tokens(
        spx: TokenStream,
        rust: TokenStream,
        offset: usize,
    ) -> Option<proc_macro2::Span> {
        let mut generated = spx.into_iter().peekable();
        let mut authored = crate::declaration::lower_methods(rust).ok()?.into_iter();
        while let Some(token) = generated.next() {
            // Only lowering a unit statement can introduce `let _ =`.
            // No host location exists for this prefix. Resume pairing
            // at the original call, including all of its arguments.
            if matches!(&token, TokenTree::Ident(id) if id == "let")
                && matches!(generated.peek(), Some(TokenTree::Ident(id)) if id == "_")
            {
                generated.next();
                if !matches!(generated.next(), Some(TokenTree::Punct(p)) if p.as_char() == '=') {
                    return None;
                }
                continue;
            }
            let original = authored.next()?;
            if matches!(&original, TokenTree::Ident(id) if id == "let") {
                let position = pair_local(token, &mut generated, original, &mut authored, offset)?;
                if position.is_some() {
                    return position;
                }
                continue;
            }
            if matches!(&original, TokenTree::Ident(id) if id == "match") {
                return locate_match(token, generated, authored, offset)?;
            }
            if let (TokenTree::Ident(ty), TokenTree::Ident(name)) = (&token, &original) {
                if ty == "Option" || ty == "Result" {
                    return locate_variant(ty.clone(), generated, name.clone(), authored, offset);
                }
            }
            if !token.span().byte_range().contains(&offset) {
                continue;
            }
            return match (token, original) {
                (TokenTree::Group(a), TokenTree::Group(b)) => locate(a, b, offset),
                (a, b)
                    if a.span().byte_range().start == offset && a.to_string() == b.to_string() =>
                {
                    Some(b.span())
                }
                _ => None,
            };
        }
        None
    }
    for (spx, rust) in expressions(source.parse().ok()?).zip(expressions(host.clone())) {
        if spx.span().byte_range().contains(&offset) {
            let span = locate(spx, rust, offset)?;
            if span.byte_range().is_empty() {
                return None; // A synthetic comma has no authored position.
            }
            let at = span.start();
            return Some((at.line, at.column + 1));
        }
    }
    None
}

/// Positions are one-based lines and Unicode scalar columns.
pub(super) struct Detail {
    pub(super) code: String,
    pub(super) rust: Option<(usize, usize)>,
    pub(super) semaprax: Option<(usize, usize)>,
}

impl Detail {
    pub(super) fn describe(&self, path: &str) -> String {
        let code = &self.code;
        let hint = format!("{code} (run `semaprax explain {code}`)");
        let Some((line, column)) = self.semaprax else {
            return hint;
        };
        let local = format!("SEMAPRAX {line}:{column}");
        if let Some((row, col)) = self.rust {
            format!("{path}:{row}:{col} ({local}) {hint}")
        } else {
            format!("{local} {hint}")
        }
    }
}

pub(super) fn describe(
    stderr: &[u8],
    path: &str,
    raw_start: Option<(usize, usize)>,
    source: &str,
    host: Option<&TokenStream>,
) -> Option<String> {
    parse(stderr, raw_start, source, host).map(|detail| detail.describe(path))
}

pub(super) fn parse(
    stderr: &[u8],
    raw_start: Option<(usize, usize)>,
    source: &str,
    host: Option<&TokenStream>,
) -> Option<Detail> {
    if stderr.len() > MAX_RECORD {
        return None;
    }
    let record: Value = serde_json::from_slice(stderr).ok()?;
    if record.as_object()?.len() != 3
        || record["schema"] != "semaprax.native-rust-sdk-diagnostic.v1"
        || format!("{record}\n").as_bytes() != stderr
    {
        return None;
    }
    let code = record["code"].as_str()?;
    let tail = code.strip_prefix("SPX-")?;
    if !(4..=8).contains(&tail.len()) || !tail.is_ascii() {
        return None;
    }
    let (area, number) = tail.split_at(tail.len() - 3);
    if !area.bytes().all(|c| c.is_ascii_uppercase()) || !number.bytes().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let span = record.get("span")?;
    let mut detail = Detail {
        code: code.to_owned(),
        rust: None,
        semaprax: None,
    };
    if span.is_null() {
        return Some(detail);
    }
    if span.as_object()?.len() != 2 {
        return None;
    }
    let start = usize::try_from(span["start"].as_u64()?).ok()?;
    let end = usize::try_from(span["end"].as_u64()?).ok()?;
    source.get(start..end)?;
    let prefix = &source[..start];
    let line = prefix.bytes().filter(|&b| b == b'\n').count() + 1;
    let column = prefix.rsplit('\n').next()?.chars().count() + 1;
    detail.semaprax = Some((line, column));
    detail.rust = host
        .and_then(|tokens| expression_location(source, tokens, start))
        .or_else(|| {
            let (first_line, first_column) = raw_start?;
            let row = first_line.checked_add(line - 1)?;
            let col = if line == 1 {
                first_column.checked_add(column - 1)?
            } else {
                column
            };
            Some((row, col))
        });
    Some(detail)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn error(span: Value, code: &str) -> String {
        let value =
            json!({"code": code, "schema":"semaprax.native-rust-sdk-diagnostic.v1", "span":span});
        format!("{value}\n")
    }

    #[test]
    fn match_arm_locations_skip_generated_control_tokens() {
        let host: TokenStream =
            "fn f(tag:i64) -> i64 { match tag { -1 => { let n = 1; n }, 0 => 10, _ => 20, } }"
                .parse()
                .unwrap();
        let source = "fn f(tag:i64) -> i64 { if tag == -1 { let n = 1; n } else if tag == 0 { 10 } else { 20 } }";
        let at = |needle: &str| expression_location(source, &host, source.find(needle).unwrap());
        assert!(at("tag ==").is_some());
        assert!(at("let n").is_some());
        assert!(at("10").is_some());
        assert!(at("20").is_some());
        assert_eq!(at("if tag"), None);
        assert_eq!(at("else"), None);
        let mismatch = source.replace("10", "11");
        assert_eq!(
            expression_location(&mismatch, &host, mismatch.find("20").unwrap()),
            None
        );
    }

    #[test]
    fn match_arm_locations_follow_unit_calls_and_nested_dispatch() {
        let text = "fn f(tag:i64) -> i64 { match tag { 1 => { note(tag); match tag { 2 => missing, _ => tag } }, _ => 99 } }";
        let host = text.parse().unwrap();
        let source = "fn f(tag:i64) -> i64 { if tag == 1 { let _ = note (tag); if tag == 2 { missing } else { tag } } else { 99 } }";
        for needle in ["note", "missing", "99"] {
            assert_eq!(
                expression_location(source, &host, source.find(needle).unwrap()),
                Some((1, text.find(needle).unwrap() + 1)),
                "{needle}"
            );
        }
        assert_eq!(
            expression_location(source, &host, source.find("let _").unwrap()),
            None
        );
    }

    #[test]
    fn computed_match_maps_authored_tokens_and_never_temporary() {
        let text =
            "fn f(tag:i64) -> i64 { match select(tag) + 1 { 1 | -2 if tag > 0 => 10, _ => 20 } }";
        let host: TokenStream = text.parse().unwrap();
        let source = "fn f(tag:i64) -> i64 { let spx_match_0 = select (tag) + 1; if (spx_match_0 == 1 || spx_match_0 == -2) && (tag > 0) { 10 } else { 20 } }";
        for (generated, authored) in [
            ("select", "select"),
            ("tag) +", "tag) +"),
            ("-2", "-2"),
            ("tag > 0", "tag > 0"),
            ("10", "10"),
            ("20", "20"),
        ] {
            assert_eq!(
                expression_location(source, &host, source.find(generated).unwrap()),
                Some((1, text.find(authored).unwrap() + 1)),
                "{generated}"
            );
        }
        for (offset, _) in source.match_indices("spx_match_0") {
            assert_eq!(expression_location(source, &host, offset), None);
        }
        for broken in [
            source.replace("select (tag) + 1", "select (tag) + 2"),
            source.replace("spx_match_0 == -2", "spx_match_1 == -2"),
            source.replace("tag > 0", "tag < 0"),
        ] {
            assert_eq!(
                expression_location(&broken, &host, broken.find("20").unwrap()),
                None
            );
        }
    }

    #[test]
    fn callbacks_and_effect_sets_do_not_shift_the_next_body() {
        let host = r#"semaprax! {
    mod math;
    permit { host.math }
    import rust fn twice(n: i64) -> i64 effects { host.math } failure infallible;
    fn zero() -> i64 { 0 }
    fn choose(n: i64) -> i64 uses { host.math } {
        if n > 0 { twice(n) } else { false }
    }
}"#;
        let decl = crate::declaration::parse(host).unwrap();
        let token = decl.source.find("false").unwrap();
        let locate =
            |start| expression_location(&decl.source, decl.host_tokens.as_ref().unwrap(), start);
        assert_eq!(locate(token), Some((7, 38)));
        for injected in ["math.host", "math.main", "host.math", "InlineHost"] {
            assert_eq!(locate(decl.source.find(injected).unwrap()), None);
        }
    }

    #[test]
    fn contract_positions_skip_signatures_and_capability_sets() {
        let host = r#"semaprax! {
    mod math;
    permit { host.math }
    import rust fn twice(n: i64) -> i64 effects { host.math } failure infallible;
    fn apply(value: i64) -> i64 uses { host.math }
        requires (value > 0)
        requires ((before > 0) && true)
        ensures (result == after)
    { twice(value) + 2 }
    fn next() -> bool { false }
}"#;
        let decl = crate::declaration::parse(host).unwrap();
        let locate = |needle: &str| {
            let start = decl.source.find(needle).unwrap();
            expression_location(&decl.source, decl.host_tokens.as_ref().unwrap(), start)
        };
        assert_eq!(locate("value: i64"), None);
        assert_eq!(locate("host.math"), None);
        assert_eq!(locate("before"), Some((7, 20)));
        assert_eq!(locate("after"), Some((8, 28)));
        assert_eq!(locate("twice ("), Some((9, 7)));
        assert_eq!(locate("false"), Some((10, 25)));
    }

    #[test]
    fn initializer_and_tail_locations_survive_statement_spacing() {
        let host = r#"semaprax! {
    mod math;
    fn apply(x: i64) -> i64 requires (x > 0) {
        let first = twice(x);
        let next = first + missing;
        if next > 0 { next } else { fallback }
    }
}"#;
        let decl = crate::declaration::parse(host).unwrap();
        for (needle, location) in [
            ("twice", (4, 21)),
            ("missing", (5, 28)),
            ("fallback", (6, 37)),
        ] {
            let start = decl.source.find(needle).unwrap();
            assert_eq!(
                expression_location(&decl.source, decl.host_tokens.as_ref().unwrap(), start),
                Some(location),
                "{needle}"
            );
        }
    }

    #[test]
    fn unit_callbacks_preserve_contract_argument_and_tail_locations() {
        let host = r#"semaprax! {
    mod math;
    permit { host.events }
    import rust fn record(x: i64) -> () effects { host.events } failure infallible;
    fn apply(value: i64) -> i64 uses { host.events } requires (check) {
        record(first);
        let y = value + delta;
        record(y + missing);
        answer
    }
}"#;
        let decl = crate::declaration::parse(host).unwrap();
        let locate = |needle| {
            let at = decl.source.find(needle).unwrap();
            expression_location(&decl.source, decl.host_tokens.as_ref().unwrap(), at)
        };
        assert_eq!(locate("check"), Some((5, 64)));
        assert_eq!(locate("let _"), None);
        assert_eq!(locate("first"), Some((6, 16)));
        assert_eq!(locate("delta"), Some((7, 25)));
        assert_eq!(locate("missing"), Some((8, 20)));
        assert_eq!(locate("answer"), Some((9, 9)));
    }

    #[test]
    fn variant_payloads_pair_only_authored_tokens_in_the_selected_arm() {
        let host = r#"semaprax! {
    mod packet;
    owned;
    fn read(ok: bool, input: &[u8]) -> Option<Vec<u8>> {
        if ok { Some(bytes_copy(input)) } else { None }
    }
    fn check(ok: bool, x: &[u8]) -> Result<Vec<u8>, i64> {
        if ok { Ok(bytes_copy(x)) } else { Err(why(missing)) }
    }
}"#;
        let decl = crate::declaration::parse(host).unwrap();
        let locate = |needle: &str| {
            let offset = decl.source.find(needle).unwrap();
            expression_location(&decl.source, decl.host_tokens.as_ref().unwrap(), offset)
        };
        for needle in [
            "Option<Bytes>::",
            "Result<Bytes, i64>::",
            "value:",
            "error:",
            "{ value:",
            "{ error:",
        ] {
            assert_eq!(locate(needle), None, "{needle}");
        }
        for (needle, line, col) in [
            ("Some", 5, 17),
            ("None", 5, 50),
            ("bytes_copy", 5, 22),
            ("Ok", 8, 17),
            ("Err", 8, 44),
            ("why", 8, 48),
            ("missing", 8, 52),
        ] {
            assert_eq!(locate(needle), Some((line, col)), "{needle}");
        }
    }

    #[test]
    fn report_scalar_columns_in_both_files() {
        let source = "雪x\r\nαy";
        for (start, pos) in [(3, "8:15 (SEMAPRAX 1:2)"), (8, "9:2 (SEMAPRAX 2:2)")] {
            let bytes = error(json!({"start":start,"end":start+1}), "SPX-T203");
            let msg =
                describe(bytes.as_bytes(), "src/main.rs", Some((8, 14)), source, None).unwrap();
            assert!(
                msg.starts_with(&format!("src/main.rs:{pos} SPX-T203 ")),
                "{msg}"
            );
            let cooked = describe(bytes.as_bytes(), "src/main.rs", None, source, None).unwrap();
            assert!(cooked.starts_with("SEMAPRAX ") && !cooked.contains("main.rs"));
        }
        let bytes = error(Value::Null, "SPX-B107");
        assert_eq!(
            describe(bytes.as_bytes(), "x", Some((8, 1)), source, None).unwrap(),
            "SPX-B107 (run `semaprax explain SPX-B107`)"
        );
    }

    #[test]
    fn typed_details_accept_only_one_canonical_diagnostic() {
        let source = "雪x\r\nαy";
        let decode = |bytes: &[u8]| parse(bytes, Some((8, 14)), source, None);
        for (start, rust, local) in [(3, (8, 15), (1, 2)), (8, (9, 2), (2, 2))] {
            let record = error(json!({"start":start,"end":start+1}), "SPX-T203");
            let detail = decode(record.as_bytes()).unwrap();
            assert_eq!(detail.code, "SPX-T203");
            assert_eq!(detail.rust, Some(rust));
            assert_eq!(detail.semaprax, Some(local));
        }
        let record = error(Value::Null, "SPX-B107");
        let detail = decode(record.as_bytes()).unwrap();
        assert_eq!((detail.rust, detail.semaprax), (None, None));
        assert!(decode(b"\xff").is_none());
        assert!(decode(record.trim_end().as_bytes()).is_none());
        assert!(decode(format!("{record}{record}").as_bytes()).is_none());
        assert!(decode(format!("stdout\n{record}").as_bytes()).is_none());
        assert!(decode(format!("{record}stderr\n").as_bytes()).is_none());
    }

    #[test]
    fn never_relay_arbitrary_builder_output_or_broken_ranges() {
        for bytes in [
            "cargo:warning=anything".to_string(),
            error(Value::Null, "SPX-P106\ncargo:error=bad"),
            error(json!({"start":2,"end":3}), "SPX-P106"),
            error(json!({"start":3,"end":0}), "SPX-P106"),
            error(json!({"start":0,"end":4}), "SPX-P106"),
            error(Value::Null, "SPX-P106").replace("{", "{\"code\":\"SPX-P105\","),
        ] {
            assert_eq!(describe(bytes.as_bytes(), "x", None, "雪", None), None);
        }
    }
}
