//! Offline proof that granted captions stay provisional, static and outside
//! proposal admission, evidence and effect authority.

use std::sync::Arc;

use semaprax::agent_lifecycle::iterative::effects::{TypedEffectHandler, TypedEffectRequest};
use semaprax::agent_proposal::CompiledAgentProposalSchema;
use semaprax::agent_runtime_v2::SourceModelEvidence;
use semaprax::diagnostic::Diagnostic;
use semaprax::interpreter::retained_call::RetainedValue;
use semaprax::project::{ProgramRoot, ProjectRevision};
use semaprax::provider_adapter_sdk::{
    AdapterRequest, AdapterUsage, DisplayControl, DisplayGrant, ProgressPoll,
};

use super::*;

const READING: &str = "Reading…";
const CHECKING: &str = "Checking…";
const UNKNOWN: AdapterUsage = AdapterUsage {
    tokens_in: None,
    tokens_out: None,
    cost_micros: None,
};

type Log = Rc<RefCell<Vec<String>>>;
type Renderer<'a> = &'a mut dyn FnMut(&'static str) -> DisplayControl;

struct ProgressAdapter {
    capabilities: AdapterCapabilities,
    script: VecDeque<ProgressPoll>,
    log: Log,
    progress_polls: Rc<Cell<usize>>,
    cancel_with_caption: Option<AgentCancellation>,
    cancelled: bool,
}

impl ProgressAdapter {
    fn next(&mut self) -> ProgressPoll {
        assert!(!self.cancelled, "adapter polled after cancellation");
        let next = self.script.pop_front().expect("script has a terminal");
        if matches!(next, ProgressPoll::Proposal(AdapterPoll::Settled(_))) {
            self.log.borrow_mut().push("settled".to_owned());
        }
        next
    }
}

impl ProviderAdapter for ProgressAdapter {
    fn capabilities(&self) -> &AdapterCapabilities {
        &self.capabilities
    }

    fn start(
        &mut self,
        _capability: &AdapterInvocationCapability,
        _request: &AdapterRequest,
    ) -> Result<(), AdapterRefusal> {
        Ok(())
    }

    fn poll(&mut self) -> AdapterPoll {
        loop {
            if let ProgressPoll::Proposal(poll) = self.next() {
                return poll;
            }
        }
    }

    fn poll_with_progress(&mut self) -> ProgressPoll {
        self.progress_polls.set(self.progress_polls.get() + 1);
        let next = self.next();
        if let (ProgressPoll::Caption { .. }, Some(token)) = (&next, &self.cancel_with_caption) {
            token.cancel();
        }
        next
    }

    fn cancel(&mut self, _reason: &str) {
        self.cancelled = true;
        self.log.borrow_mut().push("cancel".to_owned());
    }
}

struct LoggedHandler {
    inner: Handler,
    log: Log,
}

impl TypedEffectHandler for LoggedHandler {
    fn execute(
        &mut self,
        request: &TypedEffectRequest<'_>,
    ) -> Option<Vec<(String, RetainedValue)>> {
        self.log.borrow_mut().push("effect".to_owned());
        self.inner.execute(request)
    }
}

struct Observed {
    status: Option<IterativeStatus>,
    codes: Vec<&'static str>,
    evidence: SourceModelEvidence,
    evidence_root: String,
    evidence_root_digest: String,
    progress_polls: usize,
}

struct Bench<'a> {
    project: &'a Arc<ProjectRevision>,
    root: &'a ProgramRoot,
    schema: &'a CompiledAgentProposalSchema,
}

