//! Typed errors produced by circuit-model operations.

/// Errors returned while creating, looking up, or serializing model data.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// An identifier is already assigned to another element.
    #[error("Duplicate element identifier {0}")]
    DuplicateIdentifier(String),
    /// An element could not be found by its identifier.
    #[error("Can't find element with identifier {id}")]
    ElementNotFound {
        /// The requested element identifier.
        id: String,
    },
    /// An element could not be found at a serialized position.
    #[error("Can't find element with position {position}")]
    PositionNotFound {
        /// The requested position string.
        position: String,
    },
    /// An element index is outside the valid range.
    #[error("parameter index out of range, index: {index}, but elements count is {len}")]
    IndexOutOfRange {
        /// The requested element index.
        index: usize,
        /// The number of elements available.
        len: usize,
    },
    /// An element arena index has no live element.
    #[error("Can't find element at index {index}")]
    ElementIndexNotFound {
        /// The missing stable arena index.
        index: u32,
    },
    /// The element arena has exhausted its representable indices.
    #[error("Element arena index space is exhausted")]
    ElementIndexExhausted,
    /// A pin label does not exist on the referenced element.
    #[error("Pin label {label} does not exist on element index {element}")]
    InvalidPin {
        /// The stable index of the referenced element.
        element: u32,
        /// The invalid numeric pin label.
        label: u8,
    },
    /// A wire already connects the specified pins.
    #[error("A wire already exists between the specified pins")]
    WireExists,
    /// No wire connects the specified pins.
    #[error("No wire exists between the specified pins")]
    WireNotFound,
    /// A wire was requested between two pins belonging to the same element pin.
    #[error("Cannot create a wire between the same pin")]
    SamePinWire,
    /// A serialized model identifier is not recognized.
    #[error("Unknown model identifier {0}")]
    UnknownModelId(String),
    /// A save file or its serialized structure is invalid.
    #[error("Invalid save: {0}")]
    InvalidSave(String),
    /// A serialized numeric value is invalid or non-finite.
    #[error("Invalid number: {0}")]
    InvalidNumber(String),
    /// An input or output operation failed.
    #[error(transparent)]
    Io(#[from] std::io::Error),
    /// JSON serialization or parsing failed.
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

#[cfg(test)]
mod tests {
    use super::Error;

    #[test]
    fn messages_match_the_reference_wording() {
        assert_eq!(
            Error::ElementNotFound { id: "abc".into() }.to_string(),
            "Can't find element with identifier abc"
        );
        assert_eq!(
            Error::PositionNotFound {
                position: "1,2,3".into()
            }
            .to_string(),
            "Can't find element with position 1,2,3"
        );
        assert_eq!(
            Error::IndexOutOfRange { index: 3, len: 2 }.to_string(),
            "parameter index out of range, index: 3, but elements count is 2"
        );
        assert_eq!(
            Error::SamePinWire.to_string(),
            "Cannot create a wire between the same pin"
        );
        assert_eq!(
            Error::UnknownModelId("Nope".into()).to_string(),
            "Unknown model identifier Nope"
        );
    }

    #[test]
    fn io_and_json_errors_convert_without_losing_the_message() {
        let io: Error = std::io::Error::new(std::io::ErrorKind::NotFound, "missing").into();
        assert!(io.to_string().contains("missing"));

        let json: Error = serde_json::from_str::<serde_json::Value>("{")
            .unwrap_err()
            .into();
        assert!(!json.to_string().is_empty());
    }
}
