//! Only the launching process owns the two one-shot events. The child opens
//! them by nonce, after checking its own signed manifest.
use crate::sidecar::supervisor::SupervisorState;
use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    process::Command,
    sync::mpsc::Receiver,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT},
        System::Threading::{
            CreateEventW, EVENT_MODIFY_STATE, OpenEventW, SetEvent, WaitForMultipleObjects,
            WaitForSingleObject,
        },
    },
    core::HSTRING,
};

const NONCE: &str = "MMK_STARTUP_NONCE";

fn name(id: &str, kind: &str) -> HSTRING {
    HSTRING::from(format!(r"Local\MMK-startup-{id}-{kind}"))
}

fn handle(h: &impl AsRawHandle) -> HANDLE {
    HANDLE(h.as_raw_handle())
}

/// A launch failure may try an older pair. If we cannot confirm the failed
/// child has stopped, propagate the error instead of launching two apps.
pub(super) fn launch(
    mut cmd: Command,
    timeout: Duration,
) -> io::Result<Option<std::process::Child>> {
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).map_err(|_| io::Error::other("startup nonce"))?;
    let id = format!("{:032x}", u128::from_le_bytes(random));
    let event = |kind| -> io::Result<_> {
        // SAFETY: valid temporary name, fresh non-inheritable handle.
        unsafe {
            let raw =
                CreateEventW(None, false, false, &name(&id, kind)).map_err(io::Error::other)?;
            Ok(OwnedHandle::from_raw_handle(raw.0))
        }
    };
    let forwarded = event("forwarded")?;
    let ready = event("ready")?;
    let Ok(mut child) = cmd.env(NONCE, id).spawn() else {
        return Ok(None);
    };
    // SAFETY: all three owned handles outlive the waits. Forwarding wins a
    // tie with process exit. For a new app, reject exit even just after ready.
    unsafe {
        let handles = [handle(&forwarded), handle(&child), handle(&ready)];
        let result = WaitForMultipleObjects(&handles, false, timeout.as_millis() as u32);
        if result == WAIT_OBJECT_0 {
            return Ok(Some(child));
        }
        if result.0 == WAIT_OBJECT_0.0 + 2
            && WaitForSingleObject(handle(&child), 500) == WAIT_TIMEOUT
        {
            return Ok(Some(child));
        }
    }
    if child.try_wait()?.is_none() {
        child.kill()?;
        child.wait()?;
    }
    Ok(None)
}

pub(crate) struct Startup(String);