impl Bench<'_> {
    fn document(&self, sequence: &str) -> String {
        crate::agent_lifecycle_v1::proposal(self.schema.schema().digest(), "5", false, sequence)
    }

    /// Drives the real bound runtime, with one script per proposal attempt.
    fn run(
        &self,
        scripts: Vec<Vec<ProgressPoll>>,
        renderer: Option<Renderer<'_>>,
        cancel_with_caption: bool,
        log: &Log,
    ) -> Result<Observed, Vec<Diagnostic>> {
        let runtime = bind(self.project.clone(), self.root)?;
        let binding = runtime.source_model_binding(SourceModelAdapterIdentity {
            provider_id: "fake.local".to_owned(),
            model_id: "fake-basic".to_owned(),
            adapter_identity: "scripted-streaming-adapter".to_owned(),
            adapter_version: "1.0.0".to_owned(),
            provider_profile: "fixture".to_owned(),
        })?;
        let policy =
            runtime.source_model_policy_binding(&binding, ModelBudgetLimits::unbounded())?;
        let cancellation = AgentCancellation::new();
        let clock = StepClock::new(0);
        let mut quoter = ExactPolicyQuoter;
        let progress_polls = Rc::new(Cell::new(0));
        let mut scripts = VecDeque::from(scripts);
        let adapter_log = Rc::clone(log);
        let adapter_polls = Rc::clone(&progress_polls);
        let adapter_token = cancel_with_caption.then(|| cancellation.clone());
        let mut factory = move || -> Box<dyn ProviderAdapter> {
            Box::new(ProgressAdapter {
                capabilities: bound_capabilities(),
                script: scripts.pop_front().expect("one script per attempt").into(),
                log: Rc::clone(&adapter_log),
                progress_polls: Rc::clone(&adapter_polls),
                cancel_with_caption: adapter_token.clone(),
                cancelled: false,
            })
        };
        let mut source = StreamingSourceProposalAdapter::new_bound_with_policy(
            &mut factory,
            AdapterInvocationCapability::grant("offline progress fixture"),
            self.schema,
            binding.clone(),
            binding.invocation_capability(),
            policy,
            &mut quoter,
            &cancellation,
            &clock,
            0,
        )?;
        if let Some(render) = renderer {
            source = source.with_progress_display(
                DisplayGrant::new(&[READING, CHECKING], render).expect("valid static captions"),
            );
        }
        let mut handler = LoggedHandler {
            inner: Handler {
                calls: Vec::new(),
                wrong: false,
            },
            log: Rc::clone(log),
        };
        Ok(
            match runtime.run_live_bound_model(&mut source, &mut handler, &cancellation) {
                Ok(success) => Observed {
                    status: Some(success.run().lifecycle().status()),
                    codes: Vec::new(),
                    evidence: success.model_evidence().clone(),
                    evidence_root: success.evidence_root().canonical_json().to_owned(),
                    evidence_root_digest: success.evidence_root().digest().to_owned(),
                    progress_polls: progress_polls.get(),
                },
                Err(failure) => Observed {
                    status: None,
                    codes: failure.diagnostics().iter().map(|d| d.code).collect(),
                    evidence: failure.model_evidence().clone(),
                    evidence_root: failure.evidence_root().canonical_json().to_owned(),
                    evidence_root_digest: failure.evidence_root().digest().to_owned(),
                    progress_polls: progress_polls.get(),
                },
            },
        )
    }
}

fn with_bench(body: impl FnOnce(&Bench<'_>) -> Result<(), Vec<Diagnostic>>) {
    let fixture = typed_fixture();
    with_authenticated_project(&fixture.0.join("semaprax.toml"), |snapshot| {
        let project = snapshot.retain_revision();
        let root = project.program_root()?;
        let compiled = compile_source_agent_lifecycle_v2(
            project.sources()[0].source(),
            project.sources()[0].path(),
            "fixture.agent",
            "fixture.agent.type.step",
        )?;
        body(&Bench {
            project: &project,
            root: &root,
            schema: compiled.proposal_schema(),
        })
    })
    .unwrap();
}

fn caption(sequence: u32, utf8: &[u8], end: bool) -> ProgressPoll {
    ProgressPoll::Caption {
        sequence,
        utf8: utf8.to_vec(),
        end,
    }
}

/// Two fragments whose boundary falls inside the three-byte ellipsis.
fn split_caption(sequence: u32, text: &str) -> Vec<ProgressPoll> {
    let at = text.len() - 2;
    assert!(!text.is_char_boundary(at));
    vec![
        caption(sequence, &text.as_bytes()[..at], false),
        caption(sequence + 1, &text.as_bytes()[at..], true),
    ]
}

fn delta(bytes: &[u8]) -> ProgressPoll {
    ProgressPoll::Proposal(AdapterPoll::Event(AdapterEvent::Delta(bytes.to_vec())))
}

fn completed() -> ProgressPoll {
    ProgressPoll::Proposal(AdapterPoll::Event(AdapterEvent::Completed))
}

fn settled(bytes: &[u8]) -> ProgressPoll {
    ProgressPoll::Proposal(AdapterPoll::Settled(AdapterSettlement {
        response_bytes: bytes.to_vec(),
        usage: UNKNOWN,
    }))
}

/// Both captions, each ahead of half of a proposal settled as `settlement`.
fn streamed(document: &[u8], settlement: &[u8]) -> Vec<ProgressPoll> {
    let (first, second) = document.split_at(document.len() / 2);
    let mut script = split_caption(0, READING);
    script.push(delta(first));
    script.extend(split_caption(2, CHECKING));
    script.extend([delta(second), completed(), settled(settlement)]);
    script
}

fn assert_redacted(observed: &Observed, document: &str) {
    let retained = format!("{:?}{}", observed.evidence, observed.evidence_root);
    for secret in ["Reading", "Checking", "proposal.budget", document] {
        assert!(!retained.contains(secret), "evidence retained {secret:?}");
    }
}

#[test]
fn granted_captions_render_before_settlement_and_change_no_evidence() {
    with_bench(|bench| {
        let documents = ["0", "1", "0"].map(|sequence| bench.document(sequence));
        let scripts = || {
            documents
                .iter()
                .map(|document| streamed(document.as_bytes(), document.as_bytes()))
                .collect::<Vec<_>>()
        };
        let log = Log::default();
        let render_log = Rc::clone(&log);
        let paint = super::checked_display::renderer();
        let mut render = move |text: &'static str| {
            let control = paint(text, false);
            render_log.borrow_mut().push(format!("render:{text}"));
            control
        };
        let granted = bench.run(scripts(), Some(&mut render), false, &log)?;
        assert_eq!(granted.status, Some(IterativeStatus::Complete));
        // Each attempt restarts its caption sequence, and each effect waits
        // for that attempt's final settlement and decode.
        let attempt = ["render:Reading…", "render:Checking…", "settled", "effect"];
        assert_eq!(*log.borrow(), attempt.repeat(3));
        assert_eq!(granted.evidence.attempts().len(), 3);
        for recorded in granted.evidence.attempts() {
            assert_eq!(recorded.terminal(), "admitted");
            assert_eq!(recorded.tokens_in(), None);
            assert_eq!(recorded.tokens_out(), None);
            assert_eq!(recorded.cost_micros(), None);
            assert!(recorded.reservation().is_some());
        }
        assert_redacted(&granted, &documents[0]);

        let silent_log = Log::default();
        let silent = bench.run(scripts(), None, false, &silent_log)?;
        assert_eq!(silent.status, Some(IterativeStatus::Complete));
        assert_eq!(silent.progress_polls, 0, "no grant means no progress poll");
        assert_eq!(*silent_log.borrow(), ["settled", "effect"].repeat(3));
        assert_eq!(silent.evidence, granted.evidence);
        assert_eq!(silent.evidence_root_digest, granted.evidence_root_digest);
        Ok(())
    });
}

