#![allow(unsafe_code)]

use std::ffi::{CStr, CString, c_char};
use std::path::PathBuf;

use plsdk::capi::{
    PlsdkExperiment, plsdk_abi_version, plsdk_experiment_add_element_json,
    plsdk_experiment_add_wire, plsdk_experiment_element_count, plsdk_experiment_free,
    plsdk_experiment_load, plsdk_experiment_new, plsdk_experiment_remove_element,
    plsdk_experiment_save, plsdk_experiment_subject, plsdk_experiment_wire_count, plsdk_last_error,
    plsdk_string_free,
};
use plsdk::model::experiment::CircuitExperiment;
use plsdk::model::plsav::{SaveFile, Summary};

fn temp_path(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("plsdk-c-api-{name}-{}.plsav", uuid::Uuid::new_v4()))
}

fn last_error_text() -> String {
    // SAFETY: `plsdk_last_error` returns a library-owned, NUL-terminated string
    // that remains valid until the next ABI call on this thread.
    let pointer = plsdk_last_error();
    assert!(!pointer.is_null());
    // SAFETY: Pointer validity and NUL termination are guaranteed by the API.
    unsafe { CStr::from_ptr(pointer) }
        .to_str()
        .expect("last error is UTF-8")
        .to_owned()
}

fn add_switches(experiment: *mut PlsdkExperiment) {
    let simple = CString::new(
        r#"{"ModelID":"Simple Switch","Identifier":"switch-a","Position":"0.0,0.0,0.0","Rotation":"0.0,0.0,0.0","Properties":{"开关":0,"锁定":1},"Label":"simple"}"#,
    )
    .expect("simple switch JSON has no NUL");
    let spdt = CString::new(
        r#"{"ModelID":"SPDT Switch","Identifier":"switch-b","Position":"1.0,0.0,0.0","Rotation":"0.0,0.0,0.0","Properties":{"开关":1,"锁定":1},"Label":"spdt"}"#,
    )
    .expect("SPDT switch JSON has no NUL");
    // SAFETY: `experiment` is a live handle and each CString remains alive for
    // the duration of the corresponding call.
    assert_eq!(
        unsafe { plsdk_experiment_add_element_json(experiment, simple.as_ptr()) },
        0
    );
    // SAFETY: Same validity guarantees as the preceding call.
    assert_eq!(
        unsafe { plsdk_experiment_add_element_json(experiment, spdt.as_ptr()) },
        0
    );
}

fn assert_counts(experiment: *const PlsdkExperiment, elements: usize, wires: usize) {
    // SAFETY: The caller supplies a live handle for the duration of each call.
    assert_eq!(
        unsafe { plsdk_experiment_element_count(experiment) },
        elements
    );
    // SAFETY: The caller supplies a live handle for the duration of each call.
    assert_eq!(unsafe { plsdk_experiment_wire_count(experiment) }, wires);
}

#[test]
fn version_and_new_experiment_counts() {
    assert_eq!(plsdk_abi_version(), 1);
    let experiment = plsdk_experiment_new();
    assert!(!experiment.is_null());
    assert_counts(experiment, 0, 0);
    // SAFETY: This is a live handle returned above and is freed exactly once.
    unsafe { plsdk_experiment_free(experiment) };
}

