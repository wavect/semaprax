//! Offline channel and provider boundary checks for the field example.
use semaprax::agent_runtime::AgentCancellation;
use semaprax::hir::{self, ResolvedProgram};
use semaprax::interpreter::ArgumentValue;
use semaprax::provider_adapter_sdk::{speech::*, AdapterInvocationCapability};

const SOURCE: &str = include_str!("../../examples/spoken-instruction/instruction.spx");
const TERMS: SpeechOffer = SpeechOffer {
    profile: "private-profile",
    voice: 911,
    rate: 16000,
    channels: 1,
    bits: 16,
    max_text_bytes: 15,
    max_pcm_bytes: 8,
    micros_per_byte: 2,
    cooperative_cancel: true,
};

fn program(source: &str) -> ResolvedProgram {
    hir::resolve(&semaprax::check(source, "instruction.spx").unwrap()).unwrap()
}

struct Fixture {
    offer: SpeechOffer,
    calls: usize,
    bytes: &'static [u8],
    cancel: Option<AgentCancellation>,
    fail: bool,
}

impl Fixture {
    fn new() -> Self {
        Self {
            offer: TERMS,
            calls: 0,
            bytes: &[1, 2, 3, 4],
            cancel: None,
            fail: false,
        }
    }
}

impl SpeechAdapter for Fixture {
    fn offer(&self) -> SpeechOffer {
        self.offer
    }

    fn synthesize(
        &mut self,
        text: &str,
        agreed: SpeechOffer,
        output: &mut PcmSink<'_>,
    ) -> Result<(), AdapterFailure> {
        self.calls += 1;
        assert_eq!(text, "Scan the label.");
        assert!(agreed == self.offer);
        if let Some(token) = &self.cancel {
            token.cancel();
        }
        // Deliberately ignore sink errors. The host must still detect them.
        for chunk in self.bytes.chunks(2) {
            let _ = output.push(chunk);
        }
        if self.fail {
            Err(AdapterFailure)
        } else {
            Ok(())
        }
    }
}

fn run(
    session: &mut SpeechSession<'_>,
    program: &ResolvedProgram,
    args: [i64; 3],
    route: Route<'_>,
    cancel: &AgentCancellation,
) -> SpeechRun {
    session.run(
        program,
        "field.announce",
        &args.map(ArgumentValue::Int),
        10000,
        route,
        cancel,
    )
}

#[test]
fn field_instruction_replays_only_the_exact_request_without_a_second_charge() {
    let source = program(SOURCE);
    let grant = AdapterInvocationCapability::grant("private-reason");
    let mut session = SpeechSession::new(&grant, TERMS, 1, 30).unwrap();
    let mut fixture = Fixture::new();
    let cancel = AgentCancellation::new();
    let args = [911, 4, 30];
    let first = run(
        &mut session,
        &source,
        args,
        Route::Dispatch(&mut fixture),
        &cancel,
    );
    assert_eq!(
        first.usage,
        SpeechUsage {
            dispatched: true,
            replay: false,
            text_bytes: 15,
            reserved_micros: 30,
            pcm_bytes: 4
        }
    );
    let report = format!("{:?}", first.usage);
    for secret in ["Scan", "911", "private", "[1, 2"] {
        assert!(!report.contains(secret));
    }
    let record = first.result.unwrap();
    assert_eq!(record.pcm(), fixture.bytes);
    let replay = run(&mut session, &source, args, Route::Replay(&record), &cancel);
    assert_eq!(replay.result.unwrap().pcm(), record.pcm());
    assert!(replay.usage.replay && !replay.usage.dispatched);
    assert_eq!(replay.usage.reserved_micros, 0);
    for changed in [[911, 6, 30], [911, 4, 31]] {
        assert_eq!(
            run(
                &mut session,
                &source,
                changed,
                Route::Replay(&record),
                &cancel
            )
            .result
            .err(),
            Some(Refusal::ReplayMismatch)
        );
    }
    let changed = program(&SOURCE.replace("Scan", "Read"));
    assert_eq!(
        run(
            &mut session,
            &changed,
            args,
            Route::Replay(&record),
            &cancel
        )
        .result
        .err(),
        Some(Refusal::ReplayMismatch)
    );
    let mut other = SpeechSession::new(
        &grant,
        SpeechOffer {
            profile: "different",
            ..TERMS
        },
        0,
        0,
    )
    .unwrap();
    assert_eq!(
        run(&mut other, &source, args, Route::Replay(&record), &cancel)
            .result
            .err(),
        Some(Refusal::ReplayMismatch)
    );
    assert_eq!(
        run(
            &mut session,
            &source,
            args,
            Route::Dispatch(&mut fixture),
            &cancel
        )
        .result
        .err(),
        Some(Refusal::Budget)
    );
    assert_eq!(fixture.calls, 1);
}

