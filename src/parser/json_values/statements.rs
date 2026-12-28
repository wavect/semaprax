//! `v["n"] = 3;`, `v.push(x);`, `let v: Json = { … };` and the loop over the
//! elements of a list.

use super::*;

/// `for x in v["list"].items() {`
pub(super) struct Visit {
    /// The name of the key of an object, and that of the element.
    key: Option<usize>,
    pub(super) name: usize,
    /// The name of the `Json`, and the token behind its path.
    pub(super) list: usize,
    end: usize,
    /// The `{` of the body.
    pub(super) open: usize,
}

impl<'a> Rewrite<'a> {
    /// The loop at `at`, if it visits a `Json`.
    pub(super) fn visit(&self, at: usize) -> Option<Visit> {
        let pair = self.is(at + 1, &TokenKind::LParen);
        let (key, name, list) = if pair {
            if !self.is(at + 3, &TokenKind::Comma) || !self.is(at + 5, &TokenKind::RParen) {
                return None;
            }
            (Some(at + 2), at + 4, at + 7)
        } else {
            (None, at + 1, at + 3)
        };
        if self.word(list - 1) != Some("in") {
            return None;
        }
        self.word(name)?;
        self.named(list)?;
        let mut end = list + 1;
        while self.is(end, &TokenKind::LBracket) {
            end = self.close(end) + 1;
        }
        let mut open = end;
        // `v.items()`, `v.iter()`: the elements themselves.
        if self.is(open, &TokenKind::Dot)
            && matches!(
                self.word(open + 1),
                Some("items" | "iter" | "entries" | "elements")
            )
            && self.is(open + 2, &TokenKind::LParen)
            && self.is(open + 3, &TokenKind::RParen)
        {
            open += 4;
        }
        self.is(open, &TokenKind::LBrace).then_some(Visit {
            key,
            name,
            list,
            end,
            open,
        })
    }

    /// Whether a statement can start at `at`.
    fn starts(&self, at: usize) -> bool {
        at > 0
            && matches!(
                self.tokens[at - 1].kind,
                TokenKind::Semicolon | TokenKind::LBrace | TokenKind::RBrace
            )
    }

    /// A statement at `at` with the token behind it, or `None` for what stays.
    pub(super) fn statement(&mut self, at: usize, end: usize) -> Read<Option<(Vec<Token>, usize)>> {
        match self.word(at) {
            Some("for") => return self.loop_over(at),
            Some("let") => {
                return Ok(match self.literal(at, end)? {
                    Some(form) => Some(form),
                    None => self.changing(at),
                })
            }
            Some(_) if self.starts(at) && self.named(at).is_some() => {}
            _ => return Ok(None),
        }
        let semicolon = self.find(at, end, &TokenKind::Semicolon);
        if semicolon >= end {
            return Ok(None);
        }
        let Some(path) = self.path(at, end)? else {
            return Ok(None);
        };
        let operator = matches!(
            self.tokens[path.end].kind,
            TokenKind::Plus | TokenKind::Minus | TokenKind::Star | TokenKind::Slash
        );
        if operator && self.is(path.end + 1, &TokenKind::Eq) {
            return self.refuse(
                at,
                "a `Json` holds numbers of two types, so it has no `+=`",
                "take the number out and write it back: `let n = v[key].as_i64().unwrap(); \
                 v[key] = n + 1;`",
            );
        }
        let (parent, key, value) = if self.is(path.end, &TokenKind::Eq) {
            let Some((node, key)) = path.parent else {
                return Ok(None);
            };
            (node, Some(key), (path.end + 1, semicolon))
        } else {
            let open = path.end + 2;
            if !self.is(path.end, &TokenKind::Dot) || !self.is(open, &TokenKind::LParen) {
                return Ok(None);
            }
            let close = self.close(open);
            if close + 1 != semicolon {
                return Ok(None);
            }
            match self.word(path.end + 1) {
                Some("push" | "append") => (path.node, None, (open + 1, close)),
                Some("set" | "insert") => {
                    let comma = self.find(open + 1, close, &TokenKind::Comma);
                    if comma >= close {
                        return Ok(None);
                    }
                    (path.node, Some((open + 1, comma)), (comma + 1, close))
                }
                _ => return Ok(None),
            }
        };
        if value.0 >= value.1 {
            return Ok(None);
        }
        if let Some((key, _)) =
            key.filter(|key| matches!(self.tokens[key.0].kind, TokenKind::Int(_)))
        {
            return self.refuse(
                key,
                "an element of a `Json` list is not replaced by its number",
                "build the list again with `list.push(x);`, or keep a `Vec` and write it as a \
                 `Json` at the end",
            );
        }
        let visited = self.names.iter().any(|held| match &held.part {
            Some((base, _)) => *base == path.base && held.from <= at && at < held.until,
            None => false,
        });
        if visited {
            return self.refuse(
                at,
                "a `Json` does not change while a loop visits its parts",
                "collect the changes in another `Json` and use that behind the loop",
            );
        }
        let anchor = self.tokens[at].span;
        let base = path.base;
        let mut output = Vec::new();
        let part = self.fresh();
        let made = self.value(value.0, value.1)?;
        output.extend(code(&format!("let {part} = _0;"), &[&made], anchor));
        let text = self.fresh();
        let (function, argument, key) = match key {
            None => ("json_push", "", Vec::new()),
            // The two calls read one key, so a computed one has a name.
            Some((from, to)) if from + 1 == to => ("json_set", "_1, ", self.range(from, to)?),
            Some((from, to)) => {
                let key = self.range(from, to)?;
                let name = self.fresh();
                output.extend(code(
                    &format!("let {name}: string = json_name(_0);"),
                    &[&key],
                    anchor,
                ));
                ("json_set", "_1, ", code(&name, &[], anchor))
            }
        };
        let node = self.fresh();
        output.extend(code(
            &format!(
                "let {node} = _0; \
                 let {text} = {function}_text(string_as_str({base}.text), {base}.nodes, {node}, \
                     {argument}string_as_str({part}.text)); \
                 {base}.nodes = {function}_nodes({base}.nodes, string_as_str({base}.text), \
                     {node}, {argument}{part}.nodes); \
                 {base}.text = {text};"
            ),
            &[&parent, &key],
            anchor,
        ));
        Ok(Some((output, semicolon + 1)))
    }

