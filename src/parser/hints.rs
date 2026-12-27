//! Fix hints for habits carried over from other languages.
//!
//! The grammar is closed and small, so the first thing a newcomer or a coding
//! agent writes is often a form the grammar rejects, such as a range loop,
//! a tuple or a `Some(x)` pattern. Left
//! alone, each surfaces as a bare ``expected `}` after block`` and costs another
//! edit-check cycle to diagnose. These helpers recognise the habit at the point
//! where the grammar already rejects it and attach the fix.
//!
//! They never change what parses. Every hinted diagnostic keeps the stable code
//! the grammar produced for that input, and no hint admits new syntax: each
//! recogniser fires only on a token sequence that was already an error.

use crate::ast::{Expr, ExprKind, MatchPattern};
use crate::diagnostic::Diagnostic;
use crate::lexer::TokenKind;

use super::Parser;

mod delimiters;

const RETURN_MESSAGE: &str =
    "`return` is not admitted in this context; a block's value is its final expression";
const RETURN_HELP: &str =
    "delete `return` and the trailing `;` so the value is the block's last expression; to leave \
     the function from inside a value that is assigned or passed, bind the value with `let` \
     first, where an arm may leave: `let parsed = match text_number { Some(n) => n, None => { \
     return 2; }, };` then `limit = parsed;`";
const LOOP_MESSAGE: &str = "only `while` loops are admitted";
const LOOP_HELP: &str =
    "write `while <condition> { <statements>; <tail> }`; the condition controls repetition and \
                         the required body tail is discarded";
const EXPRESSION_STATEMENT_HELP: &str = "a block is statements followed by exactly one final value \
                                         expression; an intermediate Copy scalar may use `expr;`, but the final value has no `;`; use an explicit binding for other values \
                                         or move it to the end of the block";
const IF_STATEMENT_HELP: &str = "a final value expression has no trailing `;`; an intermediate Copy scalar `if ... else ...` may use `;` before another item. Keep break/continue/return in statement guards, never in a `let` initializer";
/// `println("…");` as a statement: the habit is printing, not the statement.
const PRINT_NAMES: [&str; 6] = ["print", "println", "printf", "puts", "console_log", "echo"];
const PRINT_HELP: &str = "print one line with `println(text);`, or exact bytes with `let view = \
                          string_as_str(text); let written = stdout_write(str_as_bytes(view));`, \
                          under `permit { process.stdout.write }` and `uses { process.stdout.write }`";
const BRANCH_HELP: &str =
    "a statement `if` yields no value, so the enclosing block still ends with \
                           a final expression after it; to make the `if` the value, end every \
                           branch with a value and add an `else` branch";
const LOOP_VALUE_BLOCK_HELP: &str =
    "a loop body may omit its final value, but a value block inside it \
                                    still ends with a final expression";
const FUNCTION_BODY_HELP: &str = "end the function with a value expression or `return value;`; returning guards use `if condition { return value; }`; a terminal exhaustive `match` may use block arms that explicitly return on every path; loop and closure returns remain refused";
const MISSING_ELSE_HELP: &str = "`if` is an expression and always has an `else` branch";
const CALL_PATTERN_HELP: &str =
    "variant patterns name the case and its fields: `Option::Some { value: v }`, or `Some(v)` with one plain binding";
pub(super) const MODULE_HELP: &str =
    "a file starts with `module dotted.name;`, then its `@id`-annotated \
                           declarations";
pub(super) const RETURN_TYPE_HELP: &str =
    "a function whose body ends with a value declares its type after `->`; \
                                return `i64` or `bool`, or end the body with `;`";
const UNIT_TYPE_HELP: &str =
    "there is no unit type; return `i64` (conventionally `0`) or `bool` instead of `()`";
const LET_VALUE_HELP: &str =
    "every `let` binds a value at its declaration; there is no uninitialised binding";
