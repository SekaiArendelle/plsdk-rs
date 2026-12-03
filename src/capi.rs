//! C ABI for creating, editing, and serializing circuit experiments.
//!
//! This module is the only place where raw pointers cross the library boundary.
//! Opaque handles and returned strings are owned by the caller and must be freed
//! with the matching library function. A handle must not be used concurrently.

use std::alloc::{Layout, alloc};
use std::cell::RefCell;
use std::ffi::{CStr, CString, c_char};
use std::marker::PhantomData;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::ptr;
use std::rc::Rc;

use crate::model::enums::WireColor;
use crate::model::error::Error;
use crate::model::experiment::{CircuitExperiment, PinId};
use crate::model::plsav::element_from_json;
use crate::model::plsav::{SaveFile, Summary};
use crate::model::pyjson::Json;

const ABI_VERSION: u32 = 1;
const STATUS_OK: i32 = 0;
const STATUS_NULL_POINTER: i32 = 1;
const STATUS_INVALID_UTF8: i32 = 2;
const STATUS_MODEL_ERROR: i32 = 3;
const STATUS_IO_ERROR: i32 = 4;
const STATUS_PANICKED: i32 = 5;

/// Bytes reserved in front of an owned C string to record its length.
const LENGTH_PREFIX: usize = 8;
const PANIC_MESSAGE: &str = "panic caught at C ABI boundary";
const EMPTY_C_STRING: &[u8] = b"\0";
const PANIC_C_STRING: &[u8] = b"panic caught at C ABI boundary\0";

thread_local! {
    static LAST_ERROR: RefCell<Option<CString>> = const { RefCell::new(None) };
}

/// Opaque experiment handle. Obtain handles only through this library.
///
/// `Rc` in the marker deliberately makes the Rust type neither `Send` nor `Sync`;
/// C callers must serialize all access to each handle and must not race it with
/// `plsdk_experiment_free`.
pub struct PlsdkExperiment {
    save: SaveFile,
    _not_send_or_sync: PhantomData<Rc<()>>,
}

#[derive(Debug)]
struct ApiError {
    code: i32,
    message: String,
}

impl ApiError {
    fn null_argument(name: &str) -> Self {
        Self {
            code: STATUS_NULL_POINTER,
            message: format!("null pointer argument: {name}"),
        }
    }

    fn invalid_utf8(name: &str) -> Self {
        Self {
            code: STATUS_INVALID_UTF8,
            message: format!("argument is not valid UTF-8: {name}"),
        }
    }

    fn model(error: Error) -> Self {
        let code = if matches!(&error, Error::Io(_)) {
            STATUS_IO_ERROR
        } else {
            STATUS_MODEL_ERROR
        };
        // Do not include OS error text, which may contain paths or other caller data.
        let message = if code == STATUS_IO_ERROR {
            "I/O error".to_owned()
        } else {
            error.to_string()
        };
        Self { code, message }
    }
}

fn record_error(message: &str) {
    let safe_message = message.replace('\0', "\\0");
    if let Ok(value) = CString::new(safe_message) {
        LAST_ERROR.with(|last_error| *last_error.borrow_mut() = Some(value));
    }
}

fn clear_error() {
    LAST_ERROR.with(|last_error| *last_error.borrow_mut() = None);
}

/// Runs one ABI entry point behind a panic boundary and clears the prior error.
///
/// The panic payload is forgotten rather than dropped: its `Drop` implementation may
/// itself panic, and that second unwind would happen outside the guard, propagating
/// across the `extern "C"` boundary and aborting the process.
fn guarded<T>(fallback: T, call: impl FnOnce() -> T) -> T {
    match catch_unwind(AssertUnwindSafe(|| {
        clear_error();
        call()
    })) {
        Ok(value) => value,
        Err(payload) => {
            std::mem::forget(payload);
            // A failure while recording the fixed message must not unwind into C.
            let _ = catch_unwind(AssertUnwindSafe(|| record_error(PANIC_MESSAGE)));
            fallback
        }
    }
}

