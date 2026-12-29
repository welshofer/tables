//! Safe owner of a single macOS authentication session. The callback itself
//! goes to the Desktop OAuth loopback listener, never through this bridge.
//! It is also where the app looks at scroll events the way AppKit does.

#[cfg(target_os = "macos")]
pub mod completion;
#[cfg(target_os = "macos")]
pub mod script_process;

use std::ffi::{CString, c_char, c_int, c_void};
use std::ptr::NonNull;

/// Reads what web pages and PDFs say.
#[cfg(target_os = "macos")]
pub mod page {
    use super::*;
    use std::ffi::CStr;

    unsafe extern "C" {
        fn tables_page_text(address: *const c_char, seconds: f64) -> *mut c_char;
        fn tables_pdf_text(bytes: *const u8, length: usize) -> *mut c_char;
        fn free(ptr: *mut c_void);
    }

    fn owned(text: *mut c_char) -> Option<String> {
        let text = NonNull::new(text)?;
        // SAFETY: both functions return a malloc-owned string that ends with a zero, or nothing.
        let copy = unsafe { CStr::from_ptr(text.as_ptr()) }
            .to_string_lossy()
            .into_owned();
        unsafe { free(text.as_ptr().cast()) };
        Some(copy)
    }

    /// The title and the text of a page, loaded by WebKit without running its scripts. It waits
    /// for the page, and never finds anything on the thread that draws the window.
    pub fn text(address: &str, seconds: f64) -> Option<String> {
        let address = CString::new(address).ok()?;
        // SAFETY: the address is copied before the function returns.
        owned(unsafe { tables_page_text(address.as_ptr(), seconds) })
    }

    pub fn pdf(bytes: &[u8]) -> Option<String> {
        // SAFETY: the bytes are copied before the function returns.
        owned(unsafe { tables_pdf_text(bytes.as_ptr(), bytes.len()) })
    }
}

#[cfg(target_os = "macos")]
pub mod pdf {
    use super::*;

    unsafe extern "C" {
        fn tables_pdf_make(
            json: *const c_char,
            images: *const *const u8,
            lengths: *const usize,
            most: *const usize,
            count: usize,
            length: *mut usize,
        ) -> *mut u8;
        fn free(ptr: *mut c_void);
    }

    /// Draws validated page instructions as selectable text and lines, without a window.
    pub fn render(json: &str) -> Result<Vec<u8>, &'static str> {
        render_with(json, &[])
    }

    /// The same for pages with images. They name them by number: their files, and how many pixels
    /// the longer side needs at most.
    pub fn render_with(json: &str, images: &[(&[u8], usize)]) -> Result<Vec<u8>, &'static str> {
        let json = CString::new(json).map_err(|_| "The PDF contains a null character.")?;
        let bytes: Vec<_> = images.iter().map(|(bytes, _)| bytes.as_ptr()).collect();
        let lengths: Vec<_> = images.iter().map(|(bytes, _)| bytes.len()).collect();
        let most: Vec<_> = images.iter().map(|(_, most)| *most).collect();
        let mut length = 0;
        // SAFETY: native drawing is synchronous, so it only borrows these buffers, and it returns
        // one malloc-owned byte buffer.
        let bytes = unsafe {
            tables_pdf_make(
                json.as_ptr(),
                bytes.as_ptr(),
                lengths.as_ptr(),
                most.as_ptr(),
                images.len(),
                &mut length,
            )
        };
        let Some(bytes) = NonNull::new(bytes) else {
            return Err("Couldn’t draw the PDF pages.");
        };
        let result = unsafe { std::slice::from_raw_parts(bytes.as_ptr(), length) }.to_vec();
        unsafe { free(bytes.as_ptr().cast()) };
        Ok(result)
    }
}

/// Files that someone chose. In a sandbox the app may write those, but nothing beside them.
#[cfg(target_os = "macos")]
pub mod file {
    use super::*;
    use std::io::{self, ErrorKind};
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    unsafe extern "C" {
        fn tables_file_write(path: *const c_char, bytes: *const u8, length: usize) -> c_int;
    }

