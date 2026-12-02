//! Validates the generated element catalog against the Python reference fixtures.
//!
//! `tests/fixtures/elements.json` is produced by `tools/introspect_elements.py`, which
//! constructs every element with its defaults and records the exact `ModelID`, pins and
//! `as_dict()` payload. This test re-derives the same data from the Rust model.

use plsdk::model::element::{Element, ElementKind, ElementMeta, PropValue};
use plsdk::model::{Position, Rotation};
use serde_json::Value;

fn fixtures() -> Vec<Value> {
    let text = include_str!("fixtures/elements.json");
    serde_json::from_str(text).expect("fixtures parse")
}

fn number(value: &Value) -> Option<f64> {
    value.as_f64()
}

fn prop_number(value: &PropValue) -> Option<f64> {
    match value {
        PropValue::Int(v) => Some(*v as f64),
        PropValue::Num(v) => Some(*v),
        PropValue::Bool(v) => Some(u8::from(*v) as f64),
        PropValue::Null | PropValue::Str(_) => None,
    }
}

#[test]
fn every_catalogued_element_matches_the_reference_defaults() {
    let mut checked = 0usize;
    let mut skipped = Vec::new();

    for entry in fixtures() {
        let class = entry["class"].as_str().unwrap_or("?");
        let Some(model_id) = entry["model_id"].as_str() else {
            continue;
        };
        let Some(baseline) = entry["as_dict"].as_object() else {
            skipped.push(format!("{class}: no baseline payload"));
            continue;
        };

        let Some(kind) = ElementKind::default_for(model_id) else {
            skipped.push(format!("{class}: not in catalog"));
            continue;
        };
        checked += 1;

        assert_eq!(kind.model_id(), model_id, "{class} model id");
        assert_eq!(
            kind.zh_name(),
            entry["zh_name"].as_str().unwrap_or(model_id),
            "{class} zh_name"
        );

        let locked = baseline["Properties"]["锁定"]
            .as_i64()
            .map(|v| v != 0)
            .unwrap_or(true);
        let meta = ElementMeta::with_identifier("probe", Position::new(1.0, 2.0, 3.0));
        let element = Element::with_meta(meta, kind);

        // Pins: same names, labels and order.
        let expected_pins = entry["pins"].as_array();
        if let Some(expected_pins) = expected_pins {
            let actual: Vec<_> = element.pins().iter().map(|p| (p.name, p.label)).collect();
            let expected: Vec<_> = expected_pins
                .iter()
                .map(|p| {
                    (
                        p["name"].as_str().unwrap_or("?"),
                        u8::try_from(p["label"].as_u64().unwrap_or(0)).unwrap(),
                    )
                })
                .collect();
            assert_eq!(actual, expected, "{class} pins");
        }

        // Properties: same key set, numerically equal values.
        let actual_props = element.properties();
        for (key, value) in baseline["Properties"].as_object().expect("properties") {
            let Some((_, actual)) = actual_props.iter().find(|(k, _)| k == key) else {
                panic!("{class}: missing property {key}");
            };
            match (number(value), prop_number(actual)) {
                (Some(expected), Some(actual)) => {
                    assert_eq!(expected, actual, "{class}: property {key} mismatch")
                }
                _ => {
                    let actual_json = match actual {
                        PropValue::Str(s) => Value::String(s.clone()),
                        PropValue::Bool(b) => Value::Bool(*b),
                        PropValue::Null => Value::Null,
                        PropValue::Int(v) => Value::from(*v),
                        PropValue::Num(v) => Value::from(*v),
                    };
                    assert_eq!(value, &actual_json, "{class}: property {key}");
                }
            }
        }
        assert_eq!(
            actual_props.len(),
            baseline["Properties"].as_object().unwrap().len(),
            "{class}: property count"
        );
        let locked_pos = actual_props.iter().position(|(k, _)| *k == "锁定");
        assert!(locked_pos.is_some(), "{class}: missing 锁定");
        assert_eq!(
            element
                .properties()
                .iter()
                .find(|(k, _)| *k == "锁定")
                .unwrap()
                .1,
            PropValue::Int(i64::from(locked)),
            "{class}: 锁定 encoding"
        );

        // Statistics: same keys and numeric values.
        let actual_stats = element.statistics();
        let expected_stats = baseline["Statistics"].as_object().expect("statistics");
        assert_eq!(
            actual_stats.len(),
            expected_stats.len(),
            "{class}: statistics count"
        );
        for (key, value) in expected_stats {
            let Some((_, actual)) = actual_stats.iter().find(|(k, _)| k == key) else {
                panic!("{class}: missing statistic {key}");
            };
            if let Some(expected) = number(value) {
                assert_eq!(
                    prop_number(actual),
                    Some(expected),
                    "{class}: statistic {key}"
                );
            }
        }
    }

    assert!(
        checked > 80,
        "only {checked} elements checked; skips: {skipped:?}"
    );
}

#[test]
fn default_rotation_matches_the_reference_constructor_defaults() {
    // The reference lib defaults element rotation to Rotation(0, 0, 180). Python keeps
    // integer literals in that string ("0,180,0"); this crate stores f64 and therefore
    // writes "0.0,180.0,0.0". Both parse to the same rotation.
    let meta = ElementMeta::new(Position::new(1.0, 2.0, 3.0));
    assert_eq!(meta.rotation.to_plsav_string(), "0.0,180.0,0.0");
    assert_eq!(meta.rotation, Rotation::new(0.0, 0.0, 180.0));
    assert!(meta.locked);
    assert_eq!(meta.label, None);
}
