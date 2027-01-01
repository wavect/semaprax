//! Interrupted campaigns never infer a balance, repeat an uncertain call or
//! continue over damaged history. Fake providers only: every dispatch counted.

use super::provider_failures::{model, reported, with_env, TASK};
use crate::support::fixture_dir;
use semaprax_harness::bench::apptask::campaign::{self, ModelConn, Selection};
use semaprax_harness::bench::apptask::ledger::{evidence, reconcile};
use semaprax_harness::bench::apptask::model::{Generation, ModelError, Scripted, SpendLedger};
use semaprax_harness::bench::apptask::profile_arms::Pins;
use semaprax_harness::bench::apptask::profile_cli::qualify_dir;
use semaprax_harness::bench::apptask::trial::{TrialEnv, TRIAL_SCHEMA};
use semaprax_harness::bench::apptask::write_report;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

type Reply = Result<Generation, ModelError>;

fn dir(tag: &str) -> PathBuf {
    fixture_dir(&format!("hp-spend-recovery-{tag}"))
}

fn open(d: &Path) -> Result<SpendLedger, String> {
    SpendLedger::open(d, "campaign", 1.0, 100, 0.02)
}

fn refused(d: &Path) -> String {
    open(d).err().expect("the campaign must not continue")
}

fn charges(list: &[(&str, f64)]) -> BTreeMap<String, f64> {
    list.iter().map(|(k, v)| (k.to_string(), *v)).collect()
}

fn disk(d: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(d.join("ledger.json")).unwrap()).unwrap()
}

/// One planned trial of two attempts. `reply` gets the 1-based dispatch number.
fn run(
    env: &TrialEnv,
    d: &Path,
    ledger: &SpendLedger,
    calls: &Arc<AtomicUsize>,
    reply: impl Fn(usize) -> Reply + Send + Sync + 'static,
) -> Result<(usize, usize), String> {
    let calls = calls.clone();
    let conns = [ModelConn {
        spec: model(true),
        client: Box::new(Scripted(move |_: &str, _| {
            reply(calls.fetch_add(1, Ordering::SeqCst) + 1)
        })),
        workers: 1,
    }];
    let sel = Selection {
        tasks: vec![TASK.into()],
        arms: vec!["native".into()],
        reps: 1,
    };
    campaign::execute(
        env.tasks,
        env.tools,
        env.work,
        env.counter,
        env.arm_set,
        env.packs,
        env.skills,
        &conns,
        ledger,
        campaign::plan(env.tasks, env.arm_set, &sel, &[model(true)]),
        &d.join("trials.jsonl"),
    )
}

#[test]
fn a_crash_after_dispatch_blocks_resume_until_the_charge_is_supplied() {
    with_env(&dir("crash-work"), |env| {
        let d = dir("crash");
        let calls = Arc::new(AtomicUsize::new(0));
        let ledger = open(&d).unwrap();
        let seen = d.clone();
        let crash = catch_unwind(AssertUnwindSafe(|| {
            run(env, &d, &ledger, &calls, move |n| {
                let held = disk(&seen)["reservations"].as_object().unwrap().len();
                assert_eq!(held, 1, "the reservation is on disk before dispatch");
                assert_ne!(n, 2, "simulated crash");
                Err(reported(false))
            })
        }));
        assert!(crash.is_err());
        assert!(refused(&d).contains("another process"), "one owner");
        drop(ledger);

        let why = refused(&d);
        assert!(why.contains("r2") && why.contains("reconcile"), "{why}");
        assert!(evidence(&d).is_err() && write_report(&d, "x").is_err());
        for bad in [
            charges(&[]),
            charges(&[("r2", -1.0)]),
            charges(&[("r2", 0.05), ("r9", 0.0)]),
        ] {
            assert!(reconcile(&d, &bad).is_err());
        }
        reconcile(&d, &charges(&[("r2", 0.05)])).unwrap();
        assert!(reconcile(&d, &charges(&[("r2", 0.05)])).is_err(), "once");

        let ledger = open(&d).unwrap();
        assert!((ledger.spent() - 0.054).abs() < 1e-9);
        assert_eq!(ledger.snapshot()["calls"], 2);
        assert_eq!(
            calls.load(Ordering::SeqCst),
            2,
            "recovery dispatches nothing"
        );
        run(env, &d, &ledger, &calls, |_| Err(reported(false))).unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 4);
        assert!((ledger.spent() - 0.062).abs() < 1e-9);
        drop(ledger);
        write_report(&d, "x").unwrap();
        let recs: Value =
            serde_json::from_slice(&std::fs::read(d.join("recommendations.json")).unwrap())
                .unwrap();
        assert!(
            recs["withheld"].is_string(),
            "two paid calls are unreported"
        );
        assert_eq!(recs["entries"], json!([]));
    });
}

