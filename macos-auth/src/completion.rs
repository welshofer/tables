//! Canonical matching keeps the typed spelling and the source's byte boundaries.

#[cfg(target_os = "macos")]
use std::ffi::c_void;

#[cfg(target_os = "macos")]
#[repr(C)]
struct Range {
    location: isize,
    length: isize,
}

#[cfg(target_os = "macos")]
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFStringCreateWithBytes(
        allocator: *const c_void,
        bytes: *const u8,
        length: isize,
        encoding: u32,
        external: u8,
    ) -> *const c_void;
    fn CFStringGetLength(text: *const c_void) -> isize;
    fn CFStringFindWithOptions(
        text: *const c_void,
        prefix: *const c_void,
        range: Range,
        options: usize,
        result: *mut Range,
    ) -> u8;
    fn CFRelease(value: *const c_void);
}

#[cfg(target_os = "macos")]
struct Text(*const c_void);

#[cfg(target_os = "macos")]
impl Text {
    fn new(text: &str) -> Option<Self> {
        let length = isize::try_from(text.len()).ok()?;
        // Core Foundation copies these UTF-8 bytes and returns an owned string.
        let value = unsafe {
            CFStringCreateWithBytes(std::ptr::null(), text.as_ptr(), length, 0x0800_0100, 0)
        };
        (!value.is_null()).then(|| Self(value))
    }
}

#[cfg(target_os = "macos")]
impl Drop for Text {
    fn drop(&mut self) {
        // Every Text owns one non-null Create result.
        unsafe { CFRelease(self.0) }
    }
}

#[cfg(target_os = "macos")]
pub struct Prefix(Text);

#[cfg(target_os = "macos")]
impl Prefix {
    pub fn new(text: &str) -> Option<Self> {
        Text::new(text).map(Self)
    }

    pub fn suffix<'a>(&self, text: &'a str) -> Option<&'a str> {
        let source = Text::new(text)?;
        let range = Range {
            location: 0,
            length: unsafe { CFStringGetLength(source.0) },
        };
        let mut found = Range {
            location: 0,
            length: 0,
        };
        // Case-insensitive, anchored and canonically equivalent, but not accent-insensitive.
        let matched =
            unsafe { CFStringFindWithOptions(source.0, self.0.0, range, 1 | 8 | 16, &mut found) };
        if matched == 0 || found.location != 0 || found.length <= 0 {
            return None;
        }
        let mut units = 0;
        for (at, letter) in text.char_indices() {
            units += letter.len_utf16();
            if units == found.length as usize {
                return text.get(at + letter.len_utf8()..).filter(|s| !s.is_empty());
            }
            if units > found.length as usize {
                break;
            }
        }
        None
    }
}
