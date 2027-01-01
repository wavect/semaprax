//! Provider failures are not failed solutions: classification, spend, resume,
//! aggregation and qualification, with offline fake adapters only.

use super::{corpus_dir, python};
use crate::support::fixture_dir;
use semaprax_harness::bench::apptask::arms::{self, ArmSet};
use semaprax_harness::bench::apptask::cache_state::CacheTracker;
use semaprax_harness::bench::apptask::campaign::{self, ModelConn, Selection};
use semaprax_harness::bench::apptask::model::{
    Generation, Metered, ModelClient, ModelError, Scripted, SpendLedger,
};
use semaprax_harness::bench::apptask::production::{
    Admission, ProductionClient, RawClient, TrialClient,
};
use semaprax_harness::bench::apptask::profile_arms::{
    self, CampaignSpec, Criterion, Pins, ProfileArm,
};
use semaprax_harness::bench::apptask::profile_campaign::{self, ArmBackend};
use semaprax_harness::bench::apptask::profile_qualify::qualify;
use semaprax_harness::bench::apptask::report;
use semaprax_harness::bench::apptask::task::{TaskSet, Tools};
use semaprax_harness::bench::apptask::tokens::WordCounter;
use semaprax_harness::bench::apptask::trial::{run_trial, ModelSpec, TrialEnv, TrialKey};
use semaprax_harness::contract::ProjectBinding;
use semaprax_harness::diag::HarnessDiagnostic;
use semaprax_harness::receipt::{Finish, GenerationControls, PriceBook, ProposalReceipt, Usage};
use semaprax_harness::workflow::budget::BudgetConfig;
use semaprax_harness::workflow::lineage::Lineage;
use semaprax_harness::workflow::stages::{ProposalRequest, ProposalStage, StageFailure, Task};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// Two attempts per step.
pub(super) const TASK: &str = "feature-py-shop";

fn work(tag: &str) -> PathBuf {
    fixture_dir(&format!("hp-provider-failures-{tag}"))
        .canonicalize()
        .unwrap()
}

pub(super) fn model(billed: bool) -> ModelSpec {
    ModelSpec {
        id: "m".into(),
        size: "small".into(),
        billed,
    }
}

fn key() -> TrialKey {
    TrialKey {
        task: TASK.into(),
        arm: "native".into(),
        model: "m".into(),
        rep: 0,
    }
}

fn answer(set: &TaskSet) -> String {
    set.task(TASK)
        .unwrap()
        .reference_files_of(0)
        .into_iter()
        .map(|(p, c)| {
            format!(
                "=== FILE: {p} ===\n{}=== END FILE ===\n",
                String::from_utf8_lossy(&c)
            )
        })
        .collect()
}

pub(super) fn with_env<R>(w: &Path, f: impl FnOnce(&TrialEnv) -> R) -> R {
    let dir = corpus_dir().join("apptasks");
    let (set, arm_set) = (TaskSet::load(&dir).unwrap(), ArmSet::load(&dir).unwrap());
    let tools = Tools::default().with("HARNESS_PYTHON", &python());
    let skills = arms::skill_blocks(&arm_set, &w.join("skillhome"));
    f(&TrialEnv {
        tasks: &set,
        tools: &tools,
        work: w,
        counter: &WordCounter,
        packs: &BTreeMap::new(),
        arm_set: &arm_set,
        skills: &skills,
    })
}

fn generated(text: &str, cost: Option<f64>) -> Generation {
    Generation {
        text: text.into(),
        provider_in: Some(100),
        provider_out: Some(10),
        cost_usd: cost,
        latency_ms: 5,
        ..Generation::default()
    }
}

fn disconnect() -> ModelError {
    ModelError::Failed("connection reset".into())
}

/// A reply the provider charged for but that cannot be graded.
pub(super) fn reported(truncated: bool) -> ModelError {
    ModelError::Reported {
        reason: if truncated {
            "length_limited"
        } else {
            "refusal"
        }
        .into(),
        truncated,
        usage: Box::new(Generation {
            provider_in: Some(40),
            provider_out: Some(2),
            cost_usd: Some(0.004),
            ..Generation::default()
        }),
    }
}