#[test]
fn elements_wires_save_load_and_subject_round_trip() {
    let experiment = plsdk_experiment_new();
    assert!(!experiment.is_null());
    add_switches(experiment);

    let source = CString::new("switch-a").expect("source id");
    let target = CString::new("switch-b").expect("target id");
    // SAFETY: The handle is live and both identifiers are valid C strings.
    assert_eq!(
        unsafe { plsdk_experiment_add_wire(experiment, source.as_ptr(), 0, target.as_ptr(), 0, 2) },
        0
    );
    assert_counts(experiment, 2, 1);

    let path = temp_path("elements");
    let path_c = CString::new(path.to_str().expect("temporary path is UTF-8"))
        .expect("path contains no NUL");
    // SAFETY: The live experiment and path string remain valid through the call.
    assert_eq!(
        unsafe { plsdk_experiment_save(experiment, path_c.as_ptr()) },
        0
    );
    // SAFETY: The path string remains valid through the call.
    let loaded = unsafe { plsdk_experiment_load(path_c.as_ptr()) };
    assert!(!loaded.is_null(), "{}", last_error_text());
    assert_counts(loaded, 2, 1);
    // New experiments start with no subject, and an absent subject remains absent.
    // SAFETY: The handle is live; a null result for absent subject is not owned.
    assert!(unsafe { plsdk_experiment_subject(loaded) }.is_null());
    // SAFETY: Both loaded and original are live handles and are freed once.
    unsafe {
        plsdk_experiment_free(loaded);
        plsdk_experiment_free(experiment);
    }
    std::fs::remove_file(&path).expect("remove saved experiment");

    // The C surface has no subject setter. Load a subject-bearing save created
    // through the Rust model API, then check that C load/save/load preserves it.
    let subject_path = temp_path("subject-input");
    let subject_output_path = temp_path("subject-output");
    SaveFile::new(
        CircuitExperiment::new(),
        Summary::new(Some("C ABI subject round-trip".to_owned())),
    )
    .save(&subject_path)
    .expect("write subject-bearing fixture");
    let subject_path_c = CString::new(
        subject_path
            .to_str()
            .expect("subject fixture path is UTF-8"),
    )
    .expect("path contains no NUL");
    // SAFETY: The path string is valid and points to a save created above.
    let with_subject = unsafe { plsdk_experiment_load(subject_path_c.as_ptr()) };
    assert!(!with_subject.is_null(), "{}", last_error_text());
    // SAFETY: The loaded handle is live.
    let subject = unsafe { plsdk_experiment_subject(with_subject) };
    assert!(!subject.is_null());
    // SAFETY: The library returns an owned, NUL-terminated UTF-8 string.
    assert_eq!(
        unsafe { CStr::from_ptr(subject) }.to_str().unwrap(),
        "C ABI subject round-trip"
    );

    let output_path_c = CString::new(
        subject_output_path
            .to_str()
            .expect("subject output path is UTF-8"),
    )
    .expect("path contains no NUL");
    // SAFETY: Both the live handle and path string are valid through the call.
    assert_eq!(
        unsafe { plsdk_experiment_save(with_subject, output_path_c.as_ptr()) },
        0
    );
    // SAFETY: The returned subject string belongs to this library and is freed once.
    unsafe { plsdk_string_free(subject) };
    // SAFETY: Path string remains valid through the call.
    let reloaded = unsafe { plsdk_experiment_load(output_path_c.as_ptr()) };
    assert!(!reloaded.is_null(), "{}", last_error_text());
    // SAFETY: The loaded handle is live.
    let reloaded_subject = unsafe { plsdk_experiment_subject(reloaded) };
    assert!(!reloaded_subject.is_null());
    // SAFETY: The library returned an owned, NUL-terminated UTF-8 string.
    assert_eq!(
        unsafe { CStr::from_ptr(reloaded_subject) }
            .to_str()
            .unwrap(),
        "C ABI subject round-trip"
    );
    // SAFETY: Each returned string and handle is released exactly once.
    unsafe {
        plsdk_string_free(reloaded_subject);
        plsdk_experiment_free(with_subject);
        plsdk_experiment_free(reloaded);
    }
    std::fs::remove_file(&subject_path).expect("remove subject input");
    std::fs::remove_file(&subject_output_path).expect("remove subject output");
}

#[test]
fn null_malformed_and_unknown_model_inputs_report_errors() {
    let valid = CString::new(
        r#"{"ModelID":"Simple Switch","Identifier":"unused","Position":"0.0,0.0,0.0","Rotation":"0.0,0.0,0.0","Properties":{"开关":0,"锁定":1},"Label":null}"#,
    )
    .expect("JSON has no NUL");
    // SAFETY: The experiment argument is intentionally null and the JSON is a
    // valid C string; null pointer errors are part of this ABI's contract.
    assert_eq!(
        unsafe { plsdk_experiment_add_element_json(std::ptr::null_mut(), valid.as_ptr()) },
        1
    );
    assert!(!last_error_text().is_empty());

    let experiment = plsdk_experiment_new();
    assert!(!experiment.is_null());
    // SAFETY: The handle is live; the JSON argument is intentionally null.
    assert_eq!(
        unsafe { plsdk_experiment_add_element_json(experiment, std::ptr::null()) },
        1
    );
    assert!(!last_error_text().is_empty());

    let malformed = CString::new("{not json").expect("malformed JSON has no NUL");
    // SAFETY: The handle is live and malformed JSON is a valid C string.
    assert_eq!(
        unsafe { plsdk_experiment_add_element_json(experiment, malformed.as_ptr()) },
        3
    );
    assert!(!last_error_text().is_empty());

    let unknown = CString::new(
        r#"{"ModelID":"Unknown Part","Identifier":"unknown","Position":"0,0,0","Rotation":"0,0,0","Properties":{},"Label":null}"#,
    )
    .expect("JSON has no NUL");
    // SAFETY: The handle is live and the unknown model payload is a valid C string.
    assert_eq!(
        unsafe { plsdk_experiment_add_element_json(experiment, unknown.as_ptr()) },
        3
    );
    assert!(!last_error_text().is_empty());
    // SAFETY: This is a live handle returned above and is freed exactly once.
    unsafe { plsdk_experiment_free(experiment) };
}

