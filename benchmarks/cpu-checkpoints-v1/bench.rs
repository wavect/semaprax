//! Compare the actual checkpoint dispatcher with the same pure serial tree.
//! Separately time cooperative drainage with two callbacks already running.
use semaprax::structured_tasks::search::{Budget, Cancellation, Config, Failure, Search};
use std::hint::black_box;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    mpsc, Mutex,
};
use std::time::{Duration, Instant};

#[path = "../../src/structured_tasks/search/engine.rs"]
mod engine;

#[inline(never)]
fn work(seed: i64, rounds: i64) -> i64 {
    let mut value = seed;
    for n in (1..=rounds).rev() {
        value = (value * 31 + n * seed) % 1009;
    }
    value
}

fn combine(left: i64, right: i64) -> i64 {
    (left * 31 + right) % 1009
}
fn serial(depth: usize, seed: i64) -> i64 {
    if depth == 0 {
        return work(seed, 120);
    }
    combine(serial(depth - 1, seed * 2), serial(depth - 1, seed * 2 + 1))
}

fn overhead() {
    let token = Cancellation::new();
    let expected = serial(7, 1);
    let measure = |checked: bool| {
        let start = Instant::now();
        for _ in 0..50 {
            let result = if checked {
                engine::run(
                    black_box(7),
                    510,
                    1,
                    &token,
                    |seed| Ok(work(seed, 120)),
                    |a, b| Ok(combine(a, b)),
                )
                .unwrap()
            } else {
                serial(black_box(7), 1)
            };
            assert_eq!(black_box(result), expected);
        }
        start.elapsed().as_nanos() / 50
    };
    for i in 0..11 {
        let first = measure(i % 2 == 0);
        let second = measure(i % 2 != 0);
        let (control, checked) = if i % 2 == 0 {
            (second, first)
        } else {
            (first, second)
        };
        println!("cost {control} {checked}");
    }
}

fn drain() {
    let token = Cancellation::new();
    let started = Mutex::new(None);
    let (ready, wait) = mpsc::channel();
    let wait = Mutex::new(wait);
    let (resume, stalled) = mpsc::channel();
    let stalled = Mutex::new(stalled);
    let calls = AtomicUsize::new(0);
    let result = engine::run(
        3,
        30,
        2,
        &token,
        |seed| {
            calls.fetch_add(1, Ordering::Relaxed);
            match seed {
                8 => {
                    ready.send(()).unwrap();
                    stalled
                        .lock()
                        .unwrap()
                        .recv_timeout(Duration::from_secs(3))
                        .unwrap();
                    Ok(black_box(work(8, black_box(100_000))))
                }
                12 => {
                    wait.lock()
                        .unwrap()
                        .recv_timeout(Duration::from_secs(3))
                        .unwrap();
                    let start = Instant::now();
                    token.cancel();
                    *started.lock().unwrap() = Some(start);
                    resume.send(()).unwrap();
                    Ok(0)
                }
                _ => panic!("started after cancellation"),
            }
        },
        |_, _| panic!("combined after cancellation"),
    );
    let stopped = Instant::now();
    assert_eq!(result, Err(engine::Stop::External(4)));
    assert_eq!(calls.load(Ordering::Relaxed), 2);
    let start = started.lock().unwrap().take().unwrap();
    println!(
        "drain {} 100000 2",
        stopped.duration_since(start).as_nanos()
    );
}

fn project(args: &[String]) {
    use std::io::Read;
    assert_eq!(args.len(), 7);
    let [workers, steps, depth, points, seed, cap, forced]: [usize; 7] = args
        .iter()
        .map(|arg| arg.parse().unwrap())
        .collect::<Vec<_>>()
        .try_into()
        .unwrap();
    let mut source = String::new();
    std::io::stdin().read_to_string(&mut source).unwrap();
    let search = Search::prepare(&source).unwrap();
    let mut budget = Budget {
        depth,
        points,
        child: (seed != 0).then_some((seed, cap)),
    };
    if forced != 0 {
        assert!(forced - 1 < budget.effective().unwrap().0);
        budget.points = forced - 1;
    }
    let config = Config {
        workers,
        max_steps: steps,
        budget,
    };
    let receipt = search.run(config, &Cancellation::new()).unwrap();
    let projected = search.replay(&receipt).unwrap();
    println!("{}", receipt.decision());
    print!("{projected}");
}

fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|mode| mode == "--project") {
        return project(&args[1..]);
    }
    let search = Search::prepare(include_str!("callbacks.spx")).unwrap();
    for (points, child) in [(30, None), (29, None), (30, Some((2, 3)))] {
        let config = Config {
            workers: 4,
            max_steps: 1_000_000,
            budget: Budget {
                depth: 3,
                points,
                child,
            },
        };
        let receipt = search.run(config, &Cancellation::new()).unwrap();
        let _source = search.replay(&receipt).unwrap();
        println!("decision {}", receipt.decision());
    }
    overhead();
    for _ in 0..11 {
        drain();
    }
}
