//! Translate a scalar match into the SDK's checked conditional subset.
use super::{block, methods, plain, BODY};
use proc_macro2::{Delimiter, Group, Punct, Spacing, Span, TokenStream, TokenTree};
use std::fmt::Write as _;
use syn::{
    braced, parenthesized,
    parse::{ParseStream, Parser},
    Ident, LitBool, LitInt, Token,
};

// Keep the original tokens for the editor. Both the lowering and diagnostic
// mapper consume this parser, including the boundary between guards and arms.
pub(crate) struct Arm {
    pub(crate) patterns: Vec<Pattern>,
    pub(crate) guard: Option<TokenStream>,
    pub(crate) body: TokenStream,
    block: bool,
}

fn spelling(tokens: &[TokenTree]) -> String {
    tokens.iter().map(ToString::to_string).collect()
}

// Keep each comparison next to its authored endpoint. The location mapper
// consumes the same sequence as the renderer, including one-sided ranges.
type Comparison = (&'static str, Vec<TokenTree>);

pub(crate) struct Pattern {
    first: Comparison,
    second: Option<Comparison>,
    // Closed interval for duplicate detection only.
    bounds: (i64, i64),
}

impl Pattern {
    fn single(op: &'static str, endpoint: Vec<TokenTree>, low: i64, high: i64) -> Self {
        Self {
            first: (op, endpoint),
            second: None,
            bounds: (low, high),
        }
    }

    pub(crate) fn comparisons(&self) -> impl Iterator<Item = (&'static str, &[TokenTree])> {
        std::iter::once(&self.first)
            .chain(&self.second)
            .map(|(op, endpoint)| (*op, endpoint.as_slice()))
    }

    fn condition(&self, selector: &str) -> String {
        self.comparisons()
            .map(|(op, endpoint)| format!("{selector} {op} {}", spelling(endpoint)))
            .collect::<Vec<_>>()
            .join(" && ")
    }
}

fn integer(input: ParseStream<'_>) -> syn::Result<(Vec<TokenTree>, i64)> {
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
    let n = literal.parse::<i64>().map_err(|_| input.error(BODY))?;
    if n.to_string() != literal {
        return Err(input.error(BODY));
    }
    Ok((tokens, n))
}

fn pattern(input: ParseStream<'_>, boolean: &mut Option<bool>) -> syn::Result<Pattern> {
    let is_bool = input.peek(LitBool);
    if *boolean.get_or_insert(is_bool) != is_bool {
        return Err(input.error(BODY));
    }
    if is_bool {
        // Boolean and integer cases never mix, so each boolean occupies
        // a distinct singleton in the same overlap check.
        let n = i64::from(input.fork().parse::<LitBool>()?.value);
        return Ok(Pattern::single("==", vec![input.parse()?], n, n));
    }
    let lower = if input.peek(Token![..]) {
        None
    } else {
        let (start, low) = integer(input)?;
        if !input.peek(Token![..]) {
            return Ok(Pattern::single("==", start, low, low));
        }
        Some((start, low))
    };
    let inclusive = input.peek(Token![..=]);
    if inclusive {
        input.parse::<Token![..=]>()?;
    } else {
        input.parse::<Token![..]>()?;
        if input.is_empty()
            || input.peek(Token![,])
            || input.peek(Token![|])
            || input.peek(Token![if])
            || input.peek(Token![=>])
        {
            let (start, low) = lower.ok_or_else(|| input.error(BODY))?;
            return Ok(Pattern::single(">=", start, low, i64::MAX));
        }
    }
    let (end, high) = integer(input)?;
    let (op, last) = if inclusive {
        ("<=", high)
    } else {
        ("<", high.checked_sub(1).ok_or_else(|| input.error(BODY))?)
    };
    let Some((start, low)) = lower else {
        return Ok(Pattern::single(op, end, i64::MIN, last));
    };
    if last < low {
        return Err(input.error(BODY));
    }
    Ok(Pattern {
        first: (">=", start),
        second: Some((op, end)),
        bounds: (low, last),
    })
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
    {
        return Err(input.error(BODY));
    }
    Ok(Some(methods::checked(test)?))
}

// A membership test and a match arm share one closed pattern language.
fn alternatives(
    input: ParseStream<'_>,
    boolean: &mut Option<bool>,
    count: &mut usize,
    covered: &[(i64, i64)],
) -> syn::Result<Vec<Pattern>> {
    let mut patterns: Vec<Pattern> = Vec::new();
    loop {
        *count += 1;
        if *count > 32 {
            return Err(input.error(BODY));
        }
        let case = pattern(input, boolean)?;
        let (low, high) = case.bounds;
        if patterns
            .iter()
            .map(|p| p.bounds)
            .chain(covered.iter().copied())
            .any(|(first, last)| low <= last && first <= high)
        {
            return Err(input.error(BODY));
        }
        patterns.push(case);
        if !input.peek(Token![|]) {
            return Ok(patterns);
        }
        input.parse::<Token![|]>()?;
    }
}

// Parsing operator strings would invent a location in a different file.
fn operator(value: &str) -> impl Iterator<Item = TokenTree> + '_ {
    value.char_indices().map(|(index, ch)| {
        let spacing = if index + 1 == value.len() {
            Spacing::Alone
        } else {
            Spacing::Joint
        };
        TokenTree::Punct(Punct::new(ch, spacing))
    })
}