const CONDITION_ASSIGN_HELP: &str =
    "comparison is `==`; a single `=` is assignment, which is a statement and never a condition";
const TERNARY_HELP: &str =
    "there is no `? :` operator; `if` is an expression: `if <condition> { a } else { b }`";
pub(super) const CAST_HELP: &str =
    "`as` converts between `i64`, `usize`, `u8` and `f64`, from `i32`, from `i64` or `u8` to \
     `char`, and from `char` to `i64` (`i64_from_char(c)`); suffix literals such as `5i32`";
const BREAK_HELP: &str =
    "use `break;` or `continue;` as an unlabeled exit in the nearest enclosing loop";
/// `|x| …` or `|| …` where an expression was expected: closure syntax.
pub(super) const CLOSURE_HELP: &str = "`|x| …` is read only as an argument of a function declared once \
    at the top level of this file, with no `<`, `>` or `|` in an earlier argument; elsewhere, such as for \
    a method, write `fn(x: i64) -> i64 { x + 1 }` with its parameter and result types";
/// `v.sort_by(|a, b| …)`: the parser does not know the record.
pub(super) const SORT_HELP: &str = "a sort takes no comparison function, only the fields to sort by: \
    `v.sort_by(\"field:asc\");` on a `let mut` vector of a flat record, with `:desc` for the other \
    order and a comma without a space between keys, as in `\"price:desc,name:asc\"`; scalars and texts \
    sort with `v.sort();`";
/// `v.iter().map(|x| …)`, `v.filter(|x| …)` and `[x * 2 for x in v]`.
pub(super) const STAGE_HELP: &str = "the stages of a list are `map`, `filter`, `fold`, `any` and `all`, each with a closure \
    `|x| value` that has no `return` and no `?`; a loop does the rest: \
    `let mut out: Vec<i64> = []; for x in v { if x > 1 { out.push(x * 2); } }`, and a count or a sum is \
    `total += x;` in one";
const USE_HELP: &str = "`use` imports one declaration of a project module: `use function \
                        @id(\"stable.id\") from other.module as name;`; compiler-owned functions such \
                        as `string_concat` need no import";
/// `[x, y]` where no declaration spells the element type.
pub(super) const ARRAY_LITERAL_HELP: &str = "a byte array is `[1u8, 2u8]`; any other list is a `Vec` of a declared \
                                             element type: `let items: Vec<f64> = [1.5, 2.5];` or `vec_of<f64>(1.5, 2.5)`";
const IF_LET_HELP: &str =
    "a `while let` takes no `if` or `match` as its value; bind the value first, or use `loop { if \
                           let Some(v) = o { … } else { break; } }`";
const RANGE_PATTERN_HELP: &str = "a range pattern is `0..=9` or `0..9` with integer literals; for \
                                  other bounds guard the arm: `n if n >= low && n <= high => …,`";
const RANGE_ALTERNATIVE_HELP: &str =
    "a range pattern cannot be an alternative of `|`; give each its \
                                      own arm: `1 => value, 3..=5 => value,`";
const LOCAL_CONSTANT_HELP: &str = "a constant is declared outside functions; write \
                                   `let NAME: i64 = value;` here, or move `const NAME: i64 = value;` \
                                   above this function";
/// `i++` or `i--`: increment operators from C-family languages.
pub(super) const CHAR_CAST_HELP: &str =
    "convert a `char` with `i64_from_char(c)`; `c as i64` is the same conversion";
const MATCH_ARM_HELP: &str = "every arm of a `match` used as a value yields a value: `total += match value { Some(n) => n, None => 0, };`; only a `match` written as its own statement takes arms without one: `match value { Some(n) => { total += n; }, None => { bad += 1; }, }`";
pub(super) const INCREMENT_HELP: &str =
    "there is no `++` or `--`; write `i = i + 1;` with `i` declared `let mut`";
const MACRO_HELP: &str = "there are no macros; build text with `string_concat(a, b)` and \
                          `string_from_i64(n)`, and print a line with `println(text);` \
                          (`semaprax help language strings`)";
