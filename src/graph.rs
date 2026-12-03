//! A generic, deterministic undirected graph used to hold circuit wiring.

use std::error::Error;
use std::fmt;
use std::hash::Hash;

use indexmap::IndexMap;

/// Errors returned by [`UndirectedGraph`] operations.
#[derive(Debug, PartialEq, Eq)]
pub enum GraphError<K> {
    /// The node already exists.
    NodeExists(K),
    /// The node does not exist.
    NodeNotFound(K),
    /// The edge already exists.
    EdgeExists(K, K),
    /// The edge does not exist.
    EdgeNotFound(K, K),
    /// A self-loop was requested.
    SelfLoop(K),
}

impl<K: fmt::Debug> fmt::Display for GraphError<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NodeExists(node) => write!(f, "node {node:?} already exists"),
            Self::NodeNotFound(node) => write!(f, "node {node:?} does not exist"),
            Self::EdgeExists(a, b) => write!(f, "edge {a:?} <-> {b:?} already exists"),
            Self::EdgeNotFound(a, b) => write!(f, "edge {a:?} <-> {b:?} does not exist"),
            Self::SelfLoop(_) => write!(f, "self-loop edges are not allowed"),
        }
    }
}

impl<K: fmt::Debug> Error for GraphError<K> {}

/// A generic undirected graph whose nodes and neighbours retain insertion order.
///
/// [`UndirectedGraph::edges`] yields each edge once, with the endpoint created
/// first yielded first. Edges with the same first endpoint follow that endpoint's
/// adjacency insertion order. Removing entries preserves the relative order of
/// all remaining nodes and neighbours.
///
/// Adjacency entries store each edge value only once: the earlier endpoint has
/// the value and the later endpoint has a marker. This permits arbitrary `V`
/// without requiring `Clone`, while keeping symmetric neighbour lookup.
///
/// Most lookups and insertions take expected O(1) map time. Removals preserve
/// insertion order, so removing from an `IndexMap` shifts later entries. In debug
/// builds, mutators also scan the graph to check adjacency and edge-count
/// invariants, adding O(V + E) validation time.
pub struct UndirectedGraph<K, V> {
    adjacency: IndexMap<K, IndexMap<K, Option<V>>>,
    edge_count: usize,
}

impl<K: Eq + Hash + Clone, V> UndirectedGraph<K, V> {
    /// Creates an empty graph.
    ///
    /// Complexity: O(1).
    pub fn new() -> Self {
        Self {
            adjacency: IndexMap::new(),
            edge_count: 0,
        }
    }

    /// Returns the number of nodes.
    ///
    /// Complexity: O(1).
    pub fn len(&self) -> usize {
        self.adjacency.len()
    }

    /// Returns whether the graph has no nodes.
    ///
    /// Complexity: O(1).
    pub fn is_empty(&self) -> bool {
        self.adjacency.is_empty()
    }

    /// Returns the number of undirected edges.
    ///
    /// Complexity: O(1).
    pub fn edge_count(&self) -> usize {
        self.edge_count
    }

    /// Returns whether `node` is present.
    ///
    /// Complexity: O(1) expected.
    pub fn contains_node(&self, node: &K) -> bool {
        self.adjacency.contains_key(node)
    }

    /// Adds `node` at the end of node iteration order.
    ///
    /// Complexity: O(1) expected, excluding occasional map growth.
    pub fn add_node(&mut self, node: K) -> Result<(), GraphError<K>> {
        if self.adjacency.contains_key(&node) {
            return Err(GraphError::NodeExists(node));
        }

        self.adjacency.insert(node, IndexMap::new());
        self.debug_assert_consistent();
        Ok(())
    }

