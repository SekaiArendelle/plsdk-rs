//! An insertion-ordered arena of circuit elements and their wires.
//!
//! Element indices are stable for the lifetime of an experiment. Removing an
//! element leaves a tombstone, and that slot is never reused, so existing
//! [`PinId`] values can never silently refer to a different element. Iterating
//! over [`CircuitExperiment::elements`] is O(n) in the number of allocated arena
//! slots, including tombstones.

use std::collections::{HashMap, HashSet};

use crate::graph::UndirectedGraph;
use crate::model::coords::Position;
use crate::model::element::{Element, PinLabel};
use crate::model::enums::WireColor;
use crate::model::error::Error;

/// A stable index into a [`CircuitExperiment`]'s element arena.
///
/// Indices are not reused after removal.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ElementIdx(u32);

/// A pin identified by its element index and numeric pin label.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct PinId {
    /// The stable index of the element that owns this pin.
    pub element: ElementIdx,
    /// The numeric label of the pin on its element.
    pub label: PinLabel,
}

/// Metadata stored on a wire in the experiment's wire graph.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WireInfo {
    /// The wire's colour.
    pub color: WireColor,
}

/// A circuit experiment containing elements, lookup indices, and an ordered wire graph.
///
/// Removed elements leave permanent arena tombstones; new elements always append
/// at a fresh index. Iterating over elements is O(n) in allocated slots, with
/// tombstones skipped.
pub struct CircuitExperiment {
    slots: Vec<Option<Element>>,
    element_count: usize,
    identifier_index: HashMap<String, ElementIdx>,
    position_index: HashMap<Position, ElementIdx>,
    indices_valid: bool,
    wires: UndirectedGraph<PinId, WireInfo>,
}

impl CircuitExperiment {
    /// Creates an empty experiment.
    pub fn new() -> Self {
        Self {
            slots: Vec::new(),
            element_count: 0,
            identifier_index: HashMap::new(),
            position_index: HashMap::new(),
            indices_valid: true,
            wires: UndirectedGraph::new(),
        }
    }

    /// Adds an element at a fresh, never-before-used arena index.
    ///
    /// Returns [`Error::DuplicateIdentifier`] if its identifier is already in
    /// use. The first element added at a position remains the position lookup
    /// result until it is removed.
    pub fn add_element(&mut self, element: Element) -> Result<ElementIdx, Error> {
        self.ensure_indices();
        if self.identifier_index.contains_key(&element.meta.identifier) {
            return Err(Error::DuplicateIdentifier(element.meta.identifier));
        }

        let idx =
            ElementIdx(u32::try_from(self.slots.len()).map_err(|_| Error::ElementIndexExhausted)?);
        let mut labels = HashSet::with_capacity(element.pins().len());
        for pin in element.pins() {
            if !labels.insert(pin.label) {
                return Err(Error::InvalidPin {
                    element: idx.0,
                    label: pin.label,
                });
            }
        }

        let pin_ids = element
            .pins()
            .iter()
            .map(|pin| PinId {
                element: idx,
                label: pin.label,
            })
            .collect::<Vec<_>>();
        let mut inserted_nodes = Vec::with_capacity(pin_ids.len());
        for pin in pin_ids {
            if self.wires.contains_node(&pin) {
                for inserted in inserted_nodes {
                    let _ = self.wires.remove_node(&inserted);
                }
                return Err(Error::InvalidPin {
                    element: idx.0,
                    label: pin.label,
                });
            }
            if self.wires.add_node(pin).is_err() {
                for inserted in inserted_nodes {
                    let _ = self.wires.remove_node(&inserted);
                }
                return Err(Error::InvalidPin {
                    element: idx.0,
                    label: pin.label,
                });
            }
            inserted_nodes.push(pin);
        }

        let identifier = element.meta.identifier.clone();
        let position = element.meta.position;
        self.slots.push(Some(element));
        self.element_count += 1;
        self.identifier_index.insert(identifier, idx);
        self.position_index.entry(position).or_insert(idx);
        Ok(idx)
    }

    /// Removes an element, its lookup entries, and all incident wires.
    ///
    /// The arena slot remains a tombstone and is never reused. Returns
    /// [`Error::ElementIndexNotFound`] if `idx` does not identify a live element.
    pub fn remove_element(&mut self, idx: ElementIdx) -> Result<Element, Error> {
        self.ensure_indices();
        let Some(element) = self.slots.get_mut(idx.0 as usize).and_then(Option::take) else {
            return Err(Error::ElementIndexNotFound { index: idx.0 });
        };

        let nodes = self
            .wires
            .nodes()
            .copied()
            .filter(|pin| pin.element == idx)
            .collect::<Vec<_>>();
        for pin in nodes {
            let _ = self.wires.remove_node(&pin);
        }

        self.element_count -= 1;
        self.rebuild_indices();
        Ok(element)
    }

