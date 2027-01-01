//! Bounded rewriting for scalar methods, membership and match operands.
use super::BODY;
use proc_macro2::{Delimiter, Group, Ident, Punct, Spacing, TokenStream, TokenTree};

pub(super) fn checked(tokens: TokenStream) -> syn::Result<TokenStream> {
    let value = lower(tokens)?;
    if value.is_empty() || !super::permitted(value.clone()) {
        return Err(syn::Error::new(proc_macro2::Span::call_site(), BODY));
    }
    Ok(value)
}

pub(crate) fn lower(tokens: TokenStream) -> syn::Result<TokenStream> {
    fn needs_lowering(tokens: TokenStream) -> bool {
        tokens.into_iter().any(|token| match token {
            TokenTree::Punct(p) => p.as_char() == '.',
            TokenTree::Ident(id) => id == "matches" || id == "match",
            TokenTree::Group(g) => needs_lowering(g.stream()),
            _ => false,
        })
    }
    if !needs_lowering(tokens.clone()) {
        return Ok(tokens);
    }
    fn walk(tokens: TokenStream, depth: usize) -> syn::Result<TokenStream> {
        if depth > 64 {
            return Err(syn::Error::new(proc_macro2::Span::call_site(), BODY));
        }
        let mut input = tokens.into_iter().peekable();
        let mut output: Vec<TokenTree> = Vec::new();
        let mut chain = 0usize;
        while let Some(token) = input.next() {
            if let TokenTree::Punct(dot) = &token {
                if dot.as_char() == '!'
                    && matches!(output.last(), Some(TokenTree::Ident(id)) if id == "matches")
                    && matches!(input.peek(), Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis)
                {
                    output.pop();
                    let Some(TokenTree::Group(group)) = input.next() else {
                        unreachable!()
                    };
                    // Lower nested expressions first, under the same depth
                    // limit. No Rust macro is resolved or invoked.
                    let args = walk(group.stream(), depth + 1)?;
                    output.push(TokenTree::Group(super::dispatch::membership(args)?));
                    chain = 0;
                    continue;
                }
                if dot.as_char() == '.' {
                    // Match patterns also occur in diagnostic input. Keep
                    // range punctuation intact for the dispatch parser.
                    if matches!(input.peek(), Some(TokenTree::Punct(next)) if next.as_char() == '.')
                    {
                        output.push(token);
                        output.push(input.next().unwrap());
                        chain = 0;
                        continue;
                    }
                    let method = match input.next() {
                        Some(TokenTree::Ident(id)) => id,
                        _ => return Err(syn::Error::new(dot.span(), BODY)),
                    };
                    let (name, arity) = match method.to_string().as_str() {
                        "min" => ("i64_min", 1),
                        "max" => ("i64_max", 1),
                        "abs" => ("i64_abs", 0),
                        _ => return Err(syn::Error::new(method.span(), BODY)),
                    };
                    let args = match input.next() {
                        Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis => g,
                        _ => return Err(syn::Error::new(method.span(), BODY)),
                    };
                    let mut parts = args.stream().into_iter().peekable();
                    let mut argument = TokenStream::new();
                    let mut comma = false;
                    while let Some(part) = parts.next() {
                        if matches!(&part, TokenTree::Punct(p) if p.as_char() == ',') {
                            if comma || parts.peek().is_some() {
                                return Err(syn::Error::new(args.span(), BODY));
                            }
                            comma = true;
                        } else {
                            argument.extend([part]);
                        }
                    }
                    if (arity == 0 && (!argument.is_empty() || comma))
                        || (arity == 1 && argument.is_empty())
                    {
                        return Err(syn::Error::new(args.span(), BODY));
                    }
                    let last = output
                        .pop()
                        .ok_or_else(|| syn::Error::new(dot.span(), BODY))?;
                    let mut receiver = TokenStream::new();
                    match &last {
                        TokenTree::Ident(_) | TokenTree::Literal(_) => receiver.extend([last]),
                        TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis => {
                            // Preserve a direct function call as a single receiver.
                            if matches!(output.last(), Some(TokenTree::Ident(id)) if super::plain(&id.to_string()) && id != "if" && id != "else")
                            {
                                receiver.extend([output.pop().unwrap()]);
                            }
                            receiver.extend([last]);
                        }
                        _ => return Err(syn::Error::new(dot.span(), BODY)),
                    }
                    chain += 1;
                    if depth + chain > 64 {
                        return Err(syn::Error::new(dot.span(), BODY));
                    }
                    if arity == 1 {
                        receiver.extend([TokenTree::Punct(Punct::new(',', Spacing::Alone))]);
                        receiver.extend(walk(argument, depth + 1)?);
                    }
                    let mut group = Group::new(Delimiter::Parenthesis, receiver);
                    group.set_span(args.span());
                    output.push(TokenTree::Ident(Ident::new(name, method.span())));
                    output.push(TokenTree::Group(group));
                    continue;
                }
            }
            chain = 0;
            output.push(match token {
                TokenTree::Group(group) => {
                    let inner = walk(group.stream(), depth + 1)?;
                    if group.delimiter() == Delimiter::Parenthesis
                        && matches!(inner.clone().into_iter().next(), Some(TokenTree::Ident(id)) if id == "match")
                    {
                        use syn::parse::Parser;
                        // Parse from the inside out. The synthetic delimiters
                        // make diagnostics validate the entire replacement.
                        TokenTree::Group(super::dispatch::operand.parse2(inner)?)
                    } else {
                        let mut rewritten = Group::new(group.delimiter(), inner);
                        rewritten.set_span(group.span());
                        TokenTree::Group(rewritten)
                    }
                }
                other => other,
            });
        }
        Ok(output.into_iter().collect())
    }
    let output = walk(tokens, 0)?;
    super::super::budget(output.clone(), 0, 0, &mut 65_536)
        .map_err(|message| syn::Error::new(proc_macro2::Span::call_site(), message))?;
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::super::super::{parse, BODY};
    #[test]
    fn scalar_extrema_methods_lower_like_explicit_calls_and_replay() {
        let method = "semaprax! { mod math; fn f(x: i64, y: i64) -> i64 requires (x.min(y) <= y) ensures (result == (x.max(y)).abs()) { (x.max(y)).abs() } }";
        let explicit = "semaprax! { mod math; fn f(x: i64, y: i64) -> i64 requires (i64_min(x, y) <= y) ensures (result == i64_abs((i64_max(x, y)))) { i64_abs((i64_max(x, y))) } }";
        let actual = parse(method).unwrap();
        let expected = parse(explicit).unwrap();
        assert_eq!(actual.source, expected.source);
        let replay = parse(&format!("semaprax! {{ {} }}", actual.pattern)).unwrap();
        assert_eq!(replay.pattern, actual.pattern);
        assert_eq!(replay.source, actual.source);
        assert_ne!(actual.pattern, expected.pattern);

        let host = "semaprax! { mod math; fn f(x: i64, y: i64) -> i64 { 5 + pick(x).min(y).max((x + y).abs()) } }";
        let decl = parse(host).unwrap();
        let compact: String = decl.source.split_whitespace().collect();
        assert!(
            compact.contains("5+i64_max(i64_min(pick(x),y),i64_abs((x+y)))"),
            "{compact}"
        );
        assert_eq!(compact.matches("pick(x)").count(), 1);
        assert_eq!(compact.matches("x+y").count(), 1);
        let unary = parse("semaprax! { mod m; fn f(x: i64) -> i64 { -x.abs() } }").unwrap();
        assert!(unary
            .source
            .split_whitespace()
            .collect::<String>()
            .contains("-i64_abs(x)"));
    }

    #[test]
    fn scalar_extrema_methods_reject_unsupported_shapes_and_long_chains() {
        for body in [
            "x.min()",
            "x.min(y, y)",
            "x.max()",
            "x.max(y, y)",
            "x.abs(y)",
            "x.abs(,)",
            "x.other(y)",
            "x.min",
            "x.0",
            "x.min::<i64>(y)",
            "x.min!(y)",
            ".min(x)",
        ] {
            let host = format!("semaprax! {{ mod m; fn f(x: i64, y: i64) -> i64 {{ {body} }} }}");
            assert_eq!(parse(&host).err().as_deref(), Some(BODY), "{body}");
        }
        let chain = format!("x{}", ".abs()".repeat(65));
        let host = format!("semaprax! {{ mod m; fn f(x: i64) -> i64 {{ {chain} }} }}");
        assert!(parse(&host).is_err());
    }

    #[test]
    fn scalar_extrema_methods_work_in_dispatch_guards_and_selectors() {
        let host = "semaprax! { mod m; fn f(x: i64, y: i64) -> i64 { match x.min(y) { 0 if x.abs() > 0 => y.max(x), _ => 0 } } }";
        let decl = parse(host).unwrap();
        let text: String = decl.source.split_whitespace().collect();
        assert!(text.contains("letspx_match_0=i64_min(x,y);"), "{text}");
        assert!(
            text.contains("i64_abs(x)>0") && text.contains("i64_max(y,x)"),
            "{text}"
        );
    }
}