    /// Removes `node` and all its incident edges.
    ///
    /// Remaining node and neighbour order is preserved. Complexity: O(V +
    /// sum(degree(n)) for neighbours `n` of `node`) because ordered map entries
    /// shift when removed.
    pub fn remove_node(&mut self, node: &K) -> Result<(), GraphError<K>> {
        let Some((removed_node, neighbors)) = self.adjacency.shift_remove_entry(node) else {
            return Err(GraphError::NodeNotFound(node.clone()));
        };

        let removed_edges = neighbors.len();
        for neighbor in neighbors.keys() {
            if let Some(reverse_neighbors) = self.adjacency.get_mut(neighbor) {
                let removed = reverse_neighbors.shift_remove(&removed_node);
                debug_assert!(removed.is_some());
            } else {
                debug_assert!(false, "an adjacent node must exist");
            }
        }
        self.edge_count -= removed_edges;
        self.debug_assert_consistent();
        Ok(())
    }

    /// Adds an undirected edge between existing, distinct nodes.
    ///
    /// Complexity: O(1) expected map time, plus one clone of each endpoint key
    /// and occasional map growth.
    pub fn add_edge(&mut self, a: K, b: K, value: V) -> Result<(), GraphError<K>> {
        if !self.adjacency.contains_key(&a) {
            return Err(GraphError::NodeNotFound(a));
        }
        if !self.adjacency.contains_key(&b) {
            return Err(GraphError::NodeNotFound(b));
        }
        if a == b {
            return Err(GraphError::SelfLoop(a));
        }
        if self.has_edge(&a, &b) {
            return Err(GraphError::EdgeExists(a, b));
        }

        let Some(a_index) = self.adjacency.get_index_of(&a) else {
            return Err(GraphError::NodeNotFound(a));
        };
        let Some(b_index) = self.adjacency.get_index_of(&b) else {
            return Err(GraphError::NodeNotFound(b));
        };
        let (first, second) = if a_index < b_index {
            (&a, &b)
        } else {
            (&b, &a)
        };

        // Clone both keys before mutating anything: a `Clone` implementation that
        // panics must not leave one adjacency row updated and the other not.
        let first_key = first.clone();
        let second_key = second.clone();
        let first_row = self.adjacency.get_mut(first).expect("node exists");
        first_row.insert(second_key, Some(value));
        let second_row = self.adjacency.get_mut(second).expect("node exists");
        second_row.insert(first_key, None);

        self.edge_count += 1;
        self.debug_assert_consistent();
        Ok(())
    }

    /// Replaces the value of an existing edge.
    ///
    /// Complexity: O(1) expected map time, plus the cost of dropping the old
    /// value.
    pub fn set_edge(&mut self, a: &K, b: &K, value: V) -> Result<(), GraphError<K>> {
        if let Some(current) = self.edge_mut(a, b) {
            *current = value;
            self.debug_assert_consistent();
            Ok(())
        } else {
            Err(GraphError::EdgeNotFound(a.clone(), b.clone()))
        }
    }

    /// Removes an edge and returns its stored value.
    ///
    /// Remaining neighbour order is preserved. Complexity: O(degree(a) +
    /// degree(b)) because ordered map entries shift when removed.
    pub fn remove_edge(&mut self, a: &K, b: &K) -> Result<V, GraphError<K>> {
        let Some(a_index) = self.adjacency.get_index_of(a) else {
            return Err(GraphError::EdgeNotFound(a.clone(), b.clone()));
        };
        let Some(b_index) = self.adjacency.get_index_of(b) else {
            return Err(GraphError::EdgeNotFound(a.clone(), b.clone()));
        };
        let (owner, other) = if a_index < b_index { (a, b) } else { (b, a) };
        if self
            .adjacency
            .get(owner)
            .and_then(|neighbors| neighbors.get(other))
            .is_none()
        {
            return Err(GraphError::EdgeNotFound(a.clone(), b.clone()));
        }

        let stored = self
            .adjacency
            .get_mut(owner)
            .and_then(|neighbors| neighbors.shift_remove(other));
        let Some(Some(value)) = stored else {
            return Err(GraphError::EdgeNotFound(a.clone(), b.clone()));
        };

        let reverse = self
            .adjacency
            .get_mut(other)
            .and_then(|neighbors| neighbors.shift_remove(owner));
        debug_assert!(matches!(reverse, Some(None)));

        self.edge_count -= 1;
        self.debug_assert_consistent();
        Ok(value)
    }

