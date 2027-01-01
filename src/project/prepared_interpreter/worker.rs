use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::Arc;
use std::thread::JoinHandle;

use crate::diagnostic::Diagnostic;
use crate::interpreter::{self, PreparedCancellation, PreparedResolvedEvaluation};

use super::super::{ProjectExecutionRole, ProjectRevision, ProjectSnapshot};
use super::model::{
    prepare_error, request_error, worker_error, PreparedProjectExecution,
    PreparedProjectExecutionOptions, PreparedProjectInterpreterOptions,
    ProjectExecutionCancellation,
};
use super::origin::{prepare_closures, FunctionOrigin, PreparedClosures};

mod replacement;
mod untraced;

pub use untraced::UntracedPreparedProjectExecution;
#[cfg(test)]
mod tests;

#[cfg(test)]
pub(crate) use replacement::TestHook as PreparedReplacementTestHook;
use replacement::{ReplacementRequest, WorkerState};

pub(super) const MAX_PREPARED_PROJECT_INTERPRETER_WORKERS: usize = 8;
pub(super) static ACTIVE_PREPARED_PROJECT_INTERPRETER_WORKERS: AtomicUsize = AtomicUsize::new(0);

struct ExecutionRequest {
    role: ProjectExecutionRole,
    options: PreparedProjectExecutionOptions,
    cancellation: Arc<AtomicBool>,
    reply: mpsc::SyncSender<Result<PreparedProjectExecution, Vec<Diagnostic>>>,
    #[cfg(test)]
    hook: Option<ExecutionTestHook>,
}

enum WorkerMessage {
    Execute(ExecutionRequest),
    ExecuteUntraced(untraced::Request),
    Replace(ReplacementRequest),
    Shutdown,
}

/// One non-cloneable, sequential prepared evaluator over an immutable Project
/// revision. Creating it owns exactly one local worker thread.
pub struct PreparedProjectInterpreter {
    sender: SyncSender<WorkerMessage>,
    worker: Option<JoinHandle<()>>,
    ceilings: PreparedProjectInterpreterOptions,
    executing: AtomicBool,
    _worker_permit: PreparedWorkerPermit,
    #[cfg(test)]
    replacement_hook: std::sync::Mutex<Option<replacement::TestHook>>,
    #[cfg(test)]
    execution_hook: std::sync::Mutex<Option<ExecutionTestHook>>,
}

impl PreparedProjectInterpreter {
    #[cfg(test)]
    pub(crate) fn set_execution_for_test(&self, active: bool) {
        self.executing.store(active, Ordering::Release);
    }

    #[cfg(test)]
    pub(crate) fn install_replacement_hook(&self, hook: PreparedReplacementTestHook) {
        *self
            .replacement_hook
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(hook);
    }

    #[cfg(test)]
    pub(crate) fn install_execution_hook(&self, hook: ExecutionTestHook) {
        *self
            .execution_hook
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(hook);
    }

    /// Opaque identity of the one retained worker thread. Local development
    /// coordinators use it only to observe worker continuity.
    pub fn worker_id(&self) -> std::thread::ThreadId {
        self.worker
            .as_ref()
            .expect("prepared interpreter retains its worker handle")
            .thread()
            .id()
    }

    /// Replace the retained subject on this worker after exact stale-base
    /// comparison and complete candidate preparation. Ordinary admission
    /// rejection preserves the old state; a terminal worker error does not
    /// promise rollback of a possibly committed handoff.
    pub fn replace_revision(
        &self,
        expected_project_revision: &str,
        revision: Arc<ProjectRevision>,
    ) -> Result<(), Vec<Diagnostic>> {
        let _admission = ExecutionAdmission::acquire(&self.executing)?;
        replacement::validate_expected_revision(expected_project_revision)?;
        let (reply, response) = mpsc::sync_channel(0);
        let request = ReplacementRequest {
            expected: expected_project_revision.to_owned(),
            revision,
            reply,
            #[cfg(test)]
            hook: self
                .replacement_hook
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .take(),
        };
        self.sender
            .send(WorkerMessage::Replace(request))
            .map_err(|_| vec![worker_error("prepared interpreter worker is closed")])?;
        response.recv().map_err(|_| {
            vec![worker_error(
                "prepared interpreter worker terminated without a replacement response",
            )]
        })?
    }

