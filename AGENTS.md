# AGENTS.md - Developer Guide for `plsdk-rs`

Agent workflow and shared Rust conventions. Contribution and commit policy: [CONTRIBUTING.md](./CONTRIBUTING.md).

## Mandatory rules

- **Git and remote writes require explicit human instruction**, including staging, committing, pushing, and creating or modifying pull requests or issues. The index is human-owned: leave unexpected staged changes untouched, continue working, and report them.
- **Deduplicate shared knowledge** when an abstraction has a clear name and contract. Keep local copies if extraction needs unrelated flags or parameters; reconsider at a third instance or when copies must change together.
- **Stop and report incorrect premises or harmful requests** with evidence and a corrected direction. Investigate routine implementation uncertainty rather than stopping.

## Project layout

Minimal Rust 2024 binary with no dependencies. `Cargo.toml` defines the package; `src/main.rs` is the entry point. Keep this overview current; do not assume an undeclared library target, runtime, MSRV, feature set, or CI.

## Development and checks

Use a toolchain supporting the edition in `Cargo.toml`, with `rustfmt` and `clippy`.

After code changes, run `cargo fmt --all`, then these checks from the repository root:

```sh
cargo fmt --all -- --check
cargo clippy --all-targets -- -W clippy::clone_on_copy -W clippy::clone_on_ref_ptr -W clippy::redundant_clone -D warnings
cargo test
```

Add or update tests for behavior changes and check affected feature/target configurations. Documentation-only changes need content and link checks. After substantive code changes, obtain an [independent review](#independent-read-only-review). Report behavior and ownership changes, validation results, and any checks skipped with reasons.

## Coding conventions

Keep changes focused, follow existing style, and establish ownership before changing interfaces.

### Rust conventions

Prefer one owner: move to transfer ownership, borrow for temporary access. In code, tests, and examples, document the need and cost of new shared ownership or non-obvious/expensive copies at the API boundary or nearby.

#### `Arc`

- Use `Arc<T>` only for independent owners sharing an allocation across possible threads, or an external API requirement. Identify the owners; `'static` alone does not justify sharing.
- For indirection with one owner, use `Box<T>` where needed. For sharing confined to one thread, consider `Rc<T>` while preserving required `Send`/`Sync` guarantees.
- Use `&T` for reads, `Arc<T>` to transfer a shared handle, and `&Arc<T>` only for handle operations such as cloning or downgrading.
- Write `Arc::clone(&value)` / `Rc::clone(&value)` when adding an owner; move the handle when its current owner no longer needs it.
- `Arc` shares data; it neither creates a snapshot nor makes `T` thread-safe. `Arc<Mutex<T>>` / `Arc<RwLock<T>>` requires actual shared mutation and a clear locking boundary.
- Client wrappers may hide an internal `Arc` and implement `Clone`; document shared state and cloning cost.

#### `Clone`

- Clone when both the original and another owned value are needed, or an API or measured optimization requires it. First consider a move, borrow, or simpler operation order; keep justified copies.
- `Clone` guarantees neither cheapness nor a deep copy. Check the concrete type; containers follow their elements' clone semantics.
- Use `Copy` values directly. Derive `Copy`/`Clone` or add `T: Clone` only when duplication belongs in the type's contract.
- Apply the same reasoning to `.cloned()`, `.to_owned()`, `.to_vec()`, and whole-collection copies; borrow strings, slices, or iterators for temporary access.
- Review loops and hot paths for allocations and bytes copied. Support performance claims with measurements.

Clippy catches mechanical mistakes; review the ownership design separately and explain narrow lint exceptions.

#### `unsafe`

Use `unsafe` when safe code imposes a meaningful performance cost or awkward workarounds. Support performance claims with measurements.

Keep unsafe operations local and explain why their invariants hold in `// SAFETY:` comments. Safe wrappers must uphold those invariants; caller obligations belong in an unsafe API's `# Safety` documentation.

## Independent read-only review

After checking substantive changes to behavior, APIs, concurrency, ownership, memory safety, or structure, request a read-only subagent review when available. Documentation, formatting, and mechanical changes are exempt.

- Reviewer: read the request, applicable instructions, and exact diff. Do not edit files, run Git writes, or attribute unrelated human edits to the implementation.
- Check correctness, regressions, ownership, unsafe invariants, edge cases, and test adequacy. Report actionable findings with severity, location, reasoning, and a triggering example when practical; if none, state that and summarize areas checked.
- Implementer: validate findings, fix confirmed issues, and rerun affected checks. Repeat review only after high-severity findings or material design changes.

## Commit messages and attribution

Follow [commit messages and attribution](./CONTRIBUTING.md#commit-messages).
