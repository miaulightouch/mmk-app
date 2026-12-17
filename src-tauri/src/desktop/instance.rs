//! An auto-reset pair in the local Windows session, scoped to the token's
//! authentication ID. The mutex serializes launchers through event publication.
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

use windows::{
    Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0},
        Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_STATISTICS, TokenStatistics},
        System::Threading::*,
    },
    core::{HSTRING, Result},
};

fn handle(h: &OwnedHandle) -> HANDLE {
    HANDLE(h.as_raw_handle())
}
fn owned(h: HANDLE) -> OwnedHandle {
    // Only fresh, successfully opened kernel handles are transferred here.
    unsafe { OwnedHandle::from_raw_handle(h.0) }
}

pub struct Instance {
    show: OwnedHandle,
    exit: OwnedHandle,
    remote_on: OwnedHandle,
    remote_off: OwnedHandle,
}

impl Instance {
    pub fn remote(&self) -> Option<bool> {
        unsafe {
            let on = WaitForSingleObject(handle(&self.remote_on), 0) == WAIT_OBJECT_0;
            let off = WaitForSingleObject(handle(&self.remote_off), 0) == WAIT_OBJECT_0;
            if off {
                Some(false)
            } else if on {
                Some(true)
            } else {
                None
            }
        }
    }
    pub fn restore(&self) -> bool {
        unsafe { WaitForSingleObject(handle(&self.show), 0) == WAIT_OBJECT_0 }
    }
    pub fn quit(&self) -> bool {
        unsafe { WaitForSingleObject(handle(&self.exit), 0) == WAIT_OBJECT_0 }
    }
}

pub fn enter(product: &str, quit: bool) -> Result<Option<Instance>> {
    // SAFETY: pointers are backed by sized locals, handles stay owned for
    // the duration of each call, and the mutex is released on this thread.
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
        let token = owned(token);
        let mut stats = TOKEN_STATISTICS::default();
        let mut size = 0;
        GetTokenInformation(
            handle(&token),
            TokenStatistics,
            Some((&raw mut stats).cast()),
            size_of::<TOKEN_STATISTICS>() as u32,
            &mut size,
        )?;
        let id = stats.AuthenticationId;
        let name = |suffix: &str| {
            HSTRING::from(format!(
                r"Local\{product}-{}-{}-{suffix}",
                id.HighPart, id.LowPart
            ))
        };
        let lock = owned(CreateMutexW(None, false, &name("gate"))?);
        if !matches!(
            WaitForSingleObject(handle(&lock), 5000),
            WAIT_OBJECT_0 | WAIT_ABANDONED
        ) {
            return Err(windows::core::Error::from_thread());
        }
        let result = (|| {
            let restore = name("restore");
            let show = owned(CreateEventW(None, false, false, &restore)?);
            let exists = GetLastError() == ERROR_ALREADY_EXISTS;
            let exit = owned(CreateEventW(None, false, false, &name("quit"))?);
            let remote_on = owned(CreateEventW(None, false, false, &name("remote-on"))?);
            let remote_off = owned(CreateEventW(None, false, false, &name("remote-off"))?);
            if std::env::args_os().any(|a| a == "--remote-off") {
                SetEvent(handle(&remote_off))?;
                if !exists {
                    return Ok(None);
                }
            } else if std::env::args_os().any(|a| a == "--remote-on") {
                SetEvent(handle(&remote_on))?;
            } else if exists {
                SetEvent(handle(if quit { &exit } else { &show }))?;
            }
            Ok((!exists && !quit).then_some(Instance {
                show,
                exit,
                remote_on,
                remote_off,
            }))
        })();
        ReleaseMutex(handle(&lock))?;
        result
    }
}
