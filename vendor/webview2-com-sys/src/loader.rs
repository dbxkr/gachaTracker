//! GachaTracker patch: load the official WebView2Loader.dll from an explicit path at run time,
//! so the app ships as a single exe and builds with the GNU toolchain.
use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::sync::OnceLock;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryExW(name: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
}

static MODULE: OnceLock<usize> = OnceLock::new();

/// Call once before creating a WebView. `path` must be absolute.
pub fn init(path: &Path) -> bool {
    const LOAD_WITH_ALTERED_SEARCH_PATH: u32 = 8;
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let m = unsafe { LoadLibraryExW(wide.as_ptr(), std::ptr::null_mut(), LOAD_WITH_ALTERED_SEARCH_PATH) };
    !m.is_null() && MODULE.set(m as usize).is_ok()
}

pub(crate) fn symbol(name: &'static str) -> Option<*mut c_void> {
    debug_assert!(name.ends_with('\0'));
    let m = *MODULE.get()? as *mut c_void;
    let f = unsafe { GetProcAddress(m, name.as_ptr()) };
    (!f.is_null()).then_some(f)
}