    /// Returns whether the edge between `a` and `b` exists.
    ///
    /// Complexity: O(1) expected.
    pub fn has_edge(&self, a: &K, b: &K) -> bool {
        self.adjacency
            .get(a)
            .is_some_and(|neighbors| neighbors.contains_key(b))
    }

    /// Returns a shared reference to an edge's value, if the edge exists.
    ///
    /// Complexity: O(1) expected.
    pub fn edge(&self, a: &K, b: &K) -> Option<&V> {
        let a_index = self.adjacency.get_index_of(a)?;
        let b_index = self.adjacency.get_index_of(b)?;
        let (owner, other) = if a_index < b_index { (a, b) } else { (b, a) };
        self.adjacency.get(owner)?.get(other)?.as_ref()
    }

    /// Returns a mutable reference to an edge's value, if the edge exists.
    ///
    /// Complexity: O(1) expected.
    pub fn edge_mut(&mut self, a: &K, b: &K) -> Option<&mut V> {
        let a_index = self.adjacency.get_index_of(a)?;
        let b_index = self.adjacency.get_index_of(b)?;
        let (owner, other) = if a_index < b_index { (a, b) } else { (b, a) };
        self.adjacency.get_mut(owner)?.get_mut(other)?.as_mut()
    }

    /// Returns the number of edges incident to `node`.
    ///
    /// Complexity: O(1) expected.
    pub fn degree(&self, node: &K) -> Result<usize, GraphError<K>> {
        self.adjacency
            .get(node)
            .map(IndexMap::len)
            .ok_or_else(|| GraphError::NodeNotFound(node.clone()))
    }

    /// Iterates over nodes in insertion order.
    ///
    /// Creating the iterator is O(1); consuming it is O(V).
    pub fn nodes(&self) -> impl Iterator<Item = &K> {
        self.adjacency.keys()
    }

    /// Iterates over `node`'s neighbours in the order their edges were added.
    ///
    /// Creating the iterator is O(1) expected; consuming it is O(degree(node)).
    pub fn neighbors(&self, node: &K) -> Result<impl Iterator<Item = &K>, GraphError<K>> {
        self.adjacency
            .get(node)
            .map(IndexMap::keys)
            .ok_or_else(|| GraphError::NodeNotFound(node.clone()))
    }

    /// Iterates over every undirected edge exactly once.
    ///
    /// The earlier-created endpoint is first; edges sharing that endpoint follow
    /// its adjacency insertion order. Creating the iterator is O(1); consuming it
    /// is O(V + E) expected, because isolated nodes are still visited.
    pub fn edges(&self) -> impl Iterator<Item = (&K, &K, &V)> {
        let adjacency = &self.adjacency;
        adjacency
            .iter()
            .enumerate()
            .flat_map(move |(a_index, (a, neighbors))| {
                neighbors.iter().filter_map(move |(b, value)| {
                    let b_index = adjacency.get_index_of(b)?;
                    if b_index > a_index {
                        value.as_ref().map(|value| (a, b, value))
                    } else {
                        None
                    }
                })
            })
    }

    /// Removes every node and edge.
    ///
    /// Complexity: O(V + E) to drop stored entries.
    pub fn clear(&mut self) {
        self.adjacency.clear();
        self.edge_count = 0;
        self.debug_assert_consistent();
    }

