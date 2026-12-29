//! Exercise decoding independently of the server's own JSON writer.
use super::web::client::Sort;
use super::{task, transport, Error, Failure, Stage};

fn read_requests() -> Result<(), Error> {
    fn check<T>(request: super::web::client::Request<T>, path: &str) {
        assert_eq!(request.method(), "GET");
        assert_eq!(request.expected_status(), 200);
        assert_eq!(request.path(), path);
        assert_eq!(request.body(), None);
        assert_eq!(
            request.source_header(),
            ("X-Semaprax-Source", super::web::SOURCE_DIGEST)
        );
        assert!(matches!(request.decode(201, b""), Err(Error::Status(201))));
    }
    let filters = task::Filters {
        search: Some("a +".into()),
        stage: Some(Stage::Open),
        review: Some(Stage::Done),
    };
    let query = "q=a%20%2B&filter.stage=Open&filter.review=Done";
    check(task::list(), "/api/task");
    check(task::get(i64::MAX)?, "/api/task/9223372036854775807");
    check(task::labels(), "/api/~labels?entity=task");
    check(task::filtered(&filters), &format!("/api/task?{query}"));
    check(
        task::csv(&filters),
        &format!("/api/task?format=csv&{query}"),
    );
    check(
        task::page(2, Some(3), &filters)?,
        &format!("/api/task/page?limit=2&after=3&{query}"),
    );
    check(
        task::window(2, &filters, Some(Sort::Desc(task::Column::points)))?,
        &format!("/api/task/window?page=2&{query}&sort=points&dir=desc"),
    );
    Ok(())
}

