# plsdk-rs

A Rust SDK for [Physics-Lab-AR](https://github.com/Physics-Lab-AR), and a redesign of the
Python `physicslab` client rather than a translation of it. Elements are a tagged enum
instead of a class hierarchy, errors are typed values instead of exception trees,
serialisation is driven by explicit writers instead of duck-typed dictionaries, and the
HTTP client is one blocking object instead of a thread pool.

## What is here

| Path | Contents |
| --- | --- |
| `src/graph.rs` | ordered undirected graph used for wiring |
| `src/model/` | coordinates, enums, the 87-element catalog, `CircuitExperiment`, `.plsav` serialisation |
| `src/net/` | blocking client: token/email login, profile, experiment fetch and upload |
| `src/capi.rs`, `include/plsdk.h` | C ABI (`cdylib` + `staticlib`) |
| `python/` | CPython bindings over the C ABI (`ctypes`) |
| `src/main.rs` | `plsdk` CLI smoke tool |
| `docs/DESIGN.md` | type contracts, invariants, parity rules |
| `docs/ROADMAP.md` | phase status and known limits |
| `docs/survey/` | condensed notes about the Python original |
| `tools/` | generators that derive fixtures from the reference library |

## Build

```sh
cargo build --release      # library, CLI, cdylib and staticlib
cargo test                 # offline: skips live tests when secrets.toml is absent
cargo clippy --all-targets -- -D warnings
```

## Library usage

```rust
use plsdk::model::element::catalog::ParamsSwitchState;
use plsdk::model::element::{Element, ElementKind};
use plsdk::model::enums::SwitchState;
use plsdk::model::experiment::CircuitExperiment;
use plsdk::model::plsav::{SaveFile, Summary};
use plsdk::model::Position;

let mut experiment = CircuitExperiment::new();
let switch = Element::new(
    ElementKind::SimpleSwitch(ParamsSwitchState { switch_state: SwitchState::On }),
    Position::new(0.0, 0.0, 0.0),
);
experiment.add_element(switch)?;

SaveFile::new(experiment, Summary::new(Some("demo".to_owned())))
    .save(std::path::Path::new("demo.plsav"))?;
```

The `plsdk` binary does the same without writing code:

```sh
cargo run -- demo demo.plsav
cargo run -- show demo.plsav
```

## C

Build the release artifacts, then compile against `include/plsdk.h` and link
`plsdk.dll`/`plsdk.lib` (Windows) or `libplsdk.so`/`libplsdk.a` (Unix). Handles are opaque,
every status code is documented in the header, and `plsdk_last_error()` returns a borrowed
per-thread message.

## Python

```sh
cargo build --release
uv run --with pytest pytest python/tests -q
```

```python
from plsdk import Experiment
from plsdk.elements import SimpleSwitch

left, right = SimpleSwitch(position=(0, 0, 0)), SimpleSwitch(position=(1, 0, 0))
with Experiment() as experiment:
    experiment.add_element(left)
    experiment.add_element(right)
    experiment.add_wire(left["Identifier"], 0, right["Identifier"], 1, color="red")
    experiment.save("demo.plsav")
```

## Live API tests

`tests/live_api.rs` reads a gitignored `secrets.toml` at the repository root:

```toml
nickname = "..."
token = "..."
auth_code = "..."
```

Without the file those tests skip, so the suite never needs network access or credentials.
The default live tests only read (login, profile refresh, anonymous rejection); the
mutating upload test runs only with `PLSDK_LIVE_UPLOAD=1`. Credentials must never be
committed, printed, or embedded in test output.

## Parity with the Python original

`tests/golden/*.plsav` are produced by the Python library. The Rust side loads and
re-saves each one and compares them with a comparator that ignores timestamps, compares
numbers numerically, and compares coordinate strings by value (Rust writes `0.0,180.0,0.0`
where Python writes `0,180,0`). `tests/element_catalog.rs` re-derives every element's
reference `as_dict()` payload from the Rust model.

Known limits are tracked in `docs/ROADMAP.md`.