fn status_call(call: impl FnOnce() -> Result<(), ApiError>) -> i32 {
    guarded(STATUS_PANICKED, || match call() {
        Ok(()) => STATUS_OK,
        Err(error) => {
            let status = error.code;
            record_error(&error.message);
            status
        }
    })
}

fn pointer_call<T>(fallback: *mut T, call: impl FnOnce() -> Result<*mut T, ApiError>) -> *mut T {
    guarded(fallback, || match call() {
        Ok(pointer) => pointer,
        Err(error) => {
            record_error(&error.message);
            fallback
        }
    })
}

unsafe fn input_string<'a>(pointer: *const c_char, name: &str) -> Result<&'a str, ApiError> {
    if pointer.is_null() {
        return Err(ApiError::null_argument(name));
    }
    // SAFETY: The C ABI contract requires non-null string arguments to point to a
    // readable NUL-terminated byte string for the duration of this call.
    let c_string = unsafe { CStr::from_ptr(pointer) };
    c_string.to_str().map_err(|_| ApiError::invalid_utf8(name))
}

unsafe fn experiment_ref<'a>(
    pointer: *const PlsdkExperiment,
) -> Result<&'a PlsdkExperiment, ApiError> {
    if pointer.is_null() {
        return Err(ApiError::null_argument("experiment"));
    }
    // SAFETY: The caller must pass a live handle returned by this library and
    // must not concurrently mutate or free it.
    Ok(unsafe { &*pointer })
}

unsafe fn experiment_mut<'a>(
    pointer: *mut PlsdkExperiment,
) -> Result<&'a mut PlsdkExperiment, ApiError> {
    if pointer.is_null() {
        return Err(ApiError::null_argument("experiment"));
    }
    // SAFETY: The caller must pass a live, exclusively accessed handle returned
    // by this library and must not concurrently access or free it.
    Ok(unsafe { &mut *pointer })
}

fn allocate_experiment(save: SaveFile) -> Result<*mut PlsdkExperiment, ApiError> {
    let layout = Layout::new::<PlsdkExperiment>();
    // SAFETY: `layout` is the valid layout for `PlsdkExperiment`; allocation is
    // initialized below before it is exposed to the caller.
    let pointer = unsafe { alloc(layout).cast::<PlsdkExperiment>() };
    if pointer.is_null() {
        return Err(ApiError {
            code: STATUS_MODEL_ERROR,
            message: "allocation failed".to_owned(),
        });
    }
    // SAFETY: The allocation is non-null, correctly aligned, and large enough
    // for one `PlsdkExperiment`; this writes its value exactly once.
    unsafe {
        pointer.write(PlsdkExperiment {
            save,
            _not_send_or_sync: PhantomData,
        });
    }
    // SAFETY: The value was initialized in memory from the global allocator
    // using exactly the layout that Box uses for this type.
    let boxed = unsafe { Box::from_raw(pointer) };
    Ok(Box::into_raw(boxed))
}

fn new_save_file() -> SaveFile {
    SaveFile::new(CircuitExperiment::new(), Summary::new(None))
}

/// Returns the C ABI version supported by this library.
#[unsafe(no_mangle)]
pub extern "C" fn plsdk_abi_version() -> u32 {
    guarded(0, || ABI_VERSION)
}

/// Allocates an empty experiment handle.
///
/// # Ownership
/// The caller owns the returned handle and must free it exactly once with
/// [`plsdk_experiment_free`]. It must not be accessed concurrently or after it
/// has been freed.
#[unsafe(no_mangle)]
pub extern "C" fn plsdk_experiment_new() -> *mut PlsdkExperiment {
    pointer_call(ptr::null_mut(), || allocate_experiment(new_save_file()))
}

