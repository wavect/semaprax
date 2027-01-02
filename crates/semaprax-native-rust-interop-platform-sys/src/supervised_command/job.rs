//! The worker is a member of its job from creation, so neither it nor any
//! descendant ever runs outside. The job admits no breakaway and ends with its
//! only handle, which also covers a supervisor that is itself killed.
use super::{command_line, environment_block};
use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, PipeReader, Read as _};
use std::os::windows::ffi::OsStrExt as _;
use std::os::windows::io::{AsHandle as _, AsRawHandle as _, FromRawHandle as _, OwnedHandle};
use std::os::windows::process::ExitStatusExt as _;
use std::process::{Command, ExitStatus};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{
    SetHandleInformation, HANDLE, HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
    WAIT_TIMEOUT,
};
use windows_sys::Win32::System::JobObjects::{
    CreateJobObjectW, JobObjectBasicAccountingInformation, JobObjectExtendedLimitInformation,
    QueryInformationJobObject, SetInformationJobObject, TerminateJobObject,
    JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows_sys::Win32::System::Threading::{
    CreateProcessW, DeleteProcThreadAttributeList, GetExitCodeProcess,
    InitializeProcThreadAttributeList, ResumeThread, UpdateProcThreadAttribute,
    WaitForSingleObject, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT,
    EXTENDED_STARTUPINFO_PRESENT, LPPROC_THREAD_ATTRIBUTE_LIST, PROCESS_INFORMATION,
    PROC_THREAD_ATTRIBUTE_HANDLE_LIST, STARTF_USESTDHANDLES, STARTUPINFOEXW,
};

/// `PROC_THREAD_ATTRIBUTE_JOB_LIST` of `winbase.h`: attribute 13, input only.
/// A host that does not know it fails process creation.
const JOB_LIST: usize = 0x0002_000D;
const TERMINATED: u32 = 126;
const POLL: Duration = Duration::from_millis(1);

/// `settled` states that no process of the command remains and that both of
/// its pipes are closed. It is true as well when no process was created.
#[derive(Debug)]
pub struct SupervisedCommandFailure {
    pub error: io::Error,
    pub settled: bool,
}

struct Worker {
    process: OwnedHandle,
    job: OwnedHandle,
}

/// Run `command` with the caller's stdin until `end`. Its explicit environment
/// is the complete environment. Each output stream may hold `limit` bytes.
///
/// A result needs both streams at their end and the worker's exit before
/// `end`. Every remaining member of the job is then ended, in the success case
/// too, within `shutdown`.
///
/// This internal toolchain primitive must run in a single-threaded supervisor:
/// no other thread may create a process while the inheritable handles exist.
/// Windows process creation and resume are synchronous OS calls and cannot be
/// preempted by this deadline; the worker is created suspended and is not
/// deliberately resumed after the deadline.
#[doc(hidden)]
pub fn run_supervised_command(
    command: &Command,
    end: Instant,
    limit: u64,
    shutdown: Duration,
) -> Result<(ExitStatus, [Vec<u8>; 2]), SupervisedCommandFailure> {
    let mut created = false;
    let (worker, pipes) =
        spawn(command, end, &mut created).map_err(|error| SupervisedCommandFailure {
            error,
            settled: !created,
        })?;
    let closed = Arc::new(AtomicUsize::new(0));
    let result = collect(&worker, pipes, end, limit, &closed);
    let settled = worker.settle(Instant::now() + shutdown, &closed);
    match result {
        Ok(result) if settled => Ok(result),
        Ok(_) => Err(SupervisedCommandFailure {
            error: io::Error::other("command job did not settle"),
            settled,
        }),
        Err(error) => Err(SupervisedCommandFailure { error, settled }),
    }
}

fn expired() -> io::Error {
    io::ErrorKind::TimedOut.into()
}

fn collect(
    worker: &Worker,
    pipes: [PipeReader; 2],
    end: Instant,
    limit: u64,
    closed: &Arc<AtomicUsize>,
) -> io::Result<(ExitStatus, [Vec<u8>; 2])> {
    let (send, receive) = mpsc::sync_channel(2);
    for (index, pipe) in pipes.into_iter().enumerate() {
        let reply = send.clone();
        let reader_closed = Arc::clone(closed);
        if let Err(error) = std::thread::Builder::new().spawn(move || {
            let mut data = Vec::new();
            let read = pipe.take(limit.saturating_add(1)).read_to_end(&mut data);
            reader_closed.fetch_add(1, Ordering::Release);
            let _ = reply.send((index, read, data));
        }) {
            // This closure and the remaining iterator entries drop their pipes.
            closed.fetch_add(2 - index, Ordering::Release);
            return Err(error);
        }
    }
    drop(send);
    let mut streams = [Vec::new(), Vec::new()];
    for _ in 0..2 {
        let left = end
            .checked_duration_since(Instant::now())
            .ok_or_else(expired)?;
        let (index, read, data) = receive.recv_timeout(left).map_err(|error| match error {
            mpsc::RecvTimeoutError::Timeout => expired(),
            mpsc::RecvTimeoutError::Disconnected => io::Error::other("command pipe closed"),
        })?;
        if read? as u64 > limit {
            return Err(io::Error::other("command pipe limit"));
        }
        streams[index] = data;
    }
    while Instant::now() < end {
        if worker.exited()? {
            let mut code = 0;
            // SAFETY: the held process handle is live and `code` is writable.
            if unsafe { GetExitCodeProcess(worker.process.as_raw_handle(), &mut code) } == 0 {
                return Err(io::Error::last_os_error());
            }
            return Ok((ExitStatus::from_raw(code), streams));
        }
        std::thread::sleep(POLL);
    }
    Err(expired())
}

impl Worker {
    fn exited(&self) -> io::Result<bool> {
        // SAFETY: the held process handle is live; a zero wait only observes.
        match unsafe { WaitForSingleObject(self.process.as_raw_handle(), 0) } {
            WAIT_OBJECT_0 => Ok(true),
            WAIT_TIMEOUT => Ok(false),
            _ => Err(io::Error::last_os_error()),
        }
    }

    fn members(&self) -> io::Result<u32> {
        let mut accounting = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        // SAFETY: the job handle is live and the buffer has the class's type
        // and exact size.
        if unsafe {
            QueryInformationJobObject(
                self.job.as_raw_handle(),
                JobObjectBasicAccountingInformation,
                (&mut accounting as *mut JOBOBJECT_BASIC_ACCOUNTING_INFORMATION).cast(),
                std::mem::size_of_val(&accounting) as u32,
                std::ptr::null_mut(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(accounting.ActiveProcesses)
    }

    /// End every member and observe an empty job. The job handle, never a
    /// process ID, is the authority, so no recycled identity can be hit.
    fn settle(&self, stop: Instant, closed: &AtomicUsize) -> bool {
        // SAFETY: the job handle is live and exclusively owned here.
        if unsafe { TerminateJobObject(self.job.as_raw_handle(), TERMINATED) } == 0 {
            return false;
        }
        loop {
            match (self.exited(), self.members()) {
                (Ok(true), Ok(0)) if closed.load(Ordering::Acquire) == 2 => return true,
                (Ok(_), Ok(_)) => {}
                _ => return false,
            }
            if Instant::now() >= stop {
                return false;
            }
            std::thread::sleep(POLL);
        }
    }
}

struct Attributes(LPPROC_THREAD_ATTRIBUTE_LIST);
impl Drop for Attributes {
    fn drop(&mut self) {
        // SAFETY: initialized once; the backing storage outlives this guard.
        unsafe { DeleteProcThreadAttributeList(self.0) };
    }
}

fn wide(value: &OsStr) -> Vec<u16> {
    value.encode_wide().collect()
}

fn inheritable(handle: OwnedHandle) -> io::Result<OwnedHandle> {
    // SAFETY: the handle is live and owned by this call.
    if unsafe {
        SetHandleInformation(
            handle.as_raw_handle(),
            HANDLE_FLAG_INHERIT,
            HANDLE_FLAG_INHERIT,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(handle)
}

/// A private duplicate of the caller's stdin, which this process never reads.
fn standard_input() -> io::Result<OwnedHandle> {
    let stdin = io::stdin();
    let raw = stdin.as_raw_handle();
    if raw.is_null() || raw == INVALID_HANDLE_VALUE {
        return Ok(File::open("NUL")?.into());
    }
    stdin.as_handle().try_clone_to_owned()
}

fn closing_job() -> io::Result<OwnedHandle> {
    // SAFETY: an unnamed job with default security; null is checked below.
    let raw = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
    if raw.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a fresh, exclusively owned and non-inheritable handle.
    let job = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    // SAFETY: the buffer has the information class's type and exact size.
    if unsafe {
        SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            std::mem::size_of_val(&limits) as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(job)
}

fn spawn(
    command: &Command,
    end: Instant,
    created: &mut bool,
) -> io::Result<(Worker, [PipeReader; 2])> {
    let invalid = || io::Error::from(io::ErrorKind::InvalidInput);
    if command.get_current_dir().is_some() {
        return Err(invalid());
    }
    let program = wide(command.get_program());
    let arguments: Vec<_> = command.get_args().map(wide).collect();
    let mut line = command_line(&program, &arguments).ok_or_else(invalid)?;
    let application: Vec<u16> = program.into_iter().chain([0]).collect();
    let rows = command
        .get_envs()
        .filter_map(|(name, value)| Some((wide(name), wide(value?))))
        .collect();
    let environment = environment_block(rows).ok_or_else(invalid)?;

    let job = closing_job()?;
    let stdin = inheritable(standard_input()?)?;
    let (stdout, stdout_writer) = io::pipe()?;
    let (stderr, stderr_writer) = io::pipe()?;
    let stdout_writer = inheritable(stdout_writer.into())?;
    let stderr_writer = inheritable(stderr_writer.into())?;
    let inherited: [HANDLE; 3] = [
        stdin.as_raw_handle(),
        stdout_writer.as_raw_handle(),
        stderr_writer.as_raw_handle(),
    ];
    let jobs: [HANDLE; 1] = [job.as_raw_handle()];

    let mut bytes = 0;
    // SAFETY: the sizing call writes only `bytes` and is expected to fail.
    unsafe { InitializeProcThreadAttributeList(std::ptr::null_mut(), 2, 0, &mut bytes) };
    if bytes == 0 || bytes > 65_536 {
        return Err(io::Error::other("process attribute size"));
    }
    let mut backing = vec![0usize; bytes.div_ceil(std::mem::size_of::<usize>())];
    let list = backing.as_mut_ptr().cast();
    // SAFETY: `backing` is aligned, holds `bytes` and outlives the guard.
    if unsafe { InitializeProcThreadAttributeList(list, 2, 0, &mut bytes) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let attributes = Attributes(list);
    for (attribute, handles) in [
        (PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize, &inherited[..]),
        (JOB_LIST, &jobs[..]),
    ] {
        // SAFETY: both handle arrays live until after process creation.
        if unsafe {
            UpdateProcThreadAttribute(
                attributes.0,
                0,
                attribute,
                handles.as_ptr().cast(),
                std::mem::size_of_val(handles),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
    }
    let mut startup = STARTUPINFOEXW::default();
    startup.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
    startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    startup.StartupInfo.hStdInput = inherited[0];
    startup.StartupInfo.hStdOutput = inherited[1];
    startup.StartupInfo.hStdError = inherited[2];
    startup.lpAttributeList = attributes.0;
    if Instant::now() >= end {
        return Err(expired());
    }
    let mut process = PROCESS_INFORMATION::default();
    // SAFETY: every string and the environment are NUL-terminated and live, the
    // command line is writable, and the attribute list names live handles.
    if unsafe {
        CreateProcessW(
            application.as_ptr(),
            line.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
            CREATE_SUSPENDED | CREATE_UNICODE_ENVIRONMENT | EXTENDED_STARTUPINFO_PRESENT,
            environment.as_ptr().cast(),
            std::ptr::null(),
            &startup.StartupInfo,
            &mut process,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    *created = true;
    // SAFETY: creation succeeded, so both are fresh and exclusively owned.
    let (process, thread) = unsafe {
        (
            OwnedHandle::from_raw_handle(process.hProcess),
            OwnedHandle::from_raw_handle(process.hThread),
        )
    };
    // Dropping the job on either failure kills the still-suspended process.
    if Instant::now() >= end {
        return Err(expired());
    }
    // SAFETY: this is the live initial thread returned by CreateProcessW.
    if unsafe { ResumeThread(thread.as_raw_handle()) } == u32::MAX {
        return Err(io::Error::last_os_error());
    }
    // The parent's copies of the child's three handles close on return, so an
    // end of stream means that no member of the job still holds the writer.
    Ok((Worker { process, job }, [stdout, stderr]))
}

#[cfg(test)]
mod tests;
