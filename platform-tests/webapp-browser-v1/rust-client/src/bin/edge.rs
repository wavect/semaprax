#![forbid(unsafe_code)]

#[path = "../edge_web.rs"]
mod web;

use client::actions::spx_756e696f6e as union_action;
use web::client::Computed;
use web::enums::Mode;
use web::spx_636c69656e74 as client;

// The Rust spelling for dyn is itself a different, valid wire case.
fn escaped_cases() {
    for (mode, wire) in [
        (Mode::Open, "Open"),
        (Mode::Closed, "Closed"),
        (Mode::spx_64796e, "dyn"),
        (Mode::spx_7370785f363437393665, "spx_64796e"),
    ] {
        let json = format!(r#""{wire}""#);
        assert_eq!(serde_json::to_string(&mode).unwrap(), json);
        assert_eq!(serde_json::from_str::<Mode>(&json).unwrap(), mode);
        assert_eq!(Mode::try_from(wire.to_owned()), Ok(mode));
        assert!(serde_json::from_str::<Mode>(&format!(r#"{{{json}:null}}"#)).is_err());

        let filters = client::Filters {
            mode: Some(mode),
            ..Default::default()
        };
        assert_eq!(
            client::filtered(&filters).path(),
            format!("/api/client?filter.mode={wire}")
        );
    }
    for unknown in ["Dyn", "dyn ", "spx_7370785f363437393665"] {
        assert!(Mode::try_from(unknown.to_owned()).is_err());
        assert!(serde_json::from_str::<Mode>(&format!(r#""{unknown}""#)).is_err());
    }
    for invalid in ["null", "0", r#"["dyn"]"#] {
        assert!(serde_json::from_str::<Mode>(invalid).is_err());
    }
}

fn window_columns(row: &str) {
    use client::Column;
    use web::client::{Error, Sort};
    let other = row.replace(r#""id":1"#, r#""id":2"#);
    let pair = |a: &str, b: &str| format!(r#"{{"page":1,"total":2,"rows":[{a},{b}]}}"#);
    // U+1F642 precedes U+E000 by UTF-16 units. Closed precedes Open on
    // the wire, though Mode declares Open first. Never round through f64.
    let astral = row.replace('雪', "🙂");
    let bmp = other.replace('雪', "\u{e000}");
    let lower = other.replace("9007199254740993", "9007199254740992");
    let computed = other.replace("18014398509481986", "18014398509481985");
    let inactive = other.replace("true", "false");
    let closed = other.replace("Open", "Closed");
    let marker = other.replace('🙂', "\u{e000}");
    let negative = other.replace("1.25", "-1.25");
    let cases: [(Column, &str, &str, &str); 8] = [
        (Column::weight, "weight", &negative, row),
        (Column::id, "id", row, &other),
        (Column::spx_64796e, "dyn", &lower, row),
        (
            Column::spx_7370785f363437393665,
            "spx_64796e",
            &inactive,
            row,
        ),
        (Column::double, "double", &computed, row),
        (Column::mode, "mode", &closed, row),
        (Column::label, "label", &astral, &bmp),
        (Column::marker, "marker", row, &marker),
    ];
    let zero = row.replace("1.25", "0.0");
    let minus_zero = other.replace("1.25", "-0.0");
    let weights = client::window(1, &Default::default(), Some(Sort::Asc(Column::weight))).unwrap();
    assert!(weights
        .decode(200, pair(&zero, &minus_zero).as_bytes())
        .is_ok());
    for (column, field, first, second) in cases {
        let request = client::window(1, &Default::default(), Some(Sort::Asc(column))).unwrap();
        assert_eq!(
            request.path(),
            format!("/api/client/window?page=1&sort={field}&dir=asc")
        );
        assert!(
            request.decode(200, pair(first, second).as_bytes()).is_ok(),
            "{field}"
        );
        assert!(
            matches!(
                request.decode(200, pair(second, first).as_bytes()),
                Err(Error::InvalidResponse)
            ),
            "{field}"
        );
    }
}

fn main() -> Result<(), web::client::Error> {
    escaped_cases();
    let mut flags = client::Filters {
        spx_7370785f363437393665: Some(false),
        mode: Some(Mode::Open),
        ..Default::default()
    };
    let both = "filter.spx_64796e=false&filter.mode=Open";
    assert_eq!(
        client::filtered(&flags).path(),
        format!("/api/client?{both}")
    );
    assert_eq!(
        client::csv(&flags).path(),
        format!("/api/client?format=csv&{both}")
    );
    assert_eq!(
        client::page(1, None, &flags)?.path(),
        format!("/api/client/page?limit=1&{both}")
    );
    flags.spx_7370785f363437393665 = Some(true);
    assert_eq!(
        client::window(1, &flags, None)?.path(),
        "/api/client/window?page=1&filter.spx_64796e=true&filter.mode=Open"
    );
    // The source field named like the escaped keyword must stay distinct.
    let filters = web::probe::Filters {
        search: Some("two words & q=".into()),
        spx_736561726368: Some(Mode::Open),
        spx_7370785f373336353631373236333638: Some(Mode::Closed),
        q: Some(Mode::Closed),
        format: Some(Mode::Open),
    };
    // Probe has no stored text field. Preserve its fallback label as text.
    let fallback = br##"[{"entity":"probe","labels":[{"id":7,"label":"#7"}]}]"##;
    let labels = web::probe::labels().decode(200, fallback)?;
    assert_eq!((labels[0].id, labels[0].label.as_str()), (7, "#7"));
    let wrong = br##"[{"entity":"probe","labels":[{"id":7,"label":"#8"}]}]"##;
    assert_eq!(
        web::probe::labels().decode(200, wrong),
        Err(web::client::Error::InvalidResponse)
    );
    let page = web::probe::page(10, None, &filters)?;
    assert_eq!(
        page.path(),
        concat!(
            "/api/probe/page?limit=10&q=two%20words%20%26%20q%3D&filter.search=Open",
            "&filter.spx_736561726368=Closed&filter.q=Closed&filter.format=Open"
        )
    );
    let query = concat!(
        "q=two%20words%20%26%20q%3D&filter.search=Open",
        "&filter.spx_736561726368=Closed&filter.q=Closed&filter.format=Open"
    );
    let filtered = web::probe::filtered(&filters);
    let csv = web::probe::csv(&filters);
    assert_eq!(filtered.path(), format!("/api/probe?{query}"));
    assert_eq!(csv.path(), format!("/api/probe?format=csv&{query}"));
    assert_eq!(
        web::probe::filtered(&Default::default()).path(),
        web::probe::list().path()
    );
    assert_eq!(
        web::probe::csv(&Default::default()).path(),
        "/api/probe?format=csv"
    );
    // With no free-text query, the escaped search field remains an enum filter.
    let search_only = web::probe::Filters {
        spx_736561726368: Some(Mode::Open),
        ..Default::default()
    };
    assert_eq!(
        web::probe::window(1, &search_only, None)?.path(),
        "/api/probe/window?page=1&filter.search=Open"
    );
    assert_eq!(
        web::probe::window(1, &Default::default(), None)?.path(),
        "/api/probe/window?page=1"
    );
    assert_eq!(csv.method(), "GET");
    assert_eq!(csv.expected_status(), 200);
    assert!(csv.body().is_none());
    let header = "id,search,spx_736561726368,q,format\r\n";
    assert_eq!(csv.decode(200, header.as_bytes())?, header);
    use web::client::Error;
    assert_eq!(csv.decode(403, b"denied"), Err(Error::Status(403)));
    assert_eq!(filtered.decode(401, b"[]"), Err(Error::Status(401)));
    assert_eq!(filtered.decode(200, b"[{}]"), Err(Error::InvalidResponse));
    for malformed in [
        b"".as_slice(),
        b"id,search,spx_736561726368,format,q\r\n",
        b"id,search,spx_736561726368,q,format\n",
        b"id,search,spx_736561726368,q,format\r\n1,Open,Open,Open,Open\n",
        b"id,search,spx_736561726368,q,format\r\n\xff\r\n",
    ] {
        assert_eq!(csv.decode(200, malformed), Err(Error::InvalidResponse));
    }
    let export = client::csv(&Default::default());
    let stored = "id,dyn,spx_64796e,label,marker,weight,mode";
    assert_eq!(
        export.decode(200, format!("{stored}\r\n").as_bytes()),
        Err(Error::InvalidResponse)
    );
    let computed = format!("{stored},double\r\n");
    assert_eq!(export.decode(200, computed.as_bytes())?, computed);
    let mut fields = client::Fields {
        spx_64796e: 9_007_199_254_740_993,
        spx_7370785f363437393665: true,
        label: "雪".into(),
        marker: '🙂',
        weight: 1.25,
        mode: Mode::Open,
    };
    let create = client::create(&fields)?;
    assert_eq!(create.path(), "/api/client");
    let wire = r#"{"dyn":9007199254740993,"spx_64796e":true,"label":"雪","marker":"🙂","weight":1.25,"mode":"Open"}"#;
    assert_eq!(create.body(), Some(wire.as_bytes()));

    let get = client::get(1)?;
    let json = format!(r#"{{"id":1,"double":18014398509481986,{}"#, &wire[1..]);
    window_columns(&json);
    let row = get.decode(200, json.as_bytes())?;
    let tag = "d".repeat(64);
    let original = client::snapshot(1, 200, json.as_bytes(), Some(&tag))?;
    let mut draft = original.fields();
    assert_eq!(draft, fields);
    assert_eq!(original.replace(&draft)?.body(), Some(wire.as_bytes()));
    draft.label.push('!');
    assert_eq!(original.row().label, "雪");

    // Count wire bytes independently, including raw UTF-8 and JSON escapes.
    {
        const LIMIT: usize = 1 << 20;
        let mut large = original.fields();
        let (prefix, suffix) = wire.split_once('雪').unwrap();
        let escaped = r#"雪\n\u0000\"\\"#;
        let fill = "x".repeat(LIMIT - prefix.len() - escaped.len() - suffix.len());
        large.label = format!("{fill}雪\n\0\"\\");
        let expected = format!("{prefix}{fill}{escaped}{suffix}");
        assert_eq!(expected.len(), LIMIT);
        let exact = Some(expected.as_bytes());
        assert_eq!(client::create(&large)?.body(), exact);
        assert_eq!(client::replace(1, &large)?.body(), exact);
        assert_eq!(original.replace(&large)?.body(), exact);

        large.label.push('x');
        assert!(matches!(client::create(&large), Err(Error::BodyTooLarge)));
        assert!(matches!(
            client::replace(1, &large),
            Err(Error::BodyTooLarge)
        ));
        assert!(matches!(original.replace(&large), Err(Error::BodyTooLarge)));

        // Already over budget inside the label, before visiting weight.
        large.label = "x".repeat(LIMIT + 1);
        large.weight = f64::INFINITY;
        assert!(matches!(client::create(&large), Err(Error::InvalidBody)));
        assert!(matches!(
            client::replace(1, &large),
            Err(Error::InvalidBody)
        ));
        assert!(matches!(original.replace(&large), Err(Error::InvalidBody)));
    }
    assert_eq!(row.spx_64796e, fields.spx_64796e);
    assert!(row.spx_7370785f363437393665);
    assert_eq!(
        (row.label.as_str(), row.marker, row.weight),
        ("雪", '🙂', 1.25)
    );
    assert_eq!(row.mode, Mode::Open);
    assert!(matches!(
        row.double,
        Computed::Value(18_014_398_509_481_986)
    ));
    let overflow = json
        .replace("9007199254740993", "9223372036854775807")
        .replace("18014398509481986", r#"{"error":"overflow"}"#);
    let failed = get.decode(200, overflow.as_bytes())?;
    assert_eq!(failed.spx_64796e, i64::MAX);
    assert!(matches!(failed.double, Computed::Error { error } if error == "overflow"));
    for bad in [r#""Unknown""#, r#"{"Open":null}"#] {
        let invalid = json.replace(r#""Open""#, bad);
        assert!(get.decode(200, invalid.as_bytes()).is_err());
    }

    let mut input = union_action::Input {
        input_weight: -0.5,
        input_mode: Mode::Closed,
    };
    let action = union_action::request(1, &input)?;
    assert_eq!(action.path(), "/api/client/1/actions/union");
    let args = r#"{"input_weight":-0.5,"input_mode":"Closed"}"#;
    assert_eq!(action.body(), Some(args.as_bytes()));
    for invalid in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        fields.weight = invalid;
        input.input_weight = invalid;
        assert!(client::create(&fields).is_err());
        assert!(client::replace(1, &fields).is_err());
        assert!(union_action::request(1, &input).is_err());
    }
    Ok(())
}
