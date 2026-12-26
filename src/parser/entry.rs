//! Parser entry points: from source text, and from source text while keeping
//! the comments the lexer collected so they can travel alongside the program to
//! the canonical formatter.

use std::path::Path;

use crate::ast::Program;
use crate::diagnostic::Diagnostic;
use crate::lexer::{self, Comments, Token, TokenKind};

use super::Parser;

mod given_back;

impl Parser {
    pub fn new(source: &str, path: &Path) -> Result<Self, Diagnostic> {
        let path = path.display().to_string();
        let tokens = lexer::lex(source, &path)?;
        let (tokens, written) = super::captured::normalize(tokens, source, &path)?;
        let mut parser = Self::from_tokens(tokens, path)?;
        parser.strings.written = written;
        Ok(parser)
    }

    fn from_tokens(tokens: Vec<Token>, path: String) -> Result<Self, Diagnostic> {
        Self::from_tokens_after(tokens, path, &Default::default())
    }

    /// `earlier` is what a round before put into `tokens`: a provided function
    /// is no text of the file in a later round either.
    fn from_tokens_after(
        tokens: Vec<Token>,
        path: String,
        earlier: &super::text_spellings::split::Provided,
    ) -> Result<Self, Diagnostic> {
        let (tokens, refinements) = super::refinements::normalize(tokens, &path)?;
        let (tokens, quantifiers) = super::quantifiers::normalize(tokens, &path)?;
        let (tokens, returned) = given_back::normalize(tokens, &path)?;
        let tokens = super::loop_invariants::normalize(tokens);
        let tokens = super::result_names::normalize(super::known_forms::declarations(tokens));
        let file = tokens.clone();
        let (tokens, lowered) = super::field_changes::methods::normalize(tokens, &path)?;
        let (tokens, shortened) = super::field_changes::parts::normalize(tokens, &path)?;
        let tokens = super::case_values::plain_lists(tokens);
        let (tokens, read) = super::json_values::normalize(tokens, &path)?;
        let tokens = super::list_chains::normalize(super::known_forms::calls(tokens));
        let open = super::open_lists::OpenLists::of(&tokens);
        let (tokens, provided) = super::text_spellings::split::provide(tokens, &path);
        let tokens = super::class_functions::normalize(tokens);
        let tokens = super::case_values::normalize(tokens);
        let tokens = super::int_alias::normalize(super::law::normalize(tokens));
        let (tokens, tuples) = super::tuples::normalize(tokens);
        let tokens = super::declaration_sugar::normalize(tokens, &path)?;
        let tokens = super::assertions::normalize(tokens, &path)?;
        let tokens = super::pattern_sugar::while_let::normalize(tokens, &path)?;
        let tokens = super::pattern_sugar::nested_let::normalize(tokens);
        let tokens = super::pattern_sugar::let_else::normalize(tokens, &path)?;
        let tokens = super::pattern_sugar::flat_try::normalize(tokens);
        let tokens = super::pattern_sugar::copy_try::normalize(tokens);
        let tokens = super::pattern_sugar::ok_or::normalize(tokens);
        let (tokens, moved) = super::let_exit::normalize(tokens);
        let (tokens, parted) = super::map_rows::normalize(tokens, &path)?;
        let (tokens, renewed) = super::field_changes::normalize(tokens, &path)?;
        let mut generic_closes = super::lookahead::generic_closes(&tokens);
        reject_token_nesting(&tokens, &mut generic_closes, &path)?;
        let own_short_names = super::prelude_constructor::own_names(&tokens);
        let mut strings = super::string_plus::Strings::inventory(&tokens, |span| {
            provided.brought(span) || earlier.brought(span)
        });
        strings.provided = provided;
        Ok(Self {
            refinements,
            quantifiers,
            tokens,
            file,
            generic_closes,
            type_depth: 0,
            levels: Default::default(),
            in_function_body: false,
            cursor: 0,
            path,
            discards: Default::default(),
            statement_match: Default::default(),
            explicit_lexical_exits: false,
            no_result: None,
            discarded_end: 0,
            constructor_bytes: 0,
            return_type: None,
            own_short_names,
            strings,
            class_self: None,
            type_names: Vec::new(),
            lists: super::list_syntax::Lists::with_open(open),
            tuples,
            reordered: returned || lowered || shortened || read || moved || parted || renewed,
        })
    }

    /// Parse the tokens. The tokens returned are the file's own, with those of
    /// each value in a template (`captured`).
    pub(crate) fn parse_with_tokens(mut self) -> Result<(Program, Vec<Token>), Diagnostic> {
        let written = std::mem::take(&mut self.strings.written);
        let refinements = std::mem::take(&mut self.refinements);
        // Later passes reparse the expanded tokens. Only the initial pass
        // knows which declarations it added to the author's file.
        let quantifiers = std::mem::take(&mut self.quantifiers);
        let (mut program, mut tokens) = self.parse_with_modes()?;
        refinements.attach(&mut program)?;
        crate::ast::quantifiers::identify(&mut program, &quantifiers);
        written.restore(&mut tokens);
        Ok((program, tokens))
    }

