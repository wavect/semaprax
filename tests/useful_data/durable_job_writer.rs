//! Process-bound writer ownership for the generation-backed job store.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use semaprax::durable_jobs::{
    AttemptOutcome, EnqueueOutcome, EnqueueRequest, GenerationJobStore, JobId, JobState, JobStore,
    JobStoreError, LeaseToken, RetryPolicy,
};

#[path = "../support/temp_dir.rs"]
mod temp_dir;
use temp_dir::TempDir;

const CHILD: &str = "SEMAPRAX_DURABLE_JOB_LOCK_CHILD";
const ROOT: &str = "SEMAPRAX_DURABLE_JOB_LOCK_ROOT";
const READY: &str = "SEMAPRAX_DURABLE_JOB_LOCK_READY";
const CHILD_TIMEOUT: Duration = Duration::from_secs(5);

fn request(key: &[u8]) -> EnqueueRequest {
    EnqueueRequest {
        idempotency_key: key.to_vec(),
        payload: key.to_vec(),
        retry_policy: RetryPolicy::new(3, 1, 8),
        now_tick: 0,
    }
}

fn wait_for_parent() {
    // EOF is owned by the parent rather than a timer in the lock holder.
    assert_eq!(std::io::stdin().read(&mut [0]).unwrap(), 0);
}

#[test]
fn writer_lock_child() {
    let Some(mode) = std::env::var_os(CHILD) else {
        return;
    };
    let root = PathBuf::from(std::env::var_os(ROOT).unwrap());
    let ready = PathBuf::from(std::env::var_os(READY).unwrap());
    match mode.to_str().unwrap() {
        "generation" | "active" => {
            let stage = if mode == "generation" {
                root.join("generations/.stage-generation-0")
            } else {
                root.join(".stage-active-1")
            };
            std::fs::create_dir_all(stage.parent().unwrap()).unwrap();
            std::fs::write(stage, b"crash-left-uncommitted-stage").unwrap();
            std::fs::write(ready, b"stage-created").unwrap();
            wait_for_parent();
        }
        "busy" => {
            std::fs::write(ready, b"ready-to-probe").unwrap();
            wait_for_parent();
            assert!(matches!(
                GenerationJobStore::open(&root),
                Err(JobStoreError::WriterBusy)
            ));
        }
        "writer" => {
            let mut store = GenerationJobStore::open(&root).unwrap();
            assert!(matches!(
                store.enqueue_with_side_record(
                    request(b"child-job"),
                    b"child-side".to_vec(),
                    b"present".to_vec(),
                ),
                Ok(EnqueueOutcome::Created(JobId(1)))
            ));
            assert_eq!(store.claim(7, 0, 10).unwrap().0, JobId(1));
            std::fs::write(ready, b"ready").unwrap();
            wait_for_parent();
        }
        other => panic!("unexpected child mode {other}"),
    }
}

struct TestChild(Child);

impl TestChild {
    fn spawn(root: &Path, mode: &str) -> Self {
        let ready = root.join(format!("{mode}-ready"));
        let mut child = Self(
            Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "durable_job_writer::writer_lock_child",
                    "--nocapture",
                ])
                .env(CHILD, mode)
                .env(ROOT, root)
                .env(READY, &ready)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .spawn()
                .unwrap(),
        );
        let deadline = Instant::now() + CHILD_TIMEOUT;
        while !ready.is_file() {
            if let Some(status) = child.0.try_wait().unwrap() {
                panic!("{mode} child exited before becoming ready: {status}");
            }
            assert!(
                Instant::now() < deadline,
                "{mode} child did not become ready"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        child
    }

    fn finish(mut self) -> ExitStatus {
        drop(self.0.stdin.take());
        let deadline = Instant::now() + CHILD_TIMEOUT;
        loop {
            if let Some(status) = self.0.try_wait().unwrap() {
                return status;
            }
            assert!(
                Instant::now() < deadline,
                "child did not exit after stdin EOF"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn terminate(mut self) -> ExitStatus {
        self.0.kill().unwrap();
        self.0.wait().unwrap()
    }
}

impl Drop for TestChild {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

#[test]
fn child_process_writer_is_exclusive_and_releases_on_exit() {
    let root = TempDir::new("durable-job-lock");
    let writer = TestChild::spawn(&root, "writer");
    assert!(TestChild::spawn(&root, "busy").finish().success());
    assert!(writer.finish().success());

    let mut reopened = GenerationJobStore::open(&root).unwrap();
    assert_eq!(
        reopened.side_record(b"child-side"),
        Some(&b"present".to_vec())
    );
    let token = LeaseToken {
        job_id: JobId(1),
        worker_id: 7,
        generation: 1,
    };
    reopened.begin_execution(token, 0).unwrap();
    assert_eq!(
        reopened
            .complete(token, 0, AttemptOutcome::Success, None)
            .unwrap(),
        JobState::Succeeded
    );
}

#[test]
fn killed_child_stage_recovers_for_generation_and_active_paths() {
    for stage in ["generation", "active"] {
        let root = TempDir::new(&format!("durable-job-crash-{stage}"));
        let status = TestChild::spawn(&root, stage).terminate();
        assert!(!status.success(), "child must be terminated");

        let mut recovered = GenerationJobStore::open(&root).unwrap();
        assert!(matches!(
            recovered.enqueue(request(stage.as_bytes())),
            Ok(EnqueueOutcome::Created(JobId(1)))
        ));
        drop(recovered);
        let reopened = GenerationJobStore::open(&root).unwrap();
        assert_eq!(reopened.get(JobId(1)).unwrap().payload, stage.as_bytes());
    }
}