    /// `let mut v = json_parse(text)?;` with its type, which a change of a field asks
    /// for.
    fn changing(&self, at: usize) -> Option<(Vec<Token>, usize)> {
        let equals = at + 3;
        if self.word(at + 1) != Some("mut") || !self.is(equals, &TokenKind::Eq) {
            return None;
        }
        let semicolon = self.find(equals, self.tokens.len(), &TokenKind::Semicolon);
        if self.holds(equals + 1, semicolon) != Some(Holds::Json) {
            return None;
        }
        let name = &self.tokens[at..equals];
        let ty = code(": Json", &[], self.tokens[at + 2].span);
        Some(([name, &ty].concat(), equals))
    }

    /// `let v: Json = { … };`, `= [ … ];` and `= 3;`.
    fn literal(&mut self, at: usize, end: usize) -> Read<Option<(Vec<Token>, usize)>> {
        let name = at + 1 + usize::from(self.word(at + 1) == Some("mut"));
        let declared = self.word(name).is_some()
            && self.is(name + 1, &TokenKind::Colon)
            && self.word(name + 2) == Some(json::NAME)
            && self.is(name + 3, &TokenKind::Eq);
        let from = name + 4;
        if !declared || from >= end {
            return Ok(None);
        }
        let simple = matches!(
            self.tokens[from].kind,
            TokenKind::LBrace
                | TokenKind::LBracket
                | TokenKind::String(_)
                | TokenKind::Int(_)
                | TokenKind::Float(_)
                | TokenKind::Minus
        ) || matches!(self.word(from), Some("null" | "true" | "false"));
        let semicolon = self.find(from, end, &TokenKind::Semicolon);
        if !simple || semicolon >= end {
            return Ok(None);
        }
        let mut output = self.tokens[at..from].to_vec();
        output.extend(self.value(from, semicolon)?);
        Ok(Some((output, semicolon)))
    }

    /// The loop over the nodes of a list, or over the members of an object.
    fn loop_over(&mut self, at: usize) -> Read<Option<(Vec<Token>, usize)>> {
        let Some(visit) = self.visit(at) else {
            return Ok(None);
        };
        let Some(path) = self.path(visit.list, visit.end)? else {
            return Ok(None);
        };
        let close = self.close(visit.open);
        let element = self
            .names
            .iter()
            .find(|held| held.from == visit.open && held.part.is_some())
            .and_then(|held| held.part.clone());
        let Some((_, element)) = element else {
            return Ok(None);
        };
        let anchor = self.tokens[visit.list].span;
        let body = self.range(visit.open + 1, close)?;
        let base = &path.base;
        let fields = format!("string_as_str({base}.text), {base}.nodes");
        let (list, spot, last) = (self.fresh(), self.fresh(), self.fresh());
        let (object, value) = if visit.key.is_some() {
            (true, format!("{spot} + 1"))
        } else {
            (false, spot.clone())
        };
        let key = visit
            .key
            .and_then(|key| self.word(key))
            .filter(|key| *key != "_");
        let key = key.map_or(String::new(), |key| {
            format!("let {key} = json_unquoted(string_as_str({spot}_key));")
        });
        // The text of the key needs a name, as `json_unquoted` borrows it.
        let key = if key.is_empty() {
            key
        } else {
            format!("let {spot}_key = json_text({fields}, {spot}); {key}")
        };
        let template = format!(
            "let {list} = _0; \
             let mut {spot} = {list} + 1 + json_opens({fields}, {list}, {object}); \
             let {last} = json_next({base}.nodes, {list}); \
             while {spot} < {last} {{ \
                 {key} \
                 let {element} = {value}; \
                 {spot} = json_next({base}.nodes, {element}); \
                 _1 \
             }}"
        );
        Ok(Some((
            code(&template, &[&path.node, &body], anchor),
            close + 1,
        )))
    }
}
