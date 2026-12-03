# Design — `plsdk-rs`

Rust redesign of the `physicslab` Python client (Physics-Lab-AR). This document is the
authority for type contracts and invariants; the Python original is the authority for
wire-format compatibility.

The rewrite is a redesign, not a translation:

| Python original | `plsdk-rs` |
| --- | --- |
| `CircuitBase` + ~70 subclasses, dispatched through `abc`/`isinstance` | one `ElementKind` enum, matched with `match`; no trait objects |
| `Pin` objects that hold a back-reference to their element | `PinId { element: ElementIdx, label: PinLabel }`, a `Copy` value |
| exceptions raised across the API | one typed error enum per module, `Result<T>` everywhere |
| `dict` hierarchies built by hand, `json.dumps` for the status save | typed serde structs plus a small Python-compatible JSON writer |
| `UndirectedGraph[Pin, WireInfo]` vendored from PyPI | `graph::UndirectedGraph<K, V>` with an order-preserving adjacency map |
| `urllib` + ad-hoc dicts + a thread pool | blocking `net::Client` owning config, auth, and typed responses |

## Scope

Implemented: the undirected graph container, the circuit element model, `CircuitExperiment`,
`.plsav` read/write, and the HTTP client (auth, profile, save upload/download).

Not implemented: celestial, electromagnetism, and quantum-physics modules, the community
iteration APIs (comments, notifications, relations, avatars), the publishing workflow, and
the docs site. The module boundaries leave room for them; nothing here depends on their
absence.

## Crate layout

Single package `plsdk-rs`, library target `plsdk` plus a `plsdk` binary used as a manual
end-to-end smoke tool.

```text
src/
  lib.rs               re-exports, crate-level docs
  graph.rs             generic undirected graph container
  model/
    mod.rs
    error.rs           model::Error
    coords.rs          Position, Rotation
    enums.rs           wire colour, switch states, tags, experiment kind
    element/
      mod.rs           Element, ElementKind, ElementMeta, PinId, pin tables
      basic.rs         switches, bulbs, motors, ...
      logic.rs         logic gates and digital elements
      sensor.rs        sensors
      artificial.rs    composite / user-built elements
    experiment.rs      CircuitExperiment: arena + lookup indices + wire graph
    plsav/
      mod.rs           SaveFile, ExperimentEnvelope, Summary, CameraSave
      pyjson.rs        Python-compatible JSON emission and parsing helpers
  net/
    mod.rs             re-exports
    error.rs           net::Error
    client.rs          blocking Client
    auth.rs            token / email / anonymous login
    types.rs           User, ApiStatus, typed payloads
tests/
  golden/              reference .plsav files produced by the Python library
  golden_plsav.rs      round-trip parity against those files
  live_api.rs          gated integration test against the real API
```

## Ownership model

### Elements

An element is a value:

```rust
pub struct Element {
    pub meta: ElementMeta,
    pub kind: ElementKind,
}

pub struct ElementMeta {
    pub id: Identifier,        // UUID string; stable across reloads, referenced by wires
    pub position: Position,
    pub rotation: Rotation,
    pub locked: bool,
    pub label: Option<String>,
}

pub enum ElementKind {
    SimpleSwitch { state: SwitchState },
    SpdtSwitch { state: PdtSwitchState },
    // ... one variant per ModelID, payload = only the per-type state
}
```

Shared fields live once in `ElementMeta` rather than being repeated in every variant, so a
new common field does not touch every variant. Per-type behaviour (pin table, serialised
`Properties`, human name) is a `match` on `kind` in one place per concern, which keeps the
compiler able to prove exhaustiveness when a variant is added.

Elements that own child elements (composite elements) carry `Vec<Element>` in their variant
payload; wires between children are part of the parent experiment's wire graph, addressed by
the child pin ids. If a child element type must be stored heterogeneously, it is a
`Box<[Element]>`, never a `Box<dyn Trait>`.

### Arena and pin identity

`CircuitExperiment` stores elements in an insertion-ordered arena with tombstoned removal:

```rust
struct Arena { slots: Vec<Option<Element>>, free: Vec<ElementIdx> }
```

`ElementIdx(u32)` stays valid for the lifetime of the experiment even after removals, so
`PinId` values already stored in the wire graph never dangle. Both the removal tombstone and
the free list are deliberate: reusing indices would silently re-point old `PinId`s.

Wires:

```rust
pub struct PinId { pub element: ElementIdx, pub label: PinLabel }
pub struct WireInfo { pub color: WireColor }
graph: UndirectedGraph<PinId, WireInfo>
```

Lookups keep three indices: `HashMap<Identifier, ElementIdx>` for id lookup,
`HashMap<PositionKey, ElementIdx>` for the Python-compatible position lookup (first writer
wins, matching `dict` semantics), and the arena's insertion order for stable iteration.

