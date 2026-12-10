use std::ffi::c_int;

unsafe extern "C" {
    fn malloc_trim(pad: usize) -> c_int;
}

pub fn give_back_free_memory() {
    // SAFETY: malloc_trim takes no pointers; it only hands free heap pages back to the kernel.
    unsafe { malloc_trim(0) };
}
