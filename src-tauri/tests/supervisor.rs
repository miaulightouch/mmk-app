use mmk_lib::sidecar::spawn;
use mmk_proto::read_frame;
use mmk_proto::v1::{envelope::Body, event::Body as EventBody};
use std::path::Path;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};

fn fake_core() -> &'static Path {
    Path::new(env!("CARGO_BIN_EXE_fake-core"))
}

/// True if the process with this id has exited (or can no longer be opened).
fn gone_within(pid: u32, limit: Duration) -> bool {
    // SAFETY: plain Win32 calls on a handle opened and closed here.
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else {
            return true;
        };
        let r = WaitForSingleObject(h, limit.as_millis() as u32);
        let _ = CloseHandle(h);
        r == WAIT_OBJECT_0
    }
}

#[test]
fn spawn_reads_hello_and_job_close_kills_the_child() {
    let mut core = spawn(fake_core(), &["normal"], &[]).expect("spawn");
    let pid = core.id();
    let (stdin, mut stdout, _stderr) = core.take_io();

    let env = read_frame(&mut stdout).expect("frame").expect("not eof");
    let Some(Body::Event(ev)) = env.body else {
        panic!("expected an event");
    };
    assert!(matches!(ev.body, Some(EventBody::Hello(_))));

    // Keep stdin open so only the job closing can end the child.
    let _keep = stdin;
    let started = Instant::now();
    drop(core);
    assert!(
        gone_within(pid, Duration::from_secs(2)),
        "core still alive {:?} after drop",
        started.elapsed()
    );
}
