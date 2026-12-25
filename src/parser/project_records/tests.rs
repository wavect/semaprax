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
