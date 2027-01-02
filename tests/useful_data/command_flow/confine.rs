//! Redactor-confined release: value labels, exact sites and redactor drift.
use semaprax::hosted_interpreter::flow::{Denial, Policy};

const BODY: &str = "let sent = stdout_append(view); true";
const STALE: &str = "sha256:0000000000000000000000000000000000000000000000000000000000000000";

fn program(body: &str) -> String {
    format!(
        r#"
module doc.confined;
permit {{ fs.read, process.args.read, process.stdout.write }}
@id("doc.mask")
fn mask(data: borrow Slice<u8>, index: usize) -> u8 {{
    match byte_get(data, index) {{
        Option::Some {{ value: byte }} => if byte >= 48u8 && byte <= 57u8 {{ 35u8 }} else {{ byte }},
        Option::None {{}} => 0u8,
    }}
}}
@id("doc.redact")
fn redact(data: borrow Slice<u8>) -> string
    requires byte_len(data) <= 64usize
{{
    let length = byte_len(data);
    let mut out = bytes_zeroed_bounded(length, 64usize);
    let mut index = 0usize;
    while index < length {{
        out = bytes_set(out, index, mask(data, index));
        index = index + 1usize;
        index < length
    }}
    string_from_utf8(bytes_as_slice(out))
}}
@id("doc.emit")
fn emit(data: borrow Slice<u8>) -> usize uses {{ process.stdout.write }} {{
    stdout_append(data)
}}
@id("doc.spin")
fn spin(n: usize) -> usize {{ if n == 0usize {{ 0usize }} else {{ 1usize + spin(n - 1usize) }} }}
@id("doc.run")
fn run() -> bool uses {{ fs.read, process.args.read, process.stdout.write }} {{
    let name = arg_utf8(0usize);
    let owned = file_read_text(name);
    let text = string_as_str(owned);
    let raw = str_as_bytes(text);
    let clean = redact(raw);
    let clean_text = string_as_str(clean);
    let view = str_as_bytes(clean_text);
    let size = byte_len(view);
    {body}
}}
@id("main") fn main() -> i64 {{ 0 }}
"#
    )
}

#[derive(Clone)]
struct Row {
    source: &'static str,
    revision: String,
    digest: String,
    site: String,
}

fn policy(rows: &[Row]) -> Policy {
    let rows: Vec<String> = rows
        .iter()
        .map(|row| {
            format!(
                r#"{{"source":"{}","sink":"process.stdout.write","entry":"doc.run","revision":"{}","redactor":"doc.redact","redactor_digest":"{}","site":"{}","review":"ticket-1"}}"#,
                row.source, row.revision, row.digest, row.site
            )
        })
        .collect();
    let json = format!(
        r#"{{"protect":["fs.read","process.args.read"],"release":[],"confine":[{}]}}"#,
        rows.join(",")
    );
    Policy::from_json(json.as_bytes()).expect("valid confinement")
}

fn check(source: &str, rows: &[Row]) -> Result<(), Denial> {
    let ast = semaprax::check(source, "confined.spx")
        .unwrap_or_else(|errors| panic!("{errors:#?}\n{source}"));
    policy(rows).resolve(&ast, "doc.run").map(|_| ())
}

/// Approve both source classes at every reported sink site. This is the most
/// an operator could grant, so a denial cannot come from a missing row.
fn approve(source: &str) -> Vec<Row> {
    let ast = semaprax::check(source, "confined.spx")
        .unwrap_or_else(|errors| panic!("{errors:#?}\n{source}"));
    let pending = Row {
        source: "fs.read",
        revision: STALE.to_owned(),
        digest: STALE.to_owned(),
        site: "pending".to_owned(),
    };
    let notes = policy(&[pending]).confinement_notes(&ast, "doc.run");
    let field = |prefix: &str| {
        notes
            .iter()
            .find_map(|note| note.strip_prefix(prefix))
            .unwrap_or_else(|| panic!("missing {prefix}: {notes:#?}"))
            .to_owned()
    };
    let (revision, digest) = (field("revision "), field("redactor doc.redact digest "));
    let mut rows = Vec::new();
    for site in notes.iter().filter_map(|note| note.strip_prefix("site ")) {
        let (site, _) = site.split_once(" sink ").expect("site note");
        for source in ["fs.read", "process.args.read"] {
            rows.push(Row {
                source,
                revision: revision.clone(),
                digest: digest.clone(),
                site: site.to_owned(),
            });
        }
    }
    rows
}