type Reply = Result<Generation, ModelError>;

fn trial(env: &TrialEnv, billed: bool, replies: Vec<Reply>, cap: f64) -> Value {
    let left = Mutex::new(replies.into_iter());
    let client = Scripted(|_: &str, _| left.lock().unwrap().next().expect("scripted reply"));
    let ledger = SpendLedger::new(cap, 100, 0.02);
    let metered = Metered {
        inner: &client,
        ledger: &ledger,
        billed,
    };
    let arm = env.arm_set.arm("native").unwrap();
    run_trial(env, &key(), arm, &model(billed), &metered)
}

#[test]
fn provider_only_steps_are_distinct_from_wrong_answers_and_budget_refusals() {
    let w = work("classify");
    with_env(&w, |env| {
        let good = answer(env.tasks);
        let wrong = || Ok(generated("I could not work this out.", Some(0.01)));

        let r = trial(env, false, vec![Err(disconnect()), Err(disconnect())], 1.0);
        assert_eq!(
            (&r["status"], &r["passed"]),
            (&json!("provider_failed"), &json!(false)),
            "{r}"
        );
        assert_eq!(r["steps"][0]["attempts"].as_array().unwrap().len(), 2);
        assert_eq!(r["steps"][0]["attempts"][1]["error"], "connection reset");
        assert_eq!(
            (&r["totals"]["answers"], &r["totals"]["provider_errors"]),
            (&json!(0), &json!(2))
        );

        // A refusal keeps the usage and cost the provider reported for it.
        let r = trial(
            env,
            true,
            vec![Err(reported(false)), Err(reported(false))],
            1.0,
        );
        assert_eq!(r["status"], "provider_failed", "{r}");
        assert_eq!(r["totals"]["cost_usd"], 0.008);
        assert_eq!(r["totals"]["provider_in"], 80);
        assert_eq!(r["totals"]["unknown_cost_attempts"], 0);

        // Running into the output limit is the model's own unsuccessful answer.
        let r = trial(
            env,
            true,
            vec![Err(reported(true)), Err(reported(true))],
            1.0,
        );
        assert_eq!(
            (&r["status"], &r["passed"]),
            (&json!("ok"), &json!(false)),
            "{r}"
        );
        assert_eq!(
            r["steps"][0]["attempts"][0]["result"], "unusable_answer",
            "{r}"
        );

        let r = trial(env, true, vec![wrong(), wrong()], 1.0);
        assert_eq!((&r["status"], &r["passed"]), (&json!("ok"), &json!(false)));
        assert_eq!(r["totals"]["provider_errors"], 0);

        // One graded answer is enough for a measured result, right or wrong.
        let r = trial(env, true, vec![Err(disconnect()), wrong()], 1.0);
        assert_eq!((&r["status"], &r["passed"]), (&json!("ok"), &json!(false)));
        let r = trial(
            env,
            true,
            vec![Err(disconnect()), Ok(generated(&good, Some(0.01)))],
            1.0,
        );
        assert_eq!(
            (&r["status"], &r["passed"], &r["passed_first_attempt"]),
            (&json!("ok"), &json!(true), &json!(true)),
            "the model's first answer passed: {r}"
        );
        assert_eq!(r["totals"]["attempts"], 2);
        assert_eq!(r["steps"][0]["attempts"][0]["result"], "provider_failed");
        assert!(r["totals"]["provider_in"].is_null(), "one part is unknown");
        assert_eq!(r["totals"]["known_provider_in"], 100);
        assert_eq!(r["totals"]["cost_usd"], 0.01);
        assert_eq!(r["totals"]["unknown_cost_attempts"], 1);

        // The cap refuses the first call, or the one after a charged failure.
        let r = trial(env, true, vec![], 0.01);
        assert_eq!(r["status"], "budget", "{r}");
        let r = trial(env, true, vec![Err(disconnect())], 0.03);
        assert_eq!(r["status"], "budget", "{r}");
        assert_eq!(r["steps"][0]["attempts"].as_array().unwrap().len(), 2);
        assert_eq!(r["totals"]["provider_errors"], 1);
    });
}