// Keep the span of each original token only once. The repeated reads
// are always of a plain name, never a selector that can execute code.
fn comparisons(name: &mut Ident, cases: &[Pattern]) -> TokenStream {
    let mut tests = TokenStream::new();
    for (i, case) in cases.iter().enumerate() {
        if i > 0 {
            tests.extend(operator("||"));
        }
        for (j, (op, endpoint)) in case.comparisons().enumerate() {
            if j > 0 {
                tests.extend(operator("&&"));
            }
            tests.extend([TokenTree::Ident(name.clone())]);
            name.set_span(Span::call_site());
            tests.extend(operator(op));
            tests.extend(endpoint.iter().cloned());
        }
    }
    tests
}

// An operand has no statement position to bind a computed selector.
// Keep it grouped, including when a method or a lazy operation follows it.
pub(super) fn operand(input: ParseStream<'_>) -> syn::Result<Group> {
    input.parse::<Token![match]>()?;
    let (selector, arms) = parse_dispatch(input)?;
    let Selector::Named(mut name) = selector else {
        return Err(input.error(BODY));
    };
    let keyword = |word| TokenTree::Ident(Ident::new(word, Span::call_site()));
    let group = |tokens| TokenTree::Group(Group::new(Delimiter::Parenthesis, tokens));
    let mut out = TokenStream::new();
    for arm in arms {
        if arm.block {
            return Err(input.error(BODY));
        }
        let fallback = arm.patterns.is_empty() && arm.guard.is_none();
        if !fallback {
            out.extend([keyword("if")]);
            let tests = comparisons(&mut name, &arm.patterns);
            if let Some(guard) = arm.guard {
                if !tests.is_empty() {
                    out.extend([group(tests)]);
                    out.extend(operator("&&"));
                }
                out.extend([group(guard)]);
            } else {
                out.extend(tests);
            }
        }
        out.extend([TokenTree::Group(Group::new(Delimiter::Brace, arm.body))]);
        if !fallback {
            out.extend([keyword("else")]);
        }
    }
    Ok(Group::new(Delimiter::Parenthesis, out))
}

// A row denotes the product of its fields. Two rows intersect exactly
// when all corresponding fields intersect. An empty field represents _.
// Compare interval lists directly instead of expanding a Cartesian product.
fn intersect(left: &[Pattern], right: &[Pattern]) -> bool {
    left.is_empty()
        || right.is_empty()
        || left.iter().any(|a| {
            right
                .iter()
                .any(|b| a.bounds.0 <= b.bounds.1 && b.bounds.0 <= a.bounds.1)
        })
}

