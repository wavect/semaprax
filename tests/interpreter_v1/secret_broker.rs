//! Checked secret requests through a host-injected broker (#4061).
//!
//! Everything here is offline. The fake sink owns a canary that never enters
//! the program, so each disclosure check first proves that the sink used it.
use super::{cli, write_temp};
use semaprax::authentication::broker::{Approval, Broker, Refusal, Request};
use semaprax::{codegen, graph};
use std::cell::{Cell, OnceCell, RefCell};

const CANARY: &str = "CANARY-4061-b7e1d9-never-disclose";
const REFERENCE: &str = "mail.primary";
const CONSUMER: &str = "app.receipts";
const OPERATION: &str = "mail.send";
const ENTRY: &str = "app.ask";

const SOURCE: &str = r#"module app.receipts;

@id("secret.request")
record Request {
    @id("secret.reference")
    reference: string,
    @id("secret.purpose")
    purpose: string,
    @id("secret.consumer")
    consumer: string,
    @id("secret.operation")
    operation: string,
    @id("secret.expires")
    expires: i64,
}

@id("app.ask")
fn ask() -> Request
{
    Request { reference: "mail.primary", purpose: "receipt", consumer: "app.receipts", operation: "mail.send", expires: 20 }
}

@id("app.main")
fn main() -> i64
{
    let asked = ask();
    asked.expires
}
"#;

fn request(source: &str) -> Request {
    Request::evaluate(source, ENTRY).expect("checked request")
}

/// `SOURCE` with one exact replacement, which must apply.
fn edited(from: &str, to: &str) -> String {
    assert!(SOURCE.contains(from), "{from}");
    SOURCE.replace(from, to)
}

fn broker(sink: &dyn Fn(&Request) -> bool) -> Broker<'_> {
    Broker::new(REFERENCE, CONSUMER, OPERATION, sink).expect("broker scope")
}

fn approved(broker: &Broker<'_>, request: &Request) -> Approval {
    match broker.approve(request, 10, |_| true) {
        Ok(approval) => approval,
        Err(refusal) => panic!("approval refused: {refusal:?}"),
    }
}

#[test]
fn checked_request_binds_its_fields_source_and_entry() {
    let asked = request(SOURCE);
    assert_eq!(asked.reference(), REFERENCE);
    assert_eq!(asked.purpose(), "receipt");
    assert_eq!(asked.consumer(), CONSUMER);
    assert_eq!(asked.operation(), OPERATION);
    assert_eq!(asked.expires(), 20);
    assert_eq!(asked.entry(), ENTRY);
    assert!(asked == request(SOURCE));

    // Canonical text is stable and still makes the same request.
    let canonical = semaprax::formatted(SOURCE, "request.spx").expect("canonical request");
    assert_eq!(
        semaprax::formatted(&canonical, "request.spx").unwrap(),
        canonical
    );
    let again = request(&canonical);
    assert_eq!(
        (again.reference(), again.expires()),
        (asked.reference(), asked.expires())
    );

    // The revision binds exact bytes, also where no field changes.
    let changed = request(&format!("{SOURCE}// reviewed\n"));
    assert_eq!(changed.reference(), asked.reference());
    assert_ne!(changed.revision(), asked.revision());
    assert!(changed != asked);
}