#[test]
fn a_reservation_left_before_dispatch_is_not_assumed_free() {
    let d = dir("before");
    drop(open(&d).unwrap().reserve().unwrap());
    assert!(refused(&d).contains("r1"));
    reconcile(&d, &charges(&[("r1", 0.0)])).unwrap();
    let l = open(&d).unwrap();
    assert_eq!((l.spent(), &l.snapshot()["calls"]), (0.0, &json!(1)));
}

#[test]
fn a_failed_settlement_stops_dispatch_and_keeps_the_reported_cost() {
    with_env(&dir("settle-work"), |env| {
        let d = dir("settle");
        let calls = Arc::new(AtomicUsize::new(0));
        let ledger = open(&d).unwrap();
        let block = d.join("ledger.json.tmp");
        let b = block.clone();
        let why = run(env, &d, &ledger, &calls, move |_| {
            std::fs::create_dir(&b).unwrap();
            Err(reported(false))
        })
        .unwrap_err();
        assert!(why.contains("r1") && why.contains("USD 0.004"), "{why}");
        assert_eq!(calls.load(Ordering::SeqCst), 1, "no second attempt");
        assert!(ledger.reserve().is_err());
        drop(ledger);

        // Nothing can be reserved, so nothing is sent, while saving fails.
        assert!(refused(&d).contains("r1"));
        assert!(reconcile(&d, &charges(&[("r1", 0.004)])).is_err());
        std::fs::remove_dir(&block).unwrap();
        reconcile(&d, &charges(&[("r1", 0.004)])).unwrap();
        let ledger = open(&d).unwrap();
        std::fs::create_dir(&block).unwrap();
        assert!(run(env, &d, &ledger, &calls, |_| Err(reported(false))).is_err());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!((ledger.spent() - 0.004).abs() < 1e-9);
    });
}

#[test]
fn an_interrupted_append_is_completed_from_the_ledger() {
    with_env(&dir("append-work"), |env| {
        let d = dir("append");
        let calls = Arc::new(AtomicUsize::new(0));
        let ledger = open(&d).unwrap();
        let log = d.join("trials.jsonl");
        let l = log.clone();
        let why = run(env, &d, &ledger, &calls, move |n| {
            if n == 2 {
                std::fs::remove_file(&l).unwrap();
                std::fs::create_dir(&l).unwrap();
            }
            Err(reported(false))
        })
        .unwrap_err();
        assert!(why.contains("trials.jsonl"), "{why}");
        drop(ledger);
        std::fs::remove_dir(&log).unwrap();

        let saved = disk(&d)["append"]["line"].as_str().unwrap().to_string();
        let full = format!("{saved}\n");
        for (tag, found) in [
            ("none", ""),
            ("torn", &full[..full.len() / 2]),
            ("done", &full[..]),
        ] {
            let c = dir(tag);
            std::fs::copy(d.join("ledger.json"), c.join("ledger.json")).unwrap();
            std::fs::write(c.join("trials.jsonl"), found).unwrap();
            assert!(refused(&c).contains("pending append: true"));
            reconcile(&c, &charges(&[])).unwrap();
            let text = std::fs::read_to_string(c.join("trials.jsonl")).unwrap();
            assert_eq!(text, full, "{tag}");
            let l = open(&c).unwrap();
            assert!((l.spent() - 0.008).abs() < 1e-9);
            assert_eq!(l.snapshot()["unreported_runs"], json!([]));
        }
        std::fs::write(&log, "other\n").unwrap();
        assert!(reconcile(&d, &charges(&[])).is_err());
        assert_eq!(std::fs::read_to_string(&log).unwrap(), "other\n");
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    });
}

