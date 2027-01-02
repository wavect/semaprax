use super::ProjectRecords;

const STOCK: &str = r#"module shop.stock;

@id("shop.sale")
record Sale {
    @id("shop.sale.name")
    name: string,
    @id("shop.sale.count")
    count: i64,
}

@id("shop.day")
record Day {
    @id("shop.day.sales")
    sales: Vec<Sale>,
    @id("shop.day.hours")
    hours: Vec<i64>,
    @id("shop.day.grid")
    grid: Vec<Vec<i64>>,
    @id("shop.day.best")
    best: Sale,
}
"#;

fn seen(source: &str) -> super::Imported {
    let records = ProjectRecords::of([STOCK, "module \"broken", source]);
    records.imported(&crate::lexer::lex(source, "").unwrap())
}

/// A file knows the fields of an imported record by the name it gives it, and
/// a vector of records only where it has a name for the row.
#[test]
fn a_file_knows_the_records_it_imports() {
    let both = seen(
        "module shop.app; use type @id(\"shop.sale\") from shop.stock as Row; \
         use type @id(\"shop.day\") from shop.stock as Day;",
    );
    let fields: Vec<_> = both.words("Row").collect();
    assert_eq!(fields, [("name", "string"), ("count", "i64")]);
    assert_eq!(both.words("Sale").count(), 0);
    let days: Vec<_> = both.words("Day").collect();
    assert_eq!(days, [("best", "Row")]);
    let list = |field| both.list("Day", field).map(ToString::to_string);
    assert_eq!(list("sales").as_deref(), Some("Vec<Row>"));
    assert_eq!(list("hours").as_deref(), Some("Vec<i64>"));
    assert_eq!(list("grid"), None);

    let day = seen("module shop.app; use type @id(\"shop.day\") from shop.stock as Day;");
    assert!(day.list("Day", "sales").is_none());
    assert_eq!(day.words("Day").count(), 0);
    assert!(day.list("Day", "hours").is_some());
}

/// A file knows which parameters of an imported function are a `str`, also of
/// one that the compiler bundles.
#[test]
fn a_file_knows_the_texts_that_an_imported_function_reads() {
    let core = "module shop.core; @id(\"shop.row\") record Row { @id(\"shop.row.n\") n: i64, } \
        @id(\"shop.pad\") fn pad<T>(f: fn(i64) -> i64, v: borrow Vec<T>, text: borrow str, n: i64) -> i64 { n } \
        @id(\"shop.plain\") fn plain(text: string) -> i64 { 0 } \
        fn local(text: borrow str) -> i64 { 0 }";
    let app = "module shop.app; use function @id(\"shop.pad\") from shop.core as filled; \
        use function @id(\"shop.plain\") from shop.core as plain; \
        use function @id(\"std.text.ops.replace_all\") from std.text.ops as replace_all;";
    let records = ProjectRecords::of([core, app]);
    let imported = records.imported(&crate::lexer::lex(app, "").unwrap());
    assert_eq!(imported.views("filled"), [false, false, true, false]);
    assert_eq!(imported.views("replace_all"), [true, true, true]);
    for name in ["pad", "plain", "local"] {
        assert!(imported.views(name).is_empty(), "{name}");
    }
}

/// A file knows the scalar or the record that an imported function returns; a
/// record has the name that this file gives it, or none.
#[test]
fn a_file_knows_what_an_imported_function_returns() {
    let core = "module shop.core; @id(\"shop.row\") record Row { @id(\"shop.row.n\") n: f64, } \
        @id(\"shop.make\") fn make(n: f64) -> Row { Row { n: n } } \
        @id(\"shop.mean\") fn mean(n: f64) -> f64 { n } \
        @id(\"shop.all\") fn all(n: f64) -> Vec<f64> { vec_of<f64>(n) } \
        @id(\"shop.same\") fn same<T>(n: T) -> T { n }";
    let uses = "use function @id(\"shop.make\") from shop.core as build; \
        use function @id(\"shop.mean\") from shop.core as mean; \
        use function @id(\"shop.all\") from shop.core as all; \
        use function @id(\"shop.same\") from shop.core as same;";
    let named =
        format!("module shop.app; use type @id(\"shop.row\") from shop.core as Line; {uses}");
    let unnamed = format!("module shop.app; {uses}");
    let records = ProjectRecords::of([core, &named]);
    let seen = |app: &str| records.imported(&crate::lexer::lex(app, "").unwrap());
    let imported = seen(&named);
    assert_eq!(imported.result("build"), Some("Line"));
    assert_eq!(imported.result("mean"), Some("f64"));
    for name in ["make", "all", "same"] {
        assert_eq!(imported.result(name), None, "{name}");
    }
    assert_eq!(seen(&unnamed).result("build"), None);
}

#[test]
fn grouped_type_imports_supply_each_alias_before_formatting() {
    let grouped = seen(
        "module shop.app; use type from shop.stock { \"shop.sale\" as Row, \"shop.day\" as Day };",
    );
    let fields: Vec<_> = grouped.words("Row").collect();
    assert_eq!(fields, [("name", "string"), ("count", "i64")]);
    assert_eq!(
        grouped
            .list("Day", "sales")
            .map(ToString::to_string)
            .as_deref(),
        Some("Vec<Row>")
    );
}
