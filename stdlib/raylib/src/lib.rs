use raylib::prelude::*;
use std::ffi::{CStr, CString};
use std::os::raw::c_char;

#[no_mangle]
pub extern "C" fn cyz_raylib_init_window(w: i32, h: i32, title: *const c_char) {
    let t = unsafe { CStr::from_ptr(title) }.to_str().unwrap_or("cyz");
    let (mut rl, thread) = raylib::init().size(w, h).title(t).build();
    // store globally? For simplicity, run a frame loop is caller's job; here just init and close.
    let _ = (rl, thread);
}

#[no_mangle]
pub extern "C" fn cyz_raylib_close_window() {}

#[no_mangle]
pub extern "C" fn cyz_raylib_window_should_close() -> i32 { 0 }
