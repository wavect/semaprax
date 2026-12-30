//! Translate a scalar tail match into the SDK's checked conditional subset.
use super::{function_body, permitted, plain, BODY};
use proc_macro2::{TokenStream, TokenTree};
use std::fmt::Write as _;
use syn::{
    braced,
    parse::{ParseStream, Parser},
    Ident, LitBool, LitInt, Token,
};

// Keep the original tokens for the editor. Both the lowering and diagnostic
// mapper consume this parser, including the boundary between guards and arms.
pub(crate) struct Arm {
    pub(crate) patterns: Vec<Vec<TokenTree>>,
    pub(crate) guard: Option<TokenStream>,
    pub(crate) body: TokenStream,
    block: bool,
}

fn spelling(tokens: &[TokenTree]) -> String {
    tokens.iter().map(ToString::to_string).collect()
}

fn pattern(input: ParseStream<'_>, boolean: &mut Option<bool>) -> syn::Result<Vec<TokenTree>> {
    let is_bool = input.peek(LitBool);
    if *boolean.get_or_insert(is_bool) != is_bool {
        return Err(input.error(BODY));
    }
    if is_bool {
        return Ok(vec![input.parse()?]);
    }
    let mut tokens = Vec::new();
    if input.peek(Token![-]) {
        tokens.push(input.parse()?);
    }
    if !input.peek(LitInt) {
        return Err(input.error(BODY));
    }
    tokens.push(input.parse()?);
    // Compare the signed spelling too, so aliases cannot hide duplicate
    // cases. Parsing the magnitude alone would reject the minimum i64.
    let literal = spelling(&tokens);
    if !literal
        .parse::<i64>()
        .is_ok_and(|n| n.to_string() == literal)
    {
        return Err(input.error(BODY));
    }
    Ok(tokens)
}

fn guard(input: ParseStream<'_>) -> syn::Result<Option<TokenStream>> {
    if !input.peek(Token![if]) {
        return Ok(None);
    }
    input.parse::<Token![if]>()?;
    let mut test = TokenStream::new();
    while !input.is_empty() && !input.peek(Token![=>]) {
        if input.peek(Token![,]) {
            return Err(input.error(BODY));
        }
        test.extend([input.parse::<TokenTree>()?]);
    }
    if test.is_empty()
        || matches!(test.clone().into_iter().next(), Some(TokenTree::Group(g)) if g.stream().is_empty())
        || !permitted(test.clone())
    {
        return Err(input.error(BODY));
    }
    Ok(Some(test))
}

pub(crate) fn parse_arms(input: ParseStream<'_>) -> syn::Result<Vec<Arm>> {
    let mut arms = Vec::new();
    let mut covered = Vec::new();
    let mut boolean = None;
    let mut count = 0;
    loop {
        let mut patterns = Vec::new();
        let mut names = Vec::new();
        if input.peek(Token![_]) {
            input.parse::<Token![_]>()?;
        } else {
            loop {
                count += 1;
                if count > 32 {
                    return Err(input.error(BODY));
                }
                let tokens = pattern(input, &mut boolean)?;
                let name = spelling(&tokens);
                if names.contains(&name) || covered.contains(&name) {
                    return Err(input.error(BODY));
                }
                names.push(name);
                patterns.push(tokens);
                if !input.peek(Token![|]) {
                    break;
                }
                input.parse::<Token![|]>()?;
            }
        }
        let guard = guard(input)?;
        let fallback = patterns.is_empty() && guard.is_none();
        if guard.is_none() {
            covered.extend(names);
        } else if patterns.is_empty() {
            count += 1;
            if count > 32 {
                return Err(input.error(BODY));
            }
        }

        input.parse::<Token![=>]>()?;
        let block = input.peek(syn::token::Brace);
        let body = if block {
            let group;
            braced!(group in input);
            group.parse::<TokenStream>()?
        } else {
            let mut value = TokenStream::new();
            while !input.is_empty() && !input.peek(Token![,]) {
                value.extend([input.parse::<TokenTree>()?]);
            }
            if !permitted(value.clone()) {
                return Err(input.error(BODY));
            }
            value
        };
        if body.is_empty() {
            return Err(input.error(BODY));
        }
        arms.push(Arm {
            patterns,
            guard,
            body,
            block,
        });
        if fallback {
            input.parse::<Option<Token![,]>>()?;
            // At least one literal must type-check the named selector.
            if boolean.is_none() || !input.is_empty() {
                return Err(input.error(BODY));
            }
            return Ok(arms);
        }
        input.parse::<Token![,]>()?;
    }
}

pub(super) fn lower(input: ParseStream<'_>, units: &[String], result: &str) -> syn::Result<String> {
    input.parse::<Token![match]>()?;
    // Only an immutable name can be repeated safely. A callback or other
    // calculation must appear in an explicit let before the match.
    let selector = input.parse::<Ident>()?;
    if !plain(&selector.to_string()) || !matches!(result, "i64" | "bool") {
        return Err(input.error(BODY));
    }
    let cases;
    braced!(cases in input);
    if !input.is_empty() {
        return Err(input.error(BODY));
    }
    let mut out = String::new();
    for arm in parse_arms(&cases)? {
        let tests = arm
            .patterns
            .iter()
            .map(|lit| format!("{selector} == {}", spelling(lit)))
            .collect::<Vec<_>>()
            .join(" || ");
        let value = if arm.block {
            (|body: ParseStream<'_>| function_body(body, units, result)).parse2(arm.body)?
        } else {
            arm.body.to_string()
        };
        // Group the whole disjunction before the lazy guard. Duplicating
        // a guard per alternative would also duplicate callback sites.
        let condition = match (tests.is_empty(), arm.guard) {
            (false, Some(test)) => format!("({tests}) && ({test})"),
            (true, Some(test)) => format!("({test})"),
            (false, None) => tests,
            (true, None) => {
                write!(out, "{{ {value} }}").unwrap();
                break;
            }
        };
        write!(out, "if {condition} {{ {value} }} else ").unwrap();
    }
    Ok(out)
}
