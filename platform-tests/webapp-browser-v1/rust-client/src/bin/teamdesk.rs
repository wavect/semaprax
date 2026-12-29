#![forbid(unsafe_code)]

#[path = "../task_web.rs"]
mod selected;
#[path = "../teamdesk_web.rs"]
mod web;

use std::future::Future;
use web::{
    client::Computed,
    enums::{Priority, TaskStatus},
    task,
};

// Only deserialize_str may borrow the case. In particular deserialize_string
// and deserialize_any must fail even for a known case.
struct BorrowedOnly<'a>(&'a str);

impl<'de> serde::Deserializer<'de> for BorrowedOnly<'de> {
    type Error = serde::de::value::Error;

    fn deserialize_str<V: serde::de::Visitor<'de>>(
        self,
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        visitor.visit_borrowed_str(self.0)
    }

    fn deserialize_any<V: serde::de::Visitor<'de>>(self, _: V) -> Result<V::Value, Self::Error> {
        Err(serde::de::Error::custom("expected deserialize_str"))
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char string bytes byte_buf
        option unit unit_struct newtype_struct seq tuple tuple_struct map struct enum
        identifier ignored_any
    }
}

fn enum_case<E>(expected: E, name: &str, escaped: &str)
where
    E: serde::de::DeserializeOwned
        + serde::Serialize
        + TryFrom<String, Error = &'static str>
        + Eq
        + std::fmt::Debug,
{
    assert_eq!(E::deserialize(BorrowedOnly(name)).unwrap(), expected);
    assert_eq!(E::try_from(name.to_owned()).unwrap(), expected);
    let json = format!(r#""{name}""#);
    assert_eq!(serde_json::to_string(&expected).unwrap(), json);
    assert_eq!(serde_json::from_str::<E>(&json).unwrap(), expected);
    // Escaped JSON requires visiting transient decoded text.
    assert_eq!(serde_json::from_str::<E>(escaped).unwrap(), expected);
    for bad in [
        name.to_lowercase(),
        format!("{name} "),
        "Unknown".to_owned(),
    ] {
        assert!(E::deserialize(BorrowedOnly(&bad)).is_err());
        assert!(serde_json::from_str::<E>(&format!(r#""{bad}""#)).is_err());
        assert!(E::try_from(bad).is_err());
    }
    let tagged = format!(r#"{{"{name}":null}}"#);
    for bad in [tagged.as_str(), "0", "false", "null", "[]"] {
        assert!(serde_json::from_str::<E>(bad).is_err(), "{bad}");
    }
}

fn main() -> Result<(), web::client::Error> {
    enum_case(Priority::High, "High", r#""H\u0069gh""#);
    enum_case(selected::enums::Priority::High, "High", r#""H\u0069gh""#);
    enum_case(TaskStatus::Todo, "Todo", r#""\u0054odo""#);
    enum_case(selected::enums::TaskStatus::Todo, "Todo", r#""\u0054odo""#);

    let mut fields = task::Fields {
        project_id: 1,
        milestone_id: 2,
        sprint_id: 3,
        member_id: 4,
        title: "Verify references".into(),
        details: String::new(),
        priority: Priority::High,
        status: TaskStatus::Todo,
        estimate: 5,
        spent: 2,
    };
    let create = task::create(&fields)?;
    let wire = std::str::from_utf8(create.body().unwrap()).unwrap();
    let row = format!(
        r#"{{"id":5,"remaining":3,"overrun":false,"weight":15,"open":true,{}"#,
        &wire[1..]
    );
    let result = create.decode(201, row.as_bytes())?;
    assert_eq!(result.open, Computed::Value(true));
    assert_eq!(result.remaining, Computed::Value(3));
    assert_eq!(result.project_id, 1);
    let broken = row.replace(r#""project_id":1"#, r#""project_id":0"#);
    assert!(create.decode(201, broken.as_bytes()).is_err());
    selected_task(&row, &broken).expect("task-only client");
    transport_checks(&row, wire);
    fields.project_id = 0;
    assert!(task::create(&fields).is_err());
    Ok(())
}

// Consume a response built from the unscoped client's actual wire keys.
fn selected_task(row: &str, broken: &str) -> Result<(), selected::client::Error> {
    use selected::{
        client::{Computed, Error},
        enums::{Priority, TaskStatus},
        task,
    };

    assert_eq!(selected::MODULE, web::MODULE);
    assert_eq!(selected::SOURCE_DIGEST, web::SOURCE_DIGEST);
    let source = include_str!("../task_web.rs");
    let complete = include_str!("../teamdesk_web.rs");
    assert!(source.len() < complete.len());
    for name in ["list", "labels", "page", "filtered", "csv", "snapshot"] {
        let declaration = format!("pub fn {name}(");
        assert_eq!(complete.matches(&declaration).count(), 1, "{declaration}");
        assert_eq!(source.matches(&declaration).count(), 1, "{declaration}");
    }
    assert!(!complete.contains("#[macro_export]"));
    let member = complete.split_once("pub mod member {").unwrap().1;
    let member = member.split("pub mod ").next().unwrap();
    assert!(!member.contains("__spx_writes!"));
    assert!(!member.contains("pub struct Fields"));
    assert!(!member.contains("snapshot_with"));
    for generated in [source, complete] {
        assert_eq!(generated.matches("pub fn snapshot_with<").count(), 1);
        assert_eq!(
            generated.matches("impl client::EntityRow for Row").count(),
            1
        );
    }
    let modules: Vec<_> = source
        .lines()
        .filter(|s| s.trim_start().starts_with("pub mod "))
        .collect();
    assert_eq!(
        modules,
        ["pub mod client {", "pub mod enums {", "pub mod task {"]
    );
    let mut enums: Vec<_> = source
        .split_once("pub mod enums {")
        .unwrap()
        .1
        .lines()
        .filter(|s| s.trim_start().starts_with("pub enum "))
        .collect();
    enums.sort_unstable();
    assert_eq!(enums, ["pub enum Priority {", "pub enum TaskStatus {"]);

    compare_labels()?;
    compare_links()?;
    for id in [i64::MIN, -1, 0] {
        assert_eq!(
            selected::client::ReferenceId::new(id),
            Err(Error::InvalidId)
        );
    }
    let filters = task::Filters {
        search: Some("Verify references".into()),
        project_id: Some(selected::client::ReferenceId::new(1)?),
        member_id: Some(selected::client::ReferenceId::new(4)?),
        priority: Some(Priority::High),
        status: Some(TaskStatus::Todo),
        ..Default::default()
    };
    // The full client shares request builders. The standalone client emits
    // them inline. Both must produce the same requests from the same wire row.
    let all = web::task::Filters {
        search: filters.search.clone(),
        project_id: Some(web::client::ReferenceId::new(1).unwrap()),
        member_id: Some(web::client::ReferenceId::new(4).unwrap()),
        priority: Some(web::enums::Priority::High),
        status: Some(web::enums::TaskStatus::Todo),
        ..Default::default()
    };
    assert_eq!(
        task::filtered(&filters).path(),
        web::task::filtered(&all).path()
    );
    compare_windows(row, &filters, &all);
    assert_eq!(task::csv(&filters).path(), web::task::csv(&all).path());
    let tag = "b".repeat(64);
    let single = task::snapshot(5, 200, row.as_bytes(), Some(&tag))?;
    let full = web::task::snapshot(5, 200, row.as_bytes(), Some(&tag)).unwrap();
    let one = format!("[{row}]");
    let duplicate = format!("[{row},{row}]");
    let header = "id,project_id,milestone_id,sprint_id,member_id,title,details,priority,status,estimate,spent,remaining,overrun,weight,open\r\n";
    let payment = "id,invoice_id,amount,day\r\n";
    macro_rules! reads {
        ($api:ident, $snapshot:ident) => {{
            let list = $api::task::list();
            assert_eq!(list.path(), "/api/task");
            assert_eq!(
                list.decode(200, one.as_bytes()).unwrap().as_slice(),
                std::slice::from_ref($snapshot.row())
            );
            assert_eq!(
                list.decode(200, duplicate.as_bytes()),
                Err($api::client::Error::InvalidResponse)
            );
            let csv = $api::task::csv(&Default::default());
            assert_eq!(csv.decode(200, header.as_bytes()).unwrap(), header);
            assert_eq!(
                csv.decode(200, payment.as_bytes()),
                Err($api::client::Error::InvalidResponse)
            );
        }};
    }
    reads!(selected, single);
    reads!(web, full);
    let csv = web::payment::csv(&Default::default());
    assert_eq!(csv.decode(200, payment.as_bytes()).unwrap(), payment);
    assert_eq!(
        csv.decode(200, header.as_bytes()),
        Err(web::client::Error::InvalidResponse)
    );
    let single_write = single.replace(&single.fields())?;
    let full_write = full.replace(&full.fields()).unwrap();
    let pin = ("X-Semaprax-Source", web::SOURCE_DIGEST);
    assert_eq!(task::list().source_header(), pin);
    assert_eq!(web::task::list().source_header(), pin);
    assert_eq!(single_write.source_header(), pin);
    assert_eq!(full_write.source_header(), pin);
    assert_eq!(single_write.path(), full_write.path());
    assert_eq!(single_write.body(), full_write.body());
    assert_eq!(single_write.header(), ("X-Semaprax-If-Row", tag.as_str()));
    assert_eq!(single_write.header(), full_write.header());
    assert_eq!(single.delete()?.header(), full.delete().unwrap().header());
    let request = task::page(1, Some(4), &filters)?;
    assert_eq!(
        request.path(),
        web::task::page(1, Some(4), &all).unwrap().path()
    );
    assert_eq!(request.method(), "GET");
    assert!(request.body().is_none());
    assert_eq!(request.path(), "/api/task/page?limit=1&after=4&q=Verify%20references&filter.project_id=1&filter.member_id=4&filter.priority=High&filter.status=Todo");
    let page = |item: &str| format!(r#"{{"rows":[{item}],"next_after":5}}"#);
    let decoded = request.decode(200, page(row).as_bytes())?;
    assert_eq!(decoded.next_after, Some(5));
    assert_eq!(decoded.rows.len(), 1);
    let item = &decoded.rows[0];
    assert_eq!(item.id, 5);
    assert_eq!(
        (
            item.project_id,
            item.milestone_id,
            item.sprint_id,
            item.member_id
        ),
        (1, 2, 3, 4)
    );
    assert_eq!(item.priority, Priority::High);
    assert_eq!(item.status, TaskStatus::Todo);
    assert_eq!(item.weight, Computed::Value(15));
    for malformed in [page(broken), page(&row.replace("\"Todo\"", "\"Planned\""))] {
        assert_eq!(
            request.decode(200, malformed.as_bytes()),
            Err(Error::InvalidResponse)
        );
    }
    Ok(())
}

fn compare_windows(row: &str, filters: &selected::task::Filters, all: &web::task::Filters) {
    use selected::{
        client::{Error, Sort},
        task::{window, Column},
    };
    let sorted = window(1, filters, Some(Sort::Desc(Column::remaining))).unwrap();
    let full = web::task::window(
        1,
        all,
        Some(web::client::Sort::Desc(web::task::Column::remaining)),
    )
    .unwrap();
    assert_eq!(sorted.path(), "/api/task/window?page=1&q=Verify%20references&filter.project_id=1&filter.member_id=4&filter.priority=High&filter.status=Todo&sort=remaining&dir=desc");
    assert_eq!(full.path(), sorted.path());
    assert_eq!(sorted.method(), "GET");
    assert!(sorted.body().is_none());
    let other = row.replace(r#""id":5"#, r#""id":6"#);
    let low = other.replace(r#""remaining":3"#, r#""remaining":1"#);
    let failed = other.replace(r#""remaining":3"#, r#""remaining":{"error":"overflow"}"#);
    compare_labeled_windows(row, &low, filters, all);
    let pair = |a: &str, b: &str| format!(r#"{{"page":1,"total":2,"rows":[{a},{b}]}}"#);
    for (body, ids) in [
        (pair(row, &low), [5, 6]),
        (pair(&failed, row), [6, 5]),
        (pair(&other, row), [6, 5]),
    ] {
        let single = sorted.decode(200, body.as_bytes()).unwrap();
        let both = full.decode(200, body.as_bytes()).unwrap();
        assert_eq!((single.page, single.total, single.rows.len()), (1, 2, 2));
        assert_eq!((both.page, both.total), (1, 2));
        assert_eq!(single.rows.iter().map(|r| r.id).collect::<Vec<_>>(), ids);
        assert_eq!(both.rows.iter().map(|r| r.id).collect::<Vec<_>>(), ids);
    }
    for body in [pair(&low, row), pair(row, &failed), pair(row, row)] {
        assert!(matches!(
            sorted.decode(200, body.as_bytes()),
            Err(Error::InvalidResponse)
        ));
        assert!(matches!(
            full.decode(200, body.as_bytes()),
            Err(web::client::Error::InvalidResponse)
        ));
    }

    let plain = |page| window(page, &Default::default(), None);
    let max = i32::MAX as u32;
    assert!(plain(0).is_err() && plain(max + 1).is_err());
    let last = plain(max).unwrap();
    assert_eq!(last.path(), "/api/task/window?page=2147483647");
    let reply = |page: u32, total: u64, rows: &str| {
        format!(r#"{{"page":{page},"total":{total},"rows":[{rows}]}}"#)
    };
    let clamped = reply(2, 26, row);
    let result = last.decode(200, clamped.as_bytes()).unwrap();
    assert_eq!((result.page, result.total, result.rows[0].id), (2, 26, 5));
    assert!(last
        .decode(200, reply(1, 0, "").as_bytes())
        .unwrap()
        .rows
        .is_empty());
    assert!(plain(1).unwrap().decode(200, clamped.as_bytes()).is_err());
    let rows = (1..=25)
        .map(|id| row.replace(r#""id":5"#, &format!(r#""id":{id}"#)))
        .collect::<Vec<_>>()
        .join(",");
    let limit = u64::from(max) * 25;
    assert_eq!(
        last.decode(200, reply(max, limit, &rows).as_bytes())
            .unwrap()
            .total,
        limit
    );
    for bad in [
        reply(max, limit + 1, &rows),
        reply(
            max,
            limit,
            &format!("{rows},{}", row.replace(r#""id":5"#, r#""id":26"#)),
        ),
        reply(2, 26, &row.replace(r#""id":5"#, r#""id":0"#)),
        reply(2, 26, "[]"),
        clamped.replace(r#""page":2,"#, ""),
        clamped.replace(r#""total":26,"#, ""),
        r#"{"page":1,"total":0}"#.to_owned(),
        reply(1, 26, &rows),
        reply(2, 26, ""),
        reply(1, 2, row),
        reply(1, 0, row),
        reply(0, 0, ""),
        clamped.replace("26", r#""26""#),
        clamped.replacen('{', r#"{"page":2,"#, 1),
        clamped.replacen('{', r#"{"extra":true,"#, 1),
        format!("[2,26,[{row}]]"),
    ] {
        assert!(matches!(
            last.decode(200, bad.as_bytes()),
            Err(Error::InvalidResponse)
        ));
    }
}

fn compare_labeled_windows(
    row: &str,
    low: &str,
    filters: &selected::task::Filters,
    all: &web::task::Filters,
) {
    // First occurrence, not numeric order. The other targets repeat across rows.
    let high = row.replace(r#""project_id":1"#, r#""project_id":9007199254740993"#);
    let member = r#"{"entity":"member","labels":[]}"#;
    let first = r#"{"id":9007199254740993,"label":"雪"}"#;
    let second = r#"{"id":1,"label":"Delta"}"#;
    let project = format!(r#"{{"entity":"project","labels":[{first},{second}]}}"#);
    let milestone = r#"{"entity":"milestone","labels":[{"id":2,"label":"Launch"}]}"#;
    let sprint = r#"{"entity":"sprint","labels":[{"id":3,"label":"June"}]}"#;
    let groups = format!("{member},{project},{milestone},{sprint}");
    let rows = format!("{high},{low}");
    let plain = format!(r#"{{"page":1,"total":2,"rows":[{rows}]}}"#);
    let body = format!(r#"{{"page":1,"total":2,"rows":[{rows}],"labels":[{groups}]}}"#);
    let missing = body.replace(&format!("{first},"), "");
    let excess = (1..=26)
        .map(|id| format!(r#"{{"id":{id},"label":"extra"}}"#))
        .collect::<Vec<_>>()
        .join(",");
    let bad = [
        plain,
        body.replace(&rows, &format!("{low},{high}")),
        body.replace(low, &high),
        body.replace(r#""total":2"#, r#""total":3"#),
        body.replace(r#""page":1"#, r#""page":2"#),
        body.replace(&groups, &format!("{project},{member},{milestone},{sprint}")),
        body.replace(member, &project),
        body.replace(r#""member""#, r#""unknown""#),
        body.replace(&format!(",{sprint}"), ""),
        body.replace(&groups, &format!("{groups},{member}")),
        body.replace(first, second),
        body.replace(&format!("{first},{second}"), &format!("{second},{first}")),
        body.replace(first, r#"{"id":9007199254740992,"label":"雪"}"#),
        body.replace(&format!("{first},{second}"), &excess),
        body.replace(first, r#"{"id":9007199254740993,"label":false}"#),
        body.replace(first, r#"{"id":9007199254740993,"label":"雪","extra":0}"#),
        body.replacen(r#""entity":"#, r#""extra":0,"entity":"#, 1),
        body.replacen('{', r#"{"extra":0,"#, 1),
        body.replacen('{', r#"{"labels":[],"#, 1),
    ];
    // Both clients expose the same API even without the target modules.
    macro_rules! check {
        ($module:ident, $filters:expr) => {{
            use crate::$module::{
                client::{Error, LabeledWindow, Request, Sort},
                task::{labeled_window, window, Column, Row},
            };
            let sort = Some(Sort::Desc(Column::remaining));
            let ordinary = window(1, $filters, sort).unwrap();
            let req: Request<LabeledWindow<Row>> = labeled_window(1, $filters, sort).unwrap();
            assert_eq!(req.path(), format!("{}&labels=page", ordinary.path()));
            assert_eq!(req.method(), "GET");
            assert!(req.body().is_none());
            assert!(labeled_window(0, $filters, None).is_err());
            assert!(ordinary.decode(200, body.as_bytes()).is_err());
            assert!(req.decode(201, body.as_bytes()).is_err());
            let page = req.decode(200, body.as_bytes()).unwrap();
            assert_eq!((page.window.page, page.window.total), (1, 2));
            assert_eq!(page.window.rows[0].project_id, 9007199254740993);
            assert_eq!(page.label(0, Column::project_id), Some("雪"));
            assert_eq!(page.label(1, Column::project_id), Some("Delta"));
            assert_eq!(page.label(2, Column::project_id), None);
            assert_eq!(page.label(0, Column::title), None);
            for index in 0..2 {
                assert_eq!(page.label(index, Column::member_id), None);
                assert_eq!(page.label(index, Column::milestone_id), Some("Launch"));
                assert_eq!(page.label(index, Column::sprint_id), Some("June"));
            }
            let hidden = req.decode(200, missing.as_bytes()).unwrap();
            assert_eq!(hidden.label(0, Column::project_id), None);
            assert_eq!(hidden.label(1, Column::project_id), Some("Delta"));
            for wire in &bad {
                assert!(
                    matches!(
                        req.decode(200, wire.as_bytes()),
                        Err(Error::InvalidResponse)
                    ),
                    "{wire}"
                );
            }
        }};
    }
    check!(selected, filters);
    check!(web, all);
}

// A task-only client still knows every incoming field. The same row ID
// can legitimately occur in different child collections.
fn compare_links() -> Result<(), selected::client::Error> {
    use selected::client::Error;
    let request = selected::task::links(7, 1)?;
    let full = web::task::links(7, 1).unwrap();
    assert_eq!(request.path(), "/api/task/7/links?limit=1");
    assert_eq!(request.path(), full.path());
    let comment =
        r#"{"entity":"comment","field":"task_id","total":2,"labels":[{"id":7,"label":"hello"}]}"#;
    let time =
        r##"{"entity":"time_entry","field":"task_id","total":1,"labels":[{"id":7,"label":"#7"}]}"##;
    let body = format!("[{comment},{time}]");
    let groups = request.decode(200, body.as_bytes())?;
    let all = full.decode(200, body.as_bytes()).unwrap();
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].total, 2);
    assert_eq!(groups[1].labels[0].label, "#7");
    assert_eq!(all.len(), groups.len());
    for (a, b) in all.iter().zip(&groups) {
        assert_eq!((a.entity, a.field, a.total), (b.entity, b.field, b.total));
        assert_eq!(a.labels[0].id, b.labels[0].id);
        assert_eq!(a.labels[0].label, b.labels[0].label);
    }
    for bad in [
        format!("[{time},{comment}]"),
        format!("[{comment},{comment}]"),
        format!("[{comment}]"),
        format!("[{comment},{time},{time}]"),
        body.replace("#7", "#8"),
        body.replace("task_id", "member_id"),
    ] {
        assert_eq!(
            request.decode(200, bad.as_bytes()),
            Err(Error::InvalidResponse)
        );
        assert_eq!(
            full.decode(200, bad.as_bytes()),
            Err(web::client::Error::InvalidResponse)
        );
    }
    Ok(())
}

fn compare_labels() -> Result<(), selected::client::Error> {
    use selected::client::{Error, Label};

    let all = web::task::labels();
    let task = selected::task::labels();
    assert_eq!(task.path(), "/api/~labels?entity=task");
    assert_eq!(task.path(), all.path());
    assert_eq!(task.method(), "GET");
    assert!(task.body().is_none());
    assert_eq!(task.expected_status(), 200);
    let account = web::member::labels();
    assert_eq!(account.path(), "/api/~labels?entity=member");
    let empty = br#"[{"entity":"member","labels":[]}]"#;
    assert!(account.decode(200, empty).unwrap().is_empty());
    assert_eq!(task.decode(200, empty), Err(Error::InvalidResponse));
    assert_eq!(task.decode(403, b"denied"), Err(Error::Status(403)));

    // Payment has no stored text and must use its own exact ID label.
    let payment = web::payment::labels();
    let fallback = br##"[{"entity":"payment","labels":[{"id":7,"label":"#7"}]}]"##;
    assert_eq!(payment.decode(200, fallback).unwrap()[0].label, "#7");
    for label in ["#8", "雪"] {
        let wire = format!(r#"[{{"entity":"payment","labels":[{{"id":7,"label":"{label}"}}]}}]"#);
        assert_eq!(
            payment.decode(200, wire.as_bytes()),
            Err(web::client::Error::InvalidResponse)
        );
    }

    // Keep collection order, even when IDs descend and cannot round-trip via f64.
    let wire = r#"[{"entity":"task","labels":[{"id":9007199254740993,"label":"雪"},{"id":2,"label":""}]}]"#;
    let labels = task.decode(200, wire.as_bytes())?;
    assert_eq!(
        labels,
        [
            Label {
                id: 9_007_199_254_740_993,
                label: "雪".into()
            },
            Label {
                id: 2,
                label: String::new()
            },
        ]
    );
    let full = all.decode(200, wire.as_bytes()).unwrap();
    assert_eq!(labels.len(), full.len());
    for (single, all) in labels.iter().zip(full) {
        assert_eq!(single.id, all.id);
        assert_eq!(single.label, all.label);
    }

    for bad in [
        "[]",
        r#"[{"entity":"task","labels":[]},{"entity":"task","labels":[]}]"#,
        r#"[["task",[]]]"#,
        r#"[{"entity":"task","labels":[],"more":false}]"#,
        r#"[{"entity":"task","entity":"task","labels":[]}]"#,
        r#"[{"entity":"task","labels":[],"labels":[]}]"#,
        r#"[{"entity":"task"}]"#,
        r#"[{"entity":"task","labels":{}}]"#,
    ] {
        assert_eq!(
            task.decode(200, bad.as_bytes()),
            Err(Error::InvalidResponse),
            "{bad}"
        );
    }
    for bad in [
        r#"[1,"positional"]"#,
        r#"{"id":1,"label":"a","x":1}"#,
        r#"{"id":1,"id":2,"label":"b"}"#,
        r#"{"id":1,"label":"a","label":"b"}"#,
        r#"{"id":1,"label":false}"#,
        r#"{"id":1}"#,
        r#"{"id":-1,"label":"a"}"#,
        r#"{"id":0,"label":"a"}"#,
        r#"{"id":1.0,"label":"a"}"#,
        r#"{"id":"1","label":"a"}"#,
        r#"{"id":9223372036854775808,"label":"a"}"#,
        r#"{"id":1,"label":"a"},{"id":1,"label":"b"}"#,
    ] {
        let group = format!(r#"[{{"entity":"task","labels":[{bad}]}}]"#);
        assert_eq!(
            task.decode(200, group.as_bytes()),
            Err(Error::InvalidResponse),
            "{bad}"
        );
    }
    Ok(())
}

// A single deterministic yield, with no executor or wall-clock waits.
async fn suspend_once() {
    use std::task::Poll;
    let mut first = true;
    std::future::poll_fn(|cx| {
        if std::mem::take(&mut first) {
            cx.waker().wake_by_ref();
            Poll::Pending
        } else {
            Poll::Ready(())
        }
    })
    .await
}

fn after_yields(future: impl Future<Output = ()>, count: usize) {
    use std::task::{Context, Poll, Waker};
    let mut future = std::pin::pin!(future);
    let mut cx = Context::from_waker(Waker::noop());
    for _ in 0..count {
        assert_eq!(future.as_mut().poll(&mut cx), Poll::Pending);
    }
    assert_eq!(future.as_mut().poll(&mut cx), Poll::Ready(()));
}

// The selected client emits these methods inline. The full client's shared
// methods must forward the same bytes and enforce the same response rules.
fn transport_checks(row: &str, wire: &str) {
    macro_rules! exercise {
        ($api:ident) => {{
            use $api::{
                client::{Error, Response, SendError},
                task,
            };

            for id in [0, -1] {
                assert!(matches!(
                    task::snapshot_with::<()>(id, |_| panic!("sent invalid id")),
                    Err(SendError::Client(Error::InvalidId))
                ));
            }
            let pin = ("X-Semaprax-Source", $api::SOURCE_DIGEST);
            let digest = "f".repeat(64);
            let guard = ("X-Semaprax-If-Row", digest.as_str());
            let response = |status, marker: Option<&str>| Response {
                status,
                body: row.as_bytes().to_owned(),
                row: Some(digest.clone()),
                source_mismatch: marker.map(str::to_owned),
            };
            let snapshot = task::snapshot_with::<()>(5, |request| {
                assert_eq!((request.method, request.path), ("GET", "/api/task/5"));
                assert_eq!(request.body, None);
                assert_eq!(request.source, pin);
                assert_eq!(request.row, None);
                assert_eq!(request.headers().collect::<Vec<_>>(), [pin]);
                Ok(response(200, None))
            })
            .unwrap();
            assert_eq!(snapshot.row().id, 5);
            let replace = || snapshot.replace(&snapshot.fields()).unwrap();
            let saved = replace()
                .send_with(|request| {
                    assert_eq!((request.method, request.path), ("PUT", "/api/task/5"));
                    assert_eq!(request.body, Some(wire.as_bytes()));
                    assert_eq!(request.source, pin);
                    assert_eq!(request.row, Some(guard));
                    assert_eq!(request.headers().collect::<Vec<_>>(), [pin, guard]);
                    Ok::<_, ()>(response(200, None))
                })
                .unwrap();
            assert_eq!(&saved, snapshot.row());

            let mut attempts = 0;
            let failure = replace().send_with(|_| {
                attempts += 1;
                Err("connection lost")
            });
            assert!(matches!(
                failure,
                Err(SendError::Transport("connection lost"))
            ));
            assert_eq!(attempts, 1);
            assert!(matches!(
                replace().send_with(|_| Ok::<_, ()>(response(412, None))),
                Err(SendError::Client(Error::Status(412)))
            ));
            assert!(matches!(
                task::snapshot_with::<()>(5, |_| Ok(response(412, Some("1")))),
                Err(SendError::SourceChanged)
            ));
            for (status, marker) in [(200, "1"), (412, "0"), (412, "1, 1")] {
                assert!(matches!(
                    task::get(5)
                        .unwrap()
                        .send_with(|_| Ok::<_, ()>(response(status, Some(marker)))),
                    Err(SendError::Client(Error::InvalidResponse))
                ));
            }
            for invalid in [
                Response {
                    row: None,
                    ..response(200, None)
                },
                Response {
                    body: row.replace("\"id\":5", "\"id\":6").into_bytes(),
                    ..response(200, None)
                },
            ] {
                assert!(matches!(
                    task::snapshot_with::<()>(5, move |_| Ok(invalid)),
                    Err(SendError::Client(Error::InvalidResponse))
                ));
            }

            let mut events = Vec::new();
            after_yields(
                async {
                    assert!(matches!(
                        task::snapshot_with_async::<()>(0, async |_| {
                            events.push("invalid dispatch");
                            Ok(response(200, None))
                        })
                        .await,
                        Err(SendError::Client(Error::InvalidId))
                    ));
                    let fetched = task::get(5)
                        .unwrap()
                        .send_with_async(async |out| {
                            events.push("get");
                            suspend_once().await;
                            assert_eq!((out.method, out.path), ("GET", "/api/task/5"));
                            assert_eq!(out.headers().collect::<Vec<_>>(), [pin]);
                            assert!(out.body.is_none());
                            events.push("received");
                            Ok::<_, ()>(response(200, None))
                        })
                        .await
                        .unwrap();
                    assert_eq!(&fetched, snapshot.row());

                    let saved = task::snapshot_with_async::<()>(5, async |out| {
                        suspend_once().await;
                        assert_eq!(out.path, "/api/task/5");
                        assert_eq!(out.headers().collect::<Vec<_>>(), [pin]);
                        events.push("snapshot");
                        Ok(response(200, None))
                    })
                    .await
                    .unwrap();
                    assert_eq!(saved.row(), &fetched);
                    let changed = saved
                        .replace(&saved.fields())
                        .unwrap()
                        .send_with_async(async |out| {
                            let headers = out.headers();
                            let body = out.body.unwrap();
                            events.push("put");
                            suspend_once().await;
                            assert_eq!((out.method, out.path), ("PUT", "/api/task/5"));
                            assert_eq!(headers.collect::<Vec<_>>(), [pin, guard]);
                            assert_eq!(body, wire.as_bytes());
                            events.push("saved");
                            Ok::<_, ()>(response(200, None))
                        })
                        .await
                        .unwrap();
                    assert_eq!(changed, fetched);
                },
                3,
            );
            assert_eq!(events, ["get", "received", "snapshot", "put", "saved"]);

            after_yields(
                async {
                    let lost = replace()
                        .send_with_async(async |_| {
                            events.push("lost");
                            suspend_once().await;
                            Err("connection lost")
                        })
                        .await;
                    assert!(matches!(lost, Err(SendError::Transport("connection lost"))));
                    assert!(matches!(
                        replace()
                            .send_with_async(async |_| Ok::<_, ()>(response(412, None)))
                            .await,
                        Err(SendError::Client(Error::Status(412)))
                    ));
                    assert!(matches!(
                        task::snapshot_with_async::<()>(5, async |_| Ok(response(412, Some("1"))))
                            .await,
                        Err(SendError::SourceChanged)
                    ));
                    for invalid in [
                        Response {
                            row: None,
                            ..response(200, None)
                        },
                        Response {
                            body: row.replace(r#""id":5"#, r#""id":6"#).into_bytes(),
                            ..response(200, None)
                        },
                        response(200, Some("1")),
                    ] {
                        assert!(matches!(
                            task::snapshot_with_async::<()>(5, async move |_| Ok(invalid)).await,
                            Err(SendError::Client(Error::InvalidResponse))
                        ));
                    }
                },
                1,
            );

            // Dropping before polling must not dispatch. Dropping while
            // pending releases the borrow without finishing or retrying.
            for start in [false, true] {
                use std::task::{Context, Waker};
                let mut pending = std::pin::pin!(replace().send_with_async(async |out| {
                    events.push("started");
                    suspend_once().await;
                    assert_eq!(out.body, Some(wire.as_bytes()));
                    events.push("completed");
                    Ok::<_, ()>(response(200, None))
                }));
                if start {
                    assert!(pending
                        .as_mut()
                        .poll(&mut Context::from_waker(Waker::noop()))
                        .is_pending());
                }
            }
            assert_eq!(&events[5..], ["lost", "started"]);
        }};
    }
    exercise!(web);
    exercise!(selected);
}