    #[cfg(debug_assertions)]
    fn debug_assert_consistent(&self) {
        let adjacency_entries: usize = self.adjacency.values().map(IndexMap::len).sum();
        debug_assert_eq!(adjacency_entries % 2, 0);
        debug_assert_eq!(adjacency_entries / 2, self.edge_count);

        for (node_index, (node, neighbors)) in self.adjacency.iter().enumerate() {
            for (neighbor, value) in neighbors {
                let Some(neighbor_index) = self.adjacency.get_index_of(neighbor) else {
                    debug_assert!(false, "an adjacent node must exist");
                    continue;
                };
                debug_assert_ne!(node_index, neighbor_index);
                let reverse_value = self
                    .adjacency
                    .get(neighbor)
                    .and_then(|reverse_neighbors| reverse_neighbors.get(node));
                debug_assert!(reverse_value.is_some());
                debug_assert_eq!(value.is_some(), node_index < neighbor_index);
                if let Some(reverse_value) = reverse_value {
                    debug_assert_eq!(reverse_value.is_some(), neighbor_index < node_index);
                }
            }
        }
    }

    #[cfg(not(debug_assertions))]
    fn debug_assert_consistent(&self) {}
}

impl<K: Eq + Hash + Clone, V> Default for UndirectedGraph<K, V> {
    /// Creates an empty graph.
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::{GraphError, UndirectedGraph};

    #[test]
    fn add_node_duplicate_and_remove_missing_errors() {
        let mut graph = UndirectedGraph::<u32, ()>::new();
        graph.add_node(1).unwrap();

        assert_eq!(graph.add_node(1), Err(GraphError::NodeExists(1)));
        assert_eq!(graph.remove_node(&2), Err(GraphError::NodeNotFound(2)));
    }

    #[test]
    fn remove_node_deletes_incident_edges_and_keeps_count_exact() {
        // A four-node path retains the edge on the far side of its removed
        // internal node, so its remaining edge count is correctly one.
        let mut path = UndirectedGraph::<u32, ()>::new();
        for node in 1..=4 {
            path.add_node(node).unwrap();
        }
        path.add_edge(1, 2, ()).unwrap();
        path.add_edge(2, 3, ()).unwrap();
        path.add_edge(3, 4, ()).unwrap();
        path.remove_node(&2).unwrap();
        assert_eq!(path.len(), 3);
        assert_eq!(path.edge_count(), 1);
        assert!(path.has_edge(&3, &4));

        // Removing the center of a four-node star removes all three edges.
        let mut star = UndirectedGraph::<u32, ()>::new();
        for node in 0..4 {
            star.add_node(node).unwrap();
        }
        for leaf in 1..4 {
            star.add_edge(0, leaf, ()).unwrap();
        }
        star.remove_node(&0).unwrap();
        assert_eq!(star.len(), 3);
        assert_eq!(star.edge_count(), 0);
    }

    #[test]
    fn add_edge_reports_missing_duplicate_and_self_loop_without_count_changes() {
        let mut graph = UndirectedGraph::<u32, &str>::new();
        graph.add_node(1).unwrap();
        graph.add_node(2).unwrap();

        assert_eq!(
            graph.add_edge(1, 3, "missing"),
            Err(GraphError::NodeNotFound(3))
        );
        assert_eq!(graph.edge_count(), 0);
        graph.add_edge(1, 2, "wire").unwrap();

        assert_eq!(
            graph.add_edge(1, 2, "duplicate"),
            Err(GraphError::EdgeExists(1, 2))
        );
        assert_eq!(
            graph.add_edge(2, 1, "duplicate"),
            Err(GraphError::EdgeExists(2, 1))
        );
        assert_eq!(graph.add_edge(1, 1, "loop"), Err(GraphError::SelfLoop(1)));
        assert_eq!(graph.edge_count(), 1);
    }

    #[test]
    fn set_edge_requires_an_existing_edge_and_updates_its_value() {
        let mut graph = UndirectedGraph::<u32, String>::new();
        graph.add_node(1).unwrap();
        graph.add_node(2).unwrap();

        assert_eq!(
            graph.set_edge(&1, &2, "wire".to_owned()),
            Err(GraphError::EdgeNotFound(1, 2))
        );
        graph.add_edge(1, 2, "old".to_owned()).unwrap();
        graph.set_edge(&2, &1, "new".to_owned()).unwrap();
        assert_eq!(graph.edge(&1, &2).map(String::as_str), Some("new"));
        assert_eq!(graph.edge_count(), 1);
        assert_eq!(graph.degree(&1), Ok(1));
        assert_eq!(graph.degree(&2), Ok(1));
    }