#[test]
fn resume_retries_an_unresolved_trial_once_and_keeps_its_paid_attempts() {
    let w = work("resume");
    with_env(&w, |env| {
        let (up, calls) = (
            Arc::new(AtomicBool::new(false)),
            Arc::new(AtomicUsize::new(0)),
        );
        let good = answer(env.tasks);
        let (u, c) = (up.clone(), calls.clone());
        let conns = [ModelConn {
            spec: model(true),
            client: Box::new(Scripted(move |_: &str, _| {
                c.fetch_add(1, Ordering::SeqCst);
                if u.load(Ordering::SeqCst) {
                    Ok(generated(&good, Some(0.01)))
                } else {
                    Err(reported(false))
                }
            })),
            workers: 1,
        }];
        let sel = Selection {
            tasks: vec![TASK.into()],
            arms: vec!["native".into()],
            reps: 1,
        };
        let ledger = SpendLedger::new(1.0, 100, 0.02);
        let out = w.join("trials.jsonl");
        let run = || -> Vec<Value> {
            campaign::execute(
                env.tasks,
                env.tools,
                &w,
                env.counter,
                env.arm_set,
                env.packs,
                env.skills,
                &conns,
                &ledger,
                campaign::plan(env.tasks, env.arm_set, &sel, &[model(true)]),
                &out,
            )
            .unwrap();
            std::fs::read_to_string(&out)
                .unwrap()
                .lines()
                .map(|l| serde_json::from_str(l).unwrap())
                .collect()
        };

        let rows = run();
        let sum = report::summarize(&rows, &Value::Null);
        let cell = &sum["by_model_class_arm"]["m"]["feature"]["native"];
        assert_eq!(cell["accepted"]["n"], 0);
        assert!(
            cell["accepted"]["rate"].is_null() && cell["accepted"]["wilson95"].is_null(),
            "a zero denominator is no measurement: {cell}"
        );
        assert_eq!(cell["provider_failures"]["unresolved_trials"], 1);
        assert_eq!(cell["all_runs"]["known_cost_usd"], 0.008);
        assert_eq!(sum["cell_size_check"]["min_trials_per_cell"], 0);
        assert_eq!(report::outcomes(&rows)["outcomes"], json!([]));

        up.store(true, Ordering::SeqCst);
        let rows = run();
        assert_eq!(rows.len(), 2, "the failed run stays recorded");
        assert_eq!(rows[0]["status"], "provider_failed");
        let sum = report::summarize(&rows, &Value::Null);
        let cell = &sum["by_model_class_arm"]["m"]["feature"]["native"];
        assert_eq!(
            (&sum["trials_total"], &sum["runs_total"]),
            (&json!(1), &json!(2))
        );
        assert_eq!(
            (&cell["accepted"]["k"], &cell["accepted"]["n"]),
            (&json!(1), &json!(1))
        );
        assert_eq!(cell["provider_failures"]["unresolved_trials"], 0);
        assert_eq!(cell["provider_failures"]["superseded_runs"], 1);
        assert_eq!(cell["all_runs"]["attempts"], 3);
        assert_eq!(
            cell["cost_usd"]["per_accepted"], 0.018,
            "both runs are paid"
        );
        assert!((ledger.spent() - 0.018).abs() < 1e-9);
        assert_eq!(
            report::outcomes(&rows)["outcomes"]
                .as_array()
                .unwrap()
                .len(),
            1
        );

        let outcome = &report::outcomes(&rows)["outcomes"][0];
        assert_eq!(outcome["attempts"], 3);
        assert!((outcome["cost_usd"].as_f64().unwrap() - 0.018).abs() < 1e-9);
        let mut partial = rows.clone();
        partial[0]["totals"]["unknown_cost_attempts"] = json!(1);
        assert!(report::outcomes(&partial)["outcomes"][0]["cost_usd"].is_null());
        let before = calls.load(Ordering::SeqCst);
        assert_eq!(run().len(), 2, "a settled trial is not run again");
        assert_eq!(calls.load(Ordering::SeqCst), before);

        // Records of the old schema called provider failures failed solutions.
        std::fs::write(
            &out,
            "{\"schema\":\"semaprax.harness-apptrial.v1\",\"trial\":\"x\",\"status\":\"ok\"}\n",
        )
        .unwrap();
        assert!(campaign::done_ids(&out).is_err());
    });
}

