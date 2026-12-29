#![forbid(unsafe_code)]

#[path = "../lesson_web.rs"]
mod lessons;
#[path = "../node_web.rs"]
mod links;
#[path = "../topic_web.rs"]
mod topics;

use lessons::{client, lesson};
use std::io::{self, Read};

fn main() -> Result<(), client::Error> {
    let mut args = std::env::args().skip(1);
    let mode = args.next();
    let topic_id = args.next().map(|value| value.parse::<i64>().unwrap());
    if mode.as_deref() == Some("--links") {
        let limit = args.next().unwrap().parse().unwrap();
        let status = args.next().map(|value| value.parse().unwrap());
        topic_links(topic_id.unwrap(), limit, status).expect("read-only Topic client");
        return Ok(());
    }
    let filters = lesson::Filters {
        topic_id: topic_id.map(client::ReferenceId::new).transpose()?,
        ..Default::default()
    };
    if mode.as_deref() == Some("--window") {
        let request = lesson::window(1, &filters, None)?;
        assert!(request.body().is_none());
        if let Some(status) = args.next() {
            let window = request.decode(status.parse().unwrap(), &stdin_bytes())?;
            assert_eq!(window.total, 2);
            assert_eq!(window.rows.len(), 2);
            for (row, (id, title)) in window.rows.iter().zip(VISIBLE_LESSONS) {
                assert_eq!((row.id, row.title.as_str()), (id, title));
                assert_eq!(Some(row.topic_id), topic_id);
            }
        } else {
            print_request(&request);
        }
        return Ok(());
    }
    let request = lesson::labeled_window(1, &filters, None)?;
    assert!(request.body().is_none());
    if mode.as_deref() == Some("--request") {
        print_request(&request);
        return Ok(());
    }

    let body = stdin_bytes();
    let result: client::LabeledWindow<lesson::Row> = request.decode(200, &body)?;
    if let Some(id) = topic_id {
        let (expected, label) = match id {
            9_007_199_254_740_992 => (vec![1], None),
            9_007_199_254_740_993 => (vec![2, 3], Some("Visible 雪")),
            _ => panic!("unexpected topic"),
        };
        let rows = &result.window.rows;
        assert_eq!(result.window.total, expected.len() as u64);
        assert_eq!(rows.iter().map(|r| r.id).collect::<Vec<_>>(), expected);
        for (index, row) in rows.iter().enumerate() {
            assert_eq!(row.topic_id, id);
            assert_eq!(result.label(index, lesson::Column::topic_id), label);
        }
        return Ok(());
    }
    let ordinary = lesson::window(1, &Default::default(), None)?;
    assert_eq!(ordinary.path(), "/api/lesson/window?page=1");
    assert!(ordinary.decode(200, &body).is_err());
    assert_eq!((result.window.page, result.window.total), (1, 3));
    let topic = lesson::Column::topic_id;
    assert_eq!(result.window.rows[0].topic_id, 9_007_199_254_740_992);
    assert_eq!(result.window.rows[1].topic_id, 9_007_199_254_740_993);
    assert_eq!(result.label(0, topic), None);
    assert_eq!(result.label(1, topic), Some("Visible 雪"));
    assert_eq!(result.label(2, topic), Some("Visible 雪"));
    assert_eq!(result.label(3, topic), None);
    assert_eq!(result.label(1, lesson::Column::title), None);

    hostile_links();
    self_link().expect("selected Node client");
    Ok(())
}

fn self_link() -> Result<(), links::client::Error> {
    use links::node;
    let request = node::labeled_window(1, &Default::default(), None)?;
    let body = r##"{"page":1,"total":1,
        "rows":[{"id":9007199254740993,"node_id":9007199254740993,"weight":1,"positive":true}],
        "labels":[{"entity":"node","labels":[{"id":9007199254740993,"label":"#9007199254740993"}]}]}"##;
    let result = request.decode(200, body.as_bytes())?;
    assert_eq!(result.window.rows[0].id, 9_007_199_254_740_993);
    assert_eq!(
        result.label(0, node::Column::node_id),
        Some("#9007199254740993")
    );
    let rounded = body.replace("#9007199254740993", "#9007199254740992");
    assert!(request.decode(200, rounded.as_bytes()).is_err());

    let preview = node::links(9_007_199_254_740_993, 1)?;
    assert_eq!(preview.path(), "/api/node/9007199254740993/links?limit=1");
    let body = r##"[{"entity":"node","field":"node_id","total":2,
        "labels":[{"id":9007199254740993,"label":"#9007199254740993"}]}]"##;
    let groups = preview.decode(200, body.as_bytes())?;
    let item = &groups[0].labels[0];
    assert_eq!(item.id, 9_007_199_254_740_993);
    assert_eq!(item.label, "#9007199254740993");
    let rounded = body.replace("#9007199254740993", "#9007199254740992");
    assert!(preview.decode(200, rounded.as_bytes()).is_err());
    Ok(())
}

const VISIBLE_LESSONS: [(i64, &str); 2] = [(2, "Lesson 1"), (3, "Lesson 2")];

