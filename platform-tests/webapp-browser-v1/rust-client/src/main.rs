#![forbid(unsafe_code)]

mod other;
mod pages;
mod web;

use std::io::{self, Write};
use web::client::{Error, Guarded, Request, Snapshot, ROW_HEADER};
use web::task::actions::{add_points, complete};
use web::{enums::Stage, task};

// One UTF-8 JSON frame each way. Treat the HTTP payload as text so the
// transport never rounds an integer through a JavaScript number.
fn exchange(
    method: &str,
    path: &str,
    body: Option<&[u8]>,
    header: Option<(&str, &str)>,
    source: (&str, &str),
) -> (u16, String, Option<String>) {
    let frame = (
        method,
        path,
        body.map(|b| std::str::from_utf8(b).unwrap()),
        header,
        source,
    );
    println!("{}", serde_json::to_string(&frame).unwrap());
    io::stdout().flush().unwrap();
    let mut line = String::new();
    io::stdin().read_line(&mut line).unwrap();
    serde_json::from_str(&line).unwrap()
}

fn send<T>(request: Request<T>) -> Result<T, Error> {
    let (status, text, _) = exchange(
        request.method(),
        request.path(),
        request.body(),
        None,
        request.source_header(),
    );
    request.decode(status, text.as_bytes())
}

fn guarded<T>(request: Guarded<T>) -> Result<T, Error> {
    let (status, text, _) = exchange(
        request.method(),
        request.path(),
        request.body(),
        Some(request.header()),
        request.source_header(),
    );
    request.decode(status, text.as_bytes())
}

fn snapshot(id: i64) -> Result<Snapshot<task::Row>, Error> {
    let get = task::get(id)?;
    let (status, text, header) = exchange(
        get.method(),
        get.path(),
        get.body(),
        None,
        get.source_header(),
    );
    task::snapshot(id, status, text.as_bytes(), header.as_deref())
}

fn concurrent_edits() -> Result<(), Error> {
    assert_eq!(ROW_HEADER, "X-Semaprax-Row");
    let fields = task::Fields {
        title: "Shared".into(),
        points: 2,
        stage: Stage::Open,
        review: Stage::Open,
    };
    let id = send(task::create(&fields)?)?.id;
    let first = snapshot(id)?;
    let second = snapshot(id)?;
    assert_eq!(first.row().points, 2);
    let mut fields = first.fields();
    fields.points = 3;
    // The viewer may read this row but never replace it, even with its digest.
    assert!(matches!(
        guarded(first.replace(&fields)?),
        Err(Error::Status(403))
    ));
    assert_eq!(guarded(first.replace(&fields)?)?.points, 3);
    fields.points = 4;
    assert!(matches!(
        guarded(second.replace(&fields)?),
        Err(Error::Status(412))
    ));
    assert!(matches!(guarded(second.delete()?), Err(Error::Status(412))));
    let latest = snapshot(id)?;
    assert_eq!(latest.row().points, 3);
    guarded(latest.delete()?)?;
    assert!(matches!(snapshot(id), Err(Error::Status(404))));
    Ok(())
}