Removing an element removes every incident wire in the same operation: the graph owns the
edges, so the invariant "no wire references a missing element" is enforced in one place.

### Cost notes

`Identifier` is a `String` because UUIDs from existing saves must be preserved verbatim.
Pin ids are `Copy` and small; the wire graph therefore stores no strings. Cloning an
`Element` clones its UUID and label strings; that is documented at the API boundary and is
only required by `merge` and by load/round-trip tests.

## Errors

No `panic!` on caller input, no sentinel values. Each module exposes one enum:

```rust
// graph
pub enum GraphError<K> {
    NodeExists(K), NodeNotFound(K),
    EdgeExists(K, K), EdgeNotFound(K, K), SelfLoop(K),
}

// model
pub enum Error {
    DuplicateIdentifier(String),
    ElementNotFound { /* by id / by position / by index */ },
    SamePinWire(PinId),
    UnknownModelId(String),
    InvalidSave(String),   // structural problems while loading
    Io(std::io::Error),
    Json(serde_json::Error),
}

// net
pub enum Error {
    Status { code: u16, message: String },
    Api { code: Option<i64>, message: String },
    Unauthorized,
    RateLimited { retry_after: Option<Duration> },
    Transport(String),
    Decode(serde_json::Error),
}
```

Graph errors are generic over the key so callers can report the offending pin; the model
layer maps them into `model::Error` at the boundary it exposes.

## Serialisation contract

A `.plsav` file is JSON. Two of its fields (`Experiment.StatusSave`, `Experiment.CameraSave`)
are themselves JSON *strings*, produced by `json.dumps` with defaults: `ensure_ascii=True`
(so every non-ASCII character is `\uXXXX`), separators `", "` and `": "`, no trailing
whitespace. Reproducing those strings byte-for-byte requires a Python-compatible writer, not
`serde_json::to_string`.

Parity rule: for a fixed element list, wire list and identifiers, the parsed JSON trees of
`StatusSave` and `CameraSave` must be equal to the Python library's output, with numbers
compared numerically. Byte identity is *not* a goal for whole files, because the Python
library's per-element key order is incidental (it differs between element classes that
serialise the same fields) and because object order carries no meaning to the game. Byte
identity *is* required of the primitives below, and is unit-tested directly.

Timestamps (`CreationDate`) and generated UUIDs are excluded from comparison; callers can
supply both for deterministic output.

`model::pyjson` implements Python's `json.dumps` defaults:

- ordered objects (`Vec<(String, Json)>`), separators `", "` / `": "`, no indentation;
- `ensure_ascii` escaping: every non-ASCII scalar becomes `\uXXXX`, non-BMP scalars become
  a surrogate pair, and control characters use Python's short escapes (`\n`, `\t`, ...);
- float formatting matching `repr(float)` for finite values (shortest round-trip, `1.0`
  keeps its `.0`, exponent forms use signed two-digit exponents);
- a parser built on `serde_json` for reading, with a tolerant comparator used by tests.

Status-save logical order is significant: `SimulationSpeed`, `Elements`, `Wires`, with
`Elements` in arena insertion order and `Wires` in graph edge-iteration order (node-major,
matching the Python `edges()` walk).

## Graph container decision

`petgraph` was evaluated and rejected: `graphmap::GraphMap` requires `Copy + Ord + Hash`
node keys, silently replaces duplicate edges, allows self-loops, and promises no iteration
order; `UnGraph` + `NodeIndex` needs a parallel key map, permits parallel edges, and its
indices are not stable across removal (the last node is moved into the removed slot). Both
would need a wrapper implementing exactly the semantics we need anyway, while the ordering
guarantee — load-bearing for stable wire output — would still have to be maintained by hand.
Details and sources: `docs/survey/graph-container.md`.

The chosen container is therefore a small ordered adjacency map (`IndexMap<K,
IndexMap<K, Option<V>>>`), storing each edge value once, at the endpoint inserted first,
with a marker on the other side. That keeps `V: !Clone` support, avoids duplicating the
payload, and yields the same node-major edge order as the Python implementation.

## Network client

```rust
pub struct Client { /* base url, credentials, agent, retry policy */ }

impl Client {
    pub fn anonymous() -> Result<Self>;
    pub fn with_token(token: &str, auth_code: &str) -> Result<Self>;
    pub fn login_email(email: &str, password: &str) -> Result<Self>;
    pub fn user(&self) -> Result<User>;              // refreshes the cached profile
    pub fn save_circuit(&self, exp: &CircuitExperiment) -> Result<SavedExperiment>;
    pub fn load_circuit(&self, id: &str) -> Result<CircuitExperiment>;
}
```