/// One arm's local model: answers correctly when up, disconnects when down.
struct Switch {
    answer: String,
    up: AtomicBool,
    calls: AtomicUsize,
}

impl Switch {
    fn new(answer: &str, up: bool) -> Self {
        Self {
            answer: answer.into(),
            up: AtomicBool::new(up),
            calls: AtomicUsize::new(0),
        }
    }
}

impl ModelClient for Switch {
    fn generate(&self, _: &str, _: u64) -> Result<Generation, ModelError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.up.load(Ordering::SeqCst) {
            Ok(generated(&self.answer, None))
        } else {
            Err(disconnect())
        }
    }
}

struct Local {
    defaults: Switch,
    tiers: Switch,
}

impl ArmBackend for Local {
    fn origin(&self, _: &ModelSpec) -> &'static str {
        "fixture"
    }
    fn client<'a>(
        &'a self,
        arm: &ProfileArm,
        m: &ModelSpec,
        tracker: &'a CacheTracker,
        _: &TrialKey,
    ) -> Result<Box<dyn TrialClient + 'a>, String> {
        let inner = if arm.id == "tiers" {
            &self.tiers
        } else {
            &self.defaults
        };
        Ok(Box::new(RawClient::new(inner, tracker, &m.id, m.billed)))
    }
}

#[test]
fn unbilled_profile_cohort_is_inconclusive_until_resume_resolves_it() {
    let w = work("profile");
    with_env(&w, |env| {
        let good = answer(env.tasks);
        let backend = Local {
            defaults: Switch::new(&good, true),
            tiers: Switch::new(&good, false),
        };
        let mut criterion = Criterion::predeclared();
        criterion.gate.min_items = 1;
        let spec = CampaignSpec {
            id: "provider-failures".into(),
            pins: Pins {
                model: "m".into(),
                tools: "t".into(),
                taskset: env.tasks.digest.clone(),
            },
            arms: profile_arms::screening_roster("native")
                .into_iter()
                .filter(|a| a.id == "defaults" || a.id == "tiers")
                .collect(),
            tasks: vec![TASK.into()],
            reps: 1,
            criterion: criterion.clone(),
            max_usd: 1.0,
            max_calls: 100,
        };
        let ledger = SpendLedger::new(1.0, 100, 0.02);
        let run = || -> (Vec<Value>, Value) {
            profile_campaign::run(env, &spec, &[model(false)], &backend, &ledger, &w).unwrap();
            let rows: Vec<Value> = std::fs::read_to_string(w.join("trials.jsonl"))
                .unwrap()
                .lines()
                .map(|l| serde_json::from_str(l).unwrap())
                .collect();
            // Relabelled as promotable evidence, so only the provider failures can block.
            let real: Vec<Value> = rows
                .iter()
                .cloned()
                .map(|mut r| {
                    r["origin"] = json!("real");
                    r["path"] = json!("production-harness");
                    r
                })
                .collect();
            let q = qualify(&spec.to_json(), &criterion, &real, &spec.pins, &[]);
            (rows, q)
        };

        let (rows, q) = run();
        let failed = rows.iter().find(|r| r["arm"] == "tiers").unwrap();
        assert_eq!(failed["outcome"], "provider_failed", "{failed}");
        assert_eq!(failed["attempt_count"], 2);
        assert_eq!(
            failed["spend"]["complete"], true,
            "known zero cost: cost alone would not flag this trial"
        );
        let arm = &q["arms"][0];
        assert_eq!(arm["decision"], "inconclusive", "{arm}");
        assert!(
            arm["reasons"].to_string().contains("provider failure"),
            "{arm}"
        );
        assert!(arm["metrics"]["acceptance_rate"].is_null());
        assert!(arm["metrics"]["first_pass_success"].is_null());
        assert_eq!(q["unresolved_provider_failures"], 1);

        backend.tiers.up.store(true, Ordering::SeqCst);
        let (rows, q) = run();
        assert_eq!(rows.len(), 3);
        assert_eq!(
            backend.defaults.calls.load(Ordering::SeqCst),
            1,
            "the settled arm is not run again"
        );
        let arm = &q["arms"][0];
        assert_ne!(arm["decision"], "inconclusive", "{arm}");
        let m = &arm["metrics"];
        assert_eq!(
            (&m["trials"], &m["graded"], &m["accepted"]),
            (&json!(1), &json!(1), &json!(1))
        );
        assert_eq!(m["provider_failures"]["superseded_runs"], 1);
        assert_eq!(m["attempts"]["total"], 3.0, "every attempt is charged");
        assert_eq!(q["unresolved_provider_failures"], 0);
    });
}

