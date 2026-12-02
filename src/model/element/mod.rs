//! Circuit elements: one enum variant per Physics-Lab-AR `ModelID`.
//!
//! The reference Python library models elements as a class hierarchy with an abstract
//! base class. This rewrite uses a tagged enum instead: shared metadata lives in
//! [`ElementMeta`], per-type state lives in the variant payload, and behaviour that
//! depends on the type is a `match` rather than a virtual call.

pub mod catalog;

pub use catalog::{ElementKind, Levels, SensorSpec};

use crate::model::coords::{Position, Rotation};

/// Numeric label identifying a pin on its element.
pub type PinLabel = u8;

/// A static description of one pin: its stable name and its numeric label.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PinSpec {
    /// Symbolic name used by the reference library (`"red"`, `"mid"`, `"i_up"`, ...).
    pub name: &'static str,
    /// Value stored as `SourcePin`/`TargetPin` in the save file.
    pub label: PinLabel,
}

impl PinSpec {
    /// Creates a pin description.
    pub const fn new(name: &'static str, label: PinLabel) -> Self {
        Self { name, label }
    }
}

/// Metadata every element carries, independent of its type.
#[derive(Debug, Clone, PartialEq)]
pub struct ElementMeta {
    /// UUID string referenced by wires; stable across save/load.
    pub identifier: String,
    /// World-space position.
    pub position: Position,
    /// Euler rotation.
    pub rotation: Rotation,
    /// Whether the element is locked in the editor (`锁定` property).
    pub locked: bool,
    /// Optional user-visible label.
    pub label: Option<String>,
}

impl ElementMeta {
    /// Builds metadata with a fresh UUID, the given position, the default rotation,
    /// `locked = true` and no label, matching the reference constructor defaults.
    #[must_use]
    pub fn new(position: Position) -> Self {
        Self {
            identifier: uuid::Uuid::new_v4().to_string(),
            position,
            rotation: Rotation::default(),
            locked: true,
            label: None,
        }
    }

    /// Builds metadata with an explicit identifier and position, for deterministic tests.
    #[must_use]
    pub fn with_identifier(identifier: impl Into<String>, position: Position) -> Self {
        Self {
            identifier: identifier.into(),
            position,
            rotation: Rotation::default(),
            locked: true,
            label: None,
        }
    }
}

/// One circuit element: metadata plus its type-specific kind.
#[derive(Debug, Clone, PartialEq)]
pub struct Element {
    /// Shared metadata.
    pub meta: ElementMeta,
    /// Type-specific state.
    pub kind: ElementKind,
}

impl Element {
    /// Creates an element with freshly generated metadata.
    #[must_use]
    pub fn new(kind: ElementKind, position: Position) -> Self {
        Self {
            meta: ElementMeta::new(position),
            kind,
        }
    }

    /// Creates an element with explicit metadata.
    #[must_use]
    pub fn with_meta(meta: ElementMeta, kind: ElementKind) -> Self {
        Self { meta, kind }
    }

    /// The `ModelID` string this element serialises as.
    #[must_use]
    pub fn model_id(&self) -> &'static str {
        self.kind.model_id()
    }

    /// The Chinese display name reported by the reference library.
    #[must_use]
    pub fn zh_name(&self) -> &'static str {
        self.kind.zh_name()
    }

    /// The element's pins, ordered by `pin_label`.
    #[must_use]
    pub fn pins(&self) -> &'static [PinSpec] {
        self.kind.pins()
    }

    /// Looks a pin up by its symbolic name.
    #[must_use]
    pub fn pin(&self, name: &str) -> Option<PinSpec> {
        self.pins().iter().copied().find(|pin| pin.name == name)
    }

    /// Serialised `Properties`, in the reference library's key order.
    #[must_use]
    pub fn properties(&self) -> Vec<(&'static str, PropValue)> {
        self.kind.properties(self.meta.locked)
    }

    /// Serialised `Statistics`, in the reference library's key order.
    #[must_use]
    pub fn statistics(&self) -> Vec<(&'static str, PropValue)> {
        self.kind.statistics()
    }
}

/// A JSON scalar as written by the reference library.
#[derive(Debug, Clone, PartialEq)]
pub enum PropValue {
    /// JSON `null`.
    Null,
    /// JSON `true`/`false`.
    Bool(bool),
    /// An integer token, e.g. `锁定` and boolean flags the reference writes as `0`/`1`.
    Int(i64),
    /// A number; the writer emits an integer token when the value is integral.
    Num(f64),
    /// A string.
    Str(String),
}

impl PropValue {
    /// Numeric value, accepting integer tokens.
    #[must_use]
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Int(v) => Some(*v as f64),
            Self::Num(v) => Some(*v),
            Self::Bool(v) => Some(f64::from(u8::from(*v))),
            Self::Null | Self::Str(_) => None,
        }
    }

    /// Integer value, accepting both integer tokens and bool flags.
    #[must_use]
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int(v) => Some(*v),
            Self::Bool(v) => Some(i64::from(*v)),
            Self::Num(v) => Some(*v as i64),
            Self::Null | Self::Str(_) => None,
        }
    }

    /// Boolean value, accepting the `0`/`1` encoding the reference library uses.
    #[must_use]
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(v) => Some(*v),
            Self::Int(v) => Some(*v != 0),
            Self::Num(v) => Some(*v != 0.0),
            Self::Null | Self::Str(_) => None,
        }
    }
}