    /// Parse the tokens, again with each parameter mode that the file omits
    /// and a body decides written in (`param_modes`).
    fn parse_with_modes(mut self) -> Result<(Program, Vec<Token>), Diagnostic> {
        let mut file = std::mem::take(&mut self.file);
        let imported = self.strings.imported.clone();
        let path = self.path.clone();
        let (program, tokens) = self.parse_with_types()?;
        let edits = super::param_modes::choose(&program, &imported);
        if !super::param_modes::write(&mut file, &edits) {
            return Ok((program, tokens));
        }
        let mut again = Self::from_tokens(file, path)?;
        again.strings.imported = imported;
        let (program, mut tokens) = again.parse_with_types()?;
        super::param_modes::strip(&mut tokens);
        Ok((program, tokens))
    }

    /// Parse the tokens, again with each type that a later use of a list or map
    /// shows (`open_lists`).
    fn parse_with_types(mut self) -> Result<(Program, Vec<Token>), Diagnostic> {
        let Some(mut file) = self.lists.open.file.take() else {
            return self.parse_with_provided();
        };
        let imported = self.strings.imported.clone();
        let path = self.path.clone();
        for reading in 1..super::open_lists::READINGS {
            let found = self.lists.open.found.clone();
            let parsed = self.parse_with_provided();
            if !super::open_lists::declare(&mut file, &found, &path) {
                return parsed.map(|(program, mut tokens)| {
                    if reading > 1 {
                        super::open_lists::strip(&mut tokens);
                    }
                    (program, tokens)
                });
            }
            self = Self::from_tokens(file.clone(), path.clone())?;
            self.strings.imported = imported.clone();
        }
        let (program, mut tokens) = self.parse_with_provided()?;
        super::open_lists::strip(&mut tokens);
        Ok((program, tokens))
    }

    /// Parse the tokens, again with each function that a method call brought
    /// in (`text_spellings::split`). The tokens returned are
    /// the file's own.
    fn parse_with_provided(mut self) -> Result<(Program, Vec<Token>), Diagnostic> {
        let found = self.lists.open.found.clone();
        let mut methods = self.strings.text_methods.clone();
        let mut provided = std::mem::take(&mut self.strings.provided);
        let imported = self.strings.imported.clone();
        let path = self.path.clone();
        let mut parsed = self.parse_once();
        // A function brought in may type a name whose method brings in the
        // next, as in `text.split(x)` and then `parts.join(y)`. `again` answers
        // only when a parse read a provided function that no round before asked
        // for. The compiler provides a fixed list of them, so there is at most
        // one round for each.
        while let Some(tokens) = provided.again(&methods, &path) {
            let mut next = Self::from_tokens_after(tokens, path.clone(), &provided)?;
            next.strings.imported = imported.clone();
            next.lists.open.found = found.clone();
            methods = next.strings.text_methods.clone();
            parsed = next.parse_once();
        }
        let (mut program, mut tokens) = parsed?;
        super::text_operands::copy_reused_texts(&mut program);
        provided.check(&program, &path)?;
        provided.strip(&mut tokens);
        Ok((program, tokens))
    }

    /// Lex `source`, keep its comments, and parse the tokens. The program is
    /// exactly what [`crate::parse`] returns; the comments are the lexer's
    /// trivia in source order.
    pub(crate) fn parse_with_comments(
        source: &str,
        path: &Path,
    ) -> Result<(Program, Comments), Diagnostic> {
        Self::parse_among(source, path, &Default::default())
    }

    /// [`Self::parse_with_comments`] with the fields of the records that this
    /// file imports from `records`.
    pub(crate) fn parse_among(
        source: &str,
        path: &Path,
        records: &super::project_records::ProjectRecords,
    ) -> Result<(Program, Comments), Diagnostic> {
        let path = path.display().to_string();
        let (tokens, comments) = lexer::lex_with_comments(source, &path)?;
        let imported = records.imported(&tokens);
        let (tokens, written) = super::captured::normalize(tokens, source, &path)?;
        let mut parser = Self::from_tokens(tokens, path)?;
        parser.strings.written = written;
        parser.strings.imported = imported;
        Ok((parser.parse()?, comments))
    }
}