pub(super) const INDEX_HELP: &str = "`name[index]` reads a named `Vec<T>` or `Map<K, V>` whose declaration spells its types: \
                          `let name: Vec<T> = …;`; `grid[row][column]` reads a cell of a declared \
                          `Vec<Vec<T>>`, which is `vec_cell<Vec<T>>(grid, row, column)`; read a byte with `byte_get(view, index)`, which \
                          returns `Option<u8>`, after `array_as_slice(array)` or `bytes_as_slice(bytes)`";

impl Parser {
    /// `return <expr>`, `for <name> …`, or `loop {` where a statement or the
    /// block's tail expression was expected. The word is an ordinary
    /// identifier to the lexer, so this fires only when the following token
    /// could not continue an expression rooted at that identifier; a binding
    /// that happens to be called `return` still parses as before.
    pub(super) fn foreign_statement(&self) -> Option<Diagnostic> {
        let TokenKind::Ident(word) = &self.current().kind else {
            return None;
        };
        let next = self.tokens.get(self.cursor + 1).map(|token| &token.kind)?;
        // A use of a constant arrives as a call with an empty-span `()`.
        if self.inserted_call(self.cursor + 1)
            && (self.compound_operator(self.cursor + 3).is_some()
                || self
                    .tokens
                    .get(self.cursor + 3)
                    .is_some_and(|token| token.kind == TokenKind::Eq))
        {
            return Some(
                self.error_here("SPX-P106", format!("cannot assign to constant `{word}`"))
                    .with_help(format!(
                        "copy it into a local with another name and assign that: \
                         `let mut current = {word};`"
                    )),
            );
        }
        if matches!(word.as_str(), "break" | "continue")
            && matches!(next, TokenKind::Semicolon | TokenKind::RBrace)
        {
            let message = if *next == TokenKind::RBrace {
                format!("expected `;` after `{word}`")
            } else {
                format!("`{word}` is not admitted in this context")
            };
            return Some(self.error_here("SPX-P106", message).with_help(BREAK_HELP));
        }
        let (message, help) = match word.as_str() {
            "return" => (RETURN_MESSAGE, RETURN_HELP),
            // `loop[2]` indexes a declared `loop`; no loop starts with `[`.
            "loop" if *next == TokenKind::LBracket && self.introduces(word) => return None,
            "for" | "loop" => (LOOP_MESSAGE, LOOP_HELP),
            "const" | "static" if matches!(next, TokenKind::Ident(_)) => {
                ("there is no local constant", LOCAL_CONSTANT_HELP)
            }
            _ => return None,
        };
        let begins_operand = matches!(
            next,
            TokenKind::Ident(_)
                | TokenKind::Int(_)
                | TokenKind::IntMinMagnitude
                | TokenKind::Int32(_)
                | TokenKind::Uint32(_)
                | TokenKind::Int32MinMagnitude
                | TokenKind::Float(_)
                | TokenKind::Char(_)
                | TokenKind::Uint8(_)
                | TokenKind::Usize(_)
                | TokenKind::String(_)
                | TokenKind::LBracket
                | TokenKind::LBrace
                | TokenKind::Bang
                | TokenKind::Tilde
        );
        // `return -1;` and `return (a, b);` also read as a subtraction and a
        // call. A block that may end without a value would discard those, and
        // the route for exits inside loops would never see the `return`.
        let begins_operand = begins_operand
            || word == "return" && !self.introduces(word) && self.starts_return(self.cursor);
        begins_operand.then(|| self.error_here("SPX-P106", message).with_help(help))
    }

    /// A final value was terminated with `;`; a block still requires its tail.
    pub(super) fn expression_statement(&self, tail: &Expr) -> Diagnostic {
        let help = match &tail.kind {
            ExprKind::Call { name, .. } if PRINT_NAMES.contains(&name.as_str()) => PRINT_HELP,
            ExprKind::If { .. } => IF_STATEMENT_HELP,
            _ => EXPRESSION_STATEMENT_HELP,
        };
        self.error_here("SPX-P106", "expected `}` after block")
            .with_help(help)
    }