#[test]
fn request_admission_refuses_every_other_shape() {
    let body = "    Request { reference:";
    let signature = "fn ask() -> Request\n{";
    // These programs are valid, so only the request admission refuses them.
    for (case, source) in [
        (
            "field type",
            edited("expires: i64", "expires: i32")
                .replace("expires: 20", "expires: 20i32")
                .replace("    asked.expires\n", "    0\n"),
        ),
        (
            "bytes cannot stand in for a label",
            edited("reference: string", "reference: Bytes")
                .replace("reference: \"mail.primary\"", "reference: bytes_zeroed(1usize)"),
        ),
        (
            "a path cannot select a credential",
            edited("\"mail.primary\"", "\"../mail\""),
        ),
        (
            "aliased record identity",
            edited("@id(\"secret.request\")", "@id(\"app.request\")"),
        ),
        (
            "aliased field identity",
            edited("@id(\"secret.reference\")", "@id(\"app.reference\")"),
        ),
        (
            "field order",
            edited(
                "    @id(\"secret.reference\")\n    reference: string,\n    @id(\"secret.purpose\")\n    purpose: string,\n",
                "    @id(\"secret.purpose\")\n    purpose: string,\n    @id(\"secret.reference\")\n    reference: string,\n",
            )
            .replace(
                "reference: \"mail.primary\", purpose: \"receipt\"",
                "purpose: \"receipt\", reference: \"mail.primary\"",
            ),
        ),
        (
            "parameter",
            edited("fn ask()", "fn ask(n: i64)").replace("= ask()", "= ask(1)"),
        ),
        (
            "effect",
            edited("module app.receipts;\n", "module app.receipts;\n\npermit { clock.read }\n")
                .replace(signature, "fn ask() -> Request\n    uses { clock.read }\n{")
                .replace("fn main() -> i64\n", "fn main() -> i64\n    uses { clock.read }\n"),
        ),
        (
            "failed contract",
            edited(signature, "fn ask() -> Request\n    requires false\n{"),
        ),
        (
            "exhausted budget",
            edited(
                body,
                "    let mut n = 1;\n    while n > 0 {\n        n = 1;\n    }\n    Request { reference:",
            ),
        ),
        ("empty label", edited("\"mail.primary\"", "\"\"")),
        ("negative expiry", edited("expires: 20", "expires: -1")),
    ] {
        if let Err(diagnostics) = semaprax::check(&source, "request.spx") {
            panic!("{case} must be a valid program: {diagnostics:?}");
        }
        assert_eq!(
            Request::evaluate(&source, ENTRY).err(),
            Some(Refusal::Invalid),
            "{case}"
        );
    }
    for (source, entry) in [
        ("module broken; fn", ENTRY),
        (SOURCE, "app.absent"),
        (SOURCE, "ask"),
        (SOURCE, "app.main"),
    ] {
        assert_eq!(
            Request::evaluate(source, entry).err(),
            Some(Refusal::Invalid),
            "{entry}"
        );
    }
}

#[test]
fn approval_is_used_once_and_burned_by_a_failed_sink() {
    let (calls, succeed) = (Cell::new(0), Cell::new(true));
    let sink = |_: &Request| {
        calls.set(calls.get() + 1);
        succeed.get()
    };
    let (broker, asked) = (broker(&sink), request(SOURCE));

    let mut approval = approved(&broker, &asked);
    assert_eq!(calls.get(), 0, "approval alone must not reach the sink");
    assert_eq!(broker.perform(&mut approval, &asked, 11), Ok(()));
    assert_eq!(
        broker.perform(&mut approval, &asked, 12),
        Err(Refusal::Used)
    );
    assert_eq!(calls.get(), 1);

    succeed.set(false);
    let mut approval = broker.approve(&asked, 11, |_| true).unwrap();
    assert_eq!(
        broker.perform(&mut approval, &asked, 11),
        Err(Refusal::Sink)
    );
    succeed.set(true);
    assert_eq!(
        broker.perform(&mut approval, &asked, 12),
        Err(Refusal::Used)
    );
    assert_eq!(calls.get(), 2);
}