fn stdin_bytes() -> Vec<u8> {
    let mut body = Vec::new();
    io::stdin().read_to_end(&mut body).unwrap();
    body
}

fn print_request<T>(request: &client::Request<T>) {
    let wire = (request.method(), request.path(), request.source_header());
    println!("{}", serde_json::to_string(&wire).unwrap());
}

fn topic_links(id: i64, limit: u8, status: Option<u16>) -> Result<(), topics::client::Error> {
    use topics::{client, topic};
    let request: client::Request<Vec<client::LinkGroup>> = topic::links(id, limit)?;
    assert!(request.body().is_none());
    let Some(status) = status else {
        let wire = (request.method(), request.path(), request.source_header());
        println!("{}", serde_json::to_string(&wire).unwrap());
        return Ok(());
    };
    let decoded = request.decode(status, &stdin_bytes());
    if id == 9_007_199_254_740_992 {
        assert!(matches!(decoded, Err(client::Error::Status(404))));
        return Ok(());
    }
    assert_eq!(id, 9_007_199_254_740_993);
    let groups = decoded?;
    assert_eq!(groups.len(), 1);
    let group = &groups[0];
    assert_eq!((group.entity, group.field), ("lesson", "topic_id"));
    assert_eq!(group.total, 2_u64);
    assert_eq!(group.labels.len(), usize::from(limit).min(2));
    for (item, expected) in group.labels.iter().zip(VISIBLE_LESSONS) {
        assert_eq!((item.id, item.label.as_str()), expected);
    }
    Ok(())
}

fn hostile_links() {
    use topics::{client::Error, topic};
    for id in [i64::MIN, -1, 0] {
        assert!(matches!(topic::links(id, 1), Err(Error::InvalidId)));
    }
    for limit in [26, u8::MAX] {
        assert!(matches!(topic::links(1, limit), Err(Error::InvalidLimit)));
    }
    let counts = topic::links(i64::MAX, 0).unwrap();
    assert_eq!(
        counts.path(),
        "/api/topic/9223372036854775807/links?limit=0"
    );
    let max = br#"[{"entity":"lesson","field":"topic_id","total":9007199254740991,"labels":[]}]"#;
    assert_eq!(counts.decode(200, max).unwrap()[0].total, (1_u64 << 53) - 1);

    let request = topic::links(1, 25).unwrap();
    let item = r#"{"id":9223372036854775807,"label":"雪"}"#;
    let group = format!(r#"{{"entity":"lesson","field":"topic_id","total":1,"labels":[{item}]}}"#);
    let valid = format!("[{group}]");
    let groups = request.decode(200, valid.as_bytes()).unwrap();
    assert_eq!(groups[0].labels[0].id, i64::MAX);
    assert!(counts.decode(200, valid.as_bytes()).is_err());
    let reject = |body: &str| {
        assert!(
            matches!(
                request.decode(200, body.as_bytes()),
                Err(Error::InvalidResponse)
            ),
            "{body}"
        );
    };
    for bad in [
        "",
        "[]",
        "{}",
        "[null]",
        &group,
        &format!("[{group},{group}]"),
        &format!("{valid}[]"),
    ] {
        reject(bad);
    }
    for (from, to) in [
        ("lesson", "topic"),
        ("topic_id", "lesson_id"),
        (r#""total":1,"#, ""),
        (r#""total":1"#, r#""total":1,"total":1"#),
        (r#""total":1"#, r#""total":1,"extra":false"#),
        (
            &group[..],
            r#"["lesson","topic_id",1,[{"id":1,"label":"雪"}]]"#,
        ),
        ("9223372036854775807", "0"),
        ("9223372036854775807", "-1"),
        ("9223372036854775807", "9223372036854775808"),
        ("9223372036854775807", r#""1""#),
        (r#""雪""#, "null"),
        (r#""雪""#, r#""雪","extra":0"#),
        (r#""雪""#, r#""雪","label":"雪""#),
        (item, r#"[1,"雪"]"#),
        (item, ""),
    ] {
        reject(&valid.replace(from, to));
    }
    for total in ["0", "-1", "2", "1.0", "null", r#""1""#, "9007199254740992"] {
        let bad = valid.replace("total\":1", &format!("total\":{total}"));
        reject(&bad);
    }
    // A counts-only reply isolates the safe integer bound from label cardinality.
    let overflow =
        br#"[{"entity":"lesson","field":"topic_id","total":9007199254740992,"labels":[]}]"#;
    assert!(counts.decode(200, overflow).is_err());
    let two = valid.replace("total\":1", "total\":2");
    reject(&two.replace(item, &format!("{item},{item}")));
    let empty = valid
        .replace(r#""total":1"#, r#""total":0"#)
        .replace(item, "");
    assert!(request.decode(200, empty.as_bytes()).unwrap()[0]
        .labels
        .is_empty());
    let mut labels = Vec::new();
    for id in 1..=26 {
        labels.push(format!(r#"{{"id":{id},"label":"same"}}"#));
    }
    let full = valid.replace("total\":1", "total\":26");
    assert!(request
        .decode(200, full.replace(item, &labels[..25].join(",")).as_bytes())
        .is_ok());
    reject(&full.replace(item, &labels.join(",")));
}