    #[test]
    fn remove_edge_preserves_remaining_edges_and_neighbour_entries() {
        let mut graph = UndirectedGraph::<u32, &str>::new();
        for node in 1..=3 {
            graph.add_node(node).unwrap();
        }
        graph.add_edge(1, 2, "a").unwrap();
        graph.add_edge(2, 3, "b").unwrap();

        assert_eq!(graph.remove_edge(&2, &1), Ok("a"));

        assert_eq!(graph.edge_count(), 1);
        assert!(!graph.has_edge(&1, &2));
        assert!(!graph.has_edge(&2, &1));
        assert_eq!(graph.edge(&2, &3), Some(&"b"));
        assert_eq!(graph.degree(&1), Ok(0));
        assert_eq!(graph.degree(&2), Ok(1));
        assert_eq!(
            graph
                .edges()
                .map(|(a, b, v)| (*a, *b, *v))
                .collect::<Vec<_>>(),
            vec![(2, 3, "b")]
        );

        // The freed slot accepts a new edge without disturbing the survivor.
        graph.add_edge(1, 2, "c").unwrap();
        assert_eq!(
            graph
                .edges()
                .map(|(a, b, v)| (*a, *b, *v))
                .collect::<Vec<_>>(),
            vec![(1, 2, "c"), (2, 3, "b")]
        );
    }

    #[test]
    fn order_follows_recreation_after_node_removal() {
        let mut graph = UndirectedGraph::<u32, ()>::new();
        for node in 1..=3 {
            graph.add_node(node).unwrap();
        }
        graph.add_edge(1, 2, ()).unwrap();
        graph.add_edge(2, 3, ()).unwrap();

        graph.remove_node(&1).unwrap();
        // Re-adding 1 puts it at the end of the node order, so an edge between it
        // and 3 is reported after the surviving (2, 3) edge.
        graph.add_node(1).unwrap();
        graph.add_edge(1, 3, ()).unwrap();

        assert_eq!(graph.nodes().copied().collect::<Vec<_>>(), vec![2, 3, 1]);
        assert_eq!(
            graph.edges().map(|(a, b, _)| (*a, *b)).collect::<Vec<_>>(),
            vec![(2, 3), (3, 1)]
        );
        assert_eq!(graph.edge_count(), 2);
    }

    #[test]
    fn remove_edge_returns_value_and_drops_count() {
        let mut graph = UndirectedGraph::<u32, String>::new();
        graph.add_node(1).unwrap();
        graph.add_node(2).unwrap();
        graph.add_edge(1, 2, "wire".to_owned()).unwrap();

        assert_eq!(graph.remove_edge(&2, &1), Ok("wire".to_owned()));
        assert_eq!(graph.edge_count(), 0);
        assert_eq!(
            graph.remove_edge(&1, &2),
            Err(GraphError::EdgeNotFound(1, 2))
        );
    }

    #[test]
    fn edges_yield_each_edge_once_in_deterministic_order() {
        let mut graph = UndirectedGraph::<u32, &str>::new();
        for node in 1..=4 {
            graph.add_node(node).unwrap();
        }
        graph.add_edge(3, 4, "d").unwrap();
        graph.add_edge(1, 3, "b").unwrap();
        graph.add_edge(1, 2, "a").unwrap();
        graph.add_edge(2, 4, "c").unwrap();

        let edges: Vec<_> = graph
            .edges()
            .map(|(a, b, value)| (*a, *b, *value))
            .collect();
        assert_eq!(
            edges,
            vec![(1, 3, "b"), (1, 2, "a"), (2, 4, "c"), (3, 4, "d")]
        );
    }