/// Bounds pre-parse "nesting" before any AST exists, so a pathological input
/// cannot exhaust the recursive-descent parser's own stack before there is a
/// tree for [`super::depth::validate_program`] to walk. `(`/`)`, `{`/`}`, and
/// `[`/`]` are always paired in any syntactically valid program, so a blind
/// running counter over them is sound. `<`/`>` are not: SEMAPRAX uses `<` both
/// to open a generic-argument list (`Container<T>`) and as the plain
/// less-than comparison operator, and a comparison's `<` need never be
/// followed by any `>` at all (see issue #247). Counting every `<` as an
/// opener matched only by a literal `>`, as this used to, means a file of
/// many independent, syntactically shallow comparisons (`a < b`, `c < d`,
/// ... never closed by a `>` anywhere) accumulates against the same budget
/// as real nesting, even though none of them nest.
///
/// Count paired angle lists across commas using the same index as generic
/// lookahead. Also bound uninterrupted open chains, including unfinished
/// input. A comma breaks that tentative chain, so unpaired comparisons in
/// sibling arguments never accumulate. The grammar separately bounds real
/// recursive type descent, including mixed shapes and function results.
fn reject_token_nesting(
    tokens: &[Token],
    closes: &mut [super::lookahead::GenericClose],
    path: &str,
) -> Result<(), Diagnostic> {
    let mut angle_chain = 0usize;
    let mut delimiters = 0usize;
    use super::lookahead::GenericClose;
    let mut open = Vec::new();
    let mut unary_chain = 0usize;
    let mut previous_is_ident = false;
    for (i, token) in tokens.iter().enumerate() {
        match token.kind {
            TokenKind::LParen | TokenKind::LBrace | TokenKind::LBracket => delimiters += 1,
            TokenKind::RParen | TokenKind::RBrace | TokenKind::RBracket => {
                delimiters = delimiters.saturating_sub(1);
            }
            TokenKind::Lt if closes[i] != GenericClose::Unmatched => open.push(i),
            TokenKind::Gt => {
                if let Some(start) = open.pop() {
                    closes[start] = match tokens.get(i + 1).map(|t| &t.kind) {
                        Some(TokenKind::ColonColon) => GenericClose::Variant,
                        Some(TokenKind::LBrace) => GenericClose::Record,
                        Some(TokenKind::LParen) => GenericClose::Call,
                        _ => GenericClose::Other,
                    };
                }
            }
            _ => {}
        }
        angle_chain = match token.kind {
            TokenKind::Lt if angle_chain > 0 || previous_is_ident => angle_chain + 1,
            TokenKind::Ident(_) | TokenKind::Dot => angle_chain,
            _ => 0,
        };
        unary_chain = if matches!(
            token.kind,
            TokenKind::Minus | TokenKind::Bang | TokenKind::Tilde
        ) {
            unary_chain + 1
        } else {
            0
        };
        if delimiters > super::depth::MAX_SOURCE_NESTING
            || angle_chain > super::depth::MAX_SOURCE_NESTING
            || open.len() > super::depth::MAX_SOURCE_NESTING
            || unary_chain > super::depth::MAX_SOURCE_NESTING
        {
            return Err(super::depth::exceeded(token.span, path));
        }
        previous_is_ident = matches!(token.kind, TokenKind::Ident(_));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::Parser;

    /// `Parser::new` lexes token-only; `parse_with_comments` retains comments.
    /// Both public entry points must select the same program or diagnostic.
    #[test]
    fn token_only_and_comment_preserving_entry_points_agree() {
        let path = Path::new("entry.spx");
        let valid = "// lead\nmodule demo; fn main()->i64 { let _=1; 0 } // tail";
        let (program, tokens) = Parser::new(valid, path)
            .unwrap()
            .parse_with_tokens()
            .unwrap();
        let lexed = crate::lexer::lex(valid, "entry.spx").unwrap();
        assert_eq!(tokens.len(), lexed.len());
        for (parsed, lexed) in tokens.iter().zip(&lexed) {
            assert_eq!(parsed.kind, lexed.kind);
            assert_eq!(parsed.span, lexed.span);
        }
        let (commented, comments) = Parser::parse_with_comments(valid, path).unwrap();
        assert_eq!(comments.items.len(), 2);
        assert_eq!(
            crate::format::canonical(&program),
            crate::format::canonical(&commented)
        );
        let fixtures = [
            "// header\nmodule demo @id(\"m\") {\n    // inner\n}\n// tail",
            "module demo @id(\"m\") { // trailing\n}\r\n",
            "// lead\nmodule demo @id(\"m\") {",
            "// lead\nmodule \"unterminated",
            "\u{feff}// bom\nmodule demo @id(\"m\") {}",
            "// only a comment",
        ];
        for source in fixtures {
            let ordinary = format!("{:?}", Parser::new(source, path).and_then(Parser::parse));
            let preserving = format!(
                "{:?}",
                Parser::parse_with_comments(source, path).map(|(program, _)| program)
            );
            assert_eq!(ordinary, preserving, "entry points diverge for {source:?}");
        }
    }
}