/// Frees an experiment handle. A null pointer is a no-op.
///
/// # Safety
/// `experiment` must be null or a live handle returned by this library that has
/// not already been freed. No concurrent access to the handle is permitted.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn plsdk_experiment_free(experiment: *mut PlsdkExperiment) {
    guarded((), || {
        if experiment.is_null() {
            return;
        }
        // SAFETY: The public contract requires this to be a live allocation
        // returned by `allocate_experiment`; the null case was checked above.
        drop(unsafe { Box::from_raw(experiment) });
    });
}

/// Returns the number of elements, or zero for a null handle.
///
/// # Safety
/// `experiment` must be null or a live handle returned by this library. It must
/// not be concurrently mutated or freed during this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn plsdk_experiment_element_count(
    experiment: *const PlsdkExperiment,
) -> usize {
    guarded(0, || {
        // SAFETY: The helper checks null before dereferencing; the caller
        // guarantees any non-null handle is live for this call.
        match unsafe { experiment_ref(experiment) } {
            Ok(experiment) => experiment.save.experiment.len(),
            Err(error) => {
                record_error(&error.message);
                0
            }
        }
    })
}

/// Returns the number of wires, or zero for a null handle.
///
/// # Safety
/// `experiment` must be null or a live handle returned by this library. It must
/// not be concurrently mutated or freed during this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn plsdk_experiment_wire_count(experiment: *const PlsdkExperiment) -> usize {
    guarded(0, || {
        // SAFETY: The helper checks null before dereferencing; the caller
        // guarantees any non-null handle is live for this call.
        match unsafe { experiment_ref(experiment) } {
            Ok(experiment) => experiment.save.experiment.wire_count(),
            Err(error) => {
                record_error(&error.message);
                0
            }
        }
    })
}

/// Adds an element from its `.plsav`-shaped JSON object.
///
/// # Safety
/// `experiment` must be a live handle returned by this library and exclusively
/// accessed for this call. `json` must point to a readable NUL-terminated UTF-8
/// string for the duration of the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn plsdk_experiment_add_element_json(
    experiment: *mut PlsdkExperiment,
    json: *const c_char,
) -> i32 {
    status_call(|| {
        // SAFETY: Both pointers are validated by helpers before dereferencing.
        let experiment = unsafe { experiment_mut(experiment)? };
        let json = unsafe { input_string(json, "json")? };
        let parsed_value: serde_json::Value =
            serde_json::from_str(json).map_err(|error| ApiError::model(Error::Json(error)))?;
        let element =
            element_from_json(&Json::from_serde(&parsed_value)).map_err(ApiError::model)?;
        experiment
            .save
            .experiment
            .add_element(element)
            .map_err(ApiError::model)?;
        Ok(())
    })
}

/// Adds a wire between two elements by identifier and numeric pin label.
///
/// Colour codes are 0 black, 1 blue, 2 red, 3 green, and 4 yellow.
///
/// # Safety
/// `experiment` must be a live handle returned by this library and exclusively
/// accessed for this call. Both identifiers must be readable NUL-terminated
/// UTF-8 strings for the duration of the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn plsdk_experiment_add_wire(
    experiment: *mut PlsdkExperiment,
    source_id: *const c_char,
    source_pin: u8,
    target_id: *const c_char,
    target_pin: u8,
    color: i32,
) -> i32 {
    status_call(|| {
        // SAFETY: The handle and C strings are validated by the helpers first.
        let experiment = unsafe { experiment_mut(experiment)? };
        let source_id = unsafe { input_string(source_id, "source_id")? };
        let target_id = unsafe { input_string(target_id, "target_id")? };
        let color = match color {
            0 => WireColor::Black,
            1 => WireColor::Blue,
            2 => WireColor::Red,
            3 => WireColor::Green,
            4 => WireColor::Yellow,
            _ => {
                return Err(ApiError {
                    code: STATUS_MODEL_ERROR,
                    message: format!("invalid wire color code {color}"),
                });
            }
        };
        let source = experiment
            .save
            .experiment
            .element_by_id(source_id)
            .ok_or_else(|| {
                ApiError::model(Error::ElementNotFound {
                    id: source_id.to_owned(),
                })
            })?;
        let target = experiment
            .save
            .experiment
            .element_by_id(target_id)
            .ok_or_else(|| {
                ApiError::model(Error::ElementNotFound {
                    id: target_id.to_owned(),
                })
            })?;
        experiment
            .save
            .experiment
            .add_wire(
                PinId {
                    element: source,
                    label: source_pin,
                },
                PinId {
                    element: target,
                    label: target_pin,
                },
                color,
            )
            .map_err(ApiError::model)
    })
}

