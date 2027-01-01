//! Type syntax: named and primitive types, `[u8; N]` arrays, `Slice<u8>`,
//! generic parameter lists, and explicit type-argument lists. Split out of
//! `parser.rs` so the grammar root stays under its module-size budget; the
//! methods are ordinary `Parser` methods and share its private state.

use crate::ast::{
    Expr, ExprKind, FieldRequirement, FunctionAnnex, ModuleUseKind, Span, Type,
    TypeParameterDeclaration,
};
use crate::diagnostic::Diagnostic;
use crate::lexer::TokenKind;

use super::Parser;

impl Parser {
    // Refuse the binder itself, even when no literal mentions this width.
    // Functions and values have a different namespace.
    pub(super) fn type_binding(&mut self, description: &str) -> Result<(String, Span), Diagnostic> {
        let (name, span) = self.ident(description)?;
        if name == "u32" {
            return Err(Diagnostic::error(
                "SPX-S113",
                "type name `u32` is reserved for the unsigned 32-bit scalar",
                span,
            )
            .at_path(&self.path)
            .with_help(
                "rename the declared type, type parameter or local type alias and its uses",
            ));
        }
        Ok((name, span))
    }

    pub(super) fn module_use_alias(
        &mut self,
        kind: ModuleUseKind,
    ) -> Result<(String, Span), Diagnostic> {
        if kind == ModuleUseKind::Type {
            self.type_binding("workspace module use alias")
        } else {
            self.ident("workspace module use alias")
        }
    }

    pub(super) fn ty(&mut self) -> Result<Type, Diagnostic> {
        // Count edges, so a leaf below exactly 128 constructors is legal.
        // Function results recurse after the parameter list has closed.
        let limit = super::depth::MAX_SOURCE_NESTING;
        if self.type_depth > limit {
            return Err(self
                .error_here(
                    "SPX-P207",
                    format!("source nesting depth exceeds the admitted maximum ({limit})"),
                )
                .with_help(
                    "split deeply nested function or generic types into simpler declarations",
                ));
        }
        self.type_depth += 1;
        let result = self.type_inner();
        self.type_depth -= 1;
        result
    }