    /// Writes the whole file or leaves the old one.
    pub fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
        let path =
            CString::new(path.as_os_str().as_bytes()).map_err(|_| ErrorKind::InvalidInput)?;
        // SAFETY: both are only borrowed during the call.
        match unsafe { tables_file_write(path.as_ptr(), bytes.as_ptr(), bytes.len()) } {
            0 => Ok(()),
            code => Err(io::Error::from_raw_os_error(code)),
        }
    }
}

/// Pictures in the formats that only the Mac itself reads, such as HEIC and TIFF.
#[cfg(target_os = "macos")]
pub mod image {
    use super::*;

    unsafe extern "C" {
        fn tables_image_size(bytes: *const u8, length: usize, size: *mut f64) -> bool;
        fn tables_image_png(
            bytes: *const u8,
            length: usize,
            most: usize,
            made: *mut usize,
        ) -> *mut u8;
        fn free(ptr: *mut c_void);
    }

    /// The width and height in pixels, as a camera held upright saw them.
    pub fn size(bytes: &[u8]) -> Option<[f64; 2]> {
        let mut size = [0.0; 2];
        // SAFETY: the bytes are only borrowed during the call, which writes two numbers.
        unsafe { tables_image_size(bytes.as_ptr(), bytes.len(), size.as_mut_ptr()) }.then_some(size)
    }

    /// The picture as a PNG, upright and at most this many pixels wide and high.
    pub fn png(bytes: &[u8], most: usize) -> Option<Vec<u8>> {
        let mut made = 0;
        // SAFETY: the bytes are only borrowed during the call. It returns a malloc-owned buffer of
        // the length it tells, which is copied before it is freed.
        unsafe {
            let png = tables_image_png(bytes.as_ptr(), bytes.len(), most, &mut made);
            let png = NonNull::new(png)?;
            let copy = std::slice::from_raw_parts(png.as_ptr(), made).to_vec();
            free(png.as_ptr().cast());
            Some(copy)
        }
    }
}

#[cfg(target_os = "macos")]
pub mod javascript {
    use super::*;
    use std::ffi::CStr;
    use std::panic::{AssertUnwindSafe, catch_unwind};

    type Call =
        extern "C" fn(*mut c_void, *const c_char, *const c_char, *mut bool) -> *const c_char;
    unsafe extern "C" {
        fn tables_script_run(
            setup: *const c_char,
            source: *const c_char,
            call: Call,
            state: *mut c_void,
            line: *mut u32,
            stop: extern "C" fn(*mut c_void) -> bool,
            result: *mut *mut c_char,
        ) -> *mut c_char;
        fn free(ptr: *mut c_void);
        fn tables_script_interrupt_begin() -> *mut c_void;
        fn tables_script_interrupted() -> bool;
        fn tables_script_interrupt_end(previous: *mut c_void);
        fn tables_script_stdout_write(bytes: *const u8, length: usize) -> c_int;
    }

    /// Watches Control-C in a standalone Terminal process and restores its previous handler.
    pub struct Interrupt(*mut c_void);

    impl Interrupt {
        pub fn new() -> Self {
            Self(unsafe { tables_script_interrupt_begin() })
        }
        pub fn interrupted(&self) -> bool {
            unsafe { tables_script_interrupted() }
        }
    }

    impl Drop for Interrupt {
        fn drop(&mut self) {
            unsafe { tables_script_interrupt_end(self.0) }
        }
    }

    /// Writes Terminal output without blocking the Control-C cancellation path.
    pub fn write_script_output(bytes: &[u8]) -> std::io::Result<()> {
        match unsafe { tables_script_stdout_write(bytes.as_ptr(), bytes.len()) } {
            0 => Ok(()),
            -2 => Err(std::io::Error::from(std::io::ErrorKind::Interrupted)),
            _ => Err(std::io::Error::last_os_error()),
        }
    }

    /// Runs in a new context, with only this synchronous string callback exposed to its setup.
    pub fn run<F: FnMut(&str, &str) -> Result<String, String>>(
        setup: &str,
        source: &str,
        call: F,
    ) -> Result<(), (u32, String)> {
        run_with_cancel(setup, source, call, || false)
    }

