# Graph container survey

Docs.rs `latest` pages fetched for this survey resolve to **petgraph 0.8.3** and **indexmap 2.14.2**. The wire writer makes original node order and unique-edge insertion order observable; unordered-but-repeatable traversal is insufficient.

## `petgraph::graphmap::GraphMap<N, E, Undirected>`

- `E` is a generic edge weight. `N` is **not merely `Hash + Eq`**: `NodeTrait` requires `Copy + Ord + Hash` (`Ord` includes equality). This fits many small ID newtypes, but narrows “arbitrary hashable key.”
- `add_edge(a, b, e)` inserts missing nodes and, if the undirected edge already exists, **replaces its weight and returns the old weight**. It does not reject duplicates. `contains_edge` allows an average O(1) precheck; reject `a == b` separately because self-loops are allowed.
- `edge_count()` reports the exact edge count. The API has no node indices; keys remain keys when other nodes are removed.
- `all_edges()` explicitly promises arbitrary order. `nodes()` has no insertion-order guarantee in its API. Neither is suitable for wire order.
- Source: [GraphMap API](https://docs.rs/petgraph/latest/petgraph/graphmap/struct.GraphMap.html), [NodeTrait bounds](https://docs.rs/petgraph/latest/petgraph/graphmap/trait.NodeTrait.html).

## `petgraph::graph::UnGraph<N, E>` + `NodeIndex`

- Supports generic node and edge weights. Store `K` as node weight and maintain `HashMap<K, NodeIndex>` for key lookup and uniqueness; the graph itself does not find a node by weight.
- `add_edge` permits parallel edges; `update_edge` replaces an existing undirected edge or inserts one. Finding an existing edge scans the endpoint’s incident edges (O(degree)); self-loops are accepted. Guard both conditions in a wrapper. `edge_count()` is exact.
- `NodeIndex` is **not stable** under `remove_node`: the last node is moved into the removed slot. Repair the side map for that moved node after each removal.
- Node and edge iterators follow current index order, which starts in insertion order. Removing nodes/edges swap-moves the last entry, so iteration ceases to mean insertion order. The same index movement also makes saved indices unsafe as durable key mappings.
- Source: [Graph API](https://docs.rs/petgraph/latest/petgraph/graph/struct.Graph.html), [graph implementation](https://docs.rs/petgraph/latest/src/petgraph/graph_impl/mod.rs.html#628-682) (shows edge insertion has no self-loop rejection); removal/index behavior is documented on the Graph page.

## Ordered custom container (`IndexMap<K, IndexMap<K, V>>`)

A nested map alone cannot provide **global** edge insertion order: scanning rows yields node-major adjacency order. Keep each edge value once in the row of its first supplied endpoint, plus `Vec<(K, K)>` as the global edge-order ledger. Probe both orientations for duplicate/reassign/remove; this works with `K: Copy + Eq + Hash`, needs no `V: Clone`, and preserves the original endpoint orientation. Reject self-loops and missing endpoints explicitly. Reassignment updates the stored value without moving its ledger entry. Use order-preserving `shift_remove`/`retain` for nodes and adjacency rows.

| Operation | Expected cost | Notes |
|---|---:|---|
| Add node / iterate nodes | O(1) amortized / O(V) | Outer `IndexMap` gives insertion order. |
| Remove node | O(V + E) | Scan rows, drop incident edges, retain order of survivors. |
| Add edge / reassign edge | O(1) average | Check both orientations; append only new edges to the ledger. |
| Remove edge | O(E + degree) | Filter the ledger to preserve order; shift-remove adjacency entry. |
| Edge count / iterate unique edges | O(1) / O(E) | Ledger length is exact; ledger is insertion order. |

**Implementation estimate (unverified):** roughly 100–120 lines for a private type, error cases, lookup helper, mutation methods, and ordered iterators; excludes tests and docs. Costs are expected/amortized hash-table costs, not benchmark results. A neighbor iterator would need to inspect incoming rows too, or add a symmetric neighbor index.

## Recommendation

Use a small private ordered wrapper for this codebase’s stated contract, with the `IndexMap` design above if adding a dependency is acceptable. Petgraph offers useful graph algorithms, but neither requested type preserves serializer order across removals; both require wrapper logic for duplicate/self-loop rejection, and `UnGraph` adds key-index bookkeeping. The strongest case against the custom type is ongoing invariant maintenance and O(V + E) node removal; choose petgraph if graph algorithms, visitor traits, or large-graph workloads become requirements.

Migration is low with a narrow `Graph` API: rebuild a petgraph graph from ordered node/edge iterators in O(V + E), then adapt callers. Preserve the serializer’s explicit order contract in an adapter or tests because petgraph iteration after removal cannot supply it.

Published manifest counts (direct dependencies; optional/dev entries excluded from the normal build): petgraph has **3 required normal + 6 optional normal** dependencies and is **MIT OR Apache-2.0**; indexmap has **2 required normal + 6 optional normal** dependencies and is **Apache-2.0 OR MIT**. This repo is currently dependency-free per its project guide, so either crate adds dependencies. Sources: [petgraph package metadata and dependencies](https://docs.rs/crate/petgraph/latest), [petgraph published manifest](https://docs.rs/crate/petgraph/latest/source/Cargo.toml.orig), [indexmap published manifest](https://docs.rs/crate/indexmap/latest/source/Cargo.toml), [IndexMap ordering/removal API](https://docs.rs/indexmap/latest/indexmap/map/struct.IndexMap.html).

DONE graph-container.md
