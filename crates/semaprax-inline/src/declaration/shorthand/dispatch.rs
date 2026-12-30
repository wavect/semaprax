//! Translate a scalar tail match into the SDK's checked conditional subset.
use super::{function_body, permitted, plain, BODY};
use proc_macro2::{TokenStream, TokenTree};
use std::fmt::Write as _;
use syn::{braced, parse::ParseStream, Ident, LitBool, LitInt, Token};

fn pattern(input: ParseStream<'_>) -> syn::Result<String> {
    if input.peek(LitBool) {
        return Ok(input.parse::<LitBool>()?.value.to_string());
    }
    let sign = if input.parse::<Option<Token![-]>>()?.is_some() {
        "-"
    } else {
        ""
    };
    let literal = format!("{sign}{}", input.parse::<LitInt>()?);
    // Compare the signed spelling too, so aliases cannot hide duplicate
    // cases. Parsing the magnitude alone would reject the minimum i64.
    if !literal
        .parse::<i64>()
        .is_ok_and(|n| n.to_string() == literal)
    {
        return Err(input.error(BODY));
    }
    Ok(literal)
}

fn arm(input: ParseStream<'_>, units: &[String], result: &str) -> syn::Result<String> {
    input.parse::<Token![=>]>()?;
    if input.peek(syn::token::Brace) {
        let block;
        braced!(block in input);
        return function_body(&block, units, result);
    }
    let mut value = TokenStream::new();
    while !input.is_empty() && !input.peek(Token![,]) {
        value.extend([input.parse::<TokenTree>()?]);
    }
    if value.is_empty() || !permitted(value.clone()) {
        return Err(input.error(BODY));
    }
    Ok(value.to_string())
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
    let mut seen = Vec::new();
    let mut boolean = None;
    let mut out = String::new();
    while !cases.peek(Token![_]) {
        let is_bool = cases.peek(LitBool);
        if seen.len() == 32 || *boolean.get_or_insert(is_bool) != is_bool {
            return Err(cases.error(BODY));
        }
        let literal = pattern(&cases)?;
        if seen.contains(&literal) {
            return Err(cases.error(BODY));
        }
        let body = arm(&cases, units, result)?;
        cases.parse::<Token![,]>()?;
        write!(out, "if {selector} == {literal} {{ {body} }} else ").unwrap();
        seen.push(literal);
    }
    cases.parse::<Token![_]>()?;
    let fallback = arm(&cases, units, result)?;
    cases.parse::<Option<Token![,]>>()?;
    if seen.is_empty() || !cases.is_empty() || !input.is_empty() {
        return Err(cases.error(BODY));
    }
    write!(out, "{{ {fallback} }}").unwrap();
    Ok(out)
}
