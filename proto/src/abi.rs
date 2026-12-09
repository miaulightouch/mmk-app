//! The C functions the core (`mmk_core.dll`) exports, and how bytes cross between it and MMK.
//!
//! Every message is protobuf (`proto/mmk.proto`), handed over as a pointer and a length.
//!
//! ```c
//! uint32_t mmk_core_abi(void);                                              // VERSION
//! void*    mmk_core_open(const Host* host);                                 // NULL: failed
//! int32_t  mmk_core_call(void* core, const uint8_t* req, size_t len, Buf* out); // Request → Response
//! void     mmk_core_free(Buf buf);
//! void     mmk_core_close(void* core);                                      // stops capturing first
//! ```
//!
//! `mmk_core_call` returns [`OK`] with a `Response` in `out` (an `Error` response when the request failed), or
//! [`PANICKED`] with the reason (UTF-8) in `out`. What the core returns is in a [`Buf`] it allocated; MMK gives
//! it back to `mmk_core_free`. Calls may come from any thread; the core takes them one at a time.
//!
//! The core calls the [`Host`] back: `events` with each `Events` it has (on the thread that decoded them: the
//! capture's own, or the one feeding packets), and `rewrite` with each `GameMessage` of a kind `SetOptions.rewrite`
//! names. The host must not call the core from a callback, nor wait there on a thread that is calling it.

use core::ffi::c_void;

/// The ABI version; MMK loads only a core of its own.
pub const VERSION: u32 = 1;

pub const OK: i32 = 0;
pub const PANICKED: i32 = 2;

pub const SYM_ABI: &[u8] = b"mmk_core_abi\0";
pub const SYM_OPEN: &[u8] = b"mmk_core_open\0";
pub const SYM_CALL: &[u8] = b"mmk_core_call\0";
pub const SYM_FREE: &[u8] = b"mmk_core_free\0";
pub const SYM_CLOSE: &[u8] = b"mmk_core_close\0";

pub type AbiFn = unsafe extern "C" fn() -> u32;
pub type OpenFn = unsafe extern "C" fn(*const Host) -> *mut c_void;
pub type CallFn = unsafe extern "C" fn(*mut c_void, *const u8, usize, *mut Buf) -> i32;
pub type FreeFn = unsafe extern "C" fn(Buf);
pub type CloseFn = unsafe extern "C" fn(*mut c_void);

/// `events(ctx, Events bytes)`.
pub type EventsFn = unsafe extern "C" fn(*mut c_void, *const u8, usize);
/// `rewrite(ctx, GameMessage bytes, put, out)`: the host answers by calling `put(out, GameMessages bytes)` once
/// and returning 0; anything else leaves the message as it was.
pub type RewriteFn = unsafe extern "C" fn(*mut c_void, *const u8, usize, PutFn, *mut c_void) -> i32;
/// Copies the bytes given into `out` (the core's).
pub type PutFn = unsafe extern "C" fn(*mut c_void, *const u8, usize);

/// What the core calls back. Copied by `mmk_core_open`; `ctx` must stay valid until `mmk_core_close`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Host {
    pub ctx: *mut c_void,
    pub events: EventsFn,
    pub rewrite: RewriteFn,
}

/// Bytes the core allocated (a Rust `Vec<u8>` taken apart).
#[repr(C)]
#[derive(Debug)]
pub struct Buf {
    pub ptr: *mut u8,
    pub len: usize,
    pub cap: usize,
}

impl Buf {
    pub const EMPTY: Buf = Buf {
        ptr: core::ptr::null_mut(),
        len: 0,
        cap: 0,
    };

    pub fn from_vec(v: Vec<u8>) -> Buf {
        let mut v = core::mem::ManuallyDrop::new(v);
        Buf {
            ptr: v.as_mut_ptr(),
            len: v.len(),
            cap: v.capacity(),
        }
    }

    /// # Safety
    /// `self` was made by [`Buf::from_vec`] in this same library (same allocator), and not taken back before.
    pub unsafe fn into_vec(self) -> Vec<u8> {
        if self.ptr.is_null() {
            return vec![];
        }
        unsafe { Vec::from_raw_parts(self.ptr, self.len, self.cap) }
    }

    /// The bytes, without taking them over.
    ///
    /// # Safety
    /// `self` points at `len` readable bytes (or is null).
    pub unsafe fn as_slice(&self) -> &[u8] {
        if self.ptr.is_null() {
            &[]
        } else {
            unsafe { core::slice::from_raw_parts(self.ptr, self.len) }
        }
    }
}

/// `len` bytes at `ptr` (null: none).
///
/// # Safety
/// `ptr` points at `len` readable bytes, or is null.
pub unsafe fn slice<'a>(ptr: *const u8, len: usize) -> &'a [u8] {
    if ptr.is_null() || len == 0 {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(ptr, len) }
    }
}