#[test]
fn releases_only_the_redacted_value() {
    let source = program(BODY);
    let rows = approve(&source);
    assert_eq!(rows.len(), 2);
    assert_eq!(check(&source, &rows), Ok(()));
    assert_eq!(check(&source, &[]), Err(Denial::Denied));
    // The path named the file, so its own class needs a row as well.
    assert_eq!(check(&source, &rows[..1]), Err(Denial::Denied));
    let helper = program("let sent = emit(view); true");
    assert_eq!(check(&helper, &approve(&helper)), Ok(()));

    for body in [
        // A second raw write, in either order.
        "let a = stdout_append(view); let b = stdout_append(raw); a == size",
        "let b = stdout_append(raw); let a = stdout_append(view); a == size",
        // One helper site receives both values.
        "let a = emit(view); let b = emit(raw); a == size",
        // A view of the raw bytes is still raw.
        "let part = byte_range(raw, 0usize, 1usize); stdout_append(part) == 1usize",
        // Raw input decides whether an approved or a constant write happens.
        "let a = if byte_len(raw) > 3usize { stdout_append(view) } else { 0usize }; size > 0usize",
        "let m = [65u8]; let p = array_as_slice(m); let a = if byte_len(raw) > 3usize { stdout_append(p) } else { 0usize }; size > 0usize",
        "let a = byte_len(raw) > 3usize && stdout_append(view) == size; size > 0usize",
        // Raw input reaches a counter only through loop control.
        "let limit = byte_len(raw); let mut n = 0usize; while n < limit { n = n + 1usize; n < limit } let part = byte_range(view, 0usize, n); let a = stdout_append(part); size > 0usize",
        // A redacted value cannot release a control decision or the entry result.
        "if byte_len(view) > 0usize { let a = stdout_append(view); true } else { true }",
        "let a = stdout_append(view); byte_len(view) > 3usize",
        // Completion itself would report a fact about the raw input.
        "let a = stdout_append(view); byte_len(raw) > 3usize",
    ] {
        let source = program(body);
        assert_eq!(check(&source, &approve(&source)), Err(Denial::Denied), "{body}");
    }
}

#[test]
fn admits_independent_public_values_after_a_protected_read() {
    for body in [
        "let m = [65u8]; let p = array_as_slice(m); stdout_append(p) == 1usize",
        "let m = [65u8]; let p = array_as_slice(m); let hidden = byte_len(raw) > 3usize; emit(p) == 1usize",
    ] {
        let source = program(body);
        assert_eq!(check(&source, &[]), Ok(()), "{body}");
        // The conservative walk cannot model the loop in redact. With the
        // loop removed it must still deny the independent public write.
        let ast = semaprax::check(&source, "confined.spx").expect("checked");
        let conservative = Policy::from_json(br#"{"protect":["fs.read"],"release":[]}"#).unwrap();
        assert!(conservative.confinement_notes(&ast, "doc.run").is_empty());
        assert_eq!(
            conservative.resolve(&ast, "doc.run").map(|_| ()),
            Err(Denial::Incomplete)
        );
        let straight = source.replace("let clean = redact(raw);", "let clean = string_from_usize(byte_len(raw));");
        let ast = semaprax::check(&straight, "straight.spx").expect("checked");
        assert_eq!(check(&straight, &[]), Ok(()));
        assert_eq!(
            conservative.resolve(&ast, "doc.run").map(|_| ()),
            Err(Denial::Denied)
        );
    }
}

#[test]
fn binds_the_row_to_redactor_revision_and_site() {
    let source = program(BODY);
    let rows = approve(&source);
    let change = |edit: &dyn Fn(&mut Row)| {
        let mut changed = rows.clone();
        changed.iter_mut().for_each(edit);
        changed
    };
    for stale in [
        change(&|row| row.site.push('0')),
        change(&|row| row.revision = STALE.to_owned()),
        change(&|row| row.digest = STALE.to_owned()),
    ] {
        assert_eq!(check(&source, &stale), Err(Denial::Denied));
    }

    // A change in the redactor's helper invalidates the redactor review, even
    // when the operator refreshed only the program revision.
    let drifted = source.replace("35u8", "byte");
    let fresh = approve(&drifted);
    assert_ne!(fresh[0].digest, rows[0].digest);
    assert_eq!(check(&drifted, &rows), Err(Denial::Denied));
    let revision = fresh[0].revision.clone();
    let partial = change(&|row| row.revision.clone_from(&revision));
    assert_eq!(check(&drifted, &partial), Err(Denial::Denied));
    assert_eq!(check(&drifted, &fresh), Ok(()));

    // A change outside it keeps the digest and still needs the new revision.
    let elsewhere = program("let sent = stdout_append(view); 1 == 1");
    let moved = approve(&elsewhere);
    assert_eq!(moved[0].digest, rows[0].digest);
    assert_eq!(check(&elsewhere, &rows), Err(Denial::Denied));
}

#[test]
fn refuses_unmodeled_shapes_and_malformed_rows() {
    let source = program("spin(size) == size");
    assert_eq!(check(&source, &[]), Err(Denial::Incomplete));
    let row = format!(
        r#"{{"source":"fs.read","sink":"SINK","entry":"doc.run","revision":"{STALE}","redactor":"doc.redact","redactor_digest":"{STALE}","site":"s","review":"ticket-1"}}"#
    );
    let good = row.replace("SINK", "process.stdout.write");
    let wire = |release: &str, confine: &str| {
        let json =
            format!(r#"{{"protect":["fs.read"],"release":[{release}],"confine":{confine}}}"#);
        Policy::from_json(json.as_bytes()).map(|_| ())
    };
    assert_eq!(wire("", &format!("[{good}]")), Ok(()));
    let release = format!(
        r#"{{"source":"fs.read","sink":"process.stdout.write","entry":"doc.run","revision":"{STALE}","review":"ticket-1"}}"#
    );
    for (release, confine) in [
        // An entry-wide release would bypass the confinement.
        (release.as_str(), "[]".to_owned()),
        ("", "null".to_owned()),
        ("", "[[]]".to_owned()),
        ("", format!("[{good},{good}]")),
        ("", format!("[{}]", row.replace("SINK", "fs.write"))),
        ("", format!("[{}]", good.replace("\"s\"", "\"\""))),
        ("", format!("[{}]", good.replace("ticket-1", ""))),
    ] {
        assert_eq!(wire(release, &confine), Err(Denial::InvalidPolicy));
    }
}