    /// Returns an element by its stable arena index.
    pub fn element(&self, idx: ElementIdx) -> Option<&Element> {
        self.slots.get(idx.0 as usize).and_then(Option::as_ref)
    }

    /// Returns mutable access to an element by its stable arena index.
    ///
    /// Because callers may change its identifier or position, lookup indices are
    /// invalidated and subsequent lookups scan the arena until indices are rebuilt.
    pub fn element_mut(&mut self, idx: ElementIdx) -> Option<&mut Element> {
        let slot = self.slots.get_mut(idx.0 as usize)?;
        if slot.is_none() {
            return None;
        }
        self.identifier_index.clear();
        self.position_index.clear();
        self.indices_valid = false;
        slot.as_mut()
    }

    /// Returns the first live element with the given identifier.
    pub fn element_by_id(&self, identifier: &str) -> Option<ElementIdx> {
        if self.indices_valid {
            return self.identifier_index.get(identifier).copied();
        }
        self.elements()
            .find_map(|(idx, element)| (element.meta.identifier == identifier).then_some(idx))
    }

    /// Returns the first live element at `position`.
    pub fn element_by_position(&self, position: &Position) -> Option<ElementIdx> {
        if self.indices_valid {
            return self.position_index.get(position).copied();
        }
        self.elements()
            .find_map(|(idx, element)| (element.meta.position == *position).then_some(idx))
    }

    /// Looks up an element index by identifier.
    ///
    /// This is an alias for [`CircuitExperiment::element_by_id`].
    pub fn index_of(&self, identifier: &str) -> Option<ElementIdx> {
        self.element_by_id(identifier)
    }

    /// Returns the number of live elements.
    pub fn len(&self) -> usize {
        self.element_count
    }

    /// Returns whether the experiment contains no live elements.
    pub fn is_empty(&self) -> bool {
        self.element_count == 0
    }

    /// Iterates over live elements in insertion order, skipping tombstones.
    ///
    /// Creating the iterator is O(1); consuming it is O(n) in allocated arena
    /// slots, including tombstones.
    pub fn elements(&self) -> impl Iterator<Item = (ElementIdx, &Element)> {
        self.slots.iter().enumerate().filter_map(|(slot, element)| {
            let element = element.as_ref()?;
            let idx = u32::try_from(slot).ok()?;
            Some((ElementIdx(idx), element))
        })
    }

    /// Finds a pin by its symbolic name on the specified element.
    pub fn pin(&self, element: ElementIdx, name: &str) -> Option<PinId> {
        let pin = self.element(element)?.pin(name)?;
        Some(PinId {
            element,
            label: pin.label,
        })
    }

    /// Adds an undirected wire between two valid, distinct pins.
    ///
    /// Returns [`Error::SamePinWire`] for a pin wired to itself,
    /// [`Error::ElementIndexNotFound`] for a missing endpoint element,
    /// [`Error::InvalidPin`] for a label not present on its element, or
    /// [`Error::WireExists`] for an existing wire.
    pub fn add_wire(&mut self, a: PinId, b: PinId, color: WireColor) -> Result<(), Error> {
        if a == b {
            return Err(Error::SamePinWire);
        }
        let element_a = self
            .element(a.element)
            .ok_or(Error::ElementIndexNotFound { index: a.element.0 })?;
        if !element_a.pins().iter().any(|pin| pin.label == a.label) {
            return Err(Error::InvalidPin {
                element: a.element.0,
                label: a.label,
            });
        }
        let element_b = self
            .element(b.element)
            .ok_or(Error::ElementIndexNotFound { index: b.element.0 })?;
        if !element_b.pins().iter().any(|pin| pin.label == b.label) {
            return Err(Error::InvalidPin {
                element: b.element.0,
                label: b.label,
            });
        }
        if self.wires.has_edge(&a, &b) {
            return Err(Error::WireExists);
        }

        let mut inserted_nodes = Vec::with_capacity(2);
        for pin in [a, b] {
            if !self.wires.contains_node(&pin) {
                if self.wires.add_node(pin).is_err() {
                    for inserted in inserted_nodes {
                        let _ = self.wires.remove_node(&inserted);
                    }
                    return Err(Error::InvalidPin {
                        element: pin.element.0,
                        label: pin.label,
                    });
                }
                inserted_nodes.push(pin);
            }
        }
        if self.wires.add_edge(a, b, WireInfo { color }).is_err() {
            for inserted in inserted_nodes {
                let _ = self.wires.remove_node(&inserted);
            }
            return Err(Error::WireExists);
        }
        Ok(())
    }