fn tuple_membership(input: ParseStream<'_>) -> syn::Result<TokenStream> {
    let selectors;
    parenthesized!(selectors in input);
    let mut names = Vec::new();
    while !selectors.is_empty() {
        let name = selectors.parse::<Ident>()?;
        if names.len() == 8 || !plain(&name.to_string()) || names.contains(&name) {
            return Err(selectors.error(BODY));
        }
        names.push(name);
        if !selectors.is_empty() {
            selectors.parse::<Token![,]>()?;
        }
    }
    if names.len() < 2 {
        return Err(input.error(BODY));
    }
    input.parse::<Token![,]>()?;
    let mut kinds = vec![None; names.len()];
    let mut count = 0;
    let mut rows: Vec<Vec<Vec<Pattern>>> = Vec::new();
    loop {
        let fields;
        parenthesized!(fields in input);
        let mut row = Vec::new();
        for kind in &mut kinds {
            if !row.is_empty() {
                fields.parse::<Token![,]>()?;
            }
            if fields.peek(Token![_]) {
                fields.parse::<Token![_]>()?;
                count += 1;
                if count > 32 {
                    return Err(fields.error(BODY));
                }
                row.push(Vec::new());
            } else {
                row.push(alternatives(&fields, kind, &mut count, &[])?);
            }
        }
        if !fields.is_empty() {
            fields.parse::<Token![,]>()?;
        }
        if !fields.is_empty()
            || rows
                .iter()
                .any(|prior| prior.iter().zip(&row).all(|(a, b)| intersect(a, b)))
        {
            return Err(input.error(BODY));
        }
        rows.push(row);
        if !input.peek(Token![|]) {
            break;
        }
        input.parse::<Token![|]>()?;
    }
    // A selector hidden behind wildcards in every row would disappear
    // before name resolution. Keep every authored input visible to the SDK.
    if kinds.iter().any(Option::is_none) {
        return Err(input.error(BODY));
    }

    let mut tests = TokenStream::new();
    for row in rows {
        if !tests.is_empty() {
            tests.extend(operator("||"));
        }
        let mut first = true;
        for (name, cases) in names.iter_mut().zip(row) {
            if cases.is_empty() {
                continue;
            }
            if !first {
                tests.extend(operator("&&"));
            }
            first = false;
            let field = comparisons(name, &cases);
            if cases.len() > 1 {
                tests.extend([TokenTree::Group(Group::new(Delimiter::Parenthesis, field))]);
            } else {
                tests.extend(field);
            }
        }
    }
    Ok(tests)
}

pub(super) fn membership(tokens: TokenStream) -> syn::Result<Group> {
    fn parse(input: ParseStream<'_>) -> syn::Result<Group> {
        let tests = if input.peek(syn::token::Paren) {
            tuple_membership(input)?
        } else {
            let mut name = input.parse::<Ident>()?;
            if !plain(&name.to_string()) {
                return Err(input.error(BODY));
            }
            input.parse::<Token![,]>()?;
            let cases = alternatives(input, &mut None, &mut 0, &[])?;
            comparisons(&mut name, &cases)
        };
        let group = |stream| Group::new(Delimiter::Parenthesis, stream);
        let tests = group(tests);
        if let Some(condition) = guard(input)? {
            let mut joined = TokenStream::from(TokenTree::Group(tests));
            joined.extend(operator("&&"));
            joined.extend([TokenTree::Group(group(condition))]);
            Ok(group(joined))
        } else {
            Ok(tests)
        }
    }

    // Rust accepts one trailing comma, including after a guard.
    let mut parts: Vec<_> = tokens.into_iter().collect();
    if matches!(parts.last(), Some(TokenTree::Punct(p)) if p.as_char() == ',') {
        parts.pop();
    }
    parse.parse2(parts.into_iter().collect())
}

