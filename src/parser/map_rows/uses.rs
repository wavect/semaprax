//! Each use of a map of rows: set, change, remove, read, and the whole map.
use super::*;

/// A key or a value in the file, from its first token to the one behind it.
pub(super) type Range = (usize, usize);

const NAME_THE_MAP: &str = "declare it with `let mut`; a parameter is copied first: \
                            `let mut changed = m;`";

impl Rewrite<'_> {
    /// Whether the value can stand twice: a name, a path or a literal.
    pub(super) fn simple(&self, (from, end): Range) -> bool {
        (from..end).all(|at| match self.tokens[at].kind {
            TokenKind::Ident(_)
            | TokenKind::Dot
            | TokenKind::Int(_)
            | TokenKind::Char(_)
            | TokenKind::String(_) => true,
            TokenKind::Minus => at == from && matches!(self.tokens[at + 1].kind, TokenKind::Int(_)),
            _ => false,
        })
    }

    /// The map is owned by a local or by a record rooted at a local.
    /// Without naming that owner the operand cannot relocate its rows.
    pub(super) fn mentions_owner(&self, place: &Place, (from, end): Range) -> bool {
        let owner = match place.base.first().map(|token| &token.kind) {
            Some(TokenKind::Ident(root)) => root,
            _ => &place.name,
        };
        (from..end).any(|at| self.word(at) == Some(owner.as_str()))
    }

    /// Capture the key before the row expression. A simple text place also
    /// needs a lookup on the original operand to enforce the map key type
    /// before `.to_string()` could turn a number into an accepted string.
    pub(super) fn capture_key(
        &mut self,
        place: &Place,
        key: Range,
    ) -> Read<(Vec<Token>, Option<Vec<Token>>)> {
        let value = self.value(key.0, key.1)?;
        let text = place.rows.key == "string";
        if !text
            && value.len() == 1
            && (matches!(value[0].kind, TokenKind::Int(_))
                || matches!(self.word(key.0), Some("true" | "false")))
        {
            return Ok((value, None));
        }
        let name = self.fresh(&format!("{}_key", place.name));
        let (name, ty) = (self.name(&name), self.name(&place.rows.key));
        let literal = value.len() == 1 && matches!(value[0].kind, TokenKind::String(_));
        if !text || literal {
            self.put("let $0 : $1 = $2 ;", &[&name, &ty, &value]);
        } else if self.simple(key) {
            let spot = self.position(place, &value, false);
            self.put(
                "let $0 : string = $1 . to_string ( ) ;",
                &[&name, &copy(&value)],
            );
            return Ok((name, Some(spot)));
        } else {
            self.put("let $0 : string = \"\" + ( $1 ) ;", &[&name, &value]);
        }
        Ok((name, None))
    }

    pub(super) fn position(&mut self, place: &Place, key: &[Token], required: bool) -> Vec<Token> {
        let [at, ..] = self.three(place);
        let spot = self.fresh(&format!("{}_spot", place.name));
        let spot = self.name(&spot);
        let find = if required {
            "let $0 = $1 [ $2 ] as usize ;"
        } else {
            "let $0 = $1 . get_or ( $2 , 0 - 1 ) ;"
        };
        self.put(find, &[&spot, &at, key]);
        spot
    }

    /// The row at the place `index`, as its list has it.
    fn stored(&mut self, place: &Place, index: &[Token]) -> Vec<Token> {
        let [.., rows] = self.three(place);
        if place.rows.wrapped() {
            let ty = self.row_type(&place.rows);
            self.code("vec_clone_at < $0 > ( $1 , $2 )", &[&ty, &rows, index])
        } else {
            self.code("$0 [ $1 ]", &[&rows, index])
        }
    }

    fn store(&mut self, place: &Place, index: &[Token], row: &[Token]) {
        let [.., rows] = self.three(place);
        if place.rows.wrapped() {
            let ty = self.row_type(&place.rows);
            self.put(
                "$0 = vec_replace < $1 > ( $0 , $2 , $3 ) ;",
                &[&rows, &ty, index, row],
            );
        } else {
            self.put("$0 [ $1 ] = $2 ;", &[&rows, index, row]);
        }
    }

    /// `m[k] = v;`
    pub(super) fn set(&mut self, place: &Place, key: Range, value: Range) -> Read<()> {
        if place.rows.nested() {
            return self.set_group(place, key, value);
        }
        let (key, initial) = self.capture_key(place, key)?;
        let stable = initial.filter(|_| !self.mentions_owner(place, value));
        let mut value = self.value(value.0, value.1)?;
        let ty = self.row_type(&place.rows);
        if place.rows.wrapped() {
            value = self.code("$0 { items : $1 }", &[&ty, &value]);
        }
        let row = self.fresh(&format!("{}_row", place.name));
        let row = self.name(&row);
        self.put("let $0 : $1 = $2 ;", &[&row, &ty, &value]);
        // The value may have inserted, removed or moved this row.
        let spot = stable.unwrap_or_else(|| self.position(place, &key, false));
        let key = copy(&key);
        self.put("if $0 >= 0 {", &[&spot]);
        let index = self.code("$0 as usize", &[&spot]);
        self.store(place, &index, &row);
        let [at, keys, rows] = self.three(place);
        self.put(
            "} else { $0 [ $1 ] = $2 . len ( ) as i64 ; $3 . push ( $1 ) ; $2 . push ( $4 ) ; }",
            &[&at, &key, &rows, &keys, &row],
        );
        Ok(())
    }

    /// `m[k].points += 2;`, `m[k].push(x);`: the tokens in `change` stand
    /// behind `m[k]`.
    fn change(&mut self, place: &Place, key: Range, change: Range) -> Read<()> {
        let key = self.value(key.0, key.1)?;
        let spot = self.position(place, &key, true);
        // Keep the stored key across a possible relocation. The checked
        // lookup above is the only evaluation of the source key.
        let saved = self.mentions_owner(place, change).then(|| {
            let [_, keys, _] = self.three(place);
            let name = self.fresh(&format!("{}_key", place.name));
            let (name, ty) = (self.name(&name), self.name(&place.rows.key));
            self.put("let $0 : $1 = $2 [ $3 ] ;", &[&name, &ty, &keys, &spot]);
            name
        });
        let mut value = self.stored(place, &spot);
        if place.rows.wrapped() {
            let held = self.fresh(&format!("{}_held", place.name));
            let (held, ty) = (self.name(&held), self.row_type(&place.rows));
            self.put("let $0 : $1 = $2 ;", &[&held, &ty, &value]);
            value = self.code("$0 . items", &[&held]);
        }
        let row = self.fresh(&format!("{}_row", place.name));
        let row = self.name(&row);
        let ty = self.name(&place.rows.row.join(" "));
        self.put("let mut $0 : $1 = $2 ;", &[&row, &ty, &value]);
        let change = self.value(change.0, change.1)?;
        self.put("$0 $1 ;", &[&row, &change]);
        let mut value = row;
        if place.rows.wrapped() {
            let ty = self.row_type(&place.rows);
            value = self.code("$0 { items : $1 }", &[&ty, &value]);
        }
        // A change needs an existing row both at the initial read and
        // at writeback. A removed key must not target its replacement.
        let spot = if let Some(key) = saved {
            self.position(place, &key, true)
        } else {
            spot
        };
        self.store(place, &spot, &value);
        Ok(())
    }

    /// `m.remove(k);`
    fn remove(&mut self, place: &Place, key: Range) -> Read<()> {
        if place.rows.nested() {
            return self.remove_group(place, key);
        }
        let (key, initial) = self.capture_key(place, key)?;
        let spot = initial.unwrap_or_else(|| self.position(place, &key, false));
        let key = copy(&key);
        let [at, keys, rows] = self.three(place);
        let [last, moved, row] = ["last", "moved", "row"].map(|part| {
            let name = self.fresh(&format!("{}_{part}", place.name));
            self.name(&name)
        });
        self.put(
            "if $0 >= 0 { let $1 = $2 . len ( ) - 1usize ;",
            &[&spot, &last, &rows],
        );
        let (ty, key_ty) = (self.row_type(&place.rows), self.name(&place.rows.key));
        let from = self.stored(place, &last);
        self.put(
            "if $0 as usize < $1 { let $2 : $3 = $4 [ $1 ] ; let $5 : $6 = $7 ;",
            &[&spot, &last, &moved, &key_ty, &keys, &row, &ty, &from],
        );
        self.put(
            "$0 [ $1 ] = $2 ; $3 [ $2 as usize ] = $1 ;",
            &[&at, &moved, &spot, &keys],
        );
        let index = self.code("$0 as usize", &[&spot]);
        self.store(place, &index, &row);
        self.put(
            "} $0 . pop ( ) ; $1 . pop ( ) ; $2 . remove ( $3 ) ; }",
            &[&keys, &rows, &at, &key],
        );
        Ok(())
    }

    /// `m[k]` as a value.
    fn row(&mut self, place: &Place, key: Range) -> Read<Vec<Token>> {
        if place.rows.nested() {
            return self.no_group(key.0);
        }
        let [at, _, rows] = self.three(place);
        let key = self.value(key.0, key.1)?;
        let items = self.name(if place.rows.wrapped() { ". items" } else { "" });
        Ok(self.code("$0 [ $1 [ $2 ] as usize ] $3", &[&rows, &at, &key, &items]))
    }

    fn simple_key(&self, key: Range) -> Read<()> {
        if !self.simple(key) {
            return self.refuse(
                key.0,
                "the key of a map of records, cases or lists is computed where it is read twice",
                "give the key a name first: `let key = …;`, then `m.get(key)`",
            );
        }
        Ok(())
    }

    /// `if m_at.contains_key(k)`, where the key is read again.
    pub(super) fn asked(&mut self, place: &Place, key: Range) -> Read<()> {
        self.simple_key(key)?;
        let [at, ..] = self.three(place);
        let key = self.value(key.0, key.1)?;
        self.put("if $0 . contains_key ( $1 )", &[&at, &key]);
        Ok(())
    }

    /// `m.get_or(k, value)`
    fn row_or(&mut self, place: &Place, key: Range, value: Range, behind: usize) -> Read<()> {
        if place.rows.nested() {
            return self.no_group(key.0);
        }
        if self.is(behind, &TokenKind::Dot) || self.is(behind, &TokenKind::LBracket) {
            return self.refuse(
                behind,
                "a row or its substitute has no name where a part of it is read",
                "give it a name first: `let row = m.get(key).unwrap_or(other);`",
            );
        }
        self.simple_key(key)?;
        // A map fallback is an eager argument even on a hit. Bind it inside
        // this expression so an enclosing lazy operand still skips both reads.
        self.put("{", &[]);
        let key = self.value(key.0, key.1)?;
        let spot = self.position(place, &key, false);
        let path = (place.end - place.base.len() - 1, place.end);
        self.fallback_maps.push((path, self.scope.len()));
        let value = self.value(value.0, value.1)?;
        self.fallback_maps.pop();
        let fallback = self.fresh(&format!("{}_fallback", place.name));
        let fallback = self.name(&fallback);
        let ty = self.name(&place.rows.row.join(" "));
        self.put("let $0 : $1 = $2 ;", &[&fallback, &ty, &value]);
        let [.., rows] = self.three(place);
        let items = self.name(if place.rows.wrapped() { ". items" } else { "" });
        self.put(
            "if $0 >= 0 { $1 [ $0 as usize ] $2 } else { $3 } }",
            &[&spot, &rows, &items, &fallback],
        );
        Ok(())
    }

    /// The saved position stays valid while the fallback runs. A write to
    /// the map or any enclosing record would invalidate it. Other fields,
    /// other roots and a shadowing local of the same name are independent.
    pub(super) fn check_fallback_write(&self, at: usize, end: usize) -> Read<()> {
        for &((from, behind), depth) in &self.fallback_maps {
            let width = end - at;
            if width <= behind - from
                && (0..width).all(|i| self.tokens[at + i].kind == self.tokens[from + i].kind)
                && !self
                    .scope
                    .iter()
                    .skip(depth)
                    .any(|bound| self.word(at) == Some(bound.name.as_str()))
            {
                return self.refuse(
                    at,
                    "a fallback or a loop changes the map that it is reading",
                    "evaluate the fallback before reading the map: `let other = …;`; for a \
                     loop, collect the changes in a `Vec` and make them behind it",
                );
            }
        }
        Ok(())
    }

    /// The row of `key` under `name` in the block that is written, where
    /// `within` reads it.
    pub(super) fn bind_row(
        &mut self,
        place: &Place,
        key: Range,
        name: &str,
        within: Range,
    ) -> Read<()> {
        if name != "_" && (within.0..within.1).any(|at| self.word(at) == Some(name)) {
            let row = copy(&self.row(place, key)?);
            let ty = self.name(&place.rows.row.join(" "));
            let name = self.name(name);
            self.put("let $0 : $1 = $2 ;", &[&name, &ty, &row]);
        }
        self.bind(name, None, false);
        Ok(())
    }

    pub(super) fn changes(&self, at: usize, place: &Place) -> Read<()> {
        if place.mutable {
            return self.check_fallback_write(at, place.end);
        }
        self.refuse(
            at,
            &format!("the map `{}` cannot be changed", place.name),
            NAME_THE_MAP,
        )
    }

    /// Whether the statement in `from..end` behind a row changes it: it assigns,
    /// or ends in the call of a method.
    fn changes_row(&self, from: usize, end: usize) -> bool {
        let mut at = from;
        while at < end {
            if self.is(at, &TokenKind::Eq) {
                return true;
            }
            at = self.next(at);
        }
        self.is(end - 1, &TokenKind::RParen) && {
            let open = self.close(end - 1);
            open >= from + 2 && self.is(open - 2, &TokenKind::Dot)
        }
    }

    /// Rewrite the use of the map `place` at `at`; the token behind it.
    pub(super) fn used(&mut self, at: usize, place: &Place) -> Read<usize> {
        let from = place.end;
        let end = self.starts(at).then(|| self.semicolon(from)).flatten();
        match self.tokens[from].kind {
            TokenKind::LBracket if place.rows.nested() => return self.group(at, place, end),
            TokenKind::LBracket => {
                let close = self.close(from);
                let key = (from + 1, close);
                if self.is(close + 1, &TokenKind::Eq) {
                    let Some(end) = end else {
                        return self.no_form(at, place);
                    };
                    self.changes(at, place)?;
                    self.set(place, key, (close + 2, end))?;
                    return Ok(end + 1);
                }
                if let Some(end) = end {
                    let inner = self.is(close + 1, &TokenKind::Dot)
                        || self.is(close + 1, &TokenKind::LBracket);
                    if inner && self.changes_row(close + 1, end) {
                        self.changes(at, place)?;
                        self.change(place, key, (close + 1, end))?;
                        return Ok(end + 1);
                    }
                }
                let row = self.row(place, key)?;
                self.output.extend(row);
                return Ok(close + 1);
            }
            TokenKind::Dot => return self.method(at, place, end),
            TokenKind::Eq => {
                return self.refuse(
                    at,
                    &format!("the map `{}` is assigned whole", place.name),
                    "give the new map a name of its own: `let next = …;`",
                )
            }
            _ => {}
        }
        let [positions, keys, rows] = self.three(place);
        if self.argument_of(at, place) {
            self.put("$0 , $1 , $2", &[&positions, &keys, &rows]);
            return Ok(from);
        }
        let open = self.layout.enclosing[at].filter(|open| *open > 0);
        let short = place.base.is_empty()
            && open.is_some_and(|open| {
                self.is(open, &TokenKind::LBrace)
                    && self
                        .word(open - 1)
                        .is_some_and(|word| word == "with" || self.records.contains(word))
            })
            && (self.behind(at, &TokenKind::LBrace) || self.behind(at, &TokenKind::Comma))
            && self.fields.get(&place.name) == Some(&Some(place.rows.clone()));
        if short {
            self.initialize(&place.name, [positions, keys, rows]);
            return Ok(from);
        }
        if self.result.as_ref() == Some(&place.rows) && self.result_at(at, from) {
            let joined = self.joined(&place.rows);
            self.put(
                "$0 { at : $1 , keys : $2 , rows : $3 }",
                &[&joined, &positions, &keys, &rows],
            );
            return Ok(from);
        }
        self.no_form(at, place)
    }

    /// Whether the map at `at` is a whole argument of a function of the file
    /// that takes such a map there.
    fn argument_of(&self, at: usize, place: &Place) -> bool {
        let Some(open) = self.layout.enclosing[at] else {
            return false;
        };
        if open == 0 || !self.is(open, &TokenKind::LParen) {
            return false;
        }
        let whole = (self.behind(at, &TokenKind::LParen) || self.behind(at, &TokenKind::Comma))
            && (self.is(place.end, &TokenKind::Comma) || self.is(place.end, &TokenKind::RParen));
        let method = open > 1 && self.is(open - 2, &TokenKind::Dot);
        let function = self.word(open - 1).filter(|_| whole && !method);
        let Some(Some(signature)) = function.and_then(|name| self.functions.get(name)) else {
            return false;
        };
        let mut index = 0usize;
        let mut from = self.comma(open + 1, at);
        while from < at {
            index += 1;
            from = self.comma(from + 1, at);
        }
        matches!(signature.params.get(index), Some(Some(rows)) if *rows == place.rows)
    }

    fn method(&mut self, at: usize, place: &Place, end: Option<usize>) -> Read<usize> {
        let dot = place.end;
        let open = dot + 2;
        let Some(name) = self
            .word(dot + 1)
            .filter(|_| self.is(open, &TokenKind::LParen))
        else {
            return self.no_form(at, place);
        };
        let close = self.close(open);
        let argument = (open + 1, close);
        let statement = end == Some(close + 1);
        match name {
            "len" | "is_empty" | "contains_key" | "contains" | "has" | "keys" => {
                let [positions, ..] = self.three(place);
                self.output.extend(positions);
                Ok(dot)
            }
            "insert" | "set" | "put" if statement => {
                self.changes(at, place)?;
                let comma = self.comma(open + 1, close);
                if comma == close {
                    return self.no_form(at, place);
                }
                self.set(place, (open + 1, comma), (comma + 1, close))?;
                Ok(close + 2)
            }
            "remove" | "delete" if statement => {
                self.changes(at, place)?;
                self.remove(place, argument)?;
                Ok(close + 2)
            }
            "get_or" => {
                let comma = self.comma(open + 1, close);
                if comma == close {
                    return self.no_form(at, place);
                }
                self.row_or(place, (open + 1, comma), (comma + 1, close), close + 1)?;
                Ok(close + 1)
            }
            "get"
                if self.is(close + 1, &TokenKind::Dot)
                    && self.is(close + 3, &TokenKind::LParen) =>
            {
                let end = self.close(close + 3) + 1;
                match self.word(close + 2) {
                    Some("unwrap") => {
                        let row = self.row(place, argument)?;
                        self.output.extend(row);
                    }
                    Some("unwrap_or") => {
                        self.row_or(place, argument, (close + 4, end - 1), end)?;
                    }
                    Some(asked @ ("is_some" | "is_none")) => {
                        let [positions, ..] = self.three(place);
                        let key = self.value(open + 1, close)?;
                        let not = self.name(if asked == "is_none" { "!" } else { "" });
                        self.put("$0 $1 . contains_key ( $2 )", &[&not, &positions, &key]);
                    }
                    _ => return self.no_form(at, place),
                }
                Ok(end)
            }
            _ => self.no_form(at, place),
        }
    }

    pub(super) fn no_form<T>(&self, at: usize, place: &Place) -> Read<T> {
        self.refuse(
            at,
            &format!(
                "this use of `{}`, a map of records, cases or lists, has no form",
                place.name
            ),
            FORMS,
        )
    }
}
