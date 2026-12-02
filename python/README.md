# Python bindings

This directory contains a thin Python 3.11+ wrapper over the Rust SDK's C ABI
in `include/plsdk.h`. The wrapper uses only the Python standard library at
runtime; it does not add a PyO3 crate or another extension build chain.

## Build and test

From the repository root, build the native shared library:

```sh
cargo build --release
```

Then install/use pytest for the Python integration tests:

```sh
uv run --with pytest pytest python/tests -q
```

By default, the wrapper loads `target/release/plsdk.dll` on Windows,
`target/release/libplsdk.so` on Linux, or `target/release/libplsdk.dylib` on
macOS. Set `PLSDK_LIB` to override this location.

`import plsdk` loads the native library and checks the ABI version immediately, so
the library must exist before the package can be imported; the loader raises a
message naming the expected path and the `cargo build --release` command when it
is missing. This is deliberate: failing at import beats failing mid-operation with
a partially built experiment.

The generated element factories in `plsdk/elements.py` come from
`tests/fixtures/elements.json`. Regenerate them after updating that fixture with:

```sh
python tools/gen_python_elements.py
```

Factories such as `SimpleSwitch(...)` return `.plsav`-shaped dictionaries and
can be passed directly to `Experiment.add_element()`.

## ctypes boundary and ownership

`Experiment` owns exactly one opaque native handle. `close()` is idempotent,
context-manager exit releases the handle, and `__del__` is a final safety net.
`Experiment.load()` adopts the handle returned by the C API. Do not use a closed
experiment. Native handles are not thread-safe; callers must serialize access
and must not use a handle concurrently from multiple threads.

Input strings are encoded as UTF-8 and borrowed only for the duration of each C
call. Non-zero C status codes raise `PlsdkError` using the thread-local
`plsdk_last_error()` message. The `subject` getter returns a newly allocated C
string when present; the wrapper copies it into a Python string and always
releases it with `plsdk_string_free()`. The current C ABI provides no subject
setter, so `Experiment.subject` is read-only.

The binding does not expose a separate `SaveFile` type. Save/load operations
are methods on `Experiment`.