fn parse_arms(input: ParseStream<'_>) -> syn::Result<Vec<Arm>> {
    let mut arms = Vec::new();
    let mut covered = Vec::new();
    let mut boolean = None;
    let mut count = 0;
    loop {
        let patterns = if input.peek(Token![_]) {
            input.parse::<Token![_]>()?;
            Vec::new()
        } else {
            alternatives(input, &mut boolean, &mut count, &covered)?
        };
        let guard = guard(input)?;
        let fallback = patterns.is_empty() && guard.is_none();
        if guard.is_none() {
            covered.extend(patterns.iter().map(|case| case.bounds));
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
            methods::checked(value)?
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

// Reserve even unused parameters and identifiers in guards and nested arms.
// Keep the original cursor until the first computed match, so ordinary
// declarations never have to scan their identifiers a second time.
pub(super) struct Scope<'a> {
    pub(super) units: &'a [String],
    original: Option<syn::buffer::Cursor<'a>>,
    reserved: std::collections::BTreeSet<usize>,
    next: usize,
}

impl<'a> Scope<'a> {
    pub(super) fn new(units: &'a [String], original: syn::buffer::Cursor<'a>) -> Self {
        Self {
            units,
            original: Some(original),
            reserved: Default::default(),
            next: 0,
        }
    }

    fn fresh(&mut self) -> String {
        if let Some(cursor) = self.original.take() {
            let mut pending = vec![cursor.token_stream()];
            while let Some(stream) = pending.pop() {
                for token in stream {
                    match token {
                        TokenTree::Group(group) => pending.push(group.stream()),
                        TokenTree::Ident(id) => {
                            if let Some(index) = id
                                .to_string()
                                .strip_prefix("spx_match_")
                                .and_then(|s| s.parse().ok())
                            {
                                self.reserved.insert(index);
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        while self.reserved.contains(&self.next) {
            self.next += 1;
        }
        let name = format!("spx_match_{}", self.next);
        self.next += 1;
        name
    }
}

pub(crate) enum Selector {
    Named(Ident),
    Computed(TokenStream),
}

// Both lowering and diagnostic mapping need the same expression boundary.
pub(crate) fn parse_dispatch(input: ParseStream<'_>) -> syn::Result<(Selector, Vec<Arm>)> {
    let selector = if input.peek(Ident) && input.peek2(syn::token::Brace) {
        let name = input.parse::<Ident>()?;
        if !plain(&name.to_string()) {
            return Err(input.error(BODY));
        }
        Selector::Named(name)
    } else {
        let mut expr = TokenStream::new();
        while !input.is_empty() && !input.peek(syn::token::Brace) {
            if input.peek(Token![,]) {
                return Err(input.error(BODY));
            }
            expr.extend([input.parse::<TokenTree>()?]);
        }
        Selector::Computed(methods::checked(expr)?)
    };
    let cases;
    braced!(cases in input);
    if !input.is_empty() {
        return Err(input.error(BODY));
    }
    Ok((selector, parse_arms(&cases)?))
}

pub(super) fn local(
    body: &mut String,
    name: &str,
    initializer: TokenStream,
    scope: &mut Scope<'_>,
) -> syn::Result<()> {
    // Split off the entire initializer first. A computed selector runs
    // here, after earlier statements and only in the current branch.
    if matches!(initializer.clone().into_iter().next(), Some(TokenTree::Ident(id)) if id == "match")
    {
        let binding =
            (|input: ParseStream<'_>| lower(input, scope, "", Some(name))).parse2(initializer)?;
        write!(body, "{binding}; ").unwrap();
    } else {
        let value = super::tail_expr(initializer, scope, "")?;
        write!(body, "let {name} = {value}; ").unwrap();
    }
    Ok(())
}

pub(super) fn lower(
    input: ParseStream<'_>,
    scope: &mut Scope<'_>,
    result: &str,
    binding: Option<&str>,
) -> syn::Result<String> {
    input.parse::<Token![match]>()?;
    // The empty result context is an inferred local, including its arms.
    if !matches!(result, "i64" | "bool" | "") {
        return Err(input.error(BODY));
    }
    let (selector, arms) = parse_dispatch(input)?;
    let mut out = String::new();
    let selector = match selector {
        Selector::Named(id) => id.to_string(),
        Selector::Computed(expr) => {
            let name = scope.fresh();
            write!(out, "let {name} = {expr}; ").unwrap();
            name
        }
    };
    if let Some(name) = binding {
        write!(out, "let {name} = ").unwrap();
    }
    render(out, &selector, arms, |tokens| {
        (|body: ParseStream<'_>| block(body, scope, result)).parse2(tokens)
    })
}

// Predicates have no statement position for a temporary or an arm block.
// Reuse the body parser and renderer without evaluating a selector twice.
pub(super) fn predicate(input: ParseStream<'_>) -> syn::Result<String> {
    input.parse::<Token![match]>()?;
    let (selector, arms) = parse_dispatch(input)?;
    let Selector::Named(name) = selector else {
        return Err(input.error(BODY));
    };
    render(String::new(), &name.to_string(), arms, |_| {
        Err(input.error(BODY))
    })
}

fn render(
    mut out: String,
    selector: &str,
    arms: Vec<Arm>,
    mut render_block: impl FnMut(TokenStream) -> syn::Result<String>,
) -> syn::Result<String> {
    for arm in arms {
        let tests = arm
            .patterns
            .iter()
            .map(|case| case.condition(selector))
            .collect::<Vec<_>>()
            .join(" || ");
        let value = if arm.block {
            render_block(arm.body)?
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
