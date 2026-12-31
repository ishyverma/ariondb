//! C interface. See `include/ariondb.h` for the contract of each function.
//! This is the only crate in the workspace with `unsafe` code of our own.
use ariondb::api::{envelope, Handle};
use ariondb::Error;
use serde_json::Value;
use std::ffi::{c_char, CStr, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};

/// Runs `f` and turns the outcome, even a panic, into JSON. Unwinding into C is not allowed.
fn guard(f: impl FnOnce() -> Result<Value, Error>) -> *mut c_char {
    let r = catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| Err(Error::Invalid("internal panic".into())));
    CString::new(envelope(r).to_string()).expect("JSON escapes zero bytes").into_raw()
}

/// # Safety
/// `p` must be NULL or a valid zero-terminated string.
unsafe fn text<'a>(p: *const c_char) -> Result<&'a str, Error> {
    if p.is_null() {
        return Err(Error::Invalid("NULL string".into()));
    }
    unsafe { CStr::from_ptr(p) }.to_str().map_err(|_| Error::Invalid("string is not UTF-8".into()))
}

/// # Safety
/// Strings must be valid or NULL; `db` must point to writable memory.
#[no_mangle]
pub unsafe extern "C" fn arion_open(path: *const c_char, pass: *const c_char, options: *const c_char, db: *mut *mut Handle) -> *mut c_char {
    guard(|| {
        if db.is_null() {
            return Err(Error::Invalid("db is NULL".into()));
        }
        unsafe { *db = std::ptr::null_mut() };
        let options = match options.is_null() {
            true => Value::Null,
            false => serde_json::from_str(unsafe { text(options)? }).map_err(|e| Error::Invalid(e.to_string()))?,
        };
        let h = Handle::open(unsafe { text(path)? }, unsafe { text(pass)? }, options)?;
        unsafe { *db = Box::into_raw(Box::new(h)) };
        Ok(Value::Null)
    })
}

/// # Safety
/// `db` must come from `arion_open` and not be freed yet.
#[no_mangle]
pub unsafe extern "C" fn arion_call(db: *const Handle, op: *const c_char, args: *const c_char) -> *mut c_char {
    guard(|| {
        let h = unsafe { db.as_ref() }.ok_or(Error::Closed)?;
        let args = serde_json::from_str(unsafe { text(args)? }).map_err(|e| Error::Invalid(e.to_string()))?;
        h.call(unsafe { text(op)? }, args)
    })
}

/// # Safety
/// `db` must come from `arion_open` and not be freed yet.
#[no_mangle]
pub unsafe extern "C" fn arion_close(db: *const Handle) -> *mut c_char {
    guard(|| unsafe { db.as_ref() }.ok_or(Error::Closed)?.close().map(|_| Value::Null))
}

/// # Safety
/// `db` must be NULL or come from `arion_open`, and must not be used again.
#[no_mangle]
pub unsafe extern "C" fn arion_free(db: *mut Handle) {
    if !db.is_null() {
        let _ = catch_unwind(AssertUnwindSafe(|| drop(unsafe { Box::from_raw(db) })));
    }
}

/// # Safety
/// `s` must be NULL or a string returned by this library, and must not be used again.
#[no_mangle]
pub unsafe extern "C" fn arion_free_string(s: *mut c_char) {
    if !s.is_null() {
        drop(unsafe { CString::from_raw(s) });
    }
}