#[test]
fn damaged_stale_or_missing_state_is_refused_and_left_alone() {
    with_env(&dir("damage-work"), |env| {
        let d = dir("damage");
        let calls = Arc::new(AtomicUsize::new(0));
        let once = || {
            let l = open(&d).unwrap();
            run(env, &d, &l, &calls, |_| Err(reported(false))).unwrap();
        };
        once();
        let (lp, tp) = (d.join("ledger.json"), d.join("trials.jsonl"));
        let stale = std::fs::read_to_string(&lp).unwrap();
        once();
        let ledger = std::fs::read_to_string(&lp).unwrap();
        let trials = std::fs::read_to_string(&tp).unwrap();
        assert_eq!(trials.lines().count(), 2);

        let middle = trials.replacen('\n', "\nnot json\n", 1);
        let edited = ledger.replace("\"calls\":4", "\"calls\":3");
        assert_ne!(edited, ledger);
        let first = trials.split_inclusive('\n').next();
        let cases: [(&str, Option<&str>, Option<&str>); 9] = [
            ("middle", Some(&ledger), Some(&middle)),
            ("torn", Some(&ledger), Some(trials.trim_end())),
            ("old trials", Some(&ledger), first),
            ("no trials", Some(&ledger), None),
            ("no ledger", None, Some(&trials)),
            ("old ledger", Some(&stale), Some(&trials)),
            ("edited", Some(&edited), Some(&trials)),
            ("empty", Some(""), Some(&trials)),
            ("no schema", Some("{\"spent_usd\":0}"), Some(&trials)),
        ];
        for (tag, l, t) in cases {
            for (path, text) in [(&lp, l), (&tp, t)] {
                match text {
                    Some(x) => std::fs::write(path, x).unwrap(),
                    None => std::fs::remove_file(path).unwrap(),
                }
            }
            refused(&d);
            assert!(write_report(&d, "x").is_err(), "{tag}");
            assert!(reconcile(&d, &charges(&[])).is_err(), "{tag}");
            assert_eq!(std::fs::read_to_string(&lp).ok().as_deref(), l, "{tag}");
            assert_eq!(std::fs::read_to_string(&tp).ok().as_deref(), t, "{tag}");
        }
        std::fs::write(&tp, &trials).unwrap();
        std::fs::remove_file(&lp).unwrap();
        std::fs::create_dir(&lp).unwrap();
        refused(&d);
        std::fs::remove_dir(&lp).unwrap();

        std::fs::write(&lp, &ledger).unwrap();
        for (id, cap, n) in [
            ("other", 1.0, 100),
            ("campaign", 2.0, 100),
            ("campaign", 1.0, 101),
        ] {
            assert!(SpendLedger::open(&d, id, cap, n, 0.02).is_err());
        }
        let orphan = dir("orphaned-report");
        std::fs::write(orphan.join("qualification.json"), "{}").unwrap();
        assert!(refused(&orphan).contains("missing"));
        assert!(!orphan.join("ledger.json").exists());

        // A leftover temporary file was never authoritative.
        std::fs::write(d.join("ledger.json.tmp"), "{").unwrap();
        std::fs::write(d.join("qualification.json"), "{}").unwrap();
        assert!((open(&d).unwrap().spent() - 0.016).abs() < 1e-9);
        assert!(!d.join("qualification.json").exists(), "stale conclusion");
        assert_eq!(calls.load(Ordering::SeqCst), 4);
    });
}

#[test]
fn reports_own_the_directory_and_use_only_the_verified_bytes() {
    with_env(&dir("evidence-work"), |env| {
        let d = dir("evidence");
        let calls = Arc::new(AtomicUsize::new(0));
        let ledger = open(&d).unwrap();
        run(env, &d, &ledger, &calls, |_| Err(reported(false))).unwrap();
        let tp = d.join("trials.jsonl");
        let trials = std::fs::read_to_string(&tp).unwrap();
        // Same length and record count, different content.
        let swapped = trials.replacen("\"native\"", "\"nativf\"", 1);
        assert_ne!(swapped, trials);
        let want: Vec<Value> = trials
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        let pins = Pins {
            model: String::new(),
            tools: String::new(),
            taskset: String::new(),
        };
        let blocked = || {
            let why = qualify_dir(&d, &pins).unwrap_err();
            assert!(why.contains("another process"), "{why}");
            assert!(write_report(&d, "x").is_err());
            for name in ["qualification.json", "summary.json", "recommendations.json"] {
                assert!(!d.join(name).exists(), "{name}");
            }
        };

        // An active campaign blocks outside reports but can make its own.
        blocked();
        let own = ledger.evidence().unwrap();
        std::fs::write(&tp, &swapped).unwrap();
        assert_eq!(own.rows(TRIAL_SCHEMA).unwrap(), want);
        drop(own);
        assert!(ledger.evidence().is_err(), "replaced log");
        drop(ledger);
        assert!(evidence(&d).is_err() && write_report(&d, "x").is_err());

        // A report blocks campaigns and other reports until it is finished.
        std::fs::write(&tp, &trials).unwrap();
        let held = evidence(&d).unwrap();
        assert!(refused(&d).contains("another process"));
        blocked();
        std::fs::write(&tp, &swapped).unwrap();
        assert_eq!(held.rows(TRIAL_SCHEMA).unwrap(), want);
        drop(held);
        std::fs::write(&tp, &trials).unwrap();
        write_report(&d, "x").unwrap();
        assert!(d.join("recommendations.json").exists());
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    });
}

#[test]
fn charges_above_the_estimate_count_in_full_and_invalid_costs_stop() {
    let d = dir("over");
    let l = open(&d).unwrap();
    let r = l.reserve().unwrap();
    l.settle(r, Some(1.5)).unwrap();
    assert!(l.reserve().is_err() && l.fault().is_none(), "a cap refusal");
    drop(l);
    let l = open(&d).unwrap();
    assert_eq!(l.spent(), 1.5);
    assert!(l.reserve().is_err());

    let d = dir("invalid");
    let l = open(&d).unwrap();
    let r = l.reserve().unwrap();
    assert!(l.settle(r, Some(-0.01)).is_err());
    assert!(l.fault().is_some());
    drop(l);
    assert!(refused(&d).contains("r1"));
}