    /// Give a block that ended without a value the help that fits the position
    /// it was parsed in. Inner blocks attach their own help first and keep it.
    pub(super) fn attach_block_help(diagnostic: Diagnostic, description: &str) -> Diagnostic {
        if diagnostic.code != "SPX-P203" || diagnostic.help.is_some() {
            return diagnostic;
        }
        let help = match description {
            "`while` body" | "`for` body" => LOOP_VALUE_BLOCK_HELP,
            "`if` condition" | "`else`" => BRANCH_HELP,
            "function body" => FUNCTION_BODY_HELP,
            _ => return diagnostic,
        };
        diagnostic.with_help(help)
    }

    /// An arm that was written as a statement, or as a block of them.
    pub(super) fn match_arm_help(diagnostic: Diagnostic) -> Diagnostic {
        if matches!(diagnostic.code, "SPX-P201" | "SPX-P203") && diagnostic.help.is_none() {
            return diagnostic.with_help(MATCH_ARM_HELP);
        }
        diagnostic
    }

    /// The `else` branch is missing from an `if`.
    pub(super) fn missing_else(&self, diagnostic: Diagnostic) -> Diagnostic {
        if self.at_keyword("elif") || self.at_keyword("elseif") {
            diagnostic.with_help("write `else if condition { value } else { value }`")
        } else {
            diagnostic.with_help(MISSING_ELSE_HELP)
        }
    }

    /// A bare binding pattern immediately followed by `(`: the Rust and ML
    /// spelling of a payload pattern.
    pub(super) fn call_pattern(&self, pattern: &MatchPattern) -> Option<Diagnostic> {
        (matches!(pattern, MatchPattern::Binding { .. }) && self.at(&TokenKind::LParen)).then(
            || {
                self.error_here("SPX-P106", "expected `=>` after match pattern")
                    .with_help(CALL_PATTERN_HELP)
            },
        )
    }

    /// A declaration keyword from another language where `fn` or a type
    /// declaration was expected.
    pub(super) fn foreign_declaration(&self) -> Option<Diagnostic> {
        let TokenKind::Ident(word) = &self.current().kind else {
            return None;
        };
        let help = match word.as_str() {
            "func" | "function" | "def" => "write a function as `fn name() -> i64 { value }`",
            "struct" => {
                "a product type is `@id(\"…\") record Name { @id(\"…\") field: Type, }`"
            }
            "enum" => {
                "a sum type is `variant Name { @id(\"…\") Case, @id(\"…\") Case { @id(\"…\") field: Type, }, }`"
            }
            "pub" | "public" | "export" => {
                "declarations are reachable through their `@id`; there is no visibility keyword"
            }
            "const" | "static" | "let" | "var" => {
                "a module-level value is `const NAME: i64 = value;`"
            }
            "law" => {
                "a law is `@id(\"…\") law name(input: i64) requires … { proposition }`; the guard is optional"
            }
            "trait" => {
                "`class Child : Parent` inherits methods and `protocol` declares method requirements"
            }
            "type" | "typedef" => "type aliases are not admitted; write the type at each use or define a refinement with `type Percent = i64 where self >= 0 && self <= 100;`",
            _ => return None,
        };
        Some(self.error_here("SPX-P104", "expected `fn`").with_help(help))
    }

    /// `()` where a type was expected.
    pub(super) fn unit_type(&self) -> Option<Diagnostic> {
        (self.at(&TokenKind::LParen)
            && matches!(
                self.tokens.get(self.cursor + 1).map(|token| &token.kind),
                Some(TokenKind::RParen)
            ))
        .then(|| {
            self.error_here("SPX-P105", "expected type")
                .with_help(UNIT_TYPE_HELP)
        })
    }

