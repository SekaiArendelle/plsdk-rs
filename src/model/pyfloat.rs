//! Python-compatible formatting and parsing for finite floating-point values.

/// Formats a finite `f64` using Python's `repr(float)` conventions.
///
/// Python prints the shortest decimal that round-trips, and — unlike Rust's
/// `{:?}`, which rounds halfway cases away from zero — it rounds the final digit
/// to even. For `1000000000000000.25` Python prints `"1000000000000000.2"`
/// while Rust prints `"1000000000000000.3"`.
///
/// To reproduce Python's choice, the value is first rounded to the fewest
/// significant digits that parse back to the same `f64`; `flt2dec`'s
/// fixed-precision formatting rounds those digits correctly (half to even).
/// Only the notation is then rewritten: decimal notation for decimal exponents
/// in `[-4, 16)`, scientific otherwise with a signed, at-least-two-digit
/// exponent. Integral values keep `.0`, and the sign bit of zero is preserved.
///
/// # Panics
///
/// Panics for non-finite input; callers hold a domain of finite coordinates and
/// properties, and JSON has no way to represent them portably.
pub fn format_py_float(value: f64) -> String {
    assert!(
        value.is_finite(),
        "Python float formatting requires a finite value"
    );
    if value == 0.0 {
        return if value.is_sign_negative() {
            "-0.0"
        } else {
            "0.0"
        }
        .to_owned();
    }

    let sign = if value.is_sign_negative() { "-" } else { "" };
    let unsigned = value.abs();

    // Fewest significant digits whose correctly-rounded decimal parses back.
    let mut scientific = String::new();
    for precision in 0..=17 {
        let candidate = format!("{:.*e}", precision, unsigned);
        if candidate.parse::<f64>() == Ok(unsigned) {
            scientific = candidate;
            break;
        }
    }
    debug_assert!(!scientific.is_empty());

    let (mantissa, exponent) = scientific
        .split_once('e')
        .expect("Rust scientific notation always has an exponent");
    let exponent: i32 = exponent.parse().expect("valid Rust float exponent");
    let digits: String = mantissa.chars().filter(|&ch| ch != '.').collect();
    let digits = digits.trim_end_matches('0');
    let digits = if digits.is_empty() { "0" } else { digits };
    let decimal_point = exponent + 1;

    let body = if !(-4..16).contains(&exponent) {
        let (first, fraction) = digits.split_at(1);
        let exponent_sign = if exponent < 0 { '-' } else { '+' };
        if fraction.is_empty() {
            format!("{first}e{exponent_sign}{:02}", exponent.abs())
        } else {
            format!("{first}.{fraction}e{exponent_sign}{:02}", exponent.abs())
        }
    } else if decimal_point <= 0 {
        format!("0.{}{digits}", "0".repeat((-decimal_point) as usize))
    } else if decimal_point as usize >= digits.len() {
        format!(
            "{digits}{}.0",
            "0".repeat(decimal_point as usize - digits.len())
        )
    } else {
        let (integer, fraction) = digits.split_at(decimal_point as usize);
        format!("{integer}.{fraction}")
    };

    format!("{sign}{body}")
}

/// Parses a finite decimal float, rejecting non-finite values and extra text.
pub fn parse_py_float(text: &str) -> Option<f64> {
    let value = text.parse::<f64>().ok()?;
    value.is_finite().then_some(value)
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::{format_py_float, parse_py_float};

    #[test]
    fn matches_python_float_corpus_and_round_trips() {
        let fixture: Value =
            serde_json::from_str(include_str!("../../tests/fixtures/pyfloat.json"))
                .expect("valid float fixture");
        for entry in fixture["values"].as_array().expect("values array") {
            let bits = entry["f64_bits"].as_u64().expect("f64 bits");
            let expected = entry["py_repr"].as_str().expect("Python representation");
            let value = f64::from_bits(bits);
            assert_eq!(format_py_float(value), expected);
            let parsed = parse_py_float(expected).expect("finite Python representation");
            assert_eq!(parsed.to_bits(), bits);
        }
    }

    #[test]
    fn halfway_cases_round_to_even_like_python() {
        // Rust's own shortest formatting picks the odd last digit for these. They are
        // computed rather than written as literals: the exact bit patterns matter, and
        // clippy flags the long literals as excessively precise.
        let tie_15 = 1e15_f64 + 0.25;
        let tie_14 = 1e14_f64 + 0.125;
        let cases: &[(f64, &str)] = &[
            (tie_15, "1000000000000000.2"),
            (tie_14, "100000000000000.12"),
            (2.5, "2.5"),
            (0.5, "0.5"),
        ];
        for (value, expected) in cases {
            assert_eq!(&format_py_float(*value), expected);
        }
    }

    #[test]
    fn rejects_non_finite_or_trailing_text() {
        for invalid in ["NaN", "inf", "1.0x", ""] {
            assert_eq!(parse_py_float(invalid), None);
        }
    }
}