impl Startup {
    pub(crate) fn from_launcher() -> Option<Self> {
        let id = std::env::var(NONCE).ok()?;
        (id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())).then_some(Self(id))
    }

    fn signal(&self, kind: &str) -> windows::core::Result<()> {
        // SAFETY: valid name; own and close the returned handle exactly once.
        unsafe {
            let raw = OpenEventW(EVENT_MODIFY_STATE, false, &name(&self.0, kind))?;
            let event = OwnedHandle::from_raw_handle(raw.0);
            SetEvent(handle(&event))
        }
    }

    pub(crate) fn forwarded(self) {
        let _ = self.signal("forwarded");
    }

    /// Running means a compatible Hello. Require a Pong from that same
    /// initial session too, before the launcher can release the new pair.
    pub(crate) fn ready(self, states: Receiver<SupervisorState>) -> bool {
        let deadline = Instant::now() + Duration::from_secs(12);
        let mut stable_until = None;
        loop {
            // Drain already queued state changes even at the deadline. A
            // core can answer once and then die while the app stays alive.
            let left = stable_until
                .unwrap_or(deadline)
                .saturating_duration_since(Instant::now());
            match states.recv_timeout(left) {
                Ok(SupervisorState::Starting { attempt: 1 }) if stable_until.is_none() => (),
                Ok(SupervisorState::Running {
                    process_generation,
                    pongs,
                    ..
                }) if process_generation == "1" => {
                    if pongs > 0 {
                        stable_until
                            .get_or_insert_with(|| Instant::now() + Duration::from_millis(500));
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) if stable_until.is_some() => {
                    return self.signal("ready").is_ok();
                }
                _ => break,
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn child(mode: &str) -> Command {
        candidate_command(std::env::current_exe().unwrap(), mode)
    }

    fn candidate_command(app: std::path::PathBuf, mode: &str) -> Command {
        let mut cmd = Command::new(app);
        cmd.args(["--exact", "update::health::tests::candidate"])
            .env("MMK_TEST_CANDIDATE", mode)
            .stdout(std::process::Stdio::null());
        cmd
    }

    #[test]
    fn candidate() {
        match std::env::var("MMK_TEST_CANDIDATE").as_deref() {
            Ok("early-exit") => (),
            Ok("core-exit-after-pong") => {
                let (tx, states) = std::sync::mpsc::channel();
                tx.send(SupervisorState::Running {
                    process_generation: "1".into(),
                    contract_major: mmk_proto::CONTRACT_MAJOR,
                    core_version: "test".into(),
                    dev_build: false,
                    pongs: 1,
                    pong_age_ms: Some(0),
                    rtt_ms: None,
                    status: None,
                    app_dropped: 0,
                    interrupted: false,
                    resend_error: None,
                    live_error: None,
                })
                .unwrap();
                tx.send(SupervisorState::Stopped {
                    process_generation: "1".into(),
                })
                .unwrap();
                if Startup::from_launcher().unwrap().ready(states) {
                    std::thread::sleep(Duration::from_secs(1));
                }
            }
            Ok("stall") => std::thread::sleep(Duration::from_secs(15)),
            Ok("forward") => Startup::from_launcher().unwrap().forwarded(),
            Ok("ready-exit") => Startup::from_launcher().unwrap().signal("ready").unwrap(),
            Ok(mode @ ("serve" | "bad-hello")) => {
                use crate::sidecar::{credit::Credit, supervisor};
                let core = std::env::current_exe()
                    .unwrap()
                    .with_file_name("mmk-core.exe");
                let arg = if mode == "serve" {
                    "serve"
                } else {
                    "--version"
                };
                let sup = supervisor::start(
                    Some(core),
                    vec![arg.into()],
                    Default::default(),
                    std::sync::Arc::new(|_| ()),
                    std::sync::Arc::new(Credit::new(1024)),
                    Default::default(),
                );
                if Startup::from_launcher()
                    .unwrap()
                    .ready(sup.subscribe_state())
                {
                    std::thread::sleep(Duration::from_secs(1));
                }
                sup.shutdown();
            }
            _ => (),
        }
    }

    #[test]
    fn spawning_an_app_that_immediately_exits_is_not_activation() {
        assert!(
            launch(child("early-exit"), Duration::from_secs(5))
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn a_pong_followed_by_core_exit_is_not_ready() {
        assert!(
            launch(child("core-exit-after-pong"), Duration::from_secs(5))
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn silent_app_times_out() {
        assert!(
            launch(child("stall"), Duration::from_millis(500))
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn forwarding_is_terminal_but_exiting_after_ready_is_a_failure() {
        assert!(
            launch(child("forward"), Duration::from_secs(5))
                .unwrap()
                .unwrap()
                .wait()
                .unwrap()
                .success()
        );
        assert!(
            launch(child("ready-exit"), Duration::from_secs(5))
                .unwrap()
                .is_none()
        );
    }
    #[test]
    #[ignore = "local portable core, signed test app in isolated versions"]
    fn signed_pair_activation() {
        use super::super::{MAGIC, MANIFEST, PAIR, activate};
        use ring::{
            digest::{SHA256, digest},
            signature::{Ed25519KeyPair, KeyPair},
        };
        use std::{fs, path::PathBuf};
        let tmp = tempfile::tempdir().unwrap();
        let feed = tmp.path().join("update");
        fs::create_dir(&feed).unwrap();
        let key = Ed25519KeyPair::from_pkcs8(
            Ed25519KeyPair::generate_pkcs8(&ring::rand::SystemRandom::new())
                .unwrap()
                .as_ref(),
        )
        .unwrap();
        let app = std::env::current_exe().unwrap();
        let core = PathBuf::from(std::env::var_os("MMK_PORTABLE_TEST").unwrap()).join(PAIR[1]);
        fs::copy(app, feed.join(PAIR[0])).unwrap();
        fs::copy(core, feed.join(PAIR[1])).unwrap();
        let publish = |version: u64| {
            let mut msg = MAGIC.to_vec();
            msg.extend(version.to_le_bytes());
            for file in PAIR {
                msg.extend(digest(&SHA256, &fs::read(feed.join(file)).unwrap()).as_ref());
            }
            let sig = key.sign(&msg);
            msg.extend(sig.as_ref());
            fs::write(feed.join(MANIFEST), msg).unwrap();
        };
        let run = |mode: &str| {
            let mut attempts = Vec::new();
            let active = activate(tmp.path(), key.public_key().as_ref(), false, |dir| {
                let version = dir
                    .file_name()
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .parse::<u64>()
                    .unwrap();
                attempts.push(version);
                let cmd =
                    candidate_command(dir.join(PAIR[0]), if version == 2 { mode } else { "serve" });
                if let Some(mut child) = launch(cmd, Duration::from_secs(15))? {
                    assert!(child.wait()?.success());
                    Ok(true)
                } else {
                    Ok(false)
                }
            })
            .unwrap();
            assert!(active);
            attempts
        };
        publish(1);
        assert_eq!(run("serve"), [1]);
        publish(2);
        assert_eq!(run("early-exit"), [2, 1]);
        assert_eq!(run("bad-hello"), [2, 1]);
        assert_eq!(run("serve"), [2]);
    }
}
