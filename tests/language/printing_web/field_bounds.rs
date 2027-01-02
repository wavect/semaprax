//! #3888: one checked accessor for unrelated records with the same field.
use semaprax::{format, formatted, graph, hir, parse, verify};

/// `amount` is the first field of one record and the last of the other, with
/// different extra fields around it.
const BILLS: &str = r#"module bills;
@id("invoice") record Invoice {
    @id("invoice.amount") amount: i64,
    @id("invoice.paid") paid: bool,
}
@id("refund") record Refund {
    @id("refund.fee") fee: i64,
    @id("refund.code") code: i32,
    @id("refund.amount") amount: i64,
}
@id("bill.amount") fn amount_of<T: has amount: i64>(item: T) -> i64
    requires item.amount >= 0
    ensures result == item.amount
{
    item.amount
}
@id("main") fn main() -> i64 {
    let a = Invoice { amount: 7, paid: true };
    let b = Refund { fee: 90, code: 5i32, amount: 30 };
    amount_of<Invoice>(a) + amount_of(b)
}
"#;

/// Both records own text, so the accessor borrows them.
const OWNERS: &str = r#"module owners;
@id("user") record User { @id("user.name") name: string, @id("user.age") age: i64, }
@id("pet") record Pet {
    @id("pet.age") age: i64,
    @id("pet.legs") legs: i64,
    @id("pet.name") name: string,
}
@id("age") fn age_of<T: has age: i64, name: string>(item: borrow T) -> i64
    ensures result == item.age
{
    item.age
}
@id("main") fn main() -> i64 {
    let user = User { name: "Ada", age: 36 };
    let pet = Pet { age: 4, legs: 3, name: "Rex" };
    age_of<User>(user) + age_of<Pet>(pet) + age_of<User>(user)
}
"#;

fn errors(source: &str) -> [Vec<semaprax::diagnostic::Diagnostic>; 2] {
    let program = parse(source, "bills.spx").unwrap();
    [
        verify::verify(&program),
        hir::resolve(&program).unwrap_err(),
    ]
}

fn refused(source: &str, code: &str, words: &[&str]) {
    for found in errors(source) {
        assert!(
            found
                .iter()
                .any(|d| d.code == code && words.iter().all(|word| d.message.contains(*word))),
            "{found:?}\n{source}"
        );
    }
}

/// Replace text that must be there, so that a case cannot pass unchanged.
fn with(source: &str, from: &str, to: &str) -> String {
    assert!(source.contains(from), "{from}");
    source.replace(from, to)
}

#[test]
fn two_unrelated_records_run_on_every_engine() {
    super::default_prints(BILLS, 37, "");
}

#[test]
fn a_shared_borrow_reads_owning_records_on_every_engine() {
    super::default_prints(OWNERS, 76, "");
}

#[test]
fn the_constraint_round_trips_and_the_graph_binds_each_record() {
    let canonical = formatted(BILLS, "bills.spx").unwrap();
    assert!(canonical.contains("fn amount_of<T: has amount: i64>(item: T) -> i64"));
    assert!(canonical.contains("amount_of<Refund>(b)"), "{canonical}");
    assert_eq!(formatted(&canonical, "bills.spx").unwrap(), canonical);
    let program = parse(&canonical, "bills.spx").unwrap();
    assert_eq!(format::canonical(&program), canonical);
    let owners = formatted(OWNERS, "owners.spx").unwrap();
    assert!(owners.contains("<T: has age: i64, name: string>(item: borrow T)"));
    assert_eq!(formatted(&owners, "owners.spx").unwrap(), owners);

    let graph = graph::to_json(&program).unwrap();
    assert_eq!(graph::to_json(&program).unwrap(), graph);
    let facts: serde_json::Value = serde_json::from_str(&graph).unwrap();
    assert_eq!(
        facts["field_bounds"],
        serde_json::json!([{
            "function": "bill.amount",
            "parameter": "T",
            "fields": [{"name": "amount", "type": "i64"}],
            "instances": [
                {
                    "receiver": "invoice",
                    "function": "bill.amount#fields[invoice]",
                    "fields": [{"name": "amount", "field": "invoice.amount"}],
                },
                {
                    "receiver": "refund",
                    "function": "bill.amount#fields[refund]",
                    "fields": [{"name": "amount", "field": "refund.amount"}],
                },
            ],
        }])
    );
    // Each row names a function of the checked program.
    let resolved = hir::resolve(&program).unwrap();
    for id in ["bill.amount#fields[invoice]", "bill.amount#fields[refund]"] {
        assert!(
            resolved.functions.iter().any(|f| f.id.as_str() == id),
            "{id}"
        );
    }
}

#[test]
fn a_contract_on_the_projected_value_fails_alike_on_every_engine() {
    let source = with(BILLS, "\n    item.amount\n", "\n    item.amount + 1\n");
    super::default_fails(&source, ["", ""], "semaprax.contract.v1 2");
}