#[test]
fn every_refusal_happens_before_the_sink() {
    let calls = Cell::new(0);
    let sink = |_: &Request| {
        calls.set(calls.get() + 1);
        true
    };
    let asked = request(SOURCE);
    for (reference, consumer, operation) in [
        ("", CONSUMER, OPERATION),
        (REFERENCE, "", OPERATION),
        (REFERENCE, CONSUMER, ""),
    ] {
        assert_eq!(
            Broker::new(reference, consumer, operation, &sink).err(),
            Some(Refusal::Invalid)
        );
    }
    let host = broker(&sink);

    // Denied by the authorizer, or outside the scope of this broker.
    assert_eq!(
        host.approve(&asked, 10, |_| false).err(),
        Some(Refusal::Denied)
    );
    for (from, to) in [
        ("\"mail.primary\"", "\"mail.primary.alias\""),
        ("consumer: \"app.receipts\"", "consumer: \"app.other\""),
        ("\"mail.send\"", "\"mail.delete\""),
    ] {
        let other = request(&edited(from, to));
        assert_eq!(
            host.approve(&other, 10, |_| true).err(),
            Some(Refusal::Denied),
            "{to}"
        );
        let mut approval = approved(&host, &asked);
        assert_eq!(
            host.perform(&mut approval, &other, 10),
            Err(Refusal::Denied),
            "{to}"
        );
    }

    // The same fields from a changed program, or a changed purpose or expiry.
    for source in [
        format!("{SOURCE}// changed\n"),
        edited("\"receipt\"", "\"marketing\""),
        edited("expires: 20", "expires: 30"),
    ] {
        let mut approval = approved(&host, &asked);
        assert_eq!(
            host.perform(&mut approval, &request(&source), 10),
            Err(Refusal::Denied)
        );
    }

    // An equal broker is still another instance.
    let twin = broker(&sink);
    let mut approval = approved(&host, &asked);
    assert_eq!(
        twin.perform(&mut approval, &asked, 10),
        Err(Refusal::Denied)
    );

    // Expiry is exclusive, and the clock may not run behind the approval.
    for now in [20, 21] {
        assert_eq!(
            host.approve(&asked, now, |_| true).err(),
            Some(Refusal::Expired)
        );
    }
    for now in [9, 20, u64::MAX] {
        let host = broker(&sink);
        let mut approval = approved(&host, &asked);
        assert_eq!(
            host.perform(&mut approval, &asked, now),
            Err(Refusal::Expired),
            "{now}"
        );
    }

    let host = broker(&sink);
    let mut approval = approved(&host, &asked);
    approval.cancel();
    for now in [11, 12] {
        assert_eq!(
            host.perform(&mut approval, &asked, now),
            Err(Refusal::Cancelled)
        );
    }

    let mut approval = approved(&host, &asked);
    host.revoke();
    assert_eq!(
        host.perform(&mut approval, &asked, 11),
        Err(Refusal::Revoked)
    );
    assert_eq!(
        host.approve(&asked, 11, |_| true).err(),
        Some(Refusal::Revoked)
    );
    assert_eq!(calls.get(), 0);

    // A previous observation is a floor even for a still-live handle.
    let timed = broker(&sink);
    let mut early = approved(&timed, &asked);
    let _later = timed.approve(&asked, 15, |_| true).unwrap();
    assert_eq!(timed.perform(&mut early, &asked, 14), Err(Refusal::Expired));
    assert_eq!(timed.perform(&mut early, &asked, 16), Err(Refusal::Used));
    assert_eq!(calls.get(), 0);

    // Revocation belongs to one instance; this also shows the sink works.
    let mut approval = approved(&twin, &asked);
    assert_eq!(twin.perform(&mut approval, &asked, 11), Ok(()));
    assert_eq!(calls.get(), 1);
}

#[test]
fn nested_calls_on_the_same_broker_are_busy() {
    let slot = OnceCell::<&Broker<'_>>::new();
    let spare = RefCell::<Option<Approval>>::new(None);
    let calls = Cell::new(0);
    let sink = |asked: &Request| {
        calls.set(calls.get() + 1);
        let host = slot.get().expect("broker installed");
        assert_eq!(host.approve(asked, 11, |_| true).err(), Some(Refusal::Busy));
        let mut spare = spare.borrow_mut();
        let spare = spare.as_mut().expect("second approval");
        assert_eq!(host.perform(spare, asked, 11), Err(Refusal::Busy));
        true
    };
    let host = broker(&sink);
    slot.set(&host).unwrap();
    let asked = request(SOURCE);
    *spare.borrow_mut() = Some(approved(&host, &asked));

    let authorized = host.approve(&asked, 10, |asked| {
        assert_eq!(host.approve(asked, 10, |_| true).err(), Some(Refusal::Busy));
        let mut spare = spare.borrow_mut();
        let spare = spare.as_mut().expect("second approval");
        assert_eq!(host.perform(spare, asked, 10), Err(Refusal::Busy));
        true
    });
    let Ok(mut approval) = authorized else {
        panic!("a refused nested call must not refuse the outer approval");
    };
    assert_eq!(calls.get(), 0);
    assert_eq!(host.perform(&mut approval, &asked, 11), Ok(()));
    assert_eq!(calls.get(), 1);
    // The broker is free again after the outer call. Revocation while
    // the host is deciding must also suppress issuance of a new handle.
    assert!(host.approve(&asked, 12, |_| true).is_ok());
    assert_eq!(
        host.approve(&asked, 12, |_| {
            host.revoke();
            true
        })
        .unwrap_err(),
        Refusal::Revoked
    );
}

