//! Negative filter only. File::parse_if still decides which sources provide
//! imports. Avoid the extra lex for small files, even if they have a header.
use super::{lexer, BTreeSet, TokenKind, LABEL};

const LIMIT: usize = 256;

#[cfg(test)]
thread_local! {
    // Bytes examined for a terminator, then bytes submitted to the lexer.
    static PROBE: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
}

pub(super) fn unrelated(source: &str, wanted: &BTreeSet<String>) -> bool {
    if source.len() <= LIMIT {
        return false;
    }
    // A byte cap may split a scalar. Only slice the str at an ASCII semicolon.
    let end = source.as_bytes()[..LIMIT]
        .iter()
        .position(|&b| b == b';')
        .map(|i| i + 1);
    #[cfg(test)]
    {
        let (search, lex) = PROBE.get();
        PROBE.set((search + end.unwrap_or(LIMIT), lex + end.unwrap_or(0)));
    }
    end.and_then(|end| explicit(&source[..end]))
        .is_some_and(|module| !wanted.contains(module))
}

/// Require exactly the explicit, terminated subset of Parser::module_header.
/// A semicolon in a comment cannot supply the terminator token. An omitted
/// header can derive its identity from the file path, so always defer it.
fn explicit(prefix: &str) -> Option<&str> {
    let mut tokens = lexer::lex(prefix, LABEL).ok()?.into_iter();
    if !matches!(tokens.next()?.kind, TokenKind::Ident(word) if word == "module") {
        return None;
    }
    let first = tokens.next()?;
    if !matches!(first.kind, TokenKind::Ident(_)) {
        return None;
    }
    // Only borrow a contiguous name. Leave dots separated by comments or
    // whitespace to the full parser, which joins the components.
    let mut end = first.span.end;
    loop {
        let next = tokens.next()?;
        match next.kind {
            TokenKind::Dot if next.span.start == end => {
                let part = tokens.next()?;
                if part.span.start != next.span.end || !matches!(part.kind, TokenKind::Ident(_)) {
                    return None;
                }
                end = part.span.end;
            }
            TokenKind::Semicolon if tokens.next()?.kind == TokenKind::Eof => {
                return prefix.get(first.span.start..end);
            }
            _ => return None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Module, FILE_WORK};
    use super::{LIMIT, PROBE};
    use std::fmt::Write as _;

    const URI: &str = "file:///app.spx";
    const PROVIDER: &str = "file:///C:/chosen.spx";

    #[test]
    fn unrelated_bodies_are_skipped_once_independent_of_import_count() {
        let mut unrelated = String::from("module other; // family.base\n");
        for i in 0..64 {
            writeln!(unrelated, "@id(\"other.f{i}\") fn f{i}() -> i64 {{ {i} }}").unwrap();
        }
        let header = "module family // 🙂\r\n . base;";
        let broken = format!("module family.base; @\n{}", " ".repeat(LIMIT));
        for count in [1, 64] {
            let mut app = String::from("module app;\n");
            let mut base = format!("{header}\n");
            for i in 0..count {
                writeln!(app, "use function @id(\"f{i}\") from family.base as a{i};").unwrap();
                writeln!(base, "@id(\"f{i}\") fn f{i}() -> i64 {{ {i} }}").unwrap();
            }
            app.push_str("fn main() -> i64 { a0() }\n");
            base.push_str(&" ".repeat(LIMIT));
            let mut texts = vec![(URI, app.as_str())];
            let uris: Vec<_> = (0..16).map(|i| format!("file:///other{i}.spx")).collect();
            for uri in &uris {
                texts.push((uri.as_str(), unrelated.as_str()));
            }
            texts.push(("file:///broken.spx", &broken));
            texts.push((PROVIDER, &base));
            FILE_WORK.set((0, 0));
            PROBE.set((0, 0));
            let all = Module::parse_candidates(URI, &app, texts.clone(), |_, _| false).unwrap();
            assert_eq!(FILE_WORK.get(), (19, 2));
            assert_eq!(PROBE.get(), (0, 0));
            FILE_WORK.set((0, 0));
            let selected = Module::parse_sources(URI, &app, texts).unwrap();
            assert_eq!(FILE_WORK.get(), (3, 2));
            let bytes = 16 * "module other;".len() + "module family.base;".len() + header.len();
            assert_eq!(PROBE.get(), (bytes, bytes));
            assert_eq!(selected.files.len(), 2);
            assert_eq!(selected.files[1].uri, PROVIDER);
            assert_eq!(selected.files[1].text, base);
            let at = app.rfind("a0()").unwrap();
            assert!(all.definition(at).is_some());
            assert!(all.hover(at).is_some());
            assert_eq!(selected.definition(at), all.definition(at));
            assert_eq!(selected.hover(at), all.hover(at));
        }
    }

    #[test]
    fn uncertain_headers_and_tiny_files_keep_full_parsing() {
        let app =
            "module app; use function @id(\"f\") from chosen as pick; fn main() -> i64 { pick() }";
        let at = app.rfind("pick()").unwrap();
        let body = "@id(\"f\") fn value() -> i64 { 7 }";
        let padding = " ".repeat(LIMIT);
        let long = format!("//{}🙂\nmodule chosen;", "x".repeat(LIMIT - 3));
        for (prefix, tail, found) in [
            ("module chosen;", "", true),
            ("module other;", "", false),
            ("", padding.as_str(), true),
            ("module chosen\n", padding.as_str(), true),
            ("module chosen // ; misleading\n;", padding.as_str(), true),
            ("// ; module other;\nmodule chosen;", padding.as_str(), true),
            (long.as_str(), padding.as_str(), true),
            ("module other . name;", padding.as_str(), false),
            ("module chosen.;", padding.as_str(), false),
            ("module ?;", padding.as_str(), false),
        ] {
            let source = format!("{prefix}\n{body}{tail}");
            let texts = [(PROVIDER, source.as_str())];
            let all = Module::parse_candidates(URI, app, texts, |_, _| false).unwrap();
            FILE_WORK.set((0, 0));
            PROBE.set((0, 0));
            let selected = Module::parse_sources(URI, app, texts).unwrap();
            assert_eq!(FILE_WORK.get(), (2, 1 + usize::from(found)), "{prefix}");
            let expected = if source.len() <= LIMIT {
                (0, 0)
            } else if let Some(i) = source.find(';').filter(|&i| i < LIMIT) {
                (i + 1, i + 1)
            } else {
                (LIMIT, 0)
            };
            assert_eq!(PROBE.get(), expected, "{prefix}");
            assert_eq!(all.definition(at).is_some(), found, "{prefix}");
            assert_eq!(selected.definition(at), all.definition(at), "{prefix}");
            assert_eq!(selected.hover(at), all.hover(at), "{prefix}");
        }
    }
}
