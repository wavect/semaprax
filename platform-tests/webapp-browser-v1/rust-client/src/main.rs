#![forbid(unsafe_code)]

mod pages;
mod web;

use std::io::{self, Write};
use web::client::{Error, Request};
use web::task::actions::{add_points, complete};
use web::{enums::Stage, task};

// One UTF-8 JSON frame each way. Treat the HTTP payload as text so the
// transport never rounds an integer through a JavaScript number.
fn send<T>(request: Request<T>) -> Result<T, Error> {
    let body = request.body().map(|b| std::str::from_utf8(b).unwrap());
    let frame = (request.method(), request.path(), body);
    println!("{}", serde_json::to_string(&frame).unwrap());
    io::stdout().flush().unwrap();
    let mut line = String::new();
    io::stdin().read_line(&mut line).unwrap();
    let (status, text): (u16, String) = serde_json::from_str(&line).unwrap();
    request.decode(status, text.as_bytes())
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
    let total = 9_007_199_254_740_995;
    assert_eq!(send(increase()?)?.points, total);
    let list = send(task::list())?;
    assert_eq!(list.len(), 1);
    assert_eq!((list[0].id, list[0].points), (1, total));
    assert_eq!(send(get)?.points, total);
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
    Ok(())
}