/// Adapter stage that replays one scripted outcome per call.
struct Stage(std::vec::IntoIter<(Result<Vec<u8>, StageFailure>, ProposalReceipt)>);

impl ProposalStage for Stage {
    fn id(&self) -> String {
        "org.example/flaky".into()
    }
    fn propose(&mut self, r: &ProposalRequest) -> Result<Vec<u8>, StageFailure> {
        self.propose_receipted(r).0
    }
    fn propose_receipted(
        &mut self,
        _: &ProposalRequest,
    ) -> (Result<Vec<u8>, StageFailure>, ProposalReceipt) {
        self.0.next().expect("scripted outcome")
    }
    fn calls(&self) -> u32 {
        0
    }
    fn side_effecting(&self) -> bool {
        true
    }
}

#[test]
fn production_adapter_outcomes_map_to_failure_refusal_and_unusable_answer() {
    let why = |m: &str| HarnessDiagnostic::new("SPX-HPD030", m);
    let receipt = |finish: Finish| ProposalReceipt {
        unavailable: None,
        finish,
        usage: Usage {
            uncached_input: Some(40),
            output: Some(2),
            ..Usage::default()
        },
        provider_cost_micros: Some(4000),
        ..ProposalReceipt::unavailable("replaced")
    };
    let stage = Stage(
        vec![
            (
                Err(StageFailure::Uncertain(why("adapter crashed"))),
                ProposalReceipt::unavailable("provider_failure_without_receipt"),
            ),
            (
                Err(StageFailure::Refused(why("blocked"))),
                receipt(Finish::Other("refusal".into())),
            ),
            (
                Err(StageFailure::Refused(why("cut"))),
                receipt(Finish::LengthLimited),
            ),
        ]
        .into_iter(),
    );
    let lineage = Lineage::new(
        ProjectBinding {
            id: "apptask".into(),
            worktree: "w".into(),
            revision: "r".into(),
        },
        "sha256:lock",
        "t",
    );
    let (prices, tracker) = (PriceBook::default(), CacheTracker::default());
    let client = ProductionClient::new(
        Box::new(stage),
        lineage,
        "m",
        GenerationControls::default(),
        Box::new(|m, t| {
            BudgetConfig::default()
                .for_task(&Task::default())
                .count(m, t)
        }),
        &prices,
        Admission {
            max_request_tokens: 1 << 20,
            protocol_overhead_tokens: 0,
        },
        &tracker,
    );
    assert!(matches!(
        client.generate("p", 1),
        Err(ModelError::Failed(_))
    ));
    for cut in [false, true] {
        match client.generate("p", 1) {
            Err(ModelError::Reported {
                truncated, usage, ..
            }) => {
                assert_eq!(truncated, cut);
                assert_eq!((usage.provider_in, usage.cost_usd), (Some(40), Some(0.004)));
            }
            other => panic!("{other:?}"),
        }
    }
    let attempts = client.take_attempts();
    assert_eq!(attempts.len(), 3, "every dispatched attempt is recorded");
    let spend = profile_campaign::spend_of(&attempts);
    assert_eq!(
        (spend.micros, spend.known_micros, spend.unknown_attempts),
        (None, Some(8000), 1)
    );
}