    /// Called only after a declaration parser consumed an identifier and
    /// failed to find its colon. A field literally named `pub` or `let`
    /// with a colon therefore never reaches this recognizer.
    fn field_prefix(&self, noun: &str) -> Option<Diagnostic> {
        let start = self.cursor.checked_sub(1)?;
        let tokens = self.tokens.get(start..)?;
        let mut prefixes = Vec::new();
        for (index, token) in tokens.iter().take(4).enumerate() {
            let TokenKind::Ident(word) = &token.kind else {
                return None;
            };
            if matches!(tokens.get(index + 1)?.kind, TokenKind::Colon) {
                if prefixes.is_empty()
                    || word == "vec_of"
                    || (noun == "class field" && word == "fn")
                {
                    return None;
                }
                let prefix = prefixes.join(" ");
                return Some(
                    Diagnostic::error(
                        "SPX-P106",
                        format!("unexpected `{prefix}` before {noun} `{word}`"),
                        tokens[0].span,
                    )
                    .at_path(&self.path)
                    .with_help(format!(
                        "remove `{prefix}`. Keep any `@id` and write `{word}: Type,` with the field's type"
                    )),
                );
            }
            if !matches!(
                word.as_str(),
                "pub"
                    | "public"
                    | "private"
                    | "protected"
                    | "export"
                    | "let"
                    | "mut"
                    | "var"
                    | "const"
                    | "readonly"
            ) {
                return None;
            }
            prefixes.push(word.as_str());
        }
        None
    }

    /// Attach the fix for the common ways an `expected …` rejection arises.
    pub(super) fn decorate_expected(
        &self,
        diagnostic: Diagnostic,
        description: &str,
    ) -> Diagnostic {
        if let Some(noun @ ("record field" | "variant payload field" | "class field")) = description
            .strip_prefix("`:` after ")
            .and_then(|s| s.strip_suffix(" name"))
        {
            if let Some(prefix) = self.field_prefix(noun) {
                return prefix;
            }
        }
        if self.inserted_call(self.cursor) {
            if let Some(TokenKind::Ident(name)) =
                self.tokens.get(self.cursor - 1).map(|token| &token.kind)
            {
                return diagnostic.with_help(format!(
                    "`{name}` is a module constant and keeps its name in the whole file; rename \
                     the constant or this `{name}`"
                ));
            }
        }
        if description == "`=>` after match pattern" && self.in_range_alternative() {
            return diagnostic.with_help(RANGE_ALTERNATIVE_HELP);
        }
        if self.at(&TokenKind::LBracket) {
            return diagnostic.with_help(INDEX_HELP);
        }
        if let Some(help) = self.foreign_operator_help() {
            return diagnostic.with_help(help);
        }
        if self.at(&TokenKind::Bang) {
            return diagnostic.with_help(MACRO_HELP);
        }
        if let Some(noun) = description.strip_prefix("`,` after ") {
            if matches!(
                noun,
                "record field" | "variant payload field" | "class field"
            ) {
                if self.at(&TokenKind::Semicolon) {
                    return diagnostic
                        .with_help(format!("replace `;` with `,` after the {noun} type"));
                }
                if matches!(self.current().kind, TokenKind::Ident(_))
                    && self
                        .tokens
                        .get(self.cursor + 1)
                        .is_some_and(|t| matches!(t.kind, TokenKind::Colon))
                {
                    return diagnostic.with_help(format!(
                        "every {noun} ends with `,` before another field. Insert the missing comma before this name"
                    ));
                }
                if self.at(&TokenKind::At)
                    && self
                        .tokens
                        .get(self.cursor + 1)
                        .is_some_and(|t| matches!(&t.kind, TokenKind::Ident(word) if word == "id"))
                {
                    return diagnostic.with_help(format!(
                        "every {noun} ends with `,` before another declaration. Insert the missing comma before this `@id`"
                    ));
                }
            }
            if noun == "variant case" && self.at(&TokenKind::LParen) {
                return diagnostic.with_help(
                    "variant cases name their fields: `Circle { @id(\"shape.circle.radius\") \
                     radius: i64, },`; `Circle(i64),` has 1 to 4 types and no names, and a case \
                     without data is `Empty {},`",
                );
            }
            if noun == "match arm" {
                return diagnostic.with_help(
                    "every match arm ends with `,`; the last one and a block may leave it out",
                );
            }
            if self.at(&TokenKind::RBrace) {
                return diagnostic.with_help(format!(
                    "every {noun} ends with `,`, including the last one before `}}`"
                ));
            }
            return diagnostic.with_help(format!("every {noun} ends with `,`"));
        }
        let previous_is_let = self
            .cursor
            .checked_sub(1)
            .and_then(|index| self.tokens.get(index))
            .is_some_and(|token| matches!(&token.kind, TokenKind::Ident(word) if word == "let"));
        match description {
            "`{` before `if` condition" | "`{` before `while` body" if previous_is_let => {
                diagnostic.with_help(IF_LET_HELP)
            }
            "`=>` after match pattern" if self.at(&TokenKind::Dot) => {
                diagnostic.with_help(RANGE_PATTERN_HELP)
            }
            "`->` before return type" => diagnostic.with_help(RETURN_TYPE_HELP),
            "`=` in local binding" if self.at(&TokenKind::Semicolon) => {
                diagnostic.with_help(LET_VALUE_HELP)
            }
            "`{` before `if` condition" | "`{` before `while` body" if self.at(&TokenKind::Eq) => {
                diagnostic.with_help(CONDITION_ASSIGN_HELP)
            }
            _ => self.explain_closer(diagnostic),
        }
    }