    /// Checks cancellation between JavaScript instructions, including inside an endless loop.
    pub fn run_with_cancel<F: FnMut(&str, &str) -> Result<String, String>, G: Fn() -> bool>(
        setup: &str,
        source: &str,
        call: F,
        stop: G,
    ) -> Result<(), (u32, String)> {
        run_for_result(setup, source, call, stop, false).map(drop)
    }

    /// The same, and if someone wants to know, what the script comes to as JSON: what it returns,
    /// or else its last statement.
    pub fn run_for_result<F: FnMut(&str, &str) -> Result<String, String>, G: Fn() -> bool>(
        setup: &str,
        source: &str,
        call: F,
        stop: G,
        wanted: bool,
    ) -> Result<Option<String>, (u32, String)> {
        struct State<F, G> {
            call: F,
            reply: CString,
            stop: G,
        }
        extern "C" fn stopped<F, G: Fn() -> bool>(state: *mut c_void) -> bool {
            let state = unsafe { &*state.cast::<State<F, G>>() };
            catch_unwind(AssertUnwindSafe(|| (state.stop)())).unwrap_or(true)
        }
        extern "C" fn invoke<F: FnMut(&str, &str) -> Result<String, String>, G>(
            state: *mut c_void,
            name: *const c_char,
            json: *const c_char,
            failed: *mut bool,
        ) -> *const c_char {
            // SAFETY: the native function borrows this state and these UTF-8 strings only
            // during this call. The reply stays alive until the next call or the run ends.
            let state = unsafe { &mut *state.cast::<State<F, G>>() };
            let (name, json) = unsafe { (CStr::from_ptr(name), CStr::from_ptr(json)) };
            let reply = catch_unwind(AssertUnwindSafe(|| {
                (state.call)(&name.to_string_lossy(), &json.to_string_lossy())
            }))
            .unwrap_or_else(|_| Err("Couldn’t finish the script’s call.".into()));
            unsafe { *failed = reply.is_err() };
            state.reply = CString::new(reply.unwrap_or_else(|e| e).replace('\0', "�")).unwrap();
            state.reply.as_ptr()
        }
        let string =
            |s| CString::new(s).map_err(|_| (1, "The script contains a null character.".into()));
        let (setup, source) = (string(setup)?, string(source)?);
        let mut state = State {
            call,
            reply: CString::default(),
            stop,
        };
        let mut line = 1;
        let mut result: *mut c_char = std::ptr::null_mut();
        let into = match wanted {
            true => &mut result as *mut _,
            false => std::ptr::null_mut(),
        };
        let owned = |text: *mut c_char| {
            // SAFETY: what comes back is a malloc-owned string or null, copied and freed here.
            (!text.is_null()).then(|| unsafe {
                let copy = CStr::from_ptr(text).to_string_lossy().into_owned();
                free(text.cast());
                copy
            })
        };
        // SAFETY: evaluation is synchronous. The callback and its borrowed state cannot escape.
        let error = unsafe {
            tables_script_run(
                setup.as_ptr(),
                source.as_ptr(),
                invoke::<F, G>,
                (&mut state as *mut State<F, G>).cast(),
                &mut line,
                stopped::<F, G>,
                into,
            )
        };
        let (error, result) = (owned(error), owned(result));
        let Some(message) = error else {
            if (state.stop)() {
                return Err((0, "The script was stopped.".into()));
            }
            return Ok(result);
        };
        let message = if (state.stop)() {
            "The script was stopped.".into()
        } else {
            message
        };
        Err((line, message))
    }

    /// The same for scripts that run in the app, where someone can stop them.
    pub fn run_in_app<F: FnMut(&str, &str) -> Result<String, String>, G: Fn() -> bool>(
        setup: &str,
        source: &str,
        call: F,
        stop: G,
        wanted: bool,
    ) -> Result<Option<String>, (u32, String)> {
        #[cfg(feature = "store")]
        let program = crate::script_process::program();
        #[cfg(feature = "store")]
        return crate::script_process::run(&program, setup, source, call, stop, wanted);
        #[cfg(not(feature = "store"))]
        run_for_result(setup, source, call, stop, wanted)
    }
}

