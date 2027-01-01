#![forbid(unsafe_code)]

#[path = "../board_reader_web.rs"]
mod board;
#[path = "../reader_web.rs"]
mod desk;

#[path = "../member_reader_web.rs"]
mod account;

use std::future::Future;
use std::task::{Context, Poll, Waker};

fn main() {
    use desk::{client, enums::Priority, task};
    assert_eq!(client::ReferenceId::new(0), Err(client::Error::InvalidId));
    let large = task::Filters {
        project_id: Some(client::ReferenceId::new(9_007_199_254_740_993).unwrap()),
        member_id: Some(client::ReferenceId::new(i64::MAX).unwrap()),
        ..Default::default()
    };
    let query = "filter.project_id=9007199254740993&filter.member_id=9223372036854775807";
    assert_eq!(task::filtered(&large).path(), format!("/api/task?{query}"));
    assert_eq!(
        task::csv(&large).path(),
        format!("/api/task?format=csv&{query}")
    );
    let filters = task::Filters {
        project_id: Some(client::ReferenceId::new(1).unwrap()),
        priority: Some(Priority::High),
        ..Default::default()
    };
    let request = task::labeled_window(1, &filters, None).unwrap();
    let page = request
        .send_with(|get| {
            assert_eq!(get.method, "GET");
            assert!(get.body.is_none());
            assert_eq!(
                get.path,
                "/api/task/window?page=1&filter.project_id=1&filter.priority=High&labels=page"
            );
            assert_eq!(
                get.headers().collect::<Vec<_>>(),
                [("X-Semaprax-Source", desk::SOURCE_DIGEST)]
            );
            Ok::<_, ()>(client::Response {
                status: 200,
                body: br#"{"page":1,"total":1,"rows":[{
                    "id":5,"project_id":1,"milestone_id":2,"sprint_id":3,"member_id":4,
                    "title":"Review","details":"","priority":"High","status":"Todo",
                    "estimate":5,"spent":2,"remaining":3,"overrun":false,"weight":15,"open":true
                }],"labels":[{"entity":"member","labels":[]},
                    {"entity":"project","labels":[{"id":1,"label":"Delta"}]},
                    {"entity":"milestone","labels":[]},{"entity":"sprint","labels":[]}]}"#
                    .to_vec(),
                row: None,
                source_mismatch: None,
            })
        })
        .unwrap();
    assert_eq!(page.window.rows[0].priority, Priority::High);
    assert_eq!(page.label(0, task::Column::project_id), Some("Delta"));
    assert_eq!(page.label(0, task::Column::member_id), None);
    workboard();
}

fn workboard() {
    use board::{client, enums::Stage, task};
    let filters = task::Filters {
        search: Some("A B".into()),
        stage: Some(Stage::Open),
        ..Default::default()
    };
    let request = task::filtered(&filters);
    assert_eq!(request.path(), "/api/task?q=A%20B&filter.stage=Open");
    let rows = request
        .decode(
            200,
            br#"[{"id":1,"title":"A B","points":3,"stage":"Open","review":"Open"}]"#,
        )
        .unwrap();
    assert_eq!(rows[0].stage, Stage::Open);
    assert_eq!(board::member::list().method(), "GET");
    let inactive = account::member::Filters {
        active: Some(false),
        ..Default::default()
    };
    assert_eq!(
        account::member::filtered(&inactive).path(),
        "/api/member?filter.active=false"
    );
    let viewer = board::member::Filters {
        active: Some(true),
        viewer: Some(false),
        ..Default::default()
    };
    assert_eq!(
        board::member::csv(&viewer).path(),
        "/api/member?format=csv&filter.active=true&filter.viewer=false"
    );

    let send = task::csv(&filters).send_with_async(async |get| {
        assert_eq!(get.method, "GET");
        assert!(get.body.is_none());
        assert_eq!(get.path, "/api/task?format=csv&q=A%20B&filter.stage=Open");
        assert_eq!(get.source, ("X-Semaprax-Source", board::SOURCE_DIGEST));
        Ok::<_, ()>(client::Response {
            status: 412,
            body: Vec::new(),
            row: None,
            source_mismatch: Some("1".into()),
        })
    });
    let mut cx = Context::from_waker(Waker::noop());
    assert!(matches!(
        std::pin::pin!(send).poll(&mut cx),
        Poll::Ready(Err(client::SendError::SourceChanged))
    ));
}
