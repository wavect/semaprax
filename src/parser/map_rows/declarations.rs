//! Records, functions and `let`, where a map of rows is declared.
use super::*;

impl Rewrite<'_> {
    pub(super) fn declarations(&mut self) {
        for at in 0..self.tokens.len() {
            let Some(name) = self.word(at) else {
                continue;
            };
            self.taken.insert(name.to_owned());
            if !self.is(at + 2, &TokenKind::LBrace) {
                continue;
            }
            let Some(ty) = self.word(at + 1) else {
                continue;
            };
            if name == "record" {
                self.records.insert(ty.to_owned());
            } else if name == "variant"
                && super::super::case_values::vector_words(self.tokens, at + 2, ty).is_some()
            {
                self.variants.insert(ty.to_owned());
            }
        }
    }

    /// `own` or `borrow` at `at`, one token or none.
    fn mode(&self, at: usize) -> usize {
        usize::from(matches!(self.word(at), Some("own" | "borrow")))
    }

    /// What the functions of the file take and return, and the fields of its
    /// records.
    pub(super) fn signatures(&mut self) {
        for at in 0..self.tokens.len() {
            let Some(name) = self.word(at + 1) else {
                continue;
            };
            if self.word(at) == Some("fn") && self.is(at + 2, &TokenKind::LParen) {
                let close = self.close(at + 2);
                let mut params = Vec::new();
                let mut from = at + 3;
                while from < close {
                    let ty = from + 2 + self.mode(from + 2);
                    params.push(self.rows_at(ty).map(|(rows, _)| rows));
                    from = self.declared(from, close) + 1;
                }
                let result = (self.is(close + 1, &TokenKind::Arrow))
                    .then(|| self.rows_at(close + 2))
                    .flatten()
                    .map(|(rows, _)| rows);
                self.functions
                    .entry(name.to_owned())
                    .and_modify(|known| *known = None)
                    .or_insert(Some(Signature { params, result }));
            }
        }
        let mut others = BTreeSet::new();
        for at in 0..self.tokens.len() {
            if self.word(at) != Some("record") || !self.is(at + 2, &TokenKind::LBrace) {
                continue;
            }
            for field in at + 3..self.close(at + 2) {
                let Some(name) = self.word(field) else {
                    continue;
                };
                if !self.is(field + 1, &TokenKind::Colon) {
                    continue;
                }
                let Some((rows, _)) = self.rows_at(field + 2) else {
                    others.insert(name.to_owned());
                    continue;
                };
                let known = self
                    .fields
                    .entry(name.to_owned())
                    .or_insert_with(|| Some(rows.clone()));
                if known.as_ref() != Some(&rows) {
                    *known = None;
                }
            }
        }
        for name in others {
            if let Some(known) = self.fields.get_mut(&name) {
                *known = None;
            }
        }
    }

    pub(super) fn record(&mut self, at: usize) -> usize {
        let close = self.close(at + 2);
        self.scope.clear();
        self.source(at, at + 3);
        let mut from = at + 3;
        while from < close {
            let end = self.declared(from, close);
            // `@id("…")`
            let identity = self.is(from, &TokenKind::At);
            let name = if identity { self.next(from + 2) } else { from };
            self.anchor = self.tokens[name].span;
            let rows = self.rows_at(name + 2).map(|(rows, _)| rows);
            if let (Some(field), Some(rows)) = (self.word(name), rows) {
                let names = self.part_names(field);
                let types = self.part_types(&rows);
                for ((part, field), ty) in PARTS.into_iter().zip(names).zip(types) {
                    if let (true, Some(TokenKind::String(id))) =
                        (identity, self.tokens.get(from + 3).map(|id| &id.kind))
                    {
                        let mut id_tokens = self.code("@ id ( \"\" )", &[]);
                        id_tokens[3].kind = TokenKind::String(format!("{id}.{part}"));
                        self.output.extend(id_tokens);
                    }
                    let field = self.name(&field);
                    self.put("$0 : $1 ,", &[&field, &ty]);
                }
            } else {
                self.source(from, end);
                if end < close {
                    self.source(end, end + 1);
                } else {
                    self.put(",", &[]);
                }
            }
            from = end + 1;
        }
        self.source(close, close + 1);
        close + 1
    }

    /// The signature of the function at `at`.
    pub(super) fn function(&mut self, at: usize) -> usize {
        let close = self.close(at + 2);
        self.scope.clear();
        self.source(at, at + 3);
        let mut from = at + 3;
        while from < close {
            let end = self.declared(from, close);
            self.anchor = self.tokens[from].span;
            let name = self.word(from).unwrap_or("").to_owned();
            let ty = from + 2 + self.mode(from + 2);
            let rows = self.rows_at(ty).map(|(rows, _)| rows);
            if let Some(rows) = &rows {
                let names = self.part_names(&name);
                let types = self.part_types(rows);
                let mode = copy(&self.tokens[from + 2..ty]);
                for (index, (part, ty)) in names.into_iter().zip(types).enumerate() {
                    let mut part = self.name(&part);
                    if index == 0 {
                        // A mode that the body decides is written behind the
                        // name with the text (`param_modes`).
                        part[0].span = self.tokens[from].span;
                    }
                    self.put("$0 : $1 $2", &[&part, &mode, &ty]);
                    if index < 2 {
                        self.put(",", &[]);
                    }
                }
            } else {
                self.source(from, end);
            }
            if end < close {
                self.source(end, end + 1);
            }
            self.bind(&name, rows, false);
            from = end + 1;
        }
        self.source(close, close + 1);
        self.result = None;
        if !self.is(close + 1, &TokenKind::Arrow) {
            return close + 1;
        }
        self.source(close + 1, close + 2);
        let Some((rows, end)) = self.rows_at(close + 2) else {
            return close + 2;
        };
        self.anchor = self.tokens[close + 2].span;
        let joined = self.joined(&rows);
        self.output.extend(joined);
        self.result = Some(rows);
        end
    }

    fn declare(&mut self, name: &str, mutable: bool, rows: &Rows, values: [Vec<Token>; 3]) {
        let names = self.part_names(name);
        let types = self.part_types(rows);
        for ((name, ty), value) in names.into_iter().zip(types).zip(values) {
            let name = self.name(&name);
            let word = self.name(if mutable { "mut" } else { "" });
            self.put("let $0 $1 : $2 = $3 ;", &[&word, &name, &ty, &value]);
        }
    }

    /// The `let` at `at`, where its value is a map of rows.
    pub(super) fn binding(&mut self, at: usize) -> Read<Option<usize>> {
        let mutable = self.word(at + 1) == Some("mut");
        let named = at + 1 + usize::from(mutable);
        let Some(name) = self.word(named).map(str::to_owned) else {
            return Ok(None);
        };
        let typed = self.is(named + 1, &TokenKind::Colon);
        let written = typed.then(|| self.rows_at(named + 2)).flatten();
        let plain = |rewrite: &mut Self| {
            rewrite.source(at, named + 1);
            rewrite.bind(&name, None, false);
            Ok(Some(named + 1))
        };
        let from = match &written {
            Some((_, end)) => end + 1,
            None if self.is(named + 1, &TokenKind::Eq) => named + 2,
            // A record that is taken apart has its fields read by the walk.
            None if !typed => return Ok(None),
            None => return plain(self),
        };
        let Some(end) = self.semicolon(named) else {
            return plain(self);
        };
        let place = self.place(from)?.filter(|place| place.end == end);
        let call = self
            .word(from)
            .filter(|_| self.is(from + 1, &TokenKind::LParen) && self.close(from + 1) + 1 == end)
            .and_then(|function| self.returned(function));
        let rows = match (written, &place, &call) {
            (Some((rows, _)), ..) => rows,
            (None, Some(place), _) => place.rows.clone(),
            (None, None, Some(rows)) => rows.clone(),
            _ => return plain(self),
        };
        if let Some(place) = place {
            let values = self.three(&place);
            self.declare(&name, mutable, &rows, values);
        } else if self.empty(from, end) {
            let values = self.empty_parts(&rows, from, end)?;
            self.declare(&name, mutable, &rows, values);
        } else if call.is_some() {
            let whole = self.fresh(&format!("{name}_map"));
            let whole = self.name(&whole);
            let joined = self.joined(&rows);
            self.put("let $0 : $1 =", &[&whole, &joined]);
            self.source(from, from + 1);
            self.tokens(from + 1, end)?;
            self.source(end, end + 1);
            self.anchor = self.tokens[at].span;
            let values = PARTS.map(|part| self.code(&format!("$0 . {part}"), &[&whole]));
            self.declare(&name, mutable, &rows, values);
        } else if self.is(from, &TokenKind::LBrace) && self.close(from) + 1 == end {
            let values = self.empty_parts(&rows, from, end)?;
            self.declare(&name, true, &rows, values);
            let place = Place {
                base: Vec::new(),
                name: name.clone(),
                rows: rows.clone(),
                mutable: true,
                end,
            };
            let close = end - 1;
            let mut key = from + 1;
            while key < close {
                let next = self.comma(key, close);
                let mut colon = key;
                while colon < next && !self.is(colon, &TokenKind::Colon) {
                    colon = self.next(colon);
                }
                if colon >= next {
                    return self.unknown_value(from);
                }
                self.anchor = self.tokens[key].span;
                self.set(&place, (key, colon), (colon + 1, next))?;
                key = next + 1;
            }
        } else {
            return self.unknown_value(from);
        }
        self.bind(&name, Some(rows), mutable);
        Ok(Some(end + 1))
    }

    fn unknown_value<T>(&self, at: usize) -> Read<T> {
        self.refuse(
            at,
            "this value of a map of records, cases or lists has no form",
            "write `{}`, `{\"a\": value}`, the name of a map, or a call of a function of this \
             file that returns one; in a branch, declare the map first and fill it there",
        )
    }

    /// A field of map type in a record literal: `teams: found` or `teams: {}`.
    pub(super) fn field(&mut self, at: usize, name: &str) -> Read<Option<usize>> {
        let Some(known) = self.fields.get(name) else {
            return Ok(None);
        };
        if self.member(at) && !self.is(at + 1, &TokenKind::LParen) {
            return self.refuse(
                at,
                &format!("the map of rows `{name}` is read behind a value without a name"),
                "bind the record or the map first: `let shop = shops[0];`, then `shop.stock[k]`",
            );
        }
        let listed = self.behind(at, &TokenKind::LBrace) || self.behind(at, &TokenKind::Comma);
        let open = self.layout.enclosing[at].filter(|open| self.is(*open, &TokenKind::LBrace));
        let Some(open) = open.filter(|_| listed) else {
            return Ok(None);
        };
        let of_record = open > 0
            && self
                .word(open - 1)
                .is_some_and(|word| word == "with" || self.records.contains(word));
        if !of_record {
            return Ok(None);
        }
        let Some(rows) = known.clone() else {
            return self.refuse(
                at,
                &format!("`{name}` is a map of rows in one record and another type in another"),
                "give the two fields different names",
            );
        };
        if !self.is(at + 1, &TokenKind::Colon) {
            return self.refuse(
                at,
                &format!("the map of rows `{name}` is taken out of a record by a pattern"),
                "take the field by its name: `let stock = shop.stock;`",
            );
        }
        let end = self.comma(at + 2, self.close(open));
        let place = self.place(at + 2)?.filter(|place| place.end == end);
        let values =
            match place {
                Some(place) if place.rows == rows => self.three(&place),
                _ if self.empty(at + 2, end) => self.empty_parts(&rows, at + 2, end)?,
                _ => return self.refuse(
                    at + 2,
                    &format!("this value of the map of rows `{name}` has no form"),
                    "write `{}` or the name of a map: `let stock = made();`, then `stock: stock`",
                ),
            };
        self.initialize(name, values);
        Ok(Some(end))
    }

    /// The three fields for the field `name` of a record literal.
    pub(super) fn initialize(&mut self, name: &str, values: [Vec<Token>; 3]) {
        for (index, (part, value)) in self.part_names(name).into_iter().zip(values).enumerate() {
            let part = self.name(&part);
            let comma = self.name(if index == 0 { "" } else { "," });
            self.put("$0 $1 : $2", &[&comma, &part, &value]);
        }
    }
}
