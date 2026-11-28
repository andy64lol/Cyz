use std::ffi::CStr;
use std::os::raw::c_char;

unsafe fn text<'a>(s: *const c_char) -> &'a [u8] {
    if s.is_null() {
        &[]
    } else {
        CStr::from_ptr(s).to_bytes()
    }
}

#[no_mangle]
pub extern "C" fn cyz_hash_fnv1a64(s: *const c_char) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for byte in unsafe { text(s) } {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x100000001b3u64);
    }
    hash
}

#[no_mangle]
pub extern "C" fn cyz_hash_djb2(s: *const c_char) -> u64 {
    let mut hash = 5381u64;
    for byte in unsafe { text(s) } {
        hash = hash.wrapping_mul(33).wrapping_add(*byte as u64);
    }
    hash
}
