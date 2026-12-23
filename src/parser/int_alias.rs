//! `int` where a type is written means `i64`.
//!
//! The rewrite runs on the token stream before any other scan, so tuples, list
//! literals, casts and hints see one spelling. A value, field or function named
//! `int` keeps its name. A file that declares or imports a type or type
//! parameter `int` keeps that type.

use crate::lexer::{Token, TokenKind};

const DECLARATIONS: [&str; 7] = [
    "record",
    "variant",
    "class",
    "resource",
    "interface",
    "protocol",
    "agent",
];
const FUNCTION_TYPES: [&str; 5] = ["fn", "FnOnce", "FnMutI64", "FnOnceI64", "FnOnceI64Pair"];

#[derive(Clone, Copy, PartialEq)]
enum Open {
    /// `(`; true where its members are types, as in `(int, bool)`.
    Paren(bool),
    /// `<` of a type list; true where it declares type parameters.
    Angle(bool),
    /// `{` of a block, a record value or a pattern.
    Brace,
    /// `{` around the members of a declared type or the fields of a case.
    Fields,
    /// `{` around the cases of a declared variant.
    Cases,
    Bracket,
}

fn word(tokens: &[Token], index: Option<usize>) -> Option<&str> {
    match &tokens.get(index?)?.kind {
        TokenKind::Ident(word) => Some(word),
        _ => None,
    }
}

/// Every `<` that a `>` closes with nothing but a type list between them.
fn type_lists(tokens: &[Token]) -> Vec<bool> {
    let mut lists = vec![false; tokens.len()];
    let mut closers = 0usize;
    for (index, token) in tokens.iter().enumerate().rev() {
        match token.kind {
            TokenKind::Gt => closers += 1,
            TokenKind::Lt if closers > 0 => {
                lists[index] = word(tokens, index.checked_sub(1)).is_some();
                closers -= 1;
            }
            TokenKind::Ident(_)
            | TokenKind::Dot
            | TokenKind::Comma
            | TokenKind::Arrow
            | TokenKind::LParen
            | TokenKind::RParen => {}
            _ => closers = 0,
        }
    }
    lists
}

pub(super) fn normalize(mut tokens: Vec<Token>) -> Vec<Token> {
    let is_int = |token: &Token| matches!(&token.kind, TokenKind::Ident(word) if word == "int");
    if !tokens.iter().any(is_int) {
        return tokens;
    }
    let lists = type_lists(&tokens);
    let mut open: Vec<Open> = Vec::new();
    let mut uses = Vec::new();
    // Inside `use … ;`, and what the next top-level `{` opens.
    let (mut import, mut declares) = (false, Open::Brace);
    for (index, token) in tokens.iter().enumerate() {
        let back = |count: usize| index.checked_sub(count);
        let previous = back(1).map(|index| &tokens[index].kind);
        let top = open.last().copied();
        let is_type = match previous {
            Some(TokenKind::Arrow) => true,
            Some(TokenKind::Colon) => match top {
                None | Some(Open::Paren(_) | Open::Angle(_) | Open::Fields) => true,
                Some(Open::Brace) => {
                    word(&tokens, back(3)) == Some("let")
                        || word(&tokens, back(3)) == Some("mut")
                            && word(&tokens, back(4)) == Some("let")
                }
                Some(Open::Bracket | Open::Cases) => false,
            },
            Some(TokenKind::Ident(word)) => word == "as" && !import || word == "yields",
            Some(TokenKind::Lt) => matches!(top, Some(Open::Angle(false))),
            Some(TokenKind::LParen) => top == Some(Open::Paren(true)),
            Some(TokenKind::Comma) => {
                matches!(top, Some(Open::Angle(false) | Open::Paren(true)))
            }
            _ => false,
        };
        match &token.kind {
            TokenKind::Ident(name) if name == "int" => {
                let declared = top == Some(Open::Angle(true))
                    || word(&tokens, back(1)).is_some_and(|word| DECLARATIONS.contains(&word))
                        && top.is_none()
                    || import && word(&tokens, back(1)) == Some("as");
                if declared {
                    return tokens;
                }
                let named = tokens
                    .get(index + 1)
                    .is_some_and(|next| next.kind == TokenKind::Colon);
                if is_type && !named {
                    uses.push(index);
                }
            }
            TokenKind::Ident(name) => {
                import |= name == "use" && open.is_empty();
                if top.is_none()
                    && DECLARATIONS.contains(&name.as_str())
                    && word(&tokens, Some(index + 1)).is_some()
                {
                    declares = match name.as_str() {
                        "variant" => Open::Cases,
                        _ => Open::Fields,
                    };
                }
            }
            TokenKind::Semicolon => import = false,
            TokenKind::LParen => {
                let list =
                    word(&tokens, back(1)).is_some_and(|word| FUNCTION_TYPES.contains(&word));
                open.push(Open::Paren(is_type || list));
            }
            TokenKind::LBracket => open.push(Open::Bracket),
            TokenKind::LBrace => {
                open.push(match top {
                    None => declares,
                    Some(Open::Cases) => Open::Fields,
                    _ => Open::Brace,
                });
                declares = Open::Brace;
            }
            TokenKind::Lt if lists[index] => {
                let names = word(&tokens, back(2))
                    .is_some_and(|word| word == "fn" || DECLARATIONS.contains(&word));
                open.push(Open::Angle(names));
            }
            TokenKind::Gt if matches!(top, Some(Open::Angle(_))) => {
                open.pop();
            }
            TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace => {
                while matches!(open.last(), Some(Open::Angle(_))) {
                    open.pop();
                }
                open.pop();
            }
            _ => {}
        }
    }
    for index in uses {
        tokens[index].kind = TokenKind::Ident("i64".to_owned());
    }
    tokens
}
