//! The C functions an extension's backend exports (`SYM_*`), and the status codes they return.

/// The ABI version this crate implements; MMK loads only backends of its own.
pub const VERSION: u32 = 1;

pub const OK: i32 = 0;
pub const FAILED: i32 = 1;
pub const PANICKED: i32 = 2;

pub const SYM_ABI: &[u8] = b"mmk_ext_abi\0";
pub const SYM_NEW: &[u8] = b"mmk_ext_new\0";
pub const SYM_FEED: &[u8] = b"mmk_ext_feed\0";
pub const SYM_CALL: &[u8] = b"mmk_ext_call\0";
pub const SYM_FREE: &[u8] = b"mmk_ext_free\0";
pub const SYM_DROP: &[u8] = b"mmk_ext_drop\0";

pub type AbiFn = unsafe extern "C" fn() -> u32;
pub type NewFn = unsafe extern "C" fn(*const u8, usize, *mut Buf) -> *mut core::ffi::c_void;
pub type FeedFn = unsafe extern "C" fn(*mut core::ffi::c_void, *const u8, usize, *mut Buf) -> i32;
pub type CallFn = FeedFn;
pub type FreeFn = unsafe extern "C" fn(Buf);
pub type DropFn = unsafe extern "C" fn(*mut core::ffi::c_void);

/// Bytes the backend allocated (a Rust `Vec<u8>` taken apart, for one in Rust).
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
            Vec::new()
        } else {
            // SAFETY: the caller promises `ptr`, `len` and `cap` come from a `Vec<u8>` of this allocator.
            unsafe { Vec::from_raw_parts(self.ptr, self.len, self.cap) }
        }
    }

    /// The bytes, without taking them over.
    ///
    /// # Safety
    /// `self` points at `len` readable bytes (or is null).
    pub unsafe fn as_slice(&self) -> &[u8] {
        if self.ptr.is_null() {
            &[]
        } else {
            // SAFETY: the caller promises `len` readable bytes at `ptr`.
            unsafe { core::slice::from_raw_parts(self.ptr, self.len) }
        }
    }
}
