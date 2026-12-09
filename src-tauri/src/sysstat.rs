//! CPU / memory of this app, including its WebView2 child processes.

use parking_lot::Mutex;
use std::collections::HashMap;
use std::mem::{size_of, zeroed};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcessId, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};

#[derive(Clone, Copy, Debug, Default, serde::Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    /// Percent of the whole machine (all cores = 100).
    pub app_cpu: f32,
    pub webview_cpu: f32,
    /// Private bytes, MB.
    pub app_mb: f32,
    pub webview_mb: f32,
    pub webview_procs: u32,
}

pub struct Sampler {
    last: Option<(Instant, HashMap<u32, u64>)>,
    cpus: f32,
}

fn ft(f: FILETIME) -> u64 {
    ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64
}

/// (cpu time in 100 ns units, private bytes)
fn proc_info(pid: u32) -> Option<(u64, u64)> {
    unsafe {
        let h: HANDLE = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let (mut c, mut e, mut k, mut u): (FILETIME, FILETIME, FILETIME, FILETIME) =
            (zeroed(), zeroed(), zeroed(), zeroed());
        let mut m: PROCESS_MEMORY_COUNTERS_EX = zeroed();
        m.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        let ok_t = GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u) != 0;
        let ok_m = GetProcessMemoryInfo(h, &mut m as *mut _ as *mut _, m.cb) != 0;
        CloseHandle(h);
        (ok_t && ok_m).then(|| (ft(k) + ft(u), m.PrivateUsage as u64))
    }
}

struct Proc {
    pid: u32,
    parent: u32,
    /// Executable file name, lowercase.
    exe: String,
}

/// The running processes. One listing serves every caller within a second: the status sample and the
/// check for the game both need it.
fn processes() -> Arc<Vec<Proc>> {
    static LAST: Mutex<Option<(Instant, Arc<Vec<Proc>>)>> = Mutex::new(None);
    let mut last = LAST.lock();
    if let Some((_, p)) = last
        .as_ref()
        .filter(|(t, _)| t.elapsed() < Duration::from_millis(900))
    {
        return p.clone();
    }
    let mut out = vec![];
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap != INVALID_HANDLE_VALUE {
            let mut e: PROCESSENTRY32W = zeroed();
            e.dwSize = size_of::<PROCESSENTRY32W>() as u32;
            if Process32FirstW(snap, &mut e) != 0 {
                loop {
                    let len = e
                        .szExeFile
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(e.szExeFile.len());
                    let exe = String::from_utf16_lossy(&e.szExeFile[..len]).to_lowercase();
                    out.push(Proc {
                        pid: e.th32ProcessID,
                        parent: e.th32ParentProcessID,
                        exe,
                    });
                    if Process32NextW(snap, &mut e) == 0 {
                        break;
                    }
                }
            }
            CloseHandle(snap);
        }
    }
    let p = Arc::new(out);
    *last = Some((Instant::now(), p.clone()));
    p
}

/// Our pid plus every descendant (WebView2 browser/renderer/GPU processes).
fn process_tree(root: u32) -> Vec<u32> {
    let procs = processes();
    let mut out = vec![root];
    let mut i = 0;
    while i < out.len() {
        let p = out[i];
        out.extend(
            procs
                .iter()
                .filter(|c| c.parent == p && c.pid != p)
                .map(|c| c.pid),
        );
        i += 1;
    }
    out
}
impl Sampler {
    pub fn new() -> Self {
        let cpus = std::thread::available_parallelism().map_or(1, |n| n.get()) as f32;
        Self { last: None, cpus }
    }

    pub fn sample(&mut self) -> Usage {
        let me = unsafe { GetCurrentProcessId() };
        let now = Instant::now();
        let mut times = HashMap::new();
        let mut u = Usage::default();
        let prev = self.last.take();
        let wall = prev
            .as_ref()
            .map(|(t, _)| now.duration_since(*t).as_secs_f32())
            .unwrap_or(0.0);
        for pid in process_tree(me) {
            let Some((cpu, private)) = proc_info(pid) else {
                continue;
            };
            times.insert(pid, cpu);
            let pct = match (&prev, wall > 0.0) {
                (Some((_, old)), true) => old.get(&pid).map_or(0.0, |o| {
                    (cpu.saturating_sub(*o)) as f32 / 1e7 / wall / self.cpus * 100.0
                }),
                _ => 0.0,
            };
            let mb = private as f32 / 1048576.0;
            if pid == me {
                u.app_cpu = pct;
                u.app_mb = mb;
            } else {
                u.webview_cpu += pct;
                u.webview_mb += mb;
                u.webview_procs += 1;
            }
        }
        self.last = Some((now, times));
        u
    }
}

/// Whether a process with this executable name (case-insensitive) is running.
pub fn process_running(exe: &str) -> bool {
    let exe = exe.to_lowercase();
    processes().iter().any(|p| p.exe == exe)
}

/// Ids of the running processes with this executable name (case-insensitive).
pub fn pids(exe: &str) -> Vec<u32> {
    let exe = exe.to_lowercase();
    processes()
        .iter()
        .filter(|p| p.exe == exe)
        .map(|p| p.pid)
        .collect()
}

/// Full paths of the running processes with this executable name (case-insensitive). Limited query access is
/// enough, and is given where the game's protection refuses more.
pub fn image_paths(exe: &str) -> Vec<std::path::PathBuf> {
    use windows_sys::Win32::System::Threading::{PROCESS_NAME_WIN32, QueryFullProcessImageNameW};
    let exe = exe.to_lowercase();
    let mut out = vec![];
    for p in processes().iter().filter(|p| p.exe == exe) {
        // SAFETY: plain Win32 calls; the handle is closed before going on.
        unsafe {
            let h: HANDLE = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, p.pid);
            if h.is_null() {
                continue;
            }
            let mut buf = [0u16; 1024];
            let mut n = buf.len() as u32;
            if QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut n) != 0 {
                out.push(std::path::PathBuf::from(String::from_utf16_lossy(
                    &buf[..n as usize],
                )));
            }
            CloseHandle(h);
        }
    }
    out
}
