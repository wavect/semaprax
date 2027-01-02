//! Failed preparation must settle every capture without entering a task body.
use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;

struct DropCount(Arc<AtomicUsize>);

impl Drop for DropCount {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

/// The watchdog keeps a broken startup gate from hanging the test process.
/// Successful runs join the driver and therefore leave no work behind.
fn startup_failure(denied: usize, panic_hook: bool) {
    let (send, receive) = mpsc::sync_channel(1);
    let driver = std::thread::spawn(move || {
        let bodies = Arc::new(AtomicUsize::new(0));
        let dropped_a = Arc::new(AtomicUsize::new(0));
        let dropped_c = Arc::new(AtomicUsize::new(0));
        let settlements = Arc::new(AtomicUsize::new(0));
        let output = HttpsTaskOutput::default();
        let transports = Arc::new(AtomicUsize::new(0));
        let mut attempted = Vec::new();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            std::thread::scope(|scope| {
                let mut tasks = TaskScope {
                    scope,
                    cancellation: CancellationToken(Arc::new(AtomicBool::new(false))),
                    identities: BTreeSet::new(),
                    pending: Vec::new(),
                };
                // Registration is intentionally reversed; ordinals must follow
                // stable identity order, not insertion order.
                let capture = DropCount(Arc::clone(&dropped_c));
                let count = Arc::clone(&bodies);
                tasks
                    .spawn("c", move |_| {
                        let _capture = capture;
                        count.fetch_add(1, Ordering::SeqCst);
                        Ok(())
                    })
                    .unwrap();
                let mut provider = https_provider(Ok(vec![1]), Arc::clone(&settlements));
                provider.transports = Arc::clone(&transports);
                tasks
                    .spawn_https_get(
                        "b",
                        provider,
                        "https://example.test/",
                        16,
                        Duration::from_secs(1),
                        &output,
                    )
                    .unwrap();
                let capture = DropCount(Arc::clone(&dropped_a));
                let count = Arc::clone(&bodies);
                tasks
                    .spawn("a", move |_| {
                        let _capture = capture;
                        count.fetch_add(1, Ordering::SeqCst);
                        Ok(())
                    })
                    .unwrap();
                tasks.finish_with(|ordinal| {
                    attempted.push(ordinal);
                    if ordinal == denied && panic_hook {
                        panic!("startup hook panic");
                    }
                    ordinal != denied
                })
            })
        }));
        assert_eq!(transports.load(Ordering::SeqCst), 0);
        send.send((
            result,
            attempted,
            bodies.load(Ordering::SeqCst),
            dropped_a.load(Ordering::SeqCst),
            dropped_c.load(Ordering::SeqCst),
            settlements.load(Ordering::SeqCst),
            output.take().unwrap(),
        ))
        .unwrap();
    });
    let (result, attempted, bodies, dropped_a, dropped_c, settlements, output) = receive
        .recv_timeout(Duration::from_secs(5))
        .expect("startup failure did not drain its started tasks");
    driver.join().unwrap();
    if panic_hook {
        assert!(result.is_err(), "startup hook panic was lost");
    } else {
        let id = ["a", "b", "c"][denied];
        assert_eq!(result.unwrap(), Err(TaskRuntimeError::Start(id.into())));
    }
    assert_eq!(attempted, (0..=denied).collect::<Vec<_>>());
    assert_eq!(bodies, 0, "a task body ran before all starts succeeded");
    assert_eq!((dropped_a, dropped_c, settlements), (1, 1, 1));
    assert_eq!(output, None);
}

#[test]
fn denied_first_and_partial_starts_settle_all_captures() {
    // The HTTPS provider is respectively unattempted, refused and started but
    // parked. All three cases must settle it exactly once without transport.
    for denied in 0..3 {
        startup_failure(denied, false);
    }
}

#[test]
fn panicking_start_hook_releases_and_drains_parked_tasks() {
    startup_failure(2, true);
}
