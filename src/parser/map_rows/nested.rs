//! `Map<K, Map<string, V>>`: groups of entries (#3830).
//!
//! The three parts are those of every map of rows, but `rows` is one plain map
//! of all entries. Its key is the number of the group, of a fixed width, and
//! then the inner key. So the entries of a group stand together, in the order of
//! the inner keys, and no text of a key can reach into another group. `keys`
//! only counts the groups ever made: a number is never used again.
use super::uses::Range;
use super::*;

/// The number of the first group. All numbers have the same 13 digits: a run
/// cannot make the 9e12 groups that the next digit needs.
macro_rules! with_base {
    ($before:literal, $after:literal) => {
        concat!($before, " 1000000000000 ", $after)
    };
}

const GROUP_FORMS: &str = "a nested map has `m[k] = {};`, `m[k][w] = v;`, `m[k][w]`, \
                           `m[k].get_or(w, v)`, `m[k].contains_key(w)`, `m[k].len()`, \
                           `m[k].remove(w);`, `m.remove(k);`, `for k in m.keys()` and \
                           `for (w, v) in m[k]`";

/// The functions over the entries: the first place of a group, its size, the
/// whole key at a place, the inner key and the value there.
const FUNCTIONS: [(&str, &str); 5] = [
    (
        "grouped_first",
        "( cells : borrow Map < string , $1 > , mark : i64 ) -> usize { \
         let text = string_from_i64 ( mark ) ; \
         let mut low = 0usize ; let mut high = map_len ( cells ) ; \
         while low < high { \
         let middle = low + ( high - low ) / 2usize ; \
         let key = map_key_at ( cells , middle ) ; \
         let before = key < text ; \
         low = if before { middle + 1usize } else { low } ; \
         high = if before { high } else { middle } ; } low }",
    ),
    (
        "grouped_len",
        "( cells : borrow Map < string , $1 > , mark : i64 ) -> usize { \
         let low = $2 ( cells , mark ) ; let high = $2 ( cells , mark + 1 ) ; high - low }",
    ),
    (
        "grouped_key",
        "( cells : borrow Map < string , $1 > , index : usize ) -> string { \
         map_key_at ( cells , index ) }",
    ),
    (
        "grouped_name",
        "( cells : borrow Map < string , $1 > , index : usize ) -> string { \
         let key = map_key_at ( cells , index ) ; \
         let size = string_len ( key ) ; string_slice ( key , 13 , size ) }",
    ),
    (
        "grouped_value",
        "( cells : borrow Map < string , $1 > , index : usize ) -> $1 { \
         map_value_at ( cells , index ) }",
    ),
];

impl Rows {
    pub(super) fn nested(&self) -> bool {
        self.row[0] == "Map"
    }
}