/// Removes an element by identifier; incident wires are removed with it.
///
/// # Safety
/// `experiment` must be a live handle returned by this library and exclusively
/// accessed for this call. `identifier` must point to a readable NUL-terminated
/// UTF-8 string for the duration of the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn plsdk_experiment_remove_element(
    experiment: *mut PlsdkExperiment,
    identifier: *const c_char,
) -> i32 {
    status_call(|| {
        // SAFETY: The handle and C string are validated by the helpers first.
        let experiment = unsafe { experiment_mut(experiment)? };
        let identifier = unsafe { input_string(identifier, "identifier")? };
        let index = experiment
            .save
            .experiment
            .element_by_id(identifier)
            .ok_or_else(|| {
                ApiError::model(Error::ElementNotFound {
                    id: identifier.to_owned(),
                })
            })?;
        experiment
            .save
            .experiment
            .remove_element(index)
            .map_err(ApiError::model)?;
        Ok(())
    })
}

/// Serializes an experiment to a `.plsav` file at `path`.
///
/// # Safety
/// `experiment` must be a live handle returned by this library and not be
/// mutated or freed during this call. `path` must point to a readable
/// NUL-terminated UTF-8 string for the duration of the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn plsdk_experiment_save(
    experiment: *const PlsdkExperiment,
    path: *const c_char,
) -> i32 {
    status_call(|| {
        // SAFETY: Both pointers are validated by helpers before dereferencing.
        let experiment = unsafe { experiment_ref(experiment)? };
        let path = unsafe { input_string(path, "path")? };
        experiment
            .save
            .save(Path::new(path))
            .map_err(ApiError::model)
    })
}

/// Loads an experiment from a `.plsav` file, returning null on failure.
///
/// # Safety
/// `path` must point to a readable NUL-terminated UTF-8 string for the duration
/// of the call. A non-null returned handle must be freed exactly once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn plsdk_experiment_load(path: *const c_char) -> *mut PlsdkExperiment {
    pointer_call(ptr::null_mut(), || {
        // SAFETY: Null and UTF-8 validation happen before the C string is used.
        let path = unsafe { input_string(path, "path")? };
        let save = SaveFile::load(Path::new(path)).map_err(ApiError::model)?;
        allocate_experiment(save)
    })
}

/// Returns an allocated copy of the experiment subject, or null if absent or
/// not representable as a NUL-terminated C string.
///
/// Free a non-null result with [`plsdk_string_free`].
///
/// # Safety
/// `experiment` must be null or a live handle returned by this library, and it
/// must not be concurrently mutated or freed during this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn plsdk_experiment_subject(
    experiment: *const PlsdkExperiment,
) -> *mut c_char {
    pointer_call(ptr::null_mut(), || {
        // SAFETY: Null and handle validity are checked before dereferencing.
        let experiment = unsafe { experiment_ref(experiment)? };
        let Some(subject) = experiment.save.summary.subject.as_deref() else {
            return Ok(ptr::null_mut());
        };
        if subject.contains('\0') {
            return Err(ApiError {
                code: STATUS_MODEL_ERROR,
                message: "experiment subject contains an interior NUL".to_owned(),
            });
        }
        Ok(into_owned_string(subject.to_owned()))
    })
}