#[test]
fn negotiation_schema_and_budget_refusals_never_dispatch() {
    let grant = AdapterInvocationCapability::grant("offline");
    let source = program(SOURCE);
    let cancel = AgentCancellation::new();
    let mut fixture = Fixture::new();
    for offer in [
        SpeechOffer {
            rate: 8000,
            ..TERMS
        },
        SpeechOffer {
            cooperative_cancel: false,
            ..TERMS
        },
        SpeechOffer {
            max_pcm_bytes: 65537,
            ..TERMS
        },
        SpeechOffer {
            channels: 2,
            ..TERMS
        },
        SpeechOffer { bits: 8, ..TERMS },
    ] {
        assert_eq!(
            SpeechSession::new(&grant, offer, 1, 30).err(),
            Some(Refusal::Unsupported)
        );
    }
    let mut session = SpeechSession::new(&grant, TERMS, 1, 30).unwrap();
    for (args, reason) in [
        ([912, 4, 30], Refusal::Unsupported),
        ([911, -2, 30], Refusal::InvalidRequest),
        ([911, 65537, 30], Refusal::InvalidRequest),
        ([911, 4, -1], Refusal::InvalidRequest),
        ([911, 4, 29], Refusal::Budget),
    ] {
        let attempt = run(
            &mut session,
            &source,
            args,
            Route::Dispatch(&mut fixture),
            &cancel,
        );
        assert_eq!(attempt.result.err(), Some(reason));
        assert!(!attempt.usage.dispatched);
    }
    let args = [911, 4, 30];
    for (offer, micros, reason) in [
        (TERMS, 29, Refusal::Budget),
        (
            SpeechOffer {
                max_text_bytes: 14,
                ..TERMS
            },
            30,
            Refusal::Unsupported,
        ),
        (
            SpeechOffer {
                micros_per_byte: u64::MAX,
                ..TERMS
            },
            30,
            Refusal::Budget,
        ),
    ] {
        let mut limited = SpeechSession::new(&grant, offer, 1, micros).unwrap();
        assert_eq!(
            run(
                &mut limited,
                &source,
                args,
                Route::Dispatch(&mut fixture),
                &cancel
            )
            .result
            .err(),
            Some(reason)
        );
    }
    for id in ["speech.receipt.frames", "speech.request.voice"] {
        let changed = program(&SOURCE.replace(id, "field.changed"));
        assert_eq!(
            run(
                &mut session,
                &changed,
                args,
                Route::Dispatch(&mut fixture),
                &cancel
            )
            .result
            .err(),
            Some(Refusal::Channel)
        );
    }
    let invalid = program(
        &SOURCE
            .replace("str\"Scan the label.\"", "[255u8]")
            .replace("str_as_bytes(instruction)", "array_as_slice(instruction)"),
    );
    assert_eq!(
        run(
            &mut session,
            &invalid,
            args,
            Route::Dispatch(&mut fixture),
            &cancel
        )
        .result
        .err(),
        Some(Refusal::InvalidRequest)
    );
    fixture.offer.voice += 1;
    assert_eq!(
        run(
            &mut session,
            &source,
            args,
            Route::Dispatch(&mut fixture),
            &cancel
        )
        .result
        .err(),
        Some(Refusal::Unsupported)
    );
    cancel.cancel();
    assert_eq!(
        run(
            &mut session,
            &source,
            args,
            Route::Dispatch(&mut fixture),
            &cancel
        )
        .result
        .err(),
        Some(Refusal::Cancelled)
    );
    assert_eq!(fixture.calls, 0);
}

#[test]
fn dispatch_consumes_budget_but_refused_audio_never_escapes() {
    let source = program(SOURCE);
    let rejected = program(&SOURCE.replace("reply.rate == 16000", "reply.rate == 8000"));
    let grant = AdapterInvocationCapability::grant("offline");
    for (bytes, limit, reason) in [
        (&[][..], 4, Refusal::InvalidPcm),
        (&[1, 2, 3], 4, Refusal::InvalidPcm),
        (&[1, 2, 3, 4], 2, Refusal::OutputLimit),
        (&[0; 10], 12, Refusal::OutputLimit),
        (&[1, 2], 4, Refusal::Provider),
        (&[1, 2], 4, Refusal::Cancelled),
        (&[1, 2], 4, Refusal::SourceRejected),
    ] {
        let cancel = AgentCancellation::new();
        let mut fixture = Fixture {
            bytes,
            fail: reason == Refusal::Provider,
            cancel: (reason == Refusal::Cancelled).then(|| cancel.clone()),
            ..Fixture::new()
        };
        let mut session = SpeechSession::new(&grant, TERMS, 2, 30).unwrap();
        let entry = if reason == Refusal::SourceRejected {
            &rejected
        } else {
            &source
        };
        let attempt = run(
            &mut session,
            entry,
            [911, limit, 30],
            Route::Dispatch(&mut fixture),
            &cancel,
        );
        assert_eq!(attempt.result.err(), Some(reason));
        assert!(attempt.usage.dispatched);
        assert_eq!(attempt.usage.reserved_micros, 30);
        assert_eq!(
            run(
                &mut session,
                &source,
                [911, 4, 30],
                Route::Dispatch(&mut fixture),
                &AgentCancellation::new()
            )
            .result
            .err(),
            Some(Refusal::Budget)
        );
        assert_eq!(fixture.calls, 1);
    }
}