    fn type_inner(&mut self) -> Result<Type, Diagnostic> {
        if let Some(diagnostic) = self.unit_type() {
            return Err(diagnostic);
        }
        if let Some(diagnostic) = self.tuple_type_refusal() {
            return Err(diagnostic);
        }
        let pair = self.at_keyword("FnOnceI64Pair");
        let mixed = pair || self.at_keyword("FnOnceI64");
        let once = mixed || self.at_keyword("FnOnce");
        let mutable = self.at_keyword("FnMutI64");
        if once || mutable || self.at_keyword("fn") {
            self.bump();
            self.expect(&TokenKind::LParen, "`(` after `fn` in function type")?;
            let mut parameters = Vec::new();
            if !self.at(&TokenKind::RParen) {
                loop {
                    parameters.push(self.ty()?);
                    if self.at(&TokenKind::RParen) {
                        break;
                    }
                    if !self.take(&TokenKind::Comma) || self.at(&TokenKind::RParen) {
                        return Err(self.error_here(
                            "SPX-P106",
                            "function parameters require comma-separated types without a trailing comma",
                        ));
                    }
                }
            }
            self.expect(&TokenKind::RParen, "`)` after function type parameters")?;
            self.expect(&TokenKind::Arrow, "`->` after function type parameters")?;
            let result = self.ty()?;
            if once || mutable {
                let expected_parameters = if mutable { 1 } else { 0 };
                if parameters.len() != expected_parameters
                    || parameters.iter().any(|parameter| *parameter != Type::I64)
                    || result != Type::I64
                {
                    return Err(self.error_here(
                        "SPX-T308",
                        if mutable {
                            "the mutable callable profile requires `FnMutI64(i64) -> i64`"
                        } else {
                            "the affine callable profile requires `FnOnce() -> i64`"
                        },
                    ));
                }
                return Ok(if mutable {
                    Type::MutFunctionI64
                } else if pair {
                    Type::OnceFunctionI64Pair
                } else if mixed {
                    Type::OnceFunctionI64
                } else {
                    Type::OnceFunction
                });
            }
            return Ok(Type::Function {
                parameters,
                result: Box::new(result),
            });
        }
        if self.take(&TokenKind::LBracket) {
            let (element, _) = self.qualified_ident("fixed-array element type")?;
            if element != "u8" {
                return Err(self.error_here(
                    "SPX-T268",
                    "Portable Indexed Byte Data v1 admits only fixed `[u8; N]` arrays",
                ));
            }
            self.expect(&TokenKind::Semicolon, "`;` after fixed-array element type")?;
            let length = self.fixed_array_count()?;
            self.expect(&TokenKind::RBracket, "`]` after fixed-array length")?;
            return Ok(Type::ArrayU8(length));
        }
        let (name, _) = self.qualified_ident("type")?;
        if name == "Slice" {
            self.expect(&TokenKind::Lt, "`<` after `Slice`")?;
            let (element, _element_span) = self.qualified_ident("slice element type")?;
            if element != "u8" {
                return Err(self.error_here(
                    "SPX-T268",
                    "Portable Indexed Byte Data v1 admits only `Slice<u8>`",
                ));
            }
            self.expect(&TokenKind::Gt, "`>` after `Slice<u8`")?;
            return Ok(Type::SliceU8);
        }
        if name == "Map" {
            return self.string_map_type();
        }
        let is_primitive = matches!(
            name.as_str(),
            "i64"
                | "i32"
                | "u32"
                | "u8"
                | "usize"
                | "char"
                | "f32"
                | "f64"
                | "bool"
                | "string"
                | "str"
                | "Bytes"
        );
        if is_primitive && self.at(&TokenKind::Lt) {
            return Err(self.error_here(
                "SPX-P106",
                format!("primitive type `{name}` does not accept generic arguments"),
            ));
        }
        match name.as_str() {
            "i64" => Ok(Type::I64),
            "i32" => Ok(Type::I32),
            "u32" => Ok(Type::U32),
            "u8" => Ok(Type::U8),
            "usize" => Ok(Type::Usize),
            "char" => Ok(Type::Char),
            "f32" => Ok(Type::F32),
            "f64" => Ok(Type::F64),
            "bool" => Ok(Type::Bool),
            "string" => Ok(Type::String),
            "Bytes" => Ok(Type::Bytes),
            "str" => Ok(Type::Str),
            _ => Ok(Type::Named {
                name,
                arguments: self.type_arguments()?,
            }),
        }
    }

    /// String Collections v1: `Map<string, i64>` is the one admitted map
    /// instantiation. Any other spelling, including a bare `Map`, is refused
    /// here with one stable diagnostic that names the admitted form.
    fn string_map_type(&mut self) -> Result<Type, Diagnostic> {
        let refusal = |parser: &Self, found: String, help: &str| {
            parser
                .error_previous(
                    "SPX-T274",
                    format!("Map v2 requires string/i64/bool keys and scalar/String values, not `{found}`"),
                )
                .with_help(help)
        };
        let forms = "write `Map<K, V>` with K string/i64/bool and V string or a scalar";
        if !self.at(&TokenKind::Lt) {
            return Err(refusal(self, "Map".to_owned(), forms));
        }
        let arguments = self.type_arguments()?;
        if arguments.as_slice() == [Type::String, Type::I64] {
            return Ok(Type::StringMap);
        }
        let help = match arguments.first() {
            Some(Type::Char) => {
                "write `Map<string, V>`: a `char` is a key of it as the text of that one \
                 character, as in `m[c] = m.get_or(c, 0) + 1;`"
            }
            Some(Type::Usize | Type::I32 | Type::U8) => {
                "write `Map<i64, V>` and convert each key, as in `m[n as i64]`"
            }
            // The nested maps with a form are gone by now (`map_rows::nested`).
            _ if matches!(arguments.get(1), Some(Type::StringMap))
                || matches!(arguments.get(1), Some(Type::Named { name, .. }) if name == "Map") =>
            {
                "write `Map<K, Map<string, V>>` with K string/i64/bool and V string or a scalar; \
                 an inner `i64` key is the text `string_from_i64(n)`"
            }
            // A list as the value: the lists are rows (#3058).
            _ if matches!(arguments.get(1), Some(Type::Named { name, .. }) if name == "Vec") => {
                "keep the lists as the rows of a `Vec<Vec<T>>` and the place of each in a \
                 `Map<string, i64>`: `m[key] = rows.len() as i64; rows.push([1]);`, then \
                 `rows[m[key]].push(2);` and `rows[m[key]].len()`"
            }
            _ if matches!(arguments.get(1), Some(Type::Named { .. })) => {
                "a value is a scalar, a text, a record of this file, or a `Vec` of one of those; \
                 keep others in a `Vec<T>` and the place of each in a `Map<string, i64>`: \
                 `m[key] = v.len() as i64; v.push(value);`, then `v[m[key]].price`"
            }
            _ => forms,
        };
        let cases = self.map_of_cases_help(&arguments);
        let found = Type::Named {
            name: "Map".to_owned(),
            arguments,
        };
        if crate::map_ops::ast_collection(&found) {
            return Ok(found);
        }
        Err(refusal(
            self,
            found.to_string(),
            cases.as_deref().unwrap_or(help),
        ))
    }