#[test]
fn a_stopped_busy_or_panicking_display_cancels_without_refund_or_effect() {
    with_bench(|bench| {
        let document = bench.document("0");
        let partial = &document.as_bytes()[..document.len() / 2];
        let paint = super::checked_display::renderer();
        let mut stop = |text: &'static str| paint(text, true);
        let mut busy = |_: &'static str| DisplayControl::Busy;
        let mut panics = |_: &'static str| -> DisplayControl { panic!("display fixture failure") };
        let cases: [(&str, Renderer<'_>, Option<(u64, u64, i64)>); 3] = [
            ("stop", &mut stop, Some((5, 2, 0))),
            ("busy", &mut busy, None),
            ("panic", &mut panics, None),
        ];
        for (name, answer, usage) in cases {
            let mut script = vec![delta(partial)];
            if let Some((tokens_in, tokens_out, cost_micros)) = usage {
                script.push(ProgressPoll::Proposal(AdapterPoll::Event(
                    AdapterEvent::Usage {
                        tokens_in,
                        tokens_out,
                        cost_micros,
                    },
                )));
            }
            script.extend(split_caption(0, READING));
            script.extend(split_caption(2, CHECKING));
            let log = Log::default();
            let render_log = Rc::clone(&log);
            let mut render = |text: &'static str| {
                render_log.borrow_mut().push(format!("render:{text}"));
                answer(text)
            };
            let observed = bench.run(vec![script], Some(&mut render), false, &log)?;
            assert_eq!(observed.status, None, "{name}");
            assert!(
                observed.codes.contains(&"source.adapter_cancelled"),
                "{name}"
            );
            assert_eq!(*log.borrow(), ["render:Reading…", "cancel"], "{name}");
            let [attempt] = observed.evidence.attempts() else {
                panic!("{name}: exactly one attempt is recorded");
            };
            assert_eq!(attempt.terminal(), "cancelled_or_timed_out", "{name}");
            assert_eq!(attempt.response_bytes(), partial.len(), "{name}");
            assert_eq!(attempt.tokens_in(), usage.map(|value| value.0), "{name}");
            assert_eq!(attempt.tokens_out(), usage.map(|value| value.1), "{name}");
            assert_eq!(attempt.cost_micros(), usage.map(|value| value.2), "{name}");
            assert!(attempt.reservation().is_some(), "{name}");
            assert_redacted(&observed, &document);
        }
        Ok(())
    });
}

