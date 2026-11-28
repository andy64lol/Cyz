use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use std::path::Path;

unsafe fn text(s: *const c_char) -> String {
    if s.is_null() {
        String::new()
    } else {
        CStr::from_ptr(s).to_string_lossy().into_owned()
    }
}

fn own(s: String) -> *mut c_char {
    CString::new(s).unwrap_or_else(|_| CString::new("").unwrap()).into_raw()
}

#[no_mangle]
pub extern "C" fn cyz_path_join(a: *const c_char, b: *const c_char) -> *mut c_char {
    let joined = unsafe { Path::new(&text(a)).join(text(b)) };
    own(joined.to_string_lossy().into_owned())
}

#[no_mangle]
pub extern "C" fn cyz_path_filename(p: *const c_char) -> *mut c_char {
    let name = unsafe { Path::new(&text(p)) }
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    own(name)
}

#[no_mangle]
pub extern "C" fn cyz_path_extension(p: *const c_char) -> *mut c_char {
    let ext = unsafe { Path::new(&text(p)) }
        .extension()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    own(ext)
}

#[no_mangle]
pub extern "C" fn cyz_path_parent(p: *const c_char) -> *mut c_char {
    let parent = unsafe { Path::new(&text(p)) }
        .parent()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    own(parent)
}
