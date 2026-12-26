//! Safe owner of a single macOS authentication session. The callback itself
//! goes to the Desktop OAuth loopback listener, never through this bridge.

use std::ffi::{CString, c_char, c_int, c_void};
use std::ptr::NonNull;

unsafe extern "C" {
    fn tables_auth_start(url: *const c_char) -> *mut c_void;
    fn tables_auth_status(owner: *mut c_void) -> c_int;
    fn tables_auth_finish(owner: *mut c_void);
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Cancelled,
    Unavailable,
}

pub struct Session(NonNull<c_void>);

impl Session {
    pub fn start(url: &str) -> Result<Self, Error> {
        let url = CString::new(url).map_err(|_| Error::Unavailable)?;
        // SAFETY: start copies the string synchronously and transfers one
        // retained reference to the caller, balanced by Drop.
        let ptr = unsafe { tables_auth_start(url.as_ptr()) };
        NonNull::new(ptr).map(Self).ok_or(Error::Unavailable)
    }

    pub fn check(&self) -> Result<(), Error> {
        // SAFETY: the owner lives for this borrow. Status is atomic.
        match unsafe { tables_auth_status(self.0.as_ptr()) } {
            0 => Ok(()),
            1 => Err(Error::Cancelled),
            _ => Err(Error::Unavailable),
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: this non-Clone handle uniquely owns the retained reference.
        unsafe { tables_auth_finish(self.0.as_ptr()) };
    }
}