    /// Removes an undirected wire and returns its colour information.
    pub fn remove_wire(&mut self, a: PinId, b: PinId) -> Result<WireInfo, Error> {
        self.wires
            .remove_edge(&a, &b)
            .map_err(|_| Error::WireNotFound)
    }

    /// Returns the information for a wire between `a` and `b`, if present.
    pub fn wire(&self, a: PinId, b: PinId) -> Option<&WireInfo> {
        self.wires.edge(&a, &b)
    }

    /// Iterates over each undirected wire once, in graph order.
    pub fn wires(&self) -> impl Iterator<Item = (PinId, PinId, &WireInfo)> {
        self.wires.edges().map(|(a, b, info)| (*a, *b, info))
    }

    /// Returns the number of undirected wires.
    pub fn wire_count(&self) -> usize {
        self.wires.edge_count()
    }

    /// Removes all wires and graph nodes while retaining the experiment's elements.
    pub fn clear_wires(&mut self) {
        self.wires.clear();
    }

    /// Adds all elements and wires from `other` to this experiment.
    ///
    /// Elements append in their original insertion order, and their source
    /// indices are remapped to this experiment's fresh stable indices. A
    /// duplicate identifier or another validation error leaves this experiment
    /// unchanged.
    pub fn merge(&mut self, other: CircuitExperiment) -> Result<(), Error> {
        self.ensure_indices();

        let final_slot_count = self
            .slots
            .len()
            .checked_add(other.element_count)
            .ok_or(Error::ElementIndexExhausted)?;
        if final_slot_count
            .checked_sub(1)
            .is_some_and(|last| u32::try_from(last).is_err())
        {
            return Err(Error::ElementIndexExhausted);
        }

        let mut identifiers = HashSet::with_capacity(other.element_count);
        let mut index_map = HashMap::with_capacity(other.element_count);
        for (next_slot, (source_idx, element)) in (self.slots.len()..).zip(other.elements()) {
            if self.element_by_id(&element.meta.identifier).is_some()
                || !identifiers.insert(element.meta.identifier.as_str())
            {
                return Err(Error::DuplicateIdentifier(element.meta.identifier.clone()));
            }
            if let Some(label) = duplicate_pin_label(element) {
                return Err(Error::InvalidPin {
                    element: source_idx.0,
                    label,
                });
            }
            let target_idx =
                ElementIdx(u32::try_from(next_slot).map_err(|_| Error::ElementIndexExhausted)?);
            index_map.insert(source_idx, target_idx);
        }

        let mut wire_plan = Vec::with_capacity(other.wire_count());
        for (a, b, info) in other.wires() {
            if a == b {
                return Err(Error::SamePinWire);
            }
            validate_pin(&other, a)?;
            validate_pin(&other, b)?;
            let mapped_a = index_map
                .get(&a.element)
                .copied()
                .ok_or(Error::ElementIndexNotFound { index: a.element.0 })?;
            let mapped_b = index_map
                .get(&b.element)
                .copied()
                .ok_or(Error::ElementIndexNotFound { index: b.element.0 })?;
            wire_plan.push((
                PinId {
                    element: mapped_a,
                    label: a.label,
                },
                PinId {
                    element: mapped_b,
                    label: b.label,
                },
                info.color,
            ));
        }

        for element in other.slots.into_iter().flatten() {
            self.add_element(element)?;
        }
        for (a, b, color) in wire_plan {
            self.add_wire(a, b, color)?;
        }
        Ok(())
    }

    fn ensure_indices(&mut self) {
        if !self.indices_valid {
            self.rebuild_indices();
        }
    }

    fn rebuild_indices(&mut self) {
        self.identifier_index.clear();
        self.position_index.clear();
        for (slot, element) in self.slots.iter().enumerate() {
            let Some(element) = element else {
                continue;
            };
            let Ok(raw_idx) = u32::try_from(slot) else {
                continue;
            };
            let idx = ElementIdx(raw_idx);
            self.identifier_index
                .entry(element.meta.identifier.clone())
                .or_insert(idx);
            self.position_index
                .entry(element.meta.position)
                .or_insert(idx);
        }
        self.indices_valid = true;
    }
}

impl Default for CircuitExperiment {
    /// Creates an empty experiment.
    fn default() -> Self {
        Self::new()
    }
}