    pub fn execute(
        &self,
        role: ProjectExecutionRole,
        options: &PreparedProjectExecutionOptions,
        cancellation: &ProjectExecutionCancellation,
    ) -> Result<PreparedProjectExecution, Vec<Diagnostic>> {
        #[cfg(feature = "unstable-workflow-profiling")]
        let _workflow_span =
            crate::workflow_profile::span(crate::workflow_profile::Stage::PreparedExecution);
        let _admission = ExecutionAdmission::acquire(&self.executing)?;
        PreparedProjectExecutionOptions::new(
            options.max_steps,
            options.max_trace_bytes,
            options.max_trace_events,
        )
        .map_err(|diagnostic| vec![diagnostic])?;
        if options.max_trace_bytes > self.ceilings.max_trace_bytes
            || options.max_trace_events > self.ceilings.max_trace_events
        {
            return Err(vec![request_error(
                "prepared execution exceeds its worker's trace ceilings".to_owned(),
            )]);
        }
        let (reply, response) = mpsc::sync_channel(0);
        self.sender
            .send(WorkerMessage::Execute(ExecutionRequest {
                role,
                options: *options,
                cancellation: Arc::clone(&cancellation.cancelled),
                reply,
                #[cfg(test)]
                hook: self
                    .execution_hook
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .take(),
            }))
            .map_err(|_| vec![worker_error("prepared interpreter worker is closed")])?;
        response.recv().map_err(|_| {
            vec![worker_error(
                "prepared interpreter worker terminated without a response",
            )]
        })?
    }
    pub fn execute_entry(
        &self,
        options: &PreparedProjectExecutionOptions,
        cancellation: &ProjectExecutionCancellation,
    ) -> Result<PreparedProjectExecution, Vec<Diagnostic>> {
        self.execute(ProjectExecutionRole::Entry, options, cancellation)
    }
    pub fn execute_test(
        &self,
        options: &PreparedProjectExecutionOptions,
        cancellation: &ProjectExecutionCancellation,
    ) -> Result<PreparedProjectExecution, Vec<Diagnostic>> {
        self.execute(ProjectExecutionRole::Test, options, cancellation)
    }
}

impl Drop for PreparedProjectInterpreter {
    fn drop(&mut self) {
        let _ = self.sender.send(WorkerMessage::Shutdown);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[derive(Debug)]
pub(crate) struct ExecutionAdmission<'a> {
    executing: &'a AtomicBool,
}
impl<'a> ExecutionAdmission<'a> {
    pub(crate) fn acquire(executing: &'a AtomicBool) -> Result<Self, Vec<Diagnostic>> {
        executing
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| {
                vec![worker_error(
                    "prepared interpreter already has one outstanding execution",
                )]
            })?;
        Ok(Self { executing })
    }
}
impl Drop for ExecutionAdmission<'_> {
    fn drop(&mut self) {
        self.executing.store(false, Ordering::Release);
    }
}

#[derive(Debug)]
pub(super) struct PreparedWorkerPermit {
    active: &'static AtomicUsize,
}
impl PreparedWorkerPermit {
    pub(super) fn acquire(
        active: &'static AtomicUsize,
        limit: usize,
    ) -> Result<Self, Vec<Diagnostic>> {
        let mut observed = active.load(Ordering::Acquire);
        loop {
            if observed >= limit {
                return Err(vec![prepare_error(&format!(
                    "process-wide prepared interpreter worker bound of {limit} exceeded"
                ))]);
            }
            match active.compare_exchange_weak(
                observed,
                observed + 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return Ok(Self { active }),
                Err(current) => observed = current,
            }
        }
    }
}
impl Drop for PreparedWorkerPermit {
    fn drop(&mut self) {
        let previous = self.active.fetch_sub(1, Ordering::AcqRel);
        debug_assert!(previous != 0, "prepared worker accounting underflowed");
    }
}

pub fn prepare_project_interpreter(
    revision: Arc<ProjectRevision>,
    options: PreparedProjectInterpreterOptions,
) -> Result<PreparedProjectInterpreter, Vec<Diagnostic>> {
    #[cfg(feature = "unstable-workflow-profiling")]
    let _workflow_span =
        crate::workflow_profile::span(crate::workflow_profile::Stage::InterpreterPreparation);
    PreparedProjectInterpreterOptions::new(options.max_trace_bytes, options.max_trace_events)
        .map_err(|diagnostic| vec![diagnostic])?;
    let worker_permit = PreparedWorkerPermit::acquire(
        &ACTIVE_PREPARED_PROJECT_INTERPRETER_WORKERS,
        MAX_PREPARED_PROJECT_INTERPRETER_WORKERS,
    )?;
    let closures = prepare_closures(&revision)?;
    let (sender, receiver) = mpsc::sync_channel(0);
    let worker_revision = Arc::clone(&revision);
    let worker = std::thread::Builder::new()
        .name("semaprax-project-prepared".to_owned())
        .stack_size(interpreter::evaluation_stack_bytes())
        .spawn(move || worker_loop(worker_revision, closures, receiver))
        .map_err(|error| {
            vec![worker_error(&format!(
                "cannot start prepared interpreter worker: {error}"
            ))]
        })?;
    Ok(PreparedProjectInterpreter {
        sender,
        worker: Some(worker),
        ceilings: options,
        executing: AtomicBool::new(false),
        _worker_permit: worker_permit,
        #[cfg(test)]
        replacement_hook: std::sync::Mutex::new(None),
        #[cfg(test)]
        execution_hook: std::sync::Mutex::new(None),
    })
}

