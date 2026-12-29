#![forbid(unsafe_code)]

#[path = "../lesson_web.rs"]
mod lessons;
#[path = "../node_web.rs"]
mod links;

use lessons::{client, lesson};
use std::io::{self, Read};

fn main() -> Result<(), client::Error> {
    let mut args = std::env::args().skip(1);
    let mode = args.next();
    let topic_id = args.next().map(|value| value.parse::<i64>().unwrap());
    let filters = lesson::Filters {
        topic_id: topic_id.map(client::ReferenceId::new).transpose()?,
        ..Default::default()
    };
    let request = lesson::labeled_window(1, &filters, None)?;
    assert!(request.body().is_none());
    if mode.as_deref() == Some("--request") {
        let wire = (request.method(), request.path(), request.source_header());
        println!("{}", serde_json::to_string(&wire).unwrap());
        return Ok(());
    }

    let mut body = Vec::new();
    io::stdin().read_to_end(&mut body).unwrap();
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
    Ok(())
}