#[test]
fn removing_an_element_removes_incident_wires() {
    let experiment = plsdk_experiment_new();
    assert!(!experiment.is_null());
    add_switches(experiment);
    let source = CString::new("switch-a").expect("source id");
    let target = CString::new("switch-b").expect("target id");
    // SAFETY: The handle and identifiers are valid for the call.
    assert_eq!(
        unsafe { plsdk_experiment_add_wire(experiment, source.as_ptr(), 0, target.as_ptr(), 1, 0) },
        0
    );
    assert_counts(experiment, 2, 1);

    // SAFETY: The handle is live and identifier is a valid C string.
    assert_eq!(
        unsafe { plsdk_experiment_remove_element(experiment, source.as_ptr()) },
        0
    );
    assert_counts(experiment, 1, 0);
    // SAFETY: This is a live handle returned above and is freed exactly once.
    unsafe { plsdk_experiment_free(experiment) };
}

#[test]
fn invalid_utf8_is_rejected() {
    let experiment = plsdk_experiment_new();
    assert!(!experiment.is_null());
    let invalid_utf8 = [0xff_u8, 0];
    // SAFETY: The byte array is NUL-terminated and readable; it intentionally
    // contains invalid UTF-8 to verify status code 2.
    assert_eq!(
        unsafe {
            plsdk_experiment_add_element_json(experiment, invalid_utf8.as_ptr().cast::<c_char>())
        },
        2
    );
    assert!(!last_error_text().is_empty());
    // SAFETY: This is a live handle returned above and is freed exactly once.
    unsafe { plsdk_experiment_free(experiment) };
}

#[test]
fn freeing_a_null_string_is_a_no_op() {
    // SAFETY: The API explicitly accepts a null string pointer.
    unsafe { plsdk_string_free(std::ptr::null_mut()) };
}

#[test]
fn null_handles_and_strings_are_rejected_everywhere() {
    let json = CString::new("{}").expect("literal");
    let id = CString::new("x").expect("literal");
    let path = CString::new("x.plsav").expect("literal");
    let experiment = plsdk_experiment_new();
    assert!(!experiment.is_null());

    // SAFETY: Every pointer argument below is null; the API must return its documented
    // failure value without dereferencing them. `experiment` is live and freed below.
    unsafe {
        assert_eq!(plsdk_experiment_element_count(std::ptr::null()), 0);
        assert_eq!(plsdk_experiment_wire_count(std::ptr::null()), 0);
        assert_eq!(
            plsdk_experiment_add_element_json(std::ptr::null_mut(), json.as_ptr()),
            1
        );
        assert_eq!(
            plsdk_experiment_add_element_json(experiment, std::ptr::null()),
            1
        );
        assert_eq!(
            plsdk_experiment_add_wire(experiment, std::ptr::null(), 0, id.as_ptr(), 0, 1),
            1
        );
        assert_eq!(
            plsdk_experiment_remove_element(std::ptr::null_mut(), id.as_ptr()),
            1
        );
        assert_eq!(plsdk_experiment_save(std::ptr::null(), path.as_ptr()), 1);
        assert!(plsdk_experiment_subject(std::ptr::null()).is_null());
        assert!(plsdk_experiment_load(std::ptr::null()).is_null());
        // Every failed call above recorded a message; check before the closing free,
        // because a successful call clears the thread-local error.
        assert!(!last_error_text().is_empty());
        // SAFETY: This is a live handle returned above and is freed exactly once.
        plsdk_experiment_free(experiment);
    }
}

#[test]
fn invalid_utf8_identifiers_and_paths_are_rejected() {
    let experiment = plsdk_experiment_new();
    assert!(!experiment.is_null());
    add_switches(experiment);

    let invalid = [0xff_u8, 0];
    // SAFETY: The byte arrays are NUL-terminated and readable; they intentionally hold
    // invalid UTF-8 to exercise status code 2.
    unsafe {
        assert_eq!(
            plsdk_experiment_add_wire(
                experiment,
                invalid.as_ptr().cast::<c_char>(),
                0,
                invalid.as_ptr().cast::<c_char>(),
                0,
                1
            ),
            2
        );
        assert_eq!(
            plsdk_experiment_save(experiment, invalid.as_ptr().cast::<c_char>()),
            2
        );
        assert!(plsdk_experiment_load(invalid.as_ptr().cast::<c_char>()).is_null());
    }
    // SAFETY: This is a live handle returned above and is freed exactly once.
    unsafe { plsdk_experiment_free(experiment) };
}