fn duplicate_pin_label(element: &Element) -> Option<PinLabel> {
    let mut labels = HashSet::with_capacity(element.pins().len());
    element
        .pins()
        .iter()
        .find_map(|pin| (!labels.insert(pin.label)).then_some(pin.label))
}

fn validate_pin(experiment: &CircuitExperiment, pin: PinId) -> Result<(), Error> {
    let element = experiment
        .element(pin.element)
        .ok_or(Error::ElementIndexNotFound {
            index: pin.element.0,
        })?;
    if element.pins().iter().any(|spec| spec.label == pin.label) {
        Ok(())
    } else {
        Err(Error::InvalidPin {
            element: pin.element.0,
            label: pin.label,
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::model::coords::Position;
    use crate::model::element::{Element, ElementKind, ElementMeta};
    use crate::model::enums::WireColor;
    use crate::model::error::Error;

    use super::{CircuitExperiment, ElementIdx, PinId};

    fn ground(identifier: &str, position: Position) -> Element {
        Element::with_meta(
            ElementMeta::with_identifier(identifier, position),
            ElementKind::GroundComponent,
        )
    }

    fn pin(element: ElementIdx) -> PinId {
        PinId { element, label: 0 }
    }

    #[test]
    fn empty_experiment_has_no_elements_or_wires() {
        let experiment = CircuitExperiment::new();
        assert!(experiment.is_empty());
        assert_eq!(experiment.len(), 0);
        assert_eq!(experiment.wire_count(), 0);
        assert_eq!(experiment.elements().count(), 0);
        assert_eq!(experiment.wires().count(), 0);
    }

    #[test]
    fn add_duplicate_and_lookup_by_identifier_and_position() {
        let mut experiment = CircuitExperiment::new();
        let position = Position::new(1.0, 2.0, 3.0);
        let first = experiment.add_element(ground("first", position)).unwrap();
        let second = experiment.add_element(ground("second", position)).unwrap();

        assert_eq!(experiment.element_by_id("first"), Some(first));
        assert_eq!(experiment.index_of("second"), Some(second));
        assert_eq!(experiment.element_by_position(&position), Some(first));
        assert!(matches!(
            experiment.add_element(ground("first", Position::default())),
            Err(Error::DuplicateIdentifier(identifier)) if identifier == "first"
        ));
        assert_eq!(experiment.len(), 2);
    }

    #[test]
    fn removal_drops_wires_and_keeps_other_indices_valid() {
        let mut experiment = CircuitExperiment::new();
        let a = experiment
            .add_element(ground("a", Position::new(0.0, 0.0, 0.0)))
            .unwrap();
        let b = experiment
            .add_element(ground("b", Position::new(1.0, 0.0, 0.0)))
            .unwrap();
        let c = experiment
            .add_element(ground("c", Position::new(2.0, 0.0, 0.0)))
            .unwrap();
        experiment
            .add_wire(pin(a), pin(b), WireColor::Blue)
            .unwrap();
        experiment.add_wire(pin(b), pin(c), WireColor::Red).unwrap();

        let removed = experiment.remove_element(b).unwrap();
        assert_eq!(removed.meta.identifier, "b");
        assert_eq!(experiment.wire_count(), 0);
        assert_eq!(experiment.element(a).unwrap().meta.identifier, "a");
        assert_eq!(experiment.element(c).unwrap().meta.identifier, "c");
        assert_eq!(experiment.element_by_id("b"), None);
        assert_eq!(experiment.len(), 2);
        assert!(matches!(
            experiment.remove_element(b),
            Err(Error::ElementIndexNotFound { index }) if index == b.0
        ));
    }

    #[test]
    fn same_pin_and_duplicate_wire_errors_leave_counts_unchanged() {
        let mut experiment = CircuitExperiment::new();
        let a = experiment
            .add_element(ground("a", Position::default()))
            .unwrap();
        let b = experiment
            .add_element(ground("b", Position::new(1.0, 0.0, 0.0)))
            .unwrap();

        assert!(matches!(
            experiment.add_wire(pin(a), pin(a), WireColor::Blue),
            Err(Error::SamePinWire)
        ));
        assert_eq!(experiment.wire_count(), 0);
        experiment
            .add_wire(pin(a), pin(b), WireColor::Blue)
            .unwrap();
        assert!(matches!(
            experiment.add_wire(pin(b), pin(a), WireColor::Red),
            Err(Error::WireExists)
        ));
        assert_eq!(experiment.wire_count(), 1);
    }

    #[test]
    fn pin_lookup_uses_symbolic_pin_name() {
        let mut experiment = CircuitExperiment::new();
        let idx = experiment
            .add_element(ground("ground", Position::default()))
            .unwrap();
        assert_eq!(experiment.pin(idx, "i"), Some(pin(idx)));
        assert_eq!(experiment.pin(idx, "missing"), None);
        assert_eq!(experiment.pin(ElementIdx(99), "i"), None);
    }

    #[test]
    fn merge_remaps_indices_and_copies_wires() {
        let mut destination = CircuitExperiment::new();
        let existing = destination
            .add_element(ground("existing", Position::default()))
            .unwrap();

        let mut source = CircuitExperiment::new();
        let left = source
            .add_element(ground("left", Position::new(1.0, 0.0, 0.0)))
            .unwrap();
        let right = source
            .add_element(ground("right", Position::new(2.0, 0.0, 0.0)))
            .unwrap();
        source
            .add_wire(pin(left), pin(right), WireColor::Green)
            .unwrap();

        destination.merge(source).unwrap();
        let merged_left = destination.element_by_id("left").unwrap();
        let merged_right = destination.element_by_id("right").unwrap();
        assert_eq!(existing, ElementIdx(0));
        assert_eq!(merged_left, ElementIdx(1));
        assert_eq!(merged_right, ElementIdx(2));
        assert_eq!(destination.wire_count(), 1);
        assert_eq!(
            destination
                .wire(pin(merged_right), pin(merged_left))
                .unwrap()
                .color,
            WireColor::Green
        );
    }

    #[test]
    fn merge_duplicate_identifier_leaves_experiment_unchanged() {
        let mut destination = CircuitExperiment::new();
        let keep = destination
            .add_element(ground("same", Position::default()))
            .unwrap();
        let mut source = CircuitExperiment::new();
        let a = source
            .add_element(ground("new", Position::new(1.0, 0.0, 0.0)))
            .unwrap();
        let b = source
            .add_element(ground("same", Position::new(2.0, 0.0, 0.0)))
            .unwrap();
        source.add_wire(pin(a), pin(b), WireColor::Yellow).unwrap();

        assert!(matches!(
            destination.merge(source),
            Err(Error::DuplicateIdentifier(identifier)) if identifier == "same"
        ));
        assert_eq!(destination.len(), 1);
        assert_eq!(destination.wire_count(), 0);
        assert_eq!(destination.element_by_id("same"), Some(keep));
        assert_eq!(destination.element_by_id("new"), None);
    }

    #[test]
    fn insertion_order_survives_removal_and_readdition() {
        let mut experiment = CircuitExperiment::new();
        let first = experiment
            .add_element(ground("first", Position::default()))
            .unwrap();
        let second = experiment
            .add_element(ground("second", Position::new(1.0, 0.0, 0.0)))
            .unwrap();
        experiment.remove_element(first).unwrap();
        let third = experiment
            .add_element(ground("third", Position::new(2.0, 0.0, 0.0)))
            .unwrap();

        assert_eq!(
            experiment
                .elements()
                .map(|(idx, element)| (idx, element.meta.identifier.as_str()))
                .collect::<Vec<_>>(),
            vec![(second, "second"), (third, "third")]
        );
        assert_eq!(third, ElementIdx(2));
    }

    #[test]
    fn invalid_pins_and_missing_wire_are_reported_without_side_effects() {
        let mut experiment = CircuitExperiment::new();
        let a = experiment
            .add_element(ground("a", Position::default()))
            .unwrap();
        let b = experiment
            .add_element(ground("b", Position::new(1.0, 0.0, 0.0)))
            .unwrap();
        let invalid = PinId {
            element: a,
            label: 8,
        };
        assert!(matches!(
            experiment.add_wire(invalid, pin(b), WireColor::Red),
            Err(Error::InvalidPin { element, label: 8 }) if element == a.0
        ));
        assert_eq!(experiment.wire_count(), 0);
        assert!(matches!(
            experiment.remove_wire(pin(a), pin(b)),
            Err(Error::WireNotFound)
        ));
        assert_eq!(experiment.wire_count(), 0);
    }

    #[test]
    fn mutable_element_metadata_invalidates_and_refreshes_lookups() {
        let mut experiment = CircuitExperiment::new();
        let idx = experiment
            .add_element(ground("before", Position::default()))
            .unwrap();
        let new_position = Position::new(4.0, 5.0, 6.0);
        let element = experiment.element_mut(idx).unwrap();
        element.meta.identifier = "after".to_owned();
        element.meta.position = new_position;

        assert_eq!(experiment.element_by_id("before"), None);
        assert_eq!(experiment.element_by_id("after"), Some(idx));
        assert_eq!(experiment.element_by_position(&new_position), Some(idx));
        assert_eq!(experiment.index_of("after"), Some(idx));
    }
}
