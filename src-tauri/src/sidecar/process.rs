use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject,
};
use windows::core::PCWSTR;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// A Job Object that kills its processes when the last handle closes.
struct Job(#[allow(dead_code)] OwnedHandle);

/// The core process, tied to a kill-on-close Job Object so it cannot outlive
/// the app. Dropping this closes the job and ends the core.
pub struct CoreProcess {
    child: Child,
    // Closed on drop, after `child`'s handle; the job kills the core then.
    #[allow(dead_code)]
    job: Job,
}

/// Starts the core with piped stdio and no console window, inside a new job.
pub fn spawn(path: &Path, args: &[&str], envs: &[(&str, &str)]) -> io::Result<CoreProcess> {
    let mut cmd = Command::new(path);
    cmd.args(args)
        .envs(envs.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW);
    let mut child = cmd.spawn()?;
    // The job is assigned after the process starts: std has no way to spawn
    // suspended or into a job. A core that dies before the assignment is a
    // normal early exit, not a spawn failure.
    match create_job_for(&child) {
        Ok(job) => Ok(CoreProcess { child, job }),
        Err(e) => {
            if matches!(child.try_wait(), Ok(Some(_))) {
                // Already exited: hand it back so the caller reads its exit
                // status. An empty job only holds nothing.
                if let Ok(job) = create_empty_job() {
                    return Ok(CoreProcess { child, job });
                }
            }
            let _ = child.kill();
            let _ = child.wait();
            Err(e)
        }
    }
}

/// Creates a kill-on-close Job Object that holds no process yet.
///
/// This and `create_job_for` are the only places with `unsafe` for jobs.
fn create_empty_job() -> io::Result<Job> {
    let to_io = |e: windows::core::Error| io::Error::other(e);
    // SAFETY: every call receives valid arguments. The structure passed to
    // `SetInformationJobObject` is fully initialised, lives across the call
    // and its size is given exactly. `CreateJobObjectW` returns a fresh
    // handle that nothing else owns, so `OwnedHandle` may take ownership and
    // close it once.
    unsafe {
        let raw = CreateJobObjectW(None, PCWSTR::null()).map_err(to_io)?;
        let owned = OwnedHandle::from_raw_handle(raw.0);
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(
            raw,
            JobObjectExtendedLimitInformation,
            (&raw const info).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
        .map_err(to_io)?;
        Ok(Job(owned))
    }
}

/// Creates a kill-on-close Job Object and assigns `child` to it.
fn create_job_for(child: &Child) -> io::Result<Job> {
    let job = create_empty_job()?;
    // SAFETY: both handles are valid; the child handle is borrowed from
    // `child`, which outlives the call, and the job handle from `job`.
    unsafe {
        AssignProcessToJobObject(HANDLE(job.0.as_raw_handle()), HANDLE(child.as_raw_handle()))
            .map_err(io::Error::other)?;
    }
    Ok(job)
}
impl CoreProcess {
    /// The operating-system process id.
    pub fn id(&self) -> u32 {
        self.child.id()
    }

    /// Hands out the three pipes. Call once; panics if already taken.
    pub fn take_io(&mut self) -> (ChildStdin, ChildStdout, ChildStderr) {
        (
            self.child.stdin.take().expect("stdin already taken"),
            self.child.stdout.take().expect("stdout already taken"),
            self.child.stderr.take().expect("stderr already taken"),
        )
    }

    /// Kills the core and reaps it. Safe to call on an exited process.
    pub fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.child.try_wait()
    }

    /// Polls until the core exits or `d` passes; `None` means still running.
    pub fn wait_timeout(&mut self, d: Duration) -> io::Result<Option<ExitStatus>> {
        let deadline = Instant::now() + d;
        loop {
            if let Some(status) = self.child.try_wait()? {
                return Ok(Some(status));
            }
            let now = Instant::now();
            if now >= deadline {
                return Ok(None);
            }
            thread::sleep((deadline - now).min(Duration::from_millis(10)));
        }
    }
}