    #[test]
    fn degree_and_neighbors_agree_in_insertion_order() {
        let mut graph = UndirectedGraph::<u32, ()>::new();
        for node in 1..=4 {
            graph.add_node(node).unwrap();
        }
        graph.add_edge(2, 4, ()).unwrap();
        graph.add_edge(2, 1, ()).unwrap();
        graph.add_edge(2, 3, ()).unwrap();

        assert_eq!(graph.degree(&2), Ok(3));
        assert_eq!(graph.degree(&1), Ok(1));
        assert_eq!(
            graph.neighbors(&2).unwrap().copied().collect::<Vec<_>>(),
            vec![4, 1, 3]
        );
        assert_eq!(
            graph.neighbors(&1).unwrap().copied().collect::<Vec<_>>(),
            vec![2]
        );
        assert_eq!(graph.neighbors(&9).err(), Some(GraphError::NodeNotFound(9)));
    }

    #[test]
    fn clear_empties_nodes_and_edges() {
        let mut graph = UndirectedGraph::<u32, ()>::new();
        for node in 1..=3 {
            graph.add_node(node).unwrap();
        }
        graph.add_edge(1, 2, ()).unwrap();
        graph.add_edge(2, 3, ()).unwrap();

        graph.clear();

        assert!(graph.is_empty());
        assert_eq!(graph.len(), 0);
        assert_eq!(graph.edge_count(), 0);
        assert_eq!(graph.nodes().count(), 0);
        assert_eq!(graph.edges().count(), 0);
    }

    #[test]
    fn larger_chain_and_cycle_keep_counts_and_iteration_order_stable() {
        let mut graph = UndirectedGraph::<u32, u32>::default();
        for node in 0..6 {
            graph.add_node(node).unwrap();
        }
        for node in 0..5 {
            graph.add_edge(node, node + 1, node).unwrap();
        }
        graph.add_edge(5, 0, 5).unwrap();

        assert_eq!(graph.len(), 6);
        assert_eq!(graph.edge_count(), 6);
        assert_eq!(
            graph.nodes().copied().collect::<Vec<_>>(),
            vec![0, 1, 2, 3, 4, 5]
        );

        let expected = vec![
            (0, 1, 0),
            (0, 5, 5),
            (1, 2, 1),
            (2, 3, 2),
            (3, 4, 3),
            (4, 5, 4),
        ];
        let first_pass: Vec<_> = graph
            .edges()
            .map(|(a, b, value)| (*a, *b, *value))
            .collect();
        let second_pass: Vec<_> = graph
            .edges()
            .map(|(a, b, value)| (*a, *b, *value))
            .collect();
        assert_eq!(first_pass, expected);
        assert_eq!(second_pass, expected);
        assert_eq!(graph.degree(&0), Ok(2));
        assert_eq!(graph.degree(&5), Ok(2));
    }

    /// A key whose `Clone` panics for one specific value, to check that a failed
    /// clone cannot leave the two adjacency rows out of sync.
    #[derive(Debug, PartialEq, Eq, Hash)]
    struct FragileKey(u32);

    impl Clone for FragileKey {
        fn clone(&self) -> Self {
            assert_ne!(self.0, 0, "clone of key 0 panics");
            Self(self.0)
        }
    }

    #[test]
    fn panicking_clone_during_add_edge_leaves_the_graph_consistent() {
        let mut graph = UndirectedGraph::<FragileKey, ()>::new();
        graph.add_node(FragileKey(0)).unwrap();
        graph.add_node(FragileKey(1)).unwrap();

        let attempt = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            graph.add_edge(FragileKey(0), FragileKey(1), ())
        }));
        assert!(attempt.is_err(), "the clone must panic");

        assert_eq!(graph.edge_count(), 0);
        assert!(!graph.has_edge(&FragileKey(0), &FragileKey(1)));
        assert_eq!(graph.edges().count(), 0);
        assert_eq!(graph.degree(&FragileKey(0)), Ok(0));
        assert_eq!(graph.degree(&FragileKey(1)), Ok(0));
    }
}
