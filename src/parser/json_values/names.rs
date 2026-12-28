//! Which names hold a `Json`, from what the source declares: a parameter and a
//! `let` with that type, a `let` of a value that is one, the name in `Ok(v)` and
//! `Some(v)`, and the name of a loop over a list.

use super::*;

impl<'a> Rewrite<'a> {
    /// What the functions of the file return.
    pub(super) fn signatures(&mut self) {
        for at in 0..self.tokens.len() {
            if self.word(at) != Some("fn") {
                continue;
            }
            let Some(name) = self.word(at + 1) else {
                continue;
            };
            let open = self.find(at + 2, self.tokens.len(), &TokenKind::LParen);
            if open >= self.tokens.len() {
                continue;
            }
            let arrow = self.close(open) + 1;
            let result = self
                .is(arrow, &TokenKind::Arrow)
                .then(|| self.declared(arrow + 1))
                .flatten();
            self.functions.insert(name, result);
        }
    }

    /// The type at `at`.
    fn declared(&self, at: usize) -> Option<Holds> {
        match self.word(at)? {
            json::NAME if !self.is(at + 1, &TokenKind::Lt) => Some(Holds::Json),
            outer @ ("Result" | "Option")
                if self.is(at + 1, &TokenKind::Lt) && self.word(at + 2) == Some(json::NAME) =>
            {
                Some(if outer == "Result" {
                    Holds::Result
                } else {
                    Holds::Option
                })
            }
            _ => None,
        }
    }

    /// What the value `from..end` is.
    pub(super) fn holds(&self, from: usize, end: usize) -> Option<Holds> {
        if from >= end {
            return None;
        }
        if self.is(end - 1, &TokenKind::Question) {
            return self.holds(from, end - 1).map(|_| Holds::Json);
        }
        if self.is(from, &TokenKind::LParen) && self.close(from) + 1 == end {
            return self.holds(from + 1, end - 1);
        }
        let name = self.word(from)?;
        if name == "match" {
            return self.chosen(from + 1, end);
        }
        if self.named(from).is_some() {
            return self.read(from + 1, end);
        }
        // `Json::parse(x)` and `json!(x)`
        let made = match (name, self.word(from + 2)) {
            ("Json" | "JSON", Some(word)) if self.is(from + 1, &TokenKind::ColonColon) => {
                let holds = match word {
                    "parse" | "from_str" | "decode" => Holds::Result,
                    _ => Holds::Json,
                };
                Some((holds, from + 3))
            }
            ("json", _) if self.is(from + 1, &TokenKind::Bang) => Some((Holds::Json, from + 2)),
            _ => None,
        };
        let (holds, open) = match made {
            Some(made) => made,
            None => (self.returned(name)?, from + 1),
        };
        if !self.is(open, &TokenKind::LParen) {
            return None;
        }
        let close = self.close(open);
        if close + 1 == end {
            return Some(holds);
        }
        let taken = holds == Holds::Result
            && self.is(close + 1, &TokenKind::Dot)
            && matches!(self.word(close + 2), Some("unwrap" | "expect"))
            && self.is(close + 3, &TokenKind::LParen)
            && self.close(close + 3) + 1 == end;
        taken.then_some(Holds::Json)
    }

    /// What a call of `name` returns: a function of the file, or a provided one.
    fn returned(&self, name: &str) -> Option<Holds> {
        if let Some(own) = self.functions.get(name) {
            return *own;
        }
        match name {
            "json_parse" => Some(Holds::Result),
            "json_get" => Some(Holds::Option),
            "json_part" | "json_with" | "json_and" => Some(Holds::Json),
            _ if MAKERS.contains(&name) => Some(Holds::Json),
            _ => None,
        }
    }

    /// What stands behind a name of a `Json`: `["a"][0]`, `.get("a")`, nothing.
    fn read(&self, from: usize, end: usize) -> Option<Holds> {
        let mut at = from;
        while at < end && self.is(at, &TokenKind::LBracket) {
            at = self.close(at) + 1;
        }
        if at == end {
            return Some(Holds::Json);
        }
        if !self.is(at, &TokenKind::Dot) || !self.is(at + 2, &TokenKind::LParen) {
            return None;
        }
        if self.close(at + 2) + 1 != end {
            return None;
        }
        match self.word(at + 1)? {
            "get" => Some(Holds::Option),
            "clone" => Some(Holds::Json),
            _ => None,
        }
    }

    /// `match parsed { Ok(v) => v, Err(e) => { return 1; } }`: the arm that goes
    /// on has the name of the `Json` and nothing else.
    fn chosen(&self, from: usize, end: usize) -> Option<Holds> {
        let open = self.find(from, end, &TokenKind::LBrace);
        if open >= end || self.close(open) + 1 != end {
            return None;
        }
        self.holds(from, open)?;
        let goes_on = (open..end).any(|at| {
            matches!(self.word(at), Some("Ok" | "Some"))
                && self.is(at + 1, &TokenKind::LParen)
                && self.is(at + 3, &TokenKind::RParen)
                && self.is(at + 4, &TokenKind::FatArrow)
                && self.word(at + 5).is_some()
                && self.word(at + 5) == self.word(at + 2)
                && (self.is(at + 6, &TokenKind::Comma) || self.is(at + 6, &TokenKind::RBrace))
        });
        goes_on.then_some(Holds::Json)
    }