    /// The form to write for a `Map` whose key or value is a variant of this
    /// file or an `Option` (#3055). A `Map` holds one scalar or one text for a
    /// key; a vector holds the cases.
    fn map_of_cases_help(&self, arguments: &[Type]) -> Option<String> {
        let variant = |ty: &Type| match ty {
            Type::Named { name, arguments }
                if arguments.is_empty() && self.declares_variant(name) =>
            {
                Some(name.clone())
            }
            _ => None,
        };
        let [key, value] = arguments else {
            return None;
        };
        if let Some(name) = variant(key) {
            return Some(format!(
                "a `Map` has no variant as its key: give each case of `{name}` a number in a \
                 function, `fn number(value: {name}) -> i64 {{ match value {{ … }} }}`, and write \
                 `Map<i64, V>` with `m[number(value)]`"
            ));
        }
        if !crate::map_ops::ast_key(key) {
            return None;
        }
        if let Some(name) = variant(value) {
            return Some(format!(
                "`{name}` does not fit a map row. A local variant may have at most seven \
                 payload fields across all cases, each a Copy scalar or a reference to itself. \
                 Write `Map<{key}, i64>` with a case number for each key and keep other data separately"
            ));
        }
        match value {
            Type::Named { name, arguments } if name == "Option" => match arguments.as_slice() {
                [inner] if crate::map_ops::ast_value(inner) => Some(format!(
                    "a `Map` holds no `Option`: a key that is absent is the `None`; write \
                     `Map<{key}, {inner}>` and read it with `match m.get(key) {{ Some(v) => …, \
                     None => … }}`"
                )),
                _ => None,
            },
            _ => None,
        }
    }

    pub(super) fn function_type_parameters(
        &mut self,
    ) -> Result<(Vec<TypeParameterDeclaration>, Option<FunctionAnnex>), Diagnostic> {
        if !self.at(&TokenKind::Lt)
            || !matches!(
                self.tokens.get(self.cursor + 2).map(|t| &t.kind),
                Some(TokenKind::Colon)
            )
        {
            return self.type_parameters().map(|parameters| (parameters, None));
        }
        self.bump();
        let (name, span) = self.type_binding("generic type parameter")?;
        self.expect(&TokenKind::Colon, "`:` before type parameter bound")?;
        // `has` before `>` is still a protocol of that name.
        let bound = if self.at_keyword("has") && self.follows(|_| true) {
            self.bump();
            FunctionAnnex::FieldBound(self.required_fields()?)
        } else {
            FunctionAnnex::ProtocolBound(self.ident("protocol name")?.0)
        };
        self.expect(&TokenKind::Gt, "`>` after type parameter bound")?;
        Ok((vec![TypeParameterDeclaration { name, span }], Some(bound)))
    }

    /// `amount: i64, label: string` after `has`.
    fn required_fields(&mut self) -> Result<Vec<FieldRequirement>, Diagnostic> {
        let mut fields: Vec<FieldRequirement> = Vec::new();
        loop {
            if fields.len() == 16 {
                return Err(self.error_here("SPX-P106", "a bound requires at most 16 fields"));
            }
            let (name, span) = self.ident("required field name")?;
            if fields.iter().any(|field| field.name == name) {
                return Err(Diagnostic::error(
                    "SPX-P106",
                    format!("field `{name}` is required twice"),
                    span,
                )
                .at_path(&self.path));
            }
            self.expect(&TokenKind::Colon, "`:` after required field name")?;
            let ty = self.ty()?;
            fields.push(FieldRequirement { name, ty });
            if !self.take(&TokenKind::Comma) {
                return Ok(fields);
            }
        }
    }