fn decoder() -> Result<(), Error> {
    let filters = task::Filters::default();
    for page in [0, i32::MAX as u32 + 1] {
        assert!(matches!(
            task::window(page, &filters, None),
            Err(Error::InvalidPage)
        ));
    }
    for size in [0, 101, 255] {
        assert!(matches!(
            task::page(size, None, &filters),
            Err(Error::InvalidLimit)
        ));
    }
    for id in [-1, 0] {
        assert!(matches!(
            task::page(1, Some(id), &filters),
            Err(Error::InvalidId)
        ));
    }
    let request = task::page(2, Some(1), &filters)?;
    assert_eq!(request.path(), "/api/task/page?limit=2&after=1");
    assert_eq!(request.method(), "GET");
    assert!(request.body().is_none());
    let row = |id: i64| {
        format!(r#"{{"id":{id},"title":"test","points":1,"stage":"Open","review":"Open"}}"#)
    };
    let a = row(2);
    let b = row(9_007_199_254_740_993);
    let envelope = |rows: &str, next: &str| format!(r#"{{"rows":[{rows}],"next_after":{next}}}"#);
    let descending = format!(" {b}, {a} ");
    let exact = envelope(&format!("{a},{b}"), "9007199254740993");
    let page = request.decode(200, exact.as_bytes())?;
    assert_eq!(page.next_after, Some(9_007_199_254_740_993));
    assert_eq!(page.rows[1].id, page.next_after.unwrap());
    // Key order and JSON escapes must not change the decoded page.
    let reversed = format!(r#"{{"next\u005fafter":9007199254740993,"r\u006fws":[{a},{b}]}}"#);
    assert_eq!(request.decode(200, reversed.as_bytes())?, page);
    let full_last = envelope(&format!("{a},{b}"), "null");
    let terminal = request.decode(200, full_last.as_bytes())?;
    assert_eq!(terminal.rows, page.rows);
    assert_eq!(terminal.next_after, None);
    assert_eq!(
        task::page(100, page.next_after, &filters)?.path(),
        "/api/task/page?limit=100&after=9007199254740993"
    );
    assert!(matches!(
        request.decode(401, exact.as_bytes()),
        Err(Error::Status(401))
    ));
    let last = request.decode(200, br#" { "next_after" : null , "rows" : [ ] } "#)?;
    assert!(last.rows.is_empty() && last.next_after.is_none());
    for invalid in [
        r#"{"rows":[]}"#.to_owned(),
        r#"{"next_after":null}"#.to_owned(),
        r#"{"rows":[],"next_after":null,"more":false}"#.to_owned(),
        r#"{"rows":[],"next_after":null,"next_after":null}"#.to_owned(),
        r#"{"next_after":null,"rows":[],"rows":[]}"#.to_owned(),
        r#"{"rows":[],"r\u006fws":[],"next_after":null}"#.to_owned(),
        format!(r#"{{"next_after":null,"next\u005fafter":9007199254740993,"rows":[{a},{b}]}}"#),
        envelope(&format!("{a},{b}"), r#""9007199254740993""#),
        format!("{exact} {{}}"),
        format!("{reversed}\0"),
        "[[],null]".to_owned(),
        envelope("", "1"),
        envelope(&a, "2"),
        envelope(&row(1), "null"),
        envelope(&format!("{a},{a}"), "null"),
        envelope(&descending, "null"),
        envelope(&format!("{a},{b}"), "2"),
        envelope(&format!("{a},{}", row(i64::MAX)), "9223372036854775807"),
        envelope(&format!("{a},{b},{}", row(i64::MAX)), "null"),
        envelope(r#"[2,"test",1,"Open","Open"]"#, "null"),
    ] {
        assert!(
            matches!(
                request.decode(200, invalid.as_bytes()),
                Err(Error::InvalidResponse)
            ),
            "{invalid}"
        );
    }
    Ok(())
}

pub(super) fn exercise() -> Result<(), Failure> {
    read_requests()?;
    decoder()?;
    // The test transport writes as owner but reads pages as a restricted viewer.
    let filters = task::Filters {
        search: Some("snow 雪&+?#%".into()),
        stage: Some(Stage::Open),
        review: Some(Stage::Open),
    };
    for (id, points) in [(2, 1), (3, 10), (4, 8), (5, 9)] {
        let fields = task::Fields {
            title: if id == 4 {
                "=Snow 雪&+?#% 4, \"four\"".into()
            } else {
                format!("Snow 雪&+?#% {id}")
            },
            points,
            stage: Stage::Open,
            review: Stage::Open,
        };
        assert_eq!(task::create(&fields)?.send_with(transport)?.id, id);
    }
    let labels = task::labels().send_with(transport)?;
    assert_eq!(
        labels
            .iter()
            .map(|l| (l.id, l.label.as_str()))
            .collect::<Vec<_>>(),
        [(2, "Snow 雪&+?#% 2"), (4, "=Snow 雪&+?#% 4, \"four\""),]
    );
    // The viewer cannot read 3 or 5. Both full-list formats must enforce
    // this before matching the search and both namespaced enum filters.
    let rows = task::filtered(&filters).send_with(transport)?;
    assert_eq!(rows.iter().map(|r| r.id).collect::<Vec<_>>(), [2, 4]);
    let header = "id,title,points,stage,review\r\n";
    let quoted = "4,\"'=Snow 雪&+?#% 4, \"\"four\"\"\",8,Open,Open\r\n";
    assert_eq!(
        task::csv(&filters).send_with(transport)?,
        format!("{header}2,Snow 雪&+?#% 2,1,Open,Open\r\n{quoted}")
    );
    let narrow = task::Filters {
        search: Some("snow 雪&+?#% 4".into()),
        ..filters.clone()
    };
    assert_eq!(task::filtered(&narrow).send_with(transport)?, rows[1..]);
    assert_eq!(
        task::csv(&narrow).send_with(transport)?,
        format!("{header}{quoted}")
    );
    // The highest two scores are hidden. Count and sort only readable matches,
    // even when the largest valid page number clamps back to the first page.
    let sort = Sort::Desc(task::Column::points);
    let window = task::window(i32::MAX as u32, &filters, Some(sort))?.send_with(transport)?;
    assert_eq!((window.page, window.total), (1, 2));
    assert!(window.rows.iter().eq(rows.iter().rev()));
    let single = task::window(1, &narrow, None)?.send_with(transport)?;
    assert_eq!((single.page, single.total), (1, 1));
    assert_eq!(single.rows, rows[1..]);

    let done = task::Filters {
        review: Some(Stage::Done),
        ..Default::default()
    };
    assert!(task::filtered(&done).send_with(transport)?.is_empty());
    assert_eq!(task::csv(&done).send_with(transport)?, header);
    let first = task::page(1, None, &filters)?.send_with(transport)?;
    assert_eq!(first.rows.len(), 1);
    assert_eq!((first.rows[0].id, first.next_after), (2, Some(2)));
    task::delete(2)?.send_with(transport)?;
    let last = task::page(1, first.next_after, &filters)?.send_with(transport)?;
    assert_eq!(last.rows.len(), 1);
    assert_eq!((last.rows[0].id, last.next_after), (4, None));
    for id in 3..=5 {
        task::delete(id)?.send_with(transport)?;
    }
    Ok(())
}