fn main() -> Result<(), Error> {
    let mut fields = task::Fields {
        title: "Estimate".into(),
        points: 2,
        stage: Stage::Open,
        review: Stage::Open,
    };
    let get = task::get(1)?;
    let wrong = br#"{"id":2,"title":"Estimate","points":2,"stage":"Open","review":"Open"}"#;
    assert!(task::get(2)?.decode(200, wrong).is_ok());
    assert!(get.decode(200, wrong).is_err());
    let digest = "a".repeat(64);
    for header in [
        None,
        Some(""),
        Some(&digest[1..]),
        Some(&"A".repeat(64)),
        Some(&"g".repeat(64)),
        Some(&"0".repeat(65)),
    ] {
        assert!(matches!(
            task::snapshot(2, 200, wrong, header),
            Err(Error::InvalidResponse)
        ));
    }
    assert!(matches!(
        task::snapshot(1, 200, wrong, Some(&digest)),
        Err(Error::InvalidResponse)
    ));
    assert!(matches!(
        task::snapshot(2, 403, wrong, None),
        Err(Error::Status(403))
    ));
    assert!(get.decode(200, b"{").is_err());
    let text = std::str::from_utf8(wrong).unwrap();
    for invalid in [
        r#"[2,"Estimate",2,"Open","Open"]"#.to_owned(),
        text.replacen('{', r#"{"extra":true,"#, 1),
        text.replacen('{', r#"{"id":2,"#, 1),
        text.replace(r#""Open""#, r#"{"Open":null}"#),
    ] {
        assert!(task::get(2)?.decode(200, invalid.as_bytes()).is_err());
    }
    assert!(task::list()
        .decode(200, format!("[{text},{text}]").as_bytes())
        .is_err());
    assert!(task::delete(2)?.decode(204, b"null").is_err());
    let oversized = task::Fields {
        title: "x".repeat(1 << 20),
        ..fields.clone()
    };
    assert!(matches!(task::create(&oversized), Err(Error::BodyTooLarge)));
    let negative = br#"{"id":-1,"title":"Estimate","points":2,"stage":"Open","review":"Open"}"#;
    assert!(task::create(&fields)?.decode(201, negative).is_err());
    assert!(matches!(
        task::get(2)?.decode(201, wrong),
        Err(Error::Status(201))
    ));
    for id in [-1, 0] {
        assert!(task::get(id).is_err());
        assert!(task::replace(id, &fields).is_err());
        assert!(task::delete(id).is_err());
        assert!(complete::request(id, &complete::Input {}).is_err());
    }

    let row = send(task::create(&fields)?)?;
    assert_eq!((row.id, row.points), (1, 2));
    let increase = || {
        add_points::request(
            1,
            &add_points::Input {
                input_amount: 9_007_199_254_740_993,
            },
        )
    };
    // The transport dispatches the same request as a viewer, then the owner.
    assert!(matches!(send(increase()?), Err(Error::Status(403))));
    // Two independently generated clients agree on the wire call, but their
    // action implementations differ. Only the deployed source should run.
    use other::task::actions::add_points as stale;
    let old = stale::request(
        1,
        &stale::Input {
            input_amount: 9_007_199_254_740_993,
        },
    )
    .unwrap();
    let current = increase()?;
    assert_eq!(old.body(), current.body());
    assert_eq!(old.path(), current.path());
    assert_ne!(old.source_header(), current.source_header());
    let (status, text, _) = exchange(
        old.method(),
        old.path(),
        old.body(),
        None,
        old.source_header(),
    );
    assert!(matches!(
        old.decode(status, text.as_bytes()),
        Err(other::client::Error::Status(412))
    ));
    let total = 9_007_199_254_740_995;
    assert_eq!(send(current)?.points, total);
    let list = send(task::list())?;
    assert_eq!(list.len(), 1);
    assert_eq!((list[0].id, list[0].points), (1, total));
    assert_eq!(send(get)?.points, total);
    // The viewer cannot read the large row. Its digest must also be hidden.
    assert!(matches!(snapshot(1), Err(Error::Status(404))));
    let complete = || complete::request(1, &complete::Input {});
    let done = send(complete()?)?;
    assert!(matches!(done.stage, Stage::Done) && matches!(done.review, Stage::Done));
    assert!(matches!(send(complete()?), Err(Error::Status(400))));
    fields.title = "Revised".into();
    fields.points = total;
    fields.stage = Stage::Done;
    fields.review = Stage::Done;
    assert_eq!(send(task::replace(1, &fields)?)?.title, fields.title);
    send(task::delete(1)?)?;
    assert!(matches!(send(task::get(1)?), Err(Error::Status(404))));
    assert!(send(task::list())?.is_empty());
    pages::exercise()?;
    concurrent_edits()?;
    Ok(())
}