    /// What may stand between the name of a record or variant and its `{`: type
    /// parameters, then the `: Eq` opt-in to structural equality.
    pub(super) fn copy_type_header(
        &mut self,
    ) -> Result<(Vec<TypeParameterDeclaration>, Option<Type>), Diagnostic> {
        let parameters = self.type_parameters()?;
        if !self.take(&TokenKind::Colon) {
            return Ok((parameters, None));
        }
        let (name, span) = self.ident("`Eq` after `:`")?;
        if name != "Eq" {
            return Err(Diagnostic::error(
                "SPX-P106",
                format!("a record or variant can derive only `Eq`, not `{name}`"),
                span,
            )
            .at_path(&self.path)
            .with_help("write `: Eq` to admit `==` and `!=`, or remove the `:`"));
        }
        let arguments = Vec::new();
        Ok((parameters, Some(Type::Named { name, arguments })))
    }

    pub(super) fn type_parameters(&mut self) -> Result<Vec<TypeParameterDeclaration>, Diagnostic> {
        if !self.take(&TokenKind::Lt) {
            return Ok(Vec::new());
        }
        if self.at(&TokenKind::Gt) {
            return Err(self.error_here("SPX-P106", "generic parameter list cannot be empty"));
        }
        let mut parameters = Vec::new();
        loop {
            if !matches!(self.current().kind, TokenKind::Ident(_)) {
                return Err(self.error_here("SPX-P106", "expected generic type parameter"));
            }
            let (name, span) = self.type_binding("generic type parameter")?;
            parameters.push(TypeParameterDeclaration { name, span });
            if self.at(&TokenKind::Gt) {
                break;
            }
            if !self.take(&TokenKind::Comma) || self.at(&TokenKind::Gt) {
                return Err(self.error_here(
                    "SPX-P106",
                    "generic type parameters require comma-separated names without a trailing comma",
                ));
            }
        }
        self.expect(&TokenKind::Gt, "`>` after generic type parameters")?;
        Ok(parameters)
    }

    pub(super) fn type_arguments(&mut self) -> Result<Vec<Type>, Diagnostic> {
        if !self.take(&TokenKind::Lt) {
            return Ok(Vec::new());
        }
        if self.at(&TokenKind::Gt) {
            return Err(self.error_here("SPX-P106", "generic argument list cannot be empty"));
        }
        let mut arguments = Vec::new();
        loop {
            if self.at(&TokenKind::Comma) {
                return Err(self.error_here("SPX-P106", "expected generic type argument"));
            }
            arguments.push(self.ty()?);
            if self.at(&TokenKind::Gt) {
                break;
            }
            if !self.take(&TokenKind::Comma) || self.at(&TokenKind::Gt) {
                return Err(self.error_here(
                    "SPX-P106",
                    "generic type arguments require comma-separated types without a trailing comma",
                ));
            }
        }
        self.expect(&TokenKind::Gt, "`>` after generic type arguments")?;
        Ok(arguments)
    }
}

pub(super) fn expression_path(expression: &Expr) -> Option<String> {
    match &expression.kind {
        ExprKind::Var(name) => Some(name.clone()),
        ExprKind::Project { base, field, .. } => {
            let mut path = expression_path(base)?;
            path.push('.');
            path.push_str(field);
            Some(path)
        }
        _ => None,
    }
}

impl Parser {
    pub(super) fn fixed_array_count(&mut self) -> Result<u32, Diagnostic> {
        let token = self.bump().clone();
        let value = match token.kind {
            TokenKind::Int(value) if value >= 0 => u32::try_from(value).ok(),
            _ => None,
        }
        .filter(|value| *value <= 65_536)
        .ok_or_else(|| {
            Diagnostic::error(
                "SPX-T261",
                "fixed byte-array length must be a decimal constant in 0..=65536",
                token.span,
            )
            .at_path(&self.path)
        })?;
        Ok(value)
    }
}
