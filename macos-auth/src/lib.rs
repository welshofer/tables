//! Safe owner of a single macOS authentication session. The callback itself
//! goes to the Desktop OAuth loopback listener, never through this bridge.
//! It is also where the app looks at scroll events the way AppKit does.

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

/// Whether this is the app someone is using right now. Ask on the main thread.
pub fn in_front() -> bool {
    unsafe extern "C" {
        fn tables_app_in_front() -> bool;
    }
    // SAFETY: it only reads a property, and only on the main thread.
    unsafe { tables_app_in_front() }
}

/// What only AppKit knows about scrolling.
pub mod scrolling {
    unsafe extern "C" {
        fn tables_scrolling_watch();
        fn tables_scrolling_inverted() -> bool;
        fn tables_scrolling_passes(option: bool, phase: u32, momentum: u32, time: f64) -> bool;
    }

    /// Looks at the scroll events of this app from now on, before anything handles them. It never
    /// gets those that coast on after scrolling with Option, or that come a moment after it.
    pub fn watch() {
        // SAFETY: it can be called from any thread, and more than once.
        unsafe { tables_scrolling_watch() }
    }

    /// Whether macOS turned the last one around. With natural scrolling it does, so that the
    /// content follows the fingers. What should follow the wheel itself has to turn it back.
    pub fn inverted() -> bool {
        // SAFETY: it only reads an atomic.
        unsafe { tables_scrolling_inverted() }
    }

    /// For tests: whether the app would get an event with these phases, as in CGEventTypes.h, at
    /// this time in seconds.
    #[doc(hidden)]
    pub fn passes(option: bool, phase: u32, momentum: u32, time: f64) -> bool {
        // SAFETY: it makes an event of its own. Without a window, nothing else looks at one.
        unsafe { tables_scrolling_passes(option, phase, momentum, time) }
    }
}