/// Converts an owned `String` into a C string that remembers its own length.
///
/// The returned pointer points just past an eight-byte little-endian length prefix, so
/// [`free_owned_string`] can reconstruct the allocation without trusting the NUL
/// position. A caller that overwrites the terminating NUL (or any other byte) therefore
/// cannot make the free undefined behaviour.
fn into_owned_string(value: String) -> *mut c_char {
    let bytes = value.into_bytes();
    let capacity = LENGTH_PREFIX + bytes.len() + 1;
    let mut buffer = Vec::with_capacity(capacity);
    buffer.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
    buffer.extend_from_slice(&bytes);
    buffer.push(0);
    debug_assert_eq!(buffer.len(), capacity);
    let base = buffer.as_mut_ptr();
    std::mem::forget(buffer);
    // SAFETY: `base` owns a `capacity`-byte allocation and the prefix is initialised.
    unsafe { base.add(LENGTH_PREFIX).cast::<c_char>() }
}

/// Frees a pointer produced by [`into_owned_string`].
///
/// # Safety
/// `string` must be null or a pointer returned by an allocating function of this
/// library, and must be freed at most once.
unsafe fn free_owned_string(string: *mut c_char) {
    if string.is_null() {
        return;
    }
    // SAFETY: The caller contract guarantees a pointer from `into_owned_string`, whose
    // eight bytes before the payload hold the payload length.
    unsafe {
        let base = string.cast::<u8>().sub(LENGTH_PREFIX);
        let length_bytes: [u8; 8] = std::ptr::read(base.cast::<[u8; 8]>());
        let length = usize::try_from(u64::from_le_bytes(length_bytes)).unwrap_or(0);
        drop(Vec::from_raw_parts(
            base,
            LENGTH_PREFIX + length + 1,
            LENGTH_PREFIX + length + 1,
        ));
    }
}

/// Frees a string returned by this library. A null pointer is a no-op.
///
/// # Safety
/// `string` must be null or a pointer returned by an allocating function of this
/// library (`plsdk_experiment_subject`), and must be freed at most once. Pointers
/// returned by `plsdk_last_error` are borrowed and must never be passed here. The
/// allocation length is stored separately, so the caller may modify the returned bytes,
/// but doing so is pointless: the content is already decoded on the Rust side.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn plsdk_string_free(string: *mut c_char) {
    guarded((), || {
        // SAFETY: Guarded by this function's contract; `free_owned_string` tolerates
        // callers that edited the bytes, including the terminating NUL.
        unsafe { free_owned_string(string) };
    });
}

/// Returns this thread's most recent error message, or a static empty string.
///
/// The pointer is borrowed and must not be freed. It stays valid until the next ABI call
/// on this thread or until the thread exits, whichever comes first; copy the text if it
/// must outlive either event.
#[unsafe(no_mangle)]
pub extern "C" fn plsdk_last_error() -> *const c_char {
    match catch_unwind(AssertUnwindSafe(|| {
        LAST_ERROR.with(|last_error| {
            let value = last_error.borrow();
            value
                .as_ref()
                .map_or(EMPTY_C_STRING.as_ptr().cast::<c_char>(), |error| {
                    error.as_ptr()
                })
        })
    })) {
        Ok(pointer) => pointer,
        Err(payload) => {
            // The payload may have a panicking destructor; never drop it here.
            std::mem::forget(payload);
            PANIC_C_STRING.as_ptr().cast::<c_char>()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ApiError, STATUS_INVALID_UTF8, STATUS_MODEL_ERROR};

    #[test]
    fn api_errors_use_only_their_public_status_codes() {
        assert_eq!(ApiError::invalid_utf8("json").code, STATUS_INVALID_UTF8);
        assert_eq!(
            ApiError::model(crate::model::error::Error::ElementIndexExhausted).code,
            STATUS_MODEL_ERROR
        );
    }
}