    /// The `(` that `declaration_sugar` inserts after a use of a constant.
    fn inserted_call(&self, cursor: usize) -> bool {
        self.tokens.get(cursor).is_some_and(|token| {
            token.kind == TokenKind::LParen && token.span.start == token.span.end
        })
    }

    /// `1 | 2..=4` stops at the dots and `2..=4 | 7` at the `|`.
    fn in_range_alternative(&self) -> bool {
        let at_bar = self.at(&TokenKind::Pipe);
        if !at_bar && !self.at_range_dots() {
            return false;
        }
        let mut earlier = self.tokens[..self.cursor]
            .iter()
            .rev()
            .map(|token| &token.kind)
            .take_while(|kind| {
                !matches!(
                    kind,
                    TokenKind::Comma | TokenKind::LBrace | TokenKind::FatArrow
                )
            });
        if at_bar {
            earlier.any(|kind| *kind == TokenKind::Dot)
        } else {
            earlier.any(|kind| *kind == TokenKind::Pipe)
        }
    }

    /// An operator spelled the way other languages spell it, found where the
    /// expression it should continue has already ended: `c ? a : b` (the `?`
    /// parses as propagation), `x as i64`, or the word operators `and`/`or`.
    fn foreign_operator_help(&self) -> Option<&'static str> {
        let previous = self
            .cursor
            .checked_sub(1)
            .and_then(|index| self.tokens.get(index))
            .map(|token| &token.kind);
        if (previous == Some(&TokenKind::Question) && !self.at(&TokenKind::RBrace))
            || self.at_named_hole()
        {
            return Some(TERNARY_HELP);
        }
        match &self.current().kind {
            TokenKind::Ident(word) if word == "as" => Some(CAST_HELP),
            TokenKind::Ident(word) if word == "and" => Some("logical and is `&&`"),
            TokenKind::Ident(word) if word == "or" => Some("logical or is `||`"),
            _ => None,
        }
    }

    /// `use std::io;` or `use crate::x;`: a path import from another language.
    pub(super) fn use_path_help(diagnostic: Diagnostic) -> Diagnostic {
        diagnostic.with_help(USE_HELP)
    }
}