fn worker_loop(
    revision: Arc<ProjectRevision>,
    closures: PreparedClosures,
    receiver: Receiver<WorkerMessage>,
) {
    let mut state = WorkerState { revision, closures };
    while let Ok(message) = receiver.recv() {
        let request = match message {
            WorkerMessage::Execute(request) => request,
            WorkerMessage::ExecuteUntraced(request) => {
                if !untraced::process(&state, request) {
                    break;
                }
                continue;
            }
            WorkerMessage::Replace(request) => {
                if !replacement::process(&mut state, request) {
                    break;
                }
                continue;
            }
            WorkerMessage::Shutdown => break,
        };
        #[cfg(test)]
        if let Some(hook) = &request.hook {
            hook.before_execute();
        }
        let evaluated = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            execute_request(&state.revision, &state.closures, &request)
        }));
        match evaluated {
            Ok(result) => {
                if request.reply.send(result).is_err() {
                    continue;
                }
            }
            Err(_) => {
                let _ = request.reply.send(Err(vec![worker_error(
                    "prepared interpreter worker panicked and is now terminal",
                )]));
                break;
            }
        }
    }
}

#[cfg(test)]
pub(crate) enum ExecutionTestHook {
    Pause {
        entered: mpsc::SyncSender<std::thread::ThreadId>,
        resume: mpsc::Receiver<()>,
    },
}

#[cfg(test)]
impl ExecutionTestHook {
    fn before_execute(&self) {
        match self {
            Self::Pause { entered, resume } => {
                entered.send(std::thread::current().id()).unwrap();
                resume.recv().unwrap();
            }
        }
    }
}

fn execute_request(
    revision: &ProjectRevision,
    closures: &PreparedClosures,
    request: &ExecutionRequest,
) -> Result<PreparedProjectExecution, Vec<Diagnostic>> {
    let (program, prepared) = match request.role {
        ProjectExecutionRole::Entry => (revision.entry_program(), &closures.entry),
        ProjectExecutionRole::Test => (revision.test_program(), &closures.test),
    };
    let evaluated = interpreter::evaluate_prepared_resolved_zero_arg_i64(
        program,
        prepared,
        request.options.max_steps,
        request.options.max_trace_events,
        PreparedCancellation::Atomic(&request.cancellation),
    )?;
    finish_execution(
        revision,
        request.role,
        request.options,
        evaluated,
        &closures.origins,
    )
}

fn finish_execution(
    revision: &ProjectRevision,
    role: ProjectExecutionRole,
    options: PreparedProjectExecutionOptions,
    evaluated: PreparedResolvedEvaluation,
    origins: &std::collections::BTreeMap<String, FunctionOrigin>,
) -> Result<PreparedProjectExecution, Vec<Diagnostic>> {
    let (outcome, trace) = super::trace::render(revision, role, options, evaluated, origins)?;
    // call_frame clears the thread-local denial at depth zero. Consume this
    // request's denial here on the same worker, before a replacement can
    // switch revisions. Never infer a callee from the bounded trace.
    let depth_site = match outcome {
        super::ProjectPreparedExecutionOutcome::CallDepthExceeded => {
            crate::project::execution::cases::depth_site(revision)
        }
        _ => None,
    };
    Ok(PreparedProjectExecution {
        depth_site,
        role,
        steps_used: trace.steps_used(),
        max_steps: options.max_steps,
        outcome,
        trace,
    })
}

impl ProjectRevision {
    pub fn prepare_interpreter(
        self: &Arc<Self>,
        options: PreparedProjectInterpreterOptions,
    ) -> Result<PreparedProjectInterpreter, Vec<Diagnostic>> {
        prepare_project_interpreter(Arc::clone(self), options)
    }
}
impl ProjectSnapshot {
    pub fn prepare_interpreter(
        &self,
        options: PreparedProjectInterpreterOptions,
    ) -> Result<PreparedProjectInterpreter, Vec<Diagnostic>> {
        prepare_project_interpreter(self.retain_revision(), options)
    }
}