/// Apple events, such as AppleScript sends. They and their answers are JSON here, as described in
/// applescript.m.
#[cfg(target_os = "macos")]
pub mod applescript {
    use super::*;
    use std::ffi::CStr;
    use std::panic::{AssertUnwindSafe, catch_unwind};

    unsafe extern "C" {
        fn tables_events_listen(
            codes: *const c_char,
            take: extern "C" fn(*mut c_void, *const c_char, *mut c_void),
            state: *mut c_void,
        );
        fn tables_events_answer(question: *mut c_void, json: *const c_char);
    }

    /// Whoever sent an event waits until this is answered.
    pub struct Question(NonNull<c_void>);

    // SAFETY: AppKit made it, and only the main thread hands it back to AppKit.
    unsafe impl Send for Question {}

    impl Question {
        /// What the reply holds, by its four-letter words, such as `----` for the result.
        pub fn answer(self, json: &str) {
            self.send(json);
            std::mem::forget(self);
        }

        fn send(&self, json: &str) {
            let json = CString::new(json).unwrap_or_default();
            // SAFETY: the text is copied at once, and each question is answered just once.
            unsafe { tables_events_answer(self.0.as_ptr(), json.as_ptr()) }
        }
    }

    impl Drop for Question {
        fn drop(&mut self) {
            self.send(r#"{"errn":-10000}"#);
        }
    }

    /// Takes these events for as long as the app runs, each named by its class and ID as in
    /// `coregetd`. Call it on the main thread, where `take` runs as well.
    pub fn listen<F: Fn(&str, Question) + 'static>(events: &[&str], take: F) {
        extern "C" fn taken<F: Fn(&str, Question)>(
            state: *mut c_void,
            event: *const c_char,
            question: *mut c_void,
        ) {
            let Some(question) = NonNull::new(question).map(Question) else {
                return;
            };
            // SAFETY: the state is never freed, and the text lives during this call.
            let (take, event) = unsafe { (&*state.cast::<F>(), CStr::from_ptr(event)) };
            let take = || take(&event.to_string_lossy(), question);
            _ = catch_unwind(AssertUnwindSafe(take));
        }
        let codes = CString::new(events.concat()).unwrap_or_default();
        let state = Box::into_raw(Box::new(take)).cast();
        // SAFETY: AppKit keeps the state, which is leaked for it, and calls back with it only.
        unsafe { tables_events_listen(codes.as_ptr(), taken::<F>, state) }
    }
}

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

/// A document check on AppKit's main thread. Ranges are UTF-8 byte offsets.
pub mod spelling {
    use super::*;

    unsafe extern "C" {
        fn tables_spelling_check(
            text: *const c_char,
            reply: extern "C" fn(*mut c_void, usize, usize),
            state: *mut c_void,
        );
    }

    pub fn check(text: &str) -> Vec<(usize, usize)> {
        struct Check {
            bytes: Vec<usize>,
            found: Vec<(usize, usize)>,
        }
        extern "C" fn reply(state: *mut c_void, a: usize, b: usize) {
            // SAFETY: AppKit borrows the state synchronously during check.
            let state = unsafe { &mut *state.cast::<Check>() };
            if let (Some(&a), Some(&b)) = (state.bytes.get(a), state.bytes.get(b))
                && a < b
            {
                state.found.push((a, b));
            }
        }
        let Ok(input) = CString::new(text) else {
            return Vec::new();
        };
        let mut bytes = Vec::new();
        for (i, c) in text.char_indices() {
            bytes.extend(std::iter::repeat_n(i, c.len_utf16()));
        }
        bytes.push(text.len());
        let mut state = Check {
            bytes,
            found: Vec::new(),
        };
        // SAFETY: neither input nor state escapes the synchronous call.
        unsafe { tables_spelling_check(input.as_ptr(), reply, (&mut state as *mut Check).cast()) };
        state.found
    }
}