#[test]
fn invalid_pins_colours_duplicates_and_io_failures_are_reported() {
    let experiment = plsdk_experiment_new();
    assert!(!experiment.is_null());
    add_switches(experiment);
    let a = CString::new("switch-a").expect("id");
    let b = CString::new("switch-b").expect("id");
    let directory = CString::new(std::env::temp_dir().to_string_lossy().as_bytes()).expect("path");

    // SAFETY: The handle and identifiers are valid; the arguments are intentionally
    // invalid to exercise the model-error paths.
    unsafe {
        // Pin label 9 does not exist on a two-pin switch.
        assert_eq!(
            plsdk_experiment_add_wire(experiment, a.as_ptr(), 9, b.as_ptr(), 0, 1),
            3
        );
        // Colour 9 is outside the five wire colours.
        assert_eq!(
            plsdk_experiment_add_wire(experiment, a.as_ptr(), 0, b.as_ptr(), 1, 9),
            3
        );
        // A wire may only be created once.
        assert_eq!(
            plsdk_experiment_add_wire(experiment, a.as_ptr(), 0, b.as_ptr(), 1, 1),
            0
        );
        assert_eq!(
            plsdk_experiment_add_wire(experiment, a.as_ptr(), 0, b.as_ptr(), 1, 1),
            3
        );
        // A duplicate element identifier is rejected.
        let duplicate = CString::new(
            r#"{"ModelID":"Simple Switch","Identifier":"switch-a","Position":"9.0,9.0,9.0","Rotation":"0.0,0.0,0.0","Properties":{"开关":0,"锁定":1}}"#,
        )
        .expect("json");
        assert_eq!(
            plsdk_experiment_add_element_json(experiment, duplicate.as_ptr()),
            3
        );
        // Saving into a directory path fails with the I/O status.
        assert_eq!(
            plsdk_experiment_save(experiment, directory.as_ptr()),
            4
        );
    }

    // SAFETY: This is a live handle returned above and is freed exactly once.
    unsafe { plsdk_experiment_free(experiment) };
}

#[test]
fn success_clears_the_previous_error() {
    let experiment = plsdk_experiment_new();
    assert!(!experiment.is_null());
    // SAFETY: Null handle is intentionally passed to provoke an error.
    unsafe {
        assert_eq!(
            plsdk_experiment_add_element_json(std::ptr::null_mut(), std::ptr::null()),
            1
        );
    }
    assert!(!last_error_text().is_empty());

    // SAFETY: The handle is live and the identifier is valid.
    assert_eq!(
        unsafe {
            plsdk_experiment_remove_element(
                experiment,
                CString::new("absent").expect("id").as_ptr(),
            )
        },
        3
    );
    // A successful call clears the error.
    assert_eq!(
        unsafe { plsdk_experiment_element_count(experiment) },
        0
    );
    assert!(last_error_text().is_empty());
    // SAFETY: This is a live handle returned above and is freed exactly once.
    unsafe { plsdk_experiment_free(experiment) };
}

#[test]
fn subject_outlives_its_experiment_until_freed() {
    let golden = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("golden")
        .join("switches.plsav");
    let path = CString::new(golden.to_string_lossy().as_bytes()).expect("path");

    // SAFETY: The path is a valid NUL-terminated string naming a fixture file.
    let experiment = unsafe { plsdk_experiment_load(path.as_ptr()) };
    assert!(!experiment.is_null(), "golden fixture must load");

    // SAFETY: The handle is live and the returned pointer is owned by the caller.
    let subject = unsafe { plsdk_experiment_subject(experiment) };
    assert!(!subject.is_null(), "fixture has a subject");

    // Freeing the experiment must not invalidate the string, whose allocation is
    // independent of the handle.
    // SAFETY: This is a live handle returned above and is freed exactly once.
    unsafe { plsdk_experiment_free(experiment) };

    // SAFETY: The pointer is still owned by the caller and was not freed yet.
    let text = unsafe { CStr::from_ptr(subject) };
    assert_eq!(text.to_str().expect("UTF-8 subject"), "switches");

    // SAFETY: The pointer came from `plsdk_experiment_subject` and is freed once.
    unsafe { plsdk_string_free(subject) };
}

