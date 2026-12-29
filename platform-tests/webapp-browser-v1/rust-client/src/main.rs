#![forbid(unsafe_code)]

mod other;
mod pages;
mod pinned;
mod pinned_reader;
mod retitled;
mod web;

use std::io::{self, Write};
use web::client::{Error, SendError, ROW_HEADER};
use web::task::actions::{add_points, complete};
use web::{enums::Stage, task};

// One UTF-8 JSON frame each way. Treat the HTTP payload as text so the
// transport never rounds an integer through a JavaScript number.
// Each independently generated module owns its Rust types.
macro_rules! transport {
    ($module:ident, $name:ident) => {
        fn $name(out: $module::client::Outgoing<'_>) -> io::Result<$module::client::Response> {
            let frame = (
                out.method,
                out.path,
                out.body.map(|b| std::str::from_utf8(b).unwrap()),
                out.headers().collect::<Vec<_>>(),
            );
            writeln!(io::stdout(), "{}", serde_json::to_string(&frame)?)?;
            io::stdout().flush()?;
            let mut line = String::new();
            io::stdin().read_line(&mut line)?;
            let (status, text, row, source_mismatch): (_, String, _, _) =
                serde_json::from_str(&line)?;
            Ok($module::client::Response {
                status,
                body: text.into_bytes(),
                row,
                source_mismatch,
            })
        }
    };
}
transport!(web, transport);
transport!(other, old_transport);
transport!(pinned, writer);
transport!(pinned_reader, reader);
transport!(retitled, stale_writer);

// Both writers get the very same row guard. Only their deployment pins differ.
fn deployment_check(id: i64) {
    assert_eq!(pinned::SOURCE_DIGEST, retitled::SOURCE_DIGEST);
    assert_eq!(pinned::PROJECTION_DIGEST, pinned_reader::PROJECTION_DIGEST);
    assert_ne!(pinned::PROJECTION_DIGEST, retitled::PROJECTION_DIGEST);
    let read = pinned_reader::task::get(id)
        .unwrap()
        .send_with(reader)
        .unwrap();
    assert_eq!(read.points, 7);
    assert!(matches!(
        retitled::task::get(id).unwrap().send_with(stale_writer),
        Err(retitled::client::SendError::SourceChanged)
    ));
    let mut previous = None;
    let live = pinned::task::snapshot_with(id, |out| {
        let response = writer(out)?;
        previous = Some(
            retitled::task::snapshot(id, response.status, &response.body, response.row.as_deref())
                .unwrap(),
        );
        Ok::<_, io::Error>(response)
    })
    .unwrap();
    let previous = previous.unwrap();
    let mut fields = previous.fields();
    fields.points = 8;
    assert!(matches!(
        previous.replace(&fields).unwrap().send_with(stale_writer),
        Err(retitled::client::SendError::SourceChanged)
    ));
    let mut fields = live.fields();
    fields.points = 8;
    let updated = live.replace(&fields).unwrap().send_with(writer).unwrap();
    assert_eq!(updated.points, 8);
}

type Failure = SendError<io::Error>;