impl Rewrite<'_> {
    /// The words of the inner map whose `Map` is at `at`, and the token behind.
    pub(super) fn inner_map(&self, at: usize) -> Option<(Vec<String>, usize)> {
        let value = self.word(at + 4)?;
        let admitted = self.word(at) == Some("Map")
            && self.is(at + 1, &TokenKind::Lt)
            && self.word(at + 2) == Some("string")
            && self.is(at + 3, &TokenKind::Comma)
            && (scalar(value) || value == "string")
            && self.is(at + 5, &TokenKind::Gt);
        let words = ["Map", "<", "string", ",", value, ">"];
        admitted.then(|| (words.map(str::to_owned).to_vec(), at + 6))
    }

    pub(super) fn no_group<T>(&self, at: usize) -> Read<T> {
        self.refuse(
            at,
            "this use of a group of a nested map has no form",
            GROUP_FORMS,
        )
    }

    /// The names of [`FUNCTIONS`] for the value type of `rows`.
    fn functions_of(&mut self, rows: &Rows) -> [Vec<Token>; 5] {
        let value = &rows.row[4];
        if !self.grouped.contains_key(value) {
            let names = FUNCTIONS.map(|(name, _)| self.fresh(name));
            self.grouped.insert(value.clone(), names);
        }
        let names = self.grouped[value].clone();
        names.map(|name| self.name(&name))
    }

    /// The functions at the end of the file.
    pub(super) fn finish_functions(&mut self) {
        if self.grouped.is_empty() {
            return;
        }
        let module = self.module();
        for (value, names) in std::mem::take(&mut self.grouped) {
            let value = self.name(&value);
            let first = self.name(&names[0]);
            for (name, (_, body)) in names.iter().zip(FUNCTIONS) {
                let mut id = self.code("@ id ( \"\" )", &[]);
                id[3].kind = TokenKind::String(format!("{module}.{name}"));
                let name = self.name(name);
                self.put("$0 fn $1", &[&id, &name]);
                self.put(body, &[&name, &value, &first]);
            }
        }
    }

    /// The key of the entry `inner` in the group `outer`. A name is copied; its
    /// length is read so that only a text is taken.
    fn cell(&mut self, place: &Place, outer: Range, inner: Range) -> Read<Vec<Token>> {
        let [at, ..] = self.three(place);
        let key = self.value(outer.0, outer.1)?;
        let name = self.value(inner.0, inner.1)?;
        let literal = name.len() == 1 && matches!(name[0].kind, TokenKind::String(_));
        Ok(if literal {
            self.code(
                with_base!("string_from_i64 (", "+ $0 [ $1 ] ) + $2"),
                &[&at, &key, &name],
            )
        } else if self.simple(inner) {
            self.code(
                with_base!(
                    "string_from_i64 (",
                    "+ $0 [ $1 ] + 0 * string_len ( $2 ) ) + $3 . to_string ( )"
                ),
                &[&at, &key, &name, &copy(&name)],
            )
        } else {
            self.code(
                with_base!("string_from_i64 (", "+ $0 [ $1 ] ) + ( $2 )"),
                &[&at, &key, &name],
            )
        })
    }

    /// `m[k][w] = v;`
    fn set_cell(&mut self, place: &Place, outer: Range, inner: Range, value: Range) -> Read<()> {
        // A block could end the group between the lookup and the write.
        if self.mentions_owner(place, value)
            && (value.0..value.1).any(|at| self.is(at, &TokenKind::Semicolon))
        {
            return self.refuse(
                value.0,
                "a block that names the nested map is the value of one of its entries",
                "evaluate the value first: `let next = …;`, then `m[k][w] = next;`",
            );
        }
        let cell = self.cell(place, outer, inner)?;
        let value = self.value(value.0, value.1)?;
        let [.., cells] = self.three(place);
        self.put("$0 [ $1 ] = $2 ;", &[&cells, &cell, &value]);
        Ok(())
    }

    /// Remove every entry of the group whose number is `spot`.
    fn clear(&mut self, place: &Place, spot: &[Token]) {
        let [first, len, key, ..] = self.functions_of(&place.rows);
        let [.., cells] = self.three(place);
        let [mark, from, left, gone] = ["mark", "from", "left", "gone"].map(|part| {
            let name = self.fresh(&format!("{}_{part}", place.name));
            self.name(&name)
        });
        self.put(with_base!("let $0 =", "+ $1 ;"), &[&mark, spot]);
        self.put(
            "let $0 = $1 ( $2 , $3 ) ; let mut $4 = $5 ( $2 , $3 ) ;",
            &[&from, &first, &cells, &mark, &left, &len],
        );
        self.put(
            "while $0 > 0usize { let $1 = $2 ( $3 , $4 ) ; $3 . remove ( $1 ) ; \
             $0 = $0 - 1usize ; }",
            &[&left, &gone, &key, &cells, &from],
        );
    }

    /// `m[k] = {};`: a new group, or the old one without entries.
    pub(super) fn set_group(&mut self, place: &Place, key: Range, value: Range) -> Read<()> {
        if !self.empty(value.0, value.1) {
            return self.refuse(
                value.0,
                "a group of a nested map starts empty",
                "write `m[k] = {};`, then `m[k][w] = v;` for each entry",
            );
        }
        let (key, spot) = self.capture_key(place, key)?;
        let spot = spot.unwrap_or_else(|| self.position(place, &key, false));
        let key = copy(&key);
        let [at, keys, _] = self.three(place);
        self.put("if $0 >= 0 {", &[&spot]);
        self.clear(place, &spot);
        self.put(
            "} else { $0 [ $1 ] = $2 . len ( ) as i64 ; $2 . push ( $1 ) ; }",
            &[&at, &key, &keys],
        );
        Ok(())
    }

    /// `m.remove(k);`
    pub(super) fn remove_group(&mut self, place: &Place, key: Range) -> Read<()> {
        let (key, spot) = self.capture_key(place, key)?;
        let spot = spot.unwrap_or_else(|| self.position(place, &key, false));
        let key = copy(&key);
        let [at, ..] = self.three(place);
        self.put("if $0 >= 0 {", &[&spot]);
        self.clear(place, &spot);
        self.put("$0 . remove ( $1 ) ; }", &[&at, &key]);
        Ok(())
    }

    /// What stands at `m[k]`; `end` is the `;` of a statement that starts there.
    pub(super) fn group(&mut self, at: usize, place: &Place, end: Option<usize>) -> Read<usize> {
        let close = self.close(place.end);
        let outer = (place.end + 1, close);
        let next = close + 1;
        if self.is(next, &TokenKind::Eq) {
            let Some(end) = end else {
                return self.no_group(at);
            };
            self.changes(at, place)?;
            self.set_group(place, outer, (next + 1, end))?;
            return Ok(end + 1);
        }
        if self.is(next, &TokenKind::LBracket) {
            let last = self.close(next);
            let inner = (next + 1, last);
            if self.is(last + 1, &TokenKind::Eq) {
                let Some(end) = end else {
                    return self.no_group(at);
                };
                self.changes(at, place)?;
                self.set_cell(place, outer, inner, (last + 2, end))?;
                return Ok(end + 1);
            }
            let cell = self.cell(place, outer, inner)?;
            let [.., cells] = self.three(place);
            self.put("$0 [ $1 ]", &[&cells, &cell]);
            return Ok(last + 1);
        }
        let open = next + 2;
        let method = self
            .word(next + 1)
            .filter(|_| self.is(next, &TokenKind::Dot) && self.is(open, &TokenKind::LParen));
        let Some(method) = method else {
            return self.no_group(at);
        };
        let last = self.close(open);
        let statement = end == Some(last + 1);
        let comma = self.comma(open + 1, last);
        let [.., cells] = self.three(place);
        match method {
            "contains_key" | "contains" | "has" | "get" if comma == last => {
                let cell = self.cell(place, outer, (open + 1, last))?;
                let method = self.name(method);
                self.put("$0 . $1 ( $2 )", &[&cells, &method, &cell]);
            }
            "get_or" if comma < last => {
                let cell = self.cell(place, outer, (open + 1, comma))?;
                let other = self.value(comma + 1, last)?;
                self.put("$0 . get_or ( $1 , $2 )", &[&cells, &cell, &other]);
            }
            "len" | "is_empty" if open + 1 == last => {
                let [_, len, ..] = self.functions_of(&place.rows);
                let [positions, ..] = self.three(place);
                let key = self.value(outer.0, outer.1)?;
                let size = self.code(
                    with_base!("$0 ( $1 ,", "+ $2 [ $3 ] )"),
                    &[&len, &cells, &positions, &key],
                );
                let form = if method == "len" {
                    "$0"
                } else {
                    "( $0 == 0usize )"
                };
                self.put(form, &[&size]);
            }
            "insert" | "set" | "put" if statement && comma < last => {
                self.changes(at, place)?;
                self.set_cell(place, outer, (open + 1, comma), (comma + 1, last))?;
                return Ok(last + 2);
            }
            "remove" | "delete" if statement && comma == last => {
                self.changes(at, place)?;
                let cell = self.cell(place, outer, (open + 1, last))?;
                self.put("$0 . remove ( $1 ) ;", &[&cells, &cell]);
                return Ok(last + 2);
            }
            _ => return self.no_group(at),
        }
        Ok(last + 1)
    }

    /// `for (w, v) in m[k] {`, where `path` is `m`. The body cannot change `m`.
    pub(super) fn visit_group(
        &mut self,
        path: Range,
        place: &Place,
        (word, value): (&str, &str),
    ) -> Read<usize> {
        let close = self.close(place.end);
        let open = close + 1;
        if !self.is(open, &TokenKind::LBrace) {
            return self.no_group(path.0);
        }
        let end = self.close(open);
        let key = self.value(place.end + 1, close)?;
        let [first, len, _, name_at, value_at] = self.functions_of(&place.rows);
        let [positions, _, cells] = self.three(place);
        let [mark, index, stop] = ["mark", "index", "stop"].map(|part| {
            let name = self.fresh(&format!("{}_{part}", place.name));
            self.name(&name)
        });
        self.put(
            with_base!("let $0 =", "+ $1 [ $2 ] ;"),
            &[&mark, &positions, &key],
        );
        self.put(
            "let mut $0 = $1 ( $2 , $3 ) ; let $4 = $0 + $5 ( $2 , $3 ) ; while $0 < $4 {",
            &[&index, &first, &cells, &mark, &stop, &len],
        );
        let used = |rewrite: &Self, name: &str| {
            name != "_" && (open..end).any(|at| rewrite.word(at) == Some(name))
        };
        if used(self, word) {
            let word = self.name(word);
            self.put(
                "let $0 : string = $1 ( $2 , $3 ) ;",
                &[&word, &name_at, &cells, &index],
            );
        }
        if used(self, value) {
            let (value, ty) = (self.name(value), self.name(&place.rows.row[4]));
            self.put(
                "let $0 : $1 = $2 ( $3 , $4 ) ;",
                &[&value, &ty, &value_at, &cells, &index],
            );
        }
        self.put("$0 = $0 + 1usize ;", &[&index]);
        self.fallback_maps.push((path, self.scope.len()));
        self.enter();
        self.bind(word, None, false);
        self.bind(value, None, false);
        self.tokens(open + 1, end + 1)?;
        self.fallback_maps.pop();
        Ok(end + 1)
    }
}