#[test]
fn missing_mistyped_and_private_fields_are_refused() {
    refused(
        &with(
            &with(
                BILLS,
                "@id(\"refund.amount\") amount",
                "@id(\"refund.amount\") total",
            ),
            "code: 5i32, amount: 30",
            "code: 5i32, total: 30",
        ),
        "SPX-Q107",
        &["Refund", "amount: i64", "no field"],
    );
    refused(
        &with(
            &with(
                BILLS,
                "@id(\"refund.amount\") amount: i64",
                "@id(\"refund.amount\") amount: i32",
            ),
            "amount: 30",
            "amount: 30i32",
        ),
        "SPX-Q107",
        &["Refund.amount", "`i32`", "requires `i64`"],
    );
    refused(
        &with(BILLS, "@id(\"refund.amount\") amount", "amount"),
        "SPX-Q107",
        &["Refund.amount", "private"],
    );
}

#[test]
fn the_body_cannot_use_more_than_the_constraint_states() {
    // Both records could have `fee`; the signature still has to say so.
    refused(
        &with(BILLS, "\n    item.amount\n", "\n    item.fee\n"),
        "SPX-Q107",
        &["fee", "does not require"],
    );
    refused(
        &with(
            BILLS,
            "\n    item.amount\n",
            "\n    let other = item;\n    other.amount\n",
        ),
        "SPX-Q107",
        &["item", "required field"],
    );
}

#[test]
fn template_identity_and_parameter_writes_are_not_hidden_by_lowering() {
    refused(
        &with(BILLS, "@id(\"bill.amount\") fn", "fn"),
        "SPX-Q107",
        &["local identity"],
    );
    refused(
        &with(BILLS, "@id(\"bill.amount\") fn", "@id(\"main\") fn"),
        "SPX-Q107",
        &["duplicate identity"],
    );
    refused(
        &with(
            BILLS,
            "\n    item.amount\n",
            "\n    item.amount = 2;\n    item.amount\n",
        ),
        "SPX-Q107",
        &["cannot be assigned"],
    );
}

#[test]
fn a_shared_borrow_cannot_give_an_owned_field_away() {
    let source = with(OWNERS, "\n    item.age\n", "\n    consume(item.name)\n");
    let source = format!(
        "{source}@id(\"consume\") fn consume(text: string) -> i64 {{ string_len(text) }}\n"
    );
    refused(&source, "SPX-O108", &["borrowed or shared"]);
}

#[test]
fn records_with_equal_fields_keep_their_own_identity() {
    // `Twin` has every field of `Invoice`, and is still another type.
    let source = with(
        BILLS,
        "@id(\"refund\") record",
        "@id(\"twin\") record Twin { @id(\"twin.amount\") amount: i64, @id(\"twin.paid\") paid: bool, }\n@id(\"refund\") record",
    );
    let accepted = with(&source, "let a = Invoice {", "let a = Twin {");
    let accepted = with(&accepted, "amount_of<Invoice>(a)", "amount_of<Twin>(a)");
    hir::resolve(&parse(&accepted, "bills.spx").unwrap()).unwrap();
    let crossed = with(&source, "amount_of<Invoice>(a)", "amount_of<Twin>(a)");
    for found in errors(&crossed) {
        assert!(found.iter().any(|d| d.severity.is_error()), "{found:?}");
    }
}

#[test]
fn field_template_identity_cannot_hide_a_variant_case_or_payload_field() {
    for declaration in [
        "@id(\"v\") variant V { @id(\"bill.amount\") A {}, }",
        "@id(\"v\") variant V { @id(\"v.a\") A { @id(\"bill.amount\") value: i64, }, }",
    ] {
        let source = BILLS.replace(
            "@id(\"invoice\") record",
            &format!("{declaration}\n@id(\"invoice\") record"),
        );
        refused(&source, "SPX-Q107", &["duplicate identity", "bill.amount"]);
    }
}

#[test]
fn field_template_rejects_nested_private_access_and_unsubstituted_types() {
    let nested = r#"module nested;
@id("payload") record Payload { secret: i64, }
@id("row") record Row { @id("row.payload") payload: Payload, }
@id("read") fn read<T: has payload: Payload>(item: T) -> i64 { item.payload.secret }
@id("main") fn main() -> i64 { 0 }
"#;
    refused(nested, "SPX-Q107", &["nested projections"]);
    let result = BILLS.replace("(item: T) -> i64", "(item: T) -> T");
    refused(&result, "SPX-Q107", &["cannot use", "as its result"]);
    let argument = BILLS.replace("(item: T) -> i64", "(item: T, extra: Option<T>) -> i64");
    refused(
        &argument,
        "SPX-Q107",
        &["cannot use", "inside another type"],
    );
}

#[test]
fn field_template_identity_cannot_hide_a_protocol_method() {
    let declaration =
        "@id(\"p\") protocol P { @id(\"bill.amount\") fn read(self: Self) -> i64; }\n";
    let source = BILLS.replace(
        "@id(\"invoice\") record",
        &format!("{declaration}@id(\"invoice\") record"),
    );
    let program = parse(&source, "bills.spx").unwrap();
    assert!(verify::verify(&program)
        .iter()
        .any(|d| d.severity.is_error()));
    assert!(hir::resolve(&program).is_err());
}