#[test]
fn hostile_captions_and_proposals_never_reach_the_display_or_an_effect() {
    const STREAM: (&str, &str) = ("stream_refused", "source.adapter_stream");
    const DECODE: (&str, &str) = ("decode_refused", "source.adapter_decode");
    with_bench(|bench| {
        let text = bench.document("0");
        let document = text.as_bytes();
        let partial = &document[..document.len() / 2];
        let reading = READING.as_bytes();
        let both: &[&str] = &["render:Reading…", "render:Checking…"];
        let one = &both[..1];
        let none = &both[..0];
        let cases = [
            (
                "fragment ceiling",
                (0..129).map(|seq| caption(seq, &[], false)).collect(),
                none,
                STREAM,
            ),
            (
                "provider failed after progress",
                vec![
                    caption(0, reading, true),
                    ProgressPoll::Proposal(AdapterPoll::Failed {
                        failure: semaprax::live_invocation::model_invoke::ModelFailure::Timeout,
                        attempted_bytes: 0,
                    }),
                ],
                one,
                (
                    semaprax::live_invocation::model_invoke::ModelFailure::Timeout.as_str(),
                    "source.adapter_failed",
                ),
            ),
            (
                "duplicate",
                vec![caption(0, reading, true), caption(0, reading, true)],
                one,
                STREAM,
            ),
            (
                "sequence gap",
                vec![caption(1, reading, true)],
                none,
                STREAM,
            ),
            (
                "malformed UTF-8",
                vec![caption(0, b"Reading\xff", false)],
                none,
                STREAM,
            ),
            (
                "truncated UTF-8",
                vec![caption(0, &reading[..reading.len() - 1], true)],
                none,
                STREAM,
            ),
            (
                "incomplete at completion",
                vec![caption(0, b"Reading", false), delta(document), completed()],
                none,
                STREAM,
            ),
            (
                "late",
                vec![delta(document), completed(), caption(0, reading, true)],
                none,
                STREAM,
            ),
            (
                "oversized",
                vec![caption(0, &[b'R'; 257], true)],
                none,
                STREAM,
            ),
            (
                "unapproved",
                vec![caption(0, b"Reading private reasoning", true)],
                none,
                STREAM,
            ),
            (
                "settlement mismatch",
                streamed(document, b"different-settlement"),
                both,
                ("settlement_refused", "source.adapter_stream"),
            ),
            (
                "malformed proposal",
                vec![caption(0, reading, true), delta(b"!")],
                one,
                DECODE,
            ),
            ("partial proposal", streamed(partial, partial), both, DECODE),
        ];
        for (name, script, rendered, (terminal, code)) in cases {
            check_refusal(bench, name, script, false, rendered, terminal, code, &text)?;
        }
        // Cancellation that lands during the poll suppresses its caption.
        check_refusal(
            bench,
            "cancelled during poll",
            vec![caption(0, reading, true)],
            true,
            none,
            "cancelled_or_timed_out",
            "source.adapter_cancelled",
            &text,
        )
    });
}

#[allow(clippy::too_many_arguments)]
fn check_refusal(
    bench: &Bench<'_>,
    name: &str,
    script: Vec<ProgressPoll>,
    cancel_with_caption: bool,
    rendered: &[&str],
    terminal: &str,
    code: &str,
    document: &str,
) -> Result<(), Vec<Diagnostic>> {
    let log = Log::default();
    let render_log = Rc::clone(&log);
    let mut render = |text: &'static str| {
        render_log.borrow_mut().push(format!("render:{text}"));
        DisplayControl::Continue
    };
    let observed = bench.run(vec![script], Some(&mut render), cancel_with_caption, &log)?;
    assert_eq!(observed.status, None, "{name}");
    assert!(
        observed.codes.contains(&code),
        "{name}: {:?}",
        observed.codes
    );
    let log = log.borrow();
    let shown: Vec<_> = log.iter().filter(|e| e.starts_with("render:")).collect();
    assert_eq!(shown, rendered, "{name}");
    assert!(!log.iter().any(|event| event == "effect"), "{name}");
    let [attempt] = observed.evidence.attempts() else {
        panic!("{name}: exactly one attempt is recorded");
    };
    assert_eq!(attempt.terminal(), terminal, "{name}");
    assert_eq!(attempt.cost_micros(), None, "{name}");
    assert_redacted(&observed, document);
    Ok(())
}

#[test]
fn a_grant_admits_only_bounded_plain_static_captions() {
    static LONGEST: [u8; 256] = [b'a'; 256];
    static TOO_LONG: [u8; 257] = [b'a'; 257];
    let longest = std::str::from_utf8(&LONGEST).unwrap();
    let too_long = std::str::from_utf8(&TOO_LONG).unwrap();
    let mut render = |_: &'static str| DisplayControl::Continue;
    assert!(DisplayGrant::new(&["Reading…", longest], &mut render).is_some());
    assert!(DisplayGrant::new(&["a"; 32], &mut render).is_some());
    assert!(DisplayGrant::new(&["a"; 33], &mut render).is_none());
    assert!(DisplayGrant::new(&[], &mut render).is_none());
    for caption in ["", too_long, "a\nb", "\u{1b}[2J", "a\u{202e}b", "\u{2066}a"] {
        assert!(
            DisplayGrant::new(&["ok", caption], &mut render).is_none(),
            "{caption:?}"
        );
    }
}
