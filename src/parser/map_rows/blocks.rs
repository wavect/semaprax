//! `match m.get(k)`, `if let Some(row) = m.get(k)` and loops over a map of rows.
use super::uses::Range;
use super::*;

/// One arm of a `match`: its name for the row, and its value.
struct Arm {
    name: Option<String>,
    value: Range,
    block: bool,
}

impl Rewrite<'_> {
    /// The map and the key of `m.get(k)` at `at`, in front of a `{`.
    fn asks(&self, at: usize) -> Read<Option<(Place, Range)>> {
        let Some(place) = self.place(at)? else {
            return Ok(None);
        };
        let open = place.end + 2;
        if !self.is(place.end, &TokenKind::Dot)
            || self.word(place.end + 1) != Some("get")
            || !self.is(open, &TokenKind::LParen)
            || !self.is(self.close(open) + 1, &TokenKind::LBrace)
        {
            return Ok(None);
        }
        let key = (open + 1, self.close(open));
        Ok(Some((place, key)))
    }

    pub(super) fn if_let(&mut self, at: usize) -> Read<Option<usize>> {
        if self.word(at + 1) != Some("let")
            || self.word(at + 2) != Some("Some")
            || !self.is(at + 3, &TokenKind::LParen)
        {
            return Ok(None);
        }
        let close = self.close(at + 3);
        let Some((place, key)) = self.asks(close + 2)? else {
            return Ok(None);
        };
        let Some(name) = self.word(at + 4).filter(|_| close == at + 5) else {
            return self.no_form(close + 2, &place);
        };
        self.asked(&place, key)?;
        let open = key.1 + 1;
        let end = self.close(open);
        self.source(open, open + 1);
        self.enter();
        self.bind_row(&place, key, name, (open, end))?;
        self.tokens(open + 1, end + 1)?;
        Ok(Some(end + 1))
    }

    pub(super) fn choice(&mut self, at: usize) -> Read<Option<usize>> {
        let Some((place, key)) = self.asks(at + 1)? else {
            return Ok(None);
        };
        let open = key.1 + 1;
        let end = self.close(open);
        let (mut some, mut none) = (None, None);
        let mut from = open + 1;
        while from < end {
            let (name, arrow) = match self.word(from) {
                Some("Some") if self.is(from + 3, &TokenKind::RParen) => {
                    (self.word(from + 2).map(str::to_owned), from + 4)
                }
                Some("None" | "_") => (None, from + 1),
                _ => return self.no_form(at + 1, &place),
            };
            let of_row = self.word(from) == Some("Some");
            if !self.is(arrow, &TokenKind::FatArrow) || of_row && name.is_none() {
                return self.no_form(at + 1, &place);
            }
            let block = self.is(arrow + 1, &TokenKind::LBrace);
            let next = if block {
                self.close(arrow + 1) + 1
            } else {
                self.comma(arrow + 1, end)
            };
            let value = if block {
                (arrow + 2, next - 1)
            } else {
                (arrow + 1, next)
            };
            let arm = Arm { name, value, block };
            let known = if of_row { &mut some } else { &mut none };
            if known.replace(arm).is_some() {
                return self.no_form(at + 1, &place);
            }
            from = next + usize::from(self.is(next, &TokenKind::Comma));
        }
        let (Some(some), Some(none)) = (some, none) else {
            return self.no_form(at + 1, &place);
        };
        // Nothing takes the value of a `match` that stands between statements.
        let statement = self.starts(at) && !self.is(end + 1, &TokenKind::RBrace);
        self.asked(&place, key)?;
        for (index, arm) in [some, none].into_iter().enumerate() {
            self.put(if index == 0 { "{" } else { "else {" }, &[]);
            self.enter();
            if let Some(name) = &arm.name {
                self.bind_row(&place, key, name, arm.value)?;
            }
            self.tokens(arm.value.0, arm.value.1)?;
            if statement && !arm.block {
                // Behind the value: a discarded statement ends after it.
                let span = self.tokens[arm.value.1].span;
                self.output.push(Token {
                    kind: TokenKind::Semicolon,
                    span,
                });
            }
            self.leave();
            self.put("}", &[]);
        }
        Ok(Some(end + 1))
    }

    /// `for (k, v) in m`, `for v in m.values()`, `for k in m.keys()`.
    pub(super) fn visit(&mut self, at: usize) -> Read<Option<usize>> {
        let grouped = self.is(at + 1, &TokenKind::LParen);
        let first = at + 1 + usize::from(grouped);
        let paired = self.is(first + 1, &TokenKind::Comma);
        let last = if paired { first + 2 } else { first };
        let word = last + 1 + usize::from(grouped);
        if self.word(word) != Some("in") {
            return Ok(None);
        }
        let (Some(first), Some(last)) = (self.word(first), self.word(last)) else {
            return Ok(None);
        };
        let Some(place) = self.place(word + 1)? else {
            return Ok(None);
        };
        // A loop over one row is a loop over a list.
        if self.is(place.end, &TokenKind::LBracket) {
            if place.rows.nested() {
                let names = (first, if paired { last } else { "_" });
                return self
                    .visit_group((word + 1, place.end), &place, names)
                    .map(Some);
            }
            return Ok(None);
        }
        let mut open = place.end;
        let (mut key, mut row) = if paired { (first, last) } else { (first, "_") };
        if self.is(open, &TokenKind::Dot) {
            let plain = self.is(open + 2, &TokenKind::LParen) && self.close(open + 2) == open + 3;
            match self.word(open + 1).filter(|_| plain) {
                Some("values") if !paired => (key, row) = ("_", first),
                Some("keys") if !paired => {}
                Some("items" | "iter") if paired => {}
                _ => return self.no_form(word + 1, &place),
            }
            open += 4;
        }
        if !self.is(open, &TokenKind::LBrace) {
            return self.no_form(word + 1, &place);
        }
        let end = self.close(open);
        let read = row != "_" && (open..end).any(|at| self.word(at) == Some(row));
        if read && place.rows.nested() {
            return self.no_group(word + 1);
        }
        let [positions, _, rows] = self.three(&place);
        let named = key;
        let unread;
        if key == "_" && !read {
            unread = self.fresh(&format!("{}_key", place.name));
            key = &unread;
        }
        let key = self.name(key);
        if read {
            let spot = self.fresh(&format!("{}_spot", place.name));
            let (spot, row) = (self.name(&spot), self.name(row));
            let ty = self.name(&place.rows.row.join(" "));
            let items = self.name(if place.rows.wrapped() { ". items" } else { "" });
            self.put("for ( $0 , $1 ) in $2 {", &[&key, &spot, &positions]);
            self.put(
                "let $0 : $1 = $2 [ $3 as usize ] $4 ;",
                &[&row, &ty, &rows, &spot, &items],
            );
        } else {
            self.put("for $0 in $1 {", &[&key, &positions]);
        }
        self.enter();
        self.bind(named, None, false);
        self.bind(row, None, false);
        self.tokens(open + 1, end + 1)?;
        Ok(Some(end + 1))
    }
}
