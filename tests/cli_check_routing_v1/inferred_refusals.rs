//! Refusals that depend on an inferred type (issue 3019, third probe): a
//! `println` of a method that returns text, the rows that only follow from a
//! refused `let`, and a whole `for` row passed to a function.
use super::*;
use serde_json::Value;

/// A class method that returns `string`, printed without a named binding.
const ACCOUNT: &str = r#"module app.account;

permit { process.stdout.write }

@id("app.account")
class Account {
    @id("app.account.balance")
    balance: i64,
    @id("app.account.count")
    count: i64,

    @id("app.account.deposit")
    fn deposit(self, amount: i64) -> Account {
        Account { balance: self.balance + amount, count: self.count + 1 }
    }

    @id("app.account.describe")
    fn describe(self) -> string {
        "balance=" + string_from_i64(self.balance) + " ops=" + string_from_i64(self.count)
    }
}

@id("app.main")
fn main() -> i64
    uses { process.stdout.write }
{
    let mut account = Account { balance: 0, count: 0 };
    account = account.deposit(100);
    println(account.describe());
    0
}
"#;

/// One unknown function; everything after it reads the binding it left untyped.
const CASCADE: &str = r#"module app.cascade;

permit { process.stdout.write }

@id("app.main")
fn main() -> i64
    uses { process.stdout.write }
{
    let text = missing_fn("in.txt");
    let mut n = 0;
    for c in text { if c == 'a' { n += 1; } }
    println(text);
    println(string_from_i64(n + string_len(text)));
    0
}
"#;

/// A row of Copy scalars passed whole to a function.
const ORDERS: &str = r#"module app.orders;

permit { process.stdout.write }

@id("app.order")
record Order {
    @id("app.order.qty")
    qty: i64,
    @id("app.order.price")
    price: i64,
}

@id("app.total")
fn total(order: Order) -> i64
{
    order.qty * order.price
}

@id("app.main")
fn main() -> i64
    uses { process.stdout.write }
{
    let orders: Vec<Order> = [
        Order { qty: 2, price: 500 },
        Order { qty: 3, price: 10 },
    ];
    for order in orders {
        println(string_from_i64(total(order)));
    }
    0
}
"#;

fn tool(directory: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .args(arguments)
        .current_dir(directory)
        .output()
        .unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

/// The JSON rows of a failing `check`, one diagnostic a line.
fn rows(directory: &Path, file: &str) -> Vec<Value> {
    let output = cli(directory, &[file, "--json"]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    text(&output.stdout)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

#[test]
fn inferred_refusal_println_admits_a_method_that_returns_text() {
    let root = fixture();
    fs::write(root.join("account.spx"), ACCOUNT).unwrap();
    let checked = cli(&root, &["account.spx"]);
    assert_eq!(checked.status.code(), Some(0), "{checked:?}");
    for arguments in [
        &["run", "account.spx"][..],
        &["run", "account.spx", "--native"][..],
    ] {
        let ran = tool(&root, arguments);
        assert_eq!(ran.status.code(), Some(0), "{arguments:?}: {ran:?}");
        assert!(
            text(&ran.stdout).starts_with("balance=100 ops=1\n"),
            "{arguments:?}: {ran:?}"
        );
    }

    // Several values need a template: the row says so and does not call
    // `println` unknown.
    let number = ACCOUNT.replace(
        "println(account.describe());",
        "println(account.count, account.count);",
    );
    fs::write(root.join("number.spx"), number).unwrap();
    let rows = rows(&root, "number.spx");
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0]["code"], "SPX-T203");
    assert_eq!(
        rows[0]["message"],
        "`println` takes one value, or a template and its values"
    );
    assert!(
        rows[0]["help"]
            .as_str()
            .unwrap()
            .contains("println(\"{} of {}\", a, b);"),
        "{rows:?}"
    );
}

#[test]
fn inferred_refusal_rows_that_follow_a_refused_let_are_dropped() {
    let root = fixture();
    fs::write(root.join("cascade.spx"), CASCADE).unwrap();
    let rows = rows(&root, "cascade.spx");
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0]["code"], "SPX-T203");
    assert_eq!(rows[0]["message"], "unknown function `missing_fn`");
    assert_eq!(rows[0]["location"]["line"], 9);

    // A declared type keeps the binding typed, and nothing follows either.
    let declared = CASCADE.replace("let text = missing_fn", "let text: string = missing_fn");
    fs::write(root.join("declared.spx"), declared).unwrap();
    let rows = self::rows(&root, "declared.spx");
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0]["message"], "unknown function `missing_fn`");

    // An error of its own inside the loop is kept beside the first one.
    let own = CASCADE.replace("n += 1;", "n += other;");
    fs::write(root.join("own.spx"), own).unwrap();
    let rows = self::rows(&root, "own.spx");
    let messages: Vec<&str> = rows
        .iter()
        .map(|row| row["message"].as_str().unwrap())
        .collect();
    assert_eq!(
        messages,
        [
            "unknown function `missing_fn`",
            "unknown value `other` in `main`"
        ],
        "{rows:?}"
    );
}

#[test]
fn inferred_refusal_of_a_whole_row_names_the_copy_to_write() {
    let root = fixture();
    fs::write(root.join("orders.spx"), ORDERS).unwrap();
    let rows = rows(&root, "orders.spx");
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0]["code"], "SPX-T284");
    assert_eq!(
        rows[0]["help"],
        "a row is read in place and is not a value: pass the fields the call needs, or the copy \
         `Order { qty: order.qty, price: order.price }`"
    );

    // The form the help prints verifies and runs alike on both engines.
    let copied = ORDERS.replace(
        "total(order)",
        "total(Order { qty: order.qty, price: order.price })",
    );
    fs::write(root.join("copied.spx"), copied).unwrap();
    for arguments in [
        &["run", "copied.spx"][..],
        &["run", "copied.spx", "--native"][..],
    ] {
        let ran = tool(&root, arguments);
        assert_eq!(ran.status.code(), Some(0), "{arguments:?}: {ran:?}");
        assert!(
            text(&ran.stdout).starts_with("1000\n30\n"),
            "{arguments:?}: {ran:?}"
        );
    }
}