fn concurrent_edits() -> Result<(), Failure> {
    assert_eq!(ROW_HEADER, "X-Semaprax-Row");
    let fields = task::Fields {
        title: "Shared".into(),
        points: 2,
        stage: Stage::Open,
        review: Stage::Open,
    };
    let id = task::create(&fields)?.send_with(transport)?.id;
    let first = task::snapshot_with(id, transport)?;
    let second = task::snapshot_with(id, transport)?;
    assert_eq!(first.row().points, 2);
    let mut fields = first.fields();
    fields.points = 3;
    // The viewer may read this row but never replace it, even with its digest.
    assert!(matches!(
        first.replace(&fields)?.send_with(transport),
        Err(SendError::Client(Error::Status(403)))
    ));
    assert_eq!(first.replace(&fields)?.send_with(transport)?.points, 3);
    fields.points = 4;
    assert!(matches!(
        second.replace(&fields)?.send_with(transport),
        Err(SendError::Client(Error::Status(412)))
    ));
    assert!(matches!(
        second.delete()?.send_with(transport),
        Err(SendError::Client(Error::Status(412)))
    ));
    let input = add_points::Input { input_amount: 4 };
    // A readable but unwritable row must not reveal that the guard is stale.
    for status in [403, 412] {
        assert!(matches!(
            add_points::guarded(&second, &input)?.send_with(transport),
            Err(SendError::Client(Error::Status(code))) if code == status
        ));
    }
    // Decode the same authorized GET in both clients to isolate source drift.
    let mut previous = None;
    let latest = task::snapshot_with(id, |out| {
        let response = transport(out)?;
        previous = Some(
            other::task::snapshot(id, response.status, &response.body, response.row.as_deref())
                .unwrap(),
        );
        Ok::<_, io::Error>(response)
    })?;
    assert_eq!(latest.row().points, 3);
    use other::task::actions::add_points as old;
    let stale = old::guarded(&previous.unwrap(), &old::Input { input_amount: 4 }).unwrap();
    let action = add_points::guarded(&latest, &input)?;
    assert_eq!(action.header(), latest.delete()?.header());
    assert_eq!(action.header(), stale.header());
    assert_ne!(action.source_header(), stale.source_header());
    assert_eq!(action.expected_status(), 200);
    assert!(matches!(
        stale.send_with(old_transport),
        Err(other::client::SendError::SourceChanged)
    ));
    let updated = action.send_with(transport)?;
    assert_eq!((updated.id, updated.points), (id, 7));
    let final_row = task::snapshot_with(id, transport)?;
    assert_eq!(*final_row.row(), updated);
    deployment_check(id);
    let updated_row = task::snapshot_with(id, transport)?;
    assert_eq!(updated_row.row().points, 8);
    updated_row.delete()?.send_with(transport)?;
    assert!(matches!(
        task::snapshot_with(id, transport),
        Err(SendError::Client(Error::Status(404)))
    ));
    Ok(())
}

fn main() -> Result<(), Failure> {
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

    let row = task::create(&fields)?.send_with(transport)?;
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
    assert!(matches!(
        increase()?.send_with(transport),
        Err(SendError::Client(Error::Status(403)))
    ));
    // Two independently generated clients agree on the wire call, but their
    // action implementations differ. Only the deployed source should run.
    use other::task::actions::add_points as stale;
    let stale_request = || {
        stale::request(
            1,
            &stale::Input {
                input_amount: 9_007_199_254_740_993,
            },
        )
        .unwrap()
    };
    let old = stale_request();
    let current = increase()?;
    assert_eq!(old.body(), current.body());
    assert_eq!(old.path(), current.path());
    assert_ne!(old.source_header(), current.source_header());
    // Compare the old body decoder and the header-aware result on one
    // real response, without dispatching the mutation twice.
    let refusal = stale_request().send_with(|out| {
        let response = old_transport(out)?;
        assert!(matches!(
            old.decode(response.status, &response.body),
            Err(other::client::Error::Status(412))
        ));
        Ok::<_, io::Error>(response)
    });
    assert!(matches!(
        refusal,
        Err(other::client::SendError::SourceChanged)
    ));
    let total = 9_007_199_254_740_995;
    assert_eq!(current.send_with(transport)?.points, total);
    let list = task::list().send_with(transport)?;
    assert_eq!(list.len(), 1);
    assert_eq!((list[0].id, list[0].points), (1, total));
    assert_eq!(get.send_with(transport)?.points, total);
    // The viewer cannot read the large row. Its digest must also be hidden.
    assert!(matches!(
        task::snapshot_with(1, transport),
        Err(SendError::Client(Error::Status(404)))
    ));
    let complete = || complete::request(1, &complete::Input {});
    let done = complete()?.send_with(transport)?;
    assert!(matches!(done.stage, Stage::Done) && matches!(done.review, Stage::Done));
    assert!(matches!(
        complete()?.send_with(transport),
        Err(SendError::Client(Error::Status(400)))
    ));
    fields.title = "Revised".into();
    fields.points = total;
    fields.stage = Stage::Done;
    fields.review = Stage::Done;
    assert_eq!(
        task::replace(1, &fields)?.send_with(transport)?.title,
        fields.title
    );
    task::delete(1)?.send_with(transport)?;
    assert!(matches!(
        task::get(1)?.send_with(transport),
        Err(SendError::Client(Error::Status(404)))
    ));
    assert!(task::list().send_with(transport)?.is_empty());
    pages::exercise()?;
    concurrent_edits()?;
    Ok(())
}
