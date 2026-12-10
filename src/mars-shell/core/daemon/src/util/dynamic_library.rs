use std::ffi::CStr;
use std::ffi::c_char;
use std::ffi::c_int;
use std::ffi::c_void;
use std::ptr::NonNull;

use thiserror::Error;

const RTLD_NOW: c_int = 2;

unsafe extern "C" {
    fn dlopen(file: *const c_char, mode: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    fn dlclose(handle: *mut c_void) -> c_int;
}

#[derive(Debug, Error)]
pub enum LoadError {
    #[error("{0} isn't there")]
    LibraryMissing(String),
    #[error("{library} has no {symbol}")]
    SymbolMissing { library: String, symbol: String },
}

pub struct DynamicLibrary {
    name: &'static CStr,
    handle: NonNull<c_void>,
}

impl DynamicLibrary {
    pub fn open(name: &'static CStr) -> Result<DynamicLibrary, LoadError> {
        // SAFETY: a C string and a valid mode; loading a system library runs no code of ours.
        let handle = unsafe { dlopen(name.as_ptr(), RTLD_NOW) };
        let handle = NonNull::new(handle)
            .ok_or_else(|| LoadError::LibraryMissing(name.to_string_lossy().into_owned()))?;
        Ok(DynamicLibrary { name, handle })
    }

    pub fn symbol(&self, symbol: &CStr) -> Result<*mut c_void, LoadError> {
        // SAFETY: the handle is a live dlopen handle and symbol a C string.
        let found = unsafe { dlsym(self.handle.as_ptr(), symbol.as_ptr()) };
        if found.is_null() {
            return Err(LoadError::SymbolMissing {
                library: self.name.to_string_lossy().into_owned(),
                symbol: symbol.to_string_lossy().into_owned(),
            });
        }
        Ok(found)
    }
}

impl Drop for DynamicLibrary {
    fn drop(&mut self) {
        // SAFETY: the handle came from dlopen and is closed once, after its owner's last call.
        unsafe { dlclose(self.handle.as_ptr()) };
    }
}
