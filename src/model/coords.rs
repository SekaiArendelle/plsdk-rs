//! Coordinates and coordinate serialization used by circuit elements.

use std::hash::{Hash, Hasher};

use crate::model::{Error, pyfloat};

/// A three-dimensional position used as a circuit-element lookup key.
///
/// NaN coordinates are outside the supported domain because NaN is not equal
/// to itself. Constructors check finiteness in debug builds.
#[derive(Clone, Copy, Debug)]
pub struct Position {
    /// The x coordinate.
    pub x: f64,
    /// The y coordinate.
    pub y: f64,
    /// The z coordinate.
    pub z: f64,
}

impl Position {
    /// Creates a position from its x, y, and z coordinates.
    pub fn new(x: f64, y: f64, z: f64) -> Self {
        debug_assert!(x.is_finite() && y.is_finite() && z.is_finite());
        Self { x, y, z }
    }

    /// Serializes coordinates in `.plsav` x, z, y order without spaces.
    pub fn to_plsav_string(self) -> String {
        format!(
            "{},{},{}",
            pyfloat::format_py_float(self.x),
            pyfloat::format_py_float(self.z),
            pyfloat::format_py_float(self.y)
        )
    }

    /// Parses exactly three comma-separated `.plsav` values in x, z, y order.
    pub fn from_plsav_str(text: &str) -> Result<Self, Error> {
        let (x, y, z) = parse_xyz(text)?;
        Ok(Self::new(x, y, z))
    }
}

impl Default for Position {
    fn default() -> Self {
        Self::new(0.0, 0.0, 0.0)
    }
}

impl PartialEq for Position {
    fn eq(&self, other: &Self) -> bool {
        self.x == other.x && self.y == other.y && self.z == other.z
    }
}

impl Eq for Position {}

impl Hash for Position {
    fn hash<H: Hasher>(&self, state: &mut H) {
        hash_coordinate(self.x, state);
        hash_coordinate(self.y, state);
        hash_coordinate(self.z, state);
    }
}

/// A three-dimensional rotation used by a circuit element.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rotation {
    /// The x-axis rotation in degrees.
    pub x: f64,
    /// The y-axis rotation in degrees.
    pub y: f64,
    /// The z-axis rotation in degrees.
    pub z: f64,
}

impl Rotation {
    /// Creates a rotation from its x, y, and z components.
    pub fn new(x: f64, y: f64, z: f64) -> Self {
        debug_assert!(x.is_finite() && y.is_finite() && z.is_finite());
        Self { x, y, z }
    }

    /// Serializes rotations in `.plsav` x, z, y order without spaces.
    pub fn to_plsav_string(self) -> String {
        format!(
            "{},{},{}",
            pyfloat::format_py_float(self.x),
            pyfloat::format_py_float(self.z),
            pyfloat::format_py_float(self.y)
        )
    }

    /// Parses exactly three comma-separated `.plsav` values in x, z, y order.
    pub fn from_plsav_str(text: &str) -> Result<Self, Error> {
        let (x, y, z) = parse_xyz(text)?;
        Ok(Self::new(x, y, z))
    }
}

impl Default for Rotation {
    fn default() -> Self {
        Self::new(0.0, 0.0, 180.0)
    }
}

fn parse_xyz(text: &str) -> Result<(f64, f64, f64), Error> {
    let mut parts = text.split(',');
    let (Some(x_text), Some(z_text), Some(y_text)) = (parts.next(), parts.next(), parts.next())
    else {
        return Err(Error::InvalidSave(format!(
            "expected three coordinates in {text:?}"
        )));
    };
    if parts.next().is_some() {
        return Err(Error::InvalidSave(format!(
            "expected three coordinates in {text:?}"
        )));
    }
    let parse = |part: &str| {
        // Python's float() ignores surrounding whitespace, so tolerate it when reading
        // hand-edited saves. Non-finite tokens are rejected: the Rust model keeps a
        // finite coordinate domain (see the module docs).
        pyfloat::parse_py_float(part.trim()).ok_or_else(|| Error::InvalidNumber(part.to_owned()))
    };
    Ok((parse(x_text)?, parse(y_text)?, parse(z_text)?))
}

fn hash_coordinate<H: Hasher>(value: f64, state: &mut H) {
    // Float equality treats both signed zeros as equal, so their hashes must match.
    (if value == 0.0 {
        0.0_f64.to_bits()
    } else {
        value.to_bits()
    })
    .hash(state);
}

#[cfg(test)]
mod tests {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};

    use super::{Position, Rotation};

    #[test]
    fn plsav_order_and_round_trip() {
        let position = Position::new(1.0, 2.0, 3.0);
        assert_eq!(position.to_plsav_string(), "1.0,3.0,2.0");
        assert_eq!(Position::from_plsav_str("1.0,3.0,2.0").unwrap(), position);

        let rotation = Rotation::new(90.0, 45.0, -30.0);
        assert_eq!(rotation.to_plsav_string(), "90.0,-30.0,45.0");
        assert_eq!(
            Rotation::from_plsav_str("90.0,-30.0,45.0").unwrap(),
            rotation
        );
    }

    #[test]
    fn float_serialization_and_invalid_input() {
        assert_eq!(
            Position::new(1e-7, -0.0, 0.0).to_plsav_string(),
            "1e-07,0.0,-0.0"
        );
        assert!(Position::from_plsav_str("1.0,2.0").is_err());
        assert!(Position::from_plsav_str("1.0,2.0,3.0,4.0").is_err());
        assert!(Position::from_plsav_str("1.0,2.0,junk").is_err());
        assert!(Position::from_plsav_str("").is_err());
        assert!(Position::from_plsav_str(",,").is_err());
        // Non-finite values are outside the supported domain, unlike Python's float().
        assert!(Position::from_plsav_str("nan,0.0,0.0").is_err());
        assert!(Position::from_plsav_str("inf,0.0,0.0").is_err());
    }

    #[test]
    fn tolerates_whitespace_like_python_float() {
        let expected = Position::new(1.0, 2.0, 3.0);
        assert_eq!(
            Position::from_plsav_str("1.0, 3.0 , 2.0").unwrap(),
            expected
        );
    }

    #[test]
    fn signed_zero_is_preserved_per_axis() {
        let parsed = Position::from_plsav_str("0.0,-0.0,-0.0").unwrap();
        assert_eq!(parsed, Position::new(0.0, 0.0, 0.0));
        assert_eq!(parsed.to_plsav_string(), "0.0,-0.0,-0.0");
        assert!(parsed.z.is_sign_negative());
    }

    #[test]
    fn signed_zero_positions_have_equal_hashes() {
        let negative_zero = Position::new(-0.0, 0.0, 0.0);
        let positive_zero = Position::new(0.0, 0.0, 0.0);
        assert_eq!(negative_zero, positive_zero);
        let mut negative_hash = DefaultHasher::new();
        let mut positive_hash = DefaultHasher::new();
        negative_zero.hash(&mut negative_hash);
        positive_zero.hash(&mut positive_hash);
        assert_eq!(negative_hash.finish(), positive_hash.finish());
    }

    #[test]
    fn defaults_match_element_conventions() {
        assert_eq!(Position::default(), Position::new(0.0, 0.0, 0.0));
        assert_eq!(Rotation::default(), Rotation::new(0.0, 0.0, 180.0));
    }
}