Blocking, `&self`, no global mutable state. Retries apply to transport errors and 5xx only,
with capped exponential backoff; 401/403 map to `Unauthorized` and are never retried.
Response bodies are never logged, because they contain account data (email, tokens, device
ids).

## Credentials

`secrets.toml` at the repository root holds the local integration-test account and is
gitignored:

```toml
nickname = "..."
token = "..."
auth_code = "..."
```

Rules, enforced by review:

- credentials never appear in source, tests, fixtures, docs, commit messages, logs, or
  error messages;
- tests that need them load the file at runtime and **skip** when it is absent, so
  `cargo test` stays offline-safe;
- network tests assert on structural facts (id format, nickname equality from the secrets
  file, round-trip of a freshly uploaded experiment) and never print raw responses;
- destructive or publicly visible API calls (publish, delete) are out of scope for tests.

## Testing strategy

1. Unit tests per module: graph semantics (duplicates, self-loops, removal cascades, order),
   pin tables, element encode/decode.
2. Golden parity: `tests/golden/*.plsav` generated by the Python library from a scripted
   corpus; the Rust side loads each file, re-serialises, and compares `StatusSave` and
   `CameraSave` bytes, and compares the parsed structure of the outer envelope.
3. Property-ish round-trip: random small circuits built in Rust, written and read back, with
   equality checked modulo identifiers.
4. Live API (ignored by default, credentials-gated): token login, profile read, upload one
   uniquely named circuit, download it, compare `StatusSave`, leave it in place.

## Compatibility notes

- `Identifier` values are UUID v4 strings; generated ones use `uuid::Uuid::new_v4()`, which
  matches the Python library's `str(uuid.uuid4())` format.
- Element JSON always includes `Label` (possibly `null`) except where the Python original
  omits it; the generated element fixtures in `tests/fixtures/elements.json` record the
  exceptions and the Rust writer follows them section by section.
- `Position` string output always formats numbers as floats (`"1.0,3.0,2.0"`), whereas the
  Python library preserves integer literals passed by the caller (`"1,2,3"`). The Rust API
  takes `f64`, so this is a one-directional compatibility note: the game accepts both, and
  values loaded from Python-generated files round-trip identically.
- The position lookup index uses exact `f64` equality with `-0.0` canonicalised to `0.0`,
  matching Python's dict-key semantics for the values the library produces.

## Language bindings roadmap

The Rust API is the single source of truth; bindings are thin adapters over it, added
after the native API is complete and reviewed.

### Stage 1 — Rust (this crate)

`plsdk` library plus the `plsdk` binary as an end-to-end smoke tool.

### Stage 2 — C ABI

A `capi` module exported from a `cdylib` + `staticlib`, with a header generated by
`cbindgen` and committed so C consumers need no Rust toolchain at build time.

Rules:

- opaque handles (`PlsdkExperiment`, `PlsdkClient`) with explicit `_new`/`_free` pairs and
  documented ownership; no Rust types in the public signatures;
- every entry point is `extern "C"`, wrapped in `catch_unwind`, and returns an
  `int32` status code; the message is fetched with `plsdk_last_error` (thread-local, valid
  until the next call on that thread);
- strings cross the boundary as NUL-terminated UTF-8, borrowed from Rust only for the
  duration of the call; the caller owns any string the library allocates and frees it with
  `plsdk_string_free`;
- element construction crosses the boundary as JSON (`plsdk_experiment_add_element_json`)
  so adding an element variant does not change the ABI; pins are addressed by
  `(identifier, pin_label)` and wires by `plsdk_experiment_add_wire`;
- no panics, no unwinding, no global mutable state; handles are `Send` only where the
  Rust types are.

### Stage 3 — Python bindings

CPython bindings are a `ctypes` wrapper over the Stage 2 C ABI (`python/plsdk/`), not a
PyO3 extension. Rationale: the C ABI already exists for other consumers, so the Python
layer adds one language instead of a third build chain, and it is testable with
`cargo build --release` plus `pytest`. The performance cost is irrelevant for the
serialisation-shaped calls this SDK exposes.

Surface:

- `Experiment` — handle wrapper with `add_element`, `add_wire`, `remove_element`,
  `element_count`, `wire_count`, `subject`, `save`, `load`, and context-manager support;
- `plsdk.elements` — generated factory functions (one per ModelID) returning the .plsav
  element dictionaries, so Python callers never hand-write `Properties` keys;
- `PlsdkError` — raised for any non-zero status, carrying the C ABI's thread-local message.

Rules: no credentials embedded, no network calls at import time, and every handle is
freed exactly once (`close`, context manager, or `__del__`).

If GIL-bound call volume ever justifies it, a PyO3 crate can replace this layer without
touching the Rust core; the C ABI is the stable boundary either way.
