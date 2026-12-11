//! Process-bound writer ownership for the generation-backed job store.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use semaprax::durable_jobs::{
    AttemptOutcome, EnqueueOutcome, EnqueueRequest, GenerationJobStore, JobId, JobState, JobStore,
    JobStoreError, LeaseToken, RetryPolicy,
};

#[path = "../support/temp_dir.rs"]
mod temp_dir;
use temp_dir::TempDir;
#[path = "../support/ready_child.rs"]
mod ready_child;
use ready_child::{signal_ready_and_wait, ReadyChild};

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
            signal_ready_and_wait(&ready, b"stage-created");
        }
        "busy" => {
            signal_ready_and_wait(&ready, b"ready-to-probe");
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
            signal_ready_and_wait(&ready, b"ready");
        }
        other => panic!("unexpected child mode {other}"),
    }
}

fn spawn_child(root: &Path, mode: &str) -> ReadyChild {
    let ready = root.join(format!("{mode}-ready"));
    ReadyChild::spawn(
        Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "durable_job_writer::writer_lock_child",
                "--nocapture",
            ])
            .env(CHILD, mode)
            .env(ROOT, root)
            .env(READY, &ready),
        &ready,
        CHILD_TIMEOUT,
    )
    .unwrap()
}

#[test]
fn child_process_writer_is_exclusive_and_releases_on_exit() {
    let root = TempDir::new("durable-job-lock");
    let writer = spawn_child(&root, "writer");
    assert!(spawn_child(&root, "busy")
        .finish(CHILD_TIMEOUT)
        .unwrap()
        .success());
    assert!(writer.finish(CHILD_TIMEOUT).unwrap().success());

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
        let status = spawn_child(&root, stage).terminate().unwrap();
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