    fn bind(&mut self, name: &'a str, from: usize, until: usize) {
        self.names.push(Name {
            name,
            from,
            until,
            part: None,
        });
    }

    /// Every name in the order of the file, as a later one may come from an
    /// earlier one.
    pub(super) fn bindings(&mut self) {
        for at in 0..self.tokens.len() {
            match self.word(at) {
                Some("fn") => self.parameters(at),
                Some("let") => self.local(at),
                Some("match") => self.arms(at),
                Some("for") => self.visited(at),
                _ => {}
            }
        }
    }

    fn parameters(&mut self, at: usize) {
        let size = self.tokens.len();
        let open = self.find(at + 1, size, &TokenKind::LParen);
        if open >= size {
            return;
        }
        let close = self.close(open);
        let mut body = close + 1;
        while body < size
            && !self.is(body, &TokenKind::LBrace)
            && !matches!(self.word(body), Some("fn" | "record" | "variant" | "class"))
        {
            body += 1;
        }
        if !self.is(body, &TokenKind::LBrace) {
            return;
        }
        for index in open + 1..close {
            let Some(name) = self.word(index) else {
                continue;
            };
            if !self.is(index + 1, &TokenKind::Colon) {
                continue;
            }
            let mut ty = index + 2;
            while self.is(ty, &TokenKind::Amp)
                || matches!(self.word(ty), Some("borrow" | "own" | "mut"))
            {
                ty += 1;
            }
            if self.declared(ty) == Some(Holds::Json) {
                self.bind(name, index, self.close(body));
            }
        }
    }

    /// `let v = …;`, `let Ok(v) = … else { … };` and `if let Ok(v) = … { … }`.
    fn local(&mut self, at: usize) {
        let mut name = at + 1 + usize::from(self.word(at + 1) == Some("mut"));
        let pattern = matches!(self.word(name), Some("Ok" | "Some"))
            && self.is(name + 1, &TokenKind::LParen)
            && self.is(name + 3, &TokenKind::RParen);
        let block = pattern && at > 0 && matches!(self.word(at - 1), Some("if" | "while"));
        let size = self.tokens.len();
        let equals = self.find(name, size, &TokenKind::Eq);
        if equals >= size {
            return;
        }
        if pattern {
            name += 2;
        }
        let Some(word) = self.word(name) else {
            return;
        };
        let mut end = equals + 1;
        while end < size {
            let ends = match self.tokens[end].kind {
                TokenKind::Semicolon | TokenKind::RBrace | TokenKind::RParen => true,
                TokenKind::LBrace => block,
                _ => pattern && self.word(end) == Some("else"),
            };
            if ends {
                break;
            }
            end = self.next(end);
        }
        if end >= size {
            return;
        }
        let holds = self.holds(equals + 1, end);
        let (known, from, until) = if block {
            (
                holds.is_some_and(|holds| holds != Holds::Json),
                end,
                self.close(end),
            )
        } else {
            let from = self.find(end, size, &TokenKind::Semicolon);
            let until = self.layout.enclosing[at].map_or(size, |open| self.close(open));
            let known = if pattern {
                holds.is_some_and(|holds| holds != Holds::Json)
            } else {
                holds == Some(Holds::Json)
                    || self.is(name + 1, &TokenKind::Colon)
                        && self.declared(name + 2) == Some(Holds::Json)
            };
            (known, from, until)
        };
        if known {
            self.bind(word, from, until);
        }
    }

    /// The arms `Ok(v) => …` and `Some(v) => …` of a `match` at `at`.
    fn arms(&mut self, at: usize) {
        let size = self.tokens.len();
        let open = self.find(at + 1, size, &TokenKind::LBrace);
        if open >= size
            || !matches!(
                self.holds(at + 1, open),
                Some(Holds::Result | Holds::Option)
            )
        {
            return;
        }
        let close = self.close(open);
        let mut index = open + 1;
        while index < close {
            let arrow = self.find(index, close, &TokenKind::FatArrow);
            let mut end = arrow + 1;
            if self.is(end, &TokenKind::LBrace) {
                end = self.close(end) + 1;
            } else {
                end = self.find(end, close, &TokenKind::Comma);
            }
            let end = end.min(close);
            if matches!(self.word(index), Some("Ok" | "Some")) {
                if let (true, Some(name)) =
                    (self.is(index + 1, &TokenKind::LParen), self.word(index + 2))
                {
                    self.bind(name, arrow, end);
                }
            }
            index = end + usize::from(self.is(end, &TokenKind::Comma));
        }
    }

    /// `for x in v["list"] { … }` and `for (k, x) in v { … }`: `x` is a node of `v`.
    fn visited(&mut self, at: usize) {
        let Some(visit) = self.visit(at) else {
            return;
        };
        let node = self.fresh();
        let base = self
            .named(visit.list)
            .map(|held| held.part.as_ref().map_or(held.name, |(base, _)| *base));
        let until = self.close(visit.open);
        if let (Some(base), Some(name)) = (base, self.word(visit.name)) {
            self.names.push(Name {
                name,
                from: visit.open,
                until,
                part: Some((base, node)),
            });
        }
    }
}