#[test]
fn canary_reaches_only_the_designated_sink() {
    let secret = CANARY.to_owned();
    let vendor = RefCell::new(Vec::new());
    let sink = |asked: &Request| {
        vendor
            .borrow_mut()
            .push((asked.operation().to_owned(), secret.clone()));
        true
    };
    let (broker, asked) = (broker(&sink), request(SOURCE));
    let mut approval = approved(&broker, &asked);
    let success = broker.perform(&mut approval, &asked, 11);
    let replay = broker.perform(&mut approval, &asked, 11);
    assert_eq!((success, replay), (Ok(()), Err(Refusal::Used)));
    // Non-vacuity: the fake vendor really received the canary, once.
    assert_eq!(
        *vendor.borrow(),
        [(OPERATION.to_owned(), CANARY.to_owned())]
    );

    let debug = format!("{asked:?} {approval:?} {broker:?}");
    assert!(!debug.contains(REFERENCE), "{debug}");
    // What an operator can record: the scope, the revision and the outcome.
    let audit = format!(
        "{} {} {} {} {:?} {success:?} {replay:?}",
        asked.reference(),
        asked.purpose(),
        asked.consumer(),
        asked.operation(),
        asked.revision()
    );
    assert!(audit.contains(REFERENCE) && audit.contains("Used"));

    let program = semaprax::check(SOURCE, "request.spx").expect("checked source");
    let graph = graph::to_json(&program).expect("semantic graph");
    assert!(graph.contains("secret.reference"));
    let native = codegen::emit_c(&program).expect("native source");
    let broken = edited("expires: 20", "expires: true");
    let diagnostics = semaprax::check(&broken, "request.spx").expect_err("type error");

    let path = write_temp(SOURCE);
    let file = path.to_str().unwrap();
    let run = cli(&["run", file, "--call-trace", "64"]);
    assert_eq!((run.0, run.1.as_str()), (0, "20\n"), "{run:?}");
    assert!(run.2.contains("semaprax.call-trace.v1") && run.2.contains(ENTRY));
    assert_eq!(cli(&["run", file, "--call-trace", "64"]), run);
    let site = path.parent().unwrap().join("client");
    semaprax::wasm::build_web(&program, &site).expect("generate browser client");
    let mut javascript = false;
    for file in std::fs::read_dir(&site).unwrap() {
        let path = file.unwrap().path();
        let data = std::fs::read(&path).unwrap();
        assert!(!data
            .windows(CANARY.len())
            .any(|bytes| bytes == CANARY.as_bytes()));
        javascript |= path.extension().is_some_and(|ext| ext == "js") && !data.is_empty();
    }
    assert!(javascript);
    let path = write_temp(&broken);
    let refused = cli(&["check", path.to_str().unwrap(), "--json"]);
    assert_ne!(refused.0, 0);

    for (product, text) in [
        ("request debug", debug),
        ("audit", audit),
        ("graph", graph),
        ("native source", native),
        ("diagnostics", format!("{diagnostics:?}")),
        ("run and call trace", format!("{run:?}")),
        ("check output", format!("{refused:?}")),
    ] {
        assert!(!text.is_empty(), "{product}");
        assert!(!text.contains(CANARY), "{product} discloses the canary");
    }
}
