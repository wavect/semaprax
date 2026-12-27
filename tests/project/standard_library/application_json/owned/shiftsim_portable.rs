//! #3347. A pure application entry around the shipped scheduler. The stream
//! adapter, process exit and unbounded whitespace remain separate native gates.
use super::{MODEL, ORDER, REQUEST_SCHEMA, RESPONSE_SCHEMA, SAMPLE_EXPECTED, SCHEDULE};
use crate::standard_library::application_json::{
    canonical, collection_response, fixture, MANIFEST,
};
use semaprax::project;
use std::fs;

fn application() -> String {
    let sample = include_str!(
        "../../../../../examples/shiftsim-typed-record-successor/fixtures/request.json"
    );
    let malformed = include_str!(
        "../../../../../examples/shiftsim-typed-record-successor/fixtures/malformed.json"
    );
    // Valid exact integer, outside the scheduler's 1..=100000 service range.
    let invalid = sample.replacen("\"service\":1,", "\"service\":0,", 1);
    assert_ne!(sample, invalid);
    // Keep array order but reverse the root members and escape the same key
    // used in the duplicate probe. Check equivalence outside the tested codec.
    let reordered = r#"{"patients":[{"id":"P1","arrival":0,"service":1,"priority":1,"deadline":10},{"id":"P0","arrival":0,"service":1,"priority":1,"deadline":10}],"\u0073ervers":["S1","S0"]}"#;
    assert_ne!(sample, reordered);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(sample).unwrap(),
        serde_json::from_str::<serde_json::Value>(reordered).unwrap()
    );
    // The second opening quote is byte 14. The decoded key has ordinal 1.
    let duplicate = r#"{"servers":[],"\u0073ervers":[]}"#;
    let expected = std::str::from_utf8(SAMPLE_EXPECTED).unwrap();
    // receive owns the transient Bytes. Only the detached decoder outcome
    // survives that call, including on the invalid-domain path.
    format!(
        r#"module consumer.app;
use type @id("shiftsim.patient") from shiftsim.request_schema as Patient;
use type @id("shiftsim.report") from shiftsim.response_schema as Report;
use type @id("shiftsim.assignment") from shiftsim.response_schema as Assignment;
use type @id("shiftsim.metrics") from shiftsim.response_schema as Metrics;
use type @id("shiftsim.request") from shiftsim.request_schema as Request;
use type @id("shiftsim.request.json.owned-result") from shiftsim.request_schema as Decode;
use type @id("shiftsim.report.json.collection-response.encode-result") from shiftsim.response_schema as Encoded;
use type @id("shiftsim.schedule_result") from shiftsim.model as ScheduleResult;
use function @id("shiftsim.request.json.owned.decode") from shiftsim.request_schema as decode;
use function @id("shiftsim.report.json.collection-response.encode") from shiftsim.response_schema as encode;
use function @id("shiftsim.schedule.run") from shiftsim.schedule as run;

@id("consumer.receive") fn receive(raw:borrow str)->Decode {{
    let input=bytes_copy(str_as_bytes(raw));
    decode(bytes_as_slice(input))
}}

@id("consumer.decide") fn decide(decoded:own Decode)->i64 {{
    match own decoded {{
        Decode::Error{{code,offset,field}}=>if code==1 && offset=={eof}usize && field==0{{1}}else{{0}},
        Decode::Decoded{{servers,patients}}=>{{
            let outcome=run(Request{{servers:servers,patients:patients}});
            match own outcome {{
                ScheduleResult{{valid,report:Report{{assignments,metrics:Metrics{{patients:metric_patients,total_wait,max_wait,late,busy_time,makespan,peak_queue,utilization_ppm}}}}}}=>{{
                    if !valid {{2}} else {{
                        let report=Report{{assignments:assignments,metrics:Metrics{{patients:metric_patients,total_wait:total_wait,max_wait:max_wait,late:late,busy_time:busy_time,makespan:makespan,peak_queue:peak_queue,utilization_ppm:utilization_ppm}}}};
                        let encoded=encode(report,131071usize);
                        match own encoded {{
                            Encoded::Refused{{required}}=>0,
                            Encoded::Encoded{{text}}=>{{
                                let actual=string_as_str(text);
                                let expected=str{expected:?};
                                if actual==expected {{3}} else {{0}}
                            }},
                        }}
                    }}
                }},
            }}
        }},
    }}
}}

@id("consumer.main") fn main()->i64 {{
    let good=decide(receive(str{sample:?}));
    let syntax=decide(receive(str{malformed:?}));
    let domain=decide(receive(str{invalid:?}));
    let equivalent=decide(receive(str{reordered:?}));
    let duplicate=receive(str{duplicate:?});
    let repeated=match own duplicate {{
        Decode::Error{{code,offset,field}}=>code==2 && offset==14usize && field==1,
        Decode::Decoded{{servers,patients}}=>false,
    }};
    if good==3 && syntax==1 && domain==2 && equivalent==3 && repeated {{728}} else {{0}}
}}
"#,
        eof = malformed.len()
    )
}

#[test]
fn pure_shiftsim_decodes_schedules_and_encodes_on_three_backends() {
    let request = REQUEST_SCHEMA.replace("permit { process.stdin.read }\n\n", "");
    assert_ne!(request, REQUEST_SCHEMA);
    assert_eq!(canonical(&request), request);
    let root = fixture("pure-shiftsim", &request);
    fs::rename(root.join("src/schema.spx"), root.join("src/request.spx")).unwrap();
    let manifest = MANIFEST.replace(
        "\"src/schema.spx\"",
        r#""src/model.spx", "src/order.spx", "src/request.spx", "src/response.spx", "src/schedule.spx""#,
    );
    let path = root.join("semaprax.toml");
    fs::write(&path, manifest).unwrap();
    for (name, source) in [
        ("model", MODEL),
        ("order", ORDER),
        ("response", RESPONSE_SCHEMA),
        ("schedule", SCHEDULE),
    ] {
        fs::write(root.join(format!("src/{name}.spx")), source).unwrap();
    }

    let entries = [
        project::JsonCodecPlanEntry {
            source_path: "src/request.spx".to_owned(),
            record_id: "shiftsim.request".to_owned(),
            profile: project::JsonCodecProfile::OwnedRequestDecodeOnlyV1,
        },
        project::JsonCodecPlanEntry {
            source_path: "src/response.spx".to_owned(),
            record_id: "shiftsim.report".to_owned(),
            profile: project::JsonCodecProfile::CollectionResponse {
                max_string_bytes: 16,
            },
        },
    ];
    let bundle = project::with_authenticated_project(&path, |snapshot| {
        let revision = snapshot.retain_revision();
        let bundle = project::derive_json_codec_plan(&revision, &entries)?;
        project::verify_json_codec_plan(&revision, &entries, &bundle)?;
        Ok(bundle)
    })
    .unwrap();
    for entry in &entries {
        let source = bundle
            .candidate_sources
            .iter()
            .find(|s| s.path == entry.source_path)
            .unwrap();
        fs::write(root.join(&entry.source_path), &source.source).unwrap();
    }
    fs::write(root.join("src/app.spx"), canonical(&application())).unwrap();
    collection_response::qualify_report(&root, "shiftsim.report", "shiftsim.assignment");
    fs::remove_dir_all(root).unwrap();
}
