//! Reading and writing circuit `.plsav` files.
//!
//! The outer document is ordered JSON. Circuit status and camera snapshots are
//! JSON strings embedded inside that document, so both levels use [`Json`]'s
//! Python-compatible writer.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::model::coords::{Position, Rotation};
use crate::model::element::catalog::ElementKind;
use crate::model::element::{Element, ElementMeta, PropValue};
use crate::model::enums::{Tag, WireColor};
use crate::model::error::Error;
use crate::model::experiment::{CircuitExperiment, PinId};
use crate::model::pyjson::Json;

/// Camera view state stored in the experiment envelope.
#[derive(Debug, Clone, PartialEq)]
pub struct CameraSave {
    /// Camera mode (`0` for a circuit).
    pub mode: i64,
    /// Camera distance from the vision center.
    pub distance: f64,
    /// World-space vision center.
    pub vision_center: Position,
    /// Camera target rotation.
    pub target_rotation: Rotation,
}

impl CameraSave {
    /// The reference circuit camera defaults.
    #[must_use]
    pub fn circuit_default() -> Self {
        Self {
            mode: 0,
            distance: 2.7,
            vision_center: Position::new(-0.171_520_5, -0.722_814_6, 1.08),
            target_rotation: Rotation::new(50.0, 0.0, 0.0),
        }
    }
}

/// User-facing metadata serialized into the outer summary object.
#[derive(Debug, Clone, PartialEq)]
pub struct Summary {
    /// Optional experiment subject.
    pub subject: Option<String>,
    /// Optional description; line breaks are split into the reference array form.
    pub description: Option<String>,
    /// Circuit tags, emitted in sorted string order.
    pub tags: Vec<Tag>,
    /// Creation timestamp in milliseconds since the Unix epoch.
    pub creation_date: i64,
}

impl Summary {
    /// Creates a summary with the current Unix timestamp in milliseconds.
    #[must_use]
    pub fn new(subject: Option<String>) -> Self {
        Self {
            subject,
            description: None,
            tags: Vec::new(),
            creation_date: current_time_millis(),
        }
    }
}

/// A circuit experiment together with the save-file camera and summary metadata.
pub struct SaveFile {
    /// Circuit elements and wires.
    pub experiment: CircuitExperiment,
    /// Camera state.
    pub camera: CameraSave,
    /// Summary metadata.
    pub summary: Summary,
}

impl SaveFile {
    /// Creates a save file using the reference circuit camera defaults.
    #[must_use]
    pub fn new(experiment: CircuitExperiment, summary: Summary) -> Self {
        Self {
            experiment,
            camera: CameraSave::circuit_default(),
            summary,
        }
    }

    /// Converts this save file into the ordered outer JSON object.
    pub fn to_json(&self) -> Result<Json, Error> {
        self.validate_serializable_numbers()?;
        let status = status_json(&self.experiment);
        let camera = camera_json(&self.camera);
        let summary = summary_json(&self.summary);
        let subject = self
            .summary
            .subject
            .as_ref()
            .map_or(Json::Null, |value| Json::Str(value.clone()));

        Ok(Json::Object(vec![
            ("Type".to_owned(), Json::Int(0)),
            (
                "Experiment".to_owned(),
                Json::Object(vec![
                    ("ID".to_owned(), Json::Null),
                    ("Type".to_owned(), Json::Int(0)),
                    (
                        "Components".to_owned(),
                        Json::Int(self.experiment.len() as i64),
                    ),
                    ("Subject".to_owned(), subject),
                    ("StatusSave".to_owned(), Json::Str(status.to_python_json())),
                    ("CameraSave".to_owned(), Json::Str(camera.to_python_json())),
                    ("Version".to_owned(), Json::Int(2405)),
                    (
                        "CreationDate".to_owned(),
                        Json::Int(self.summary.creation_date),
                    ),
                    ("Paused".to_owned(), Json::Bool(false)),
                    ("Summary".to_owned(), Json::Null),
                    ("Plots".to_owned(), Json::Null),
                ]),
            ),
            ("ID".to_owned(), Json::Null),
            ("Summary".to_owned(), summary),
            ("CreationDate".to_owned(), Json::Int(0)),
            (
                "InternalName".to_owned(),
                self.summary
                    .subject
                    .as_ref()
                    .map_or(Json::Null, |value| Json::Str(value.clone())),
            ),
            ("Speed".to_owned(), Json::Float(1.0)),
            ("SpeedMinimum".to_owned(), Json::Float(0.0002)),
            ("SpeedMaximum".to_owned(), Json::Float(2.0)),
            ("SpeedReal".to_owned(), Json::Float(0.0)),
            ("Paused".to_owned(), Json::Bool(false)),
            ("Version".to_owned(), Json::Int(0)),
            ("CameraSnapshot".to_owned(), Json::Null),
            ("Plots".to_owned(), Json::Array(Vec::new())),
            ("Widgets".to_owned(), Json::Array(Vec::new())),
            ("WidgetGroups".to_owned(), Json::Array(Vec::new())),
            ("Bookmarks".to_owned(), Json::Object(Vec::new())),
            (
                "Interfaces".to_owned(),
                Json::Object(vec![
                    ("Play-Expanded".to_owned(), Json::Bool(false)),
                    ("Chart-Expanded".to_owned(), Json::Bool(false)),
                ]),
            ),
        ]))
    }

    fn validate_serializable_numbers(&self) -> Result<(), Error> {
        validate_number(self.camera.distance, "camera.distance")?;
        validate_position(self.camera.vision_center, "camera.vision_center")?;
        validate_rotation(self.camera.target_rotation, "camera.target_rotation")?;

        for (_, element) in self.experiment.elements() {
            validate_position(element.meta.position, "element.position")?;
            validate_rotation(element.meta.rotation, "element.rotation")?;
            for (name, value) in element.properties().into_iter().chain(element.statistics()) {
                if let PropValue::Num(value) = value {
                    validate_number(value, &format!("element numeric field {name}"))?;
                }
            }
        }
        Ok(())
    }

    /// Parses an ordered JSON save-file value.
    pub fn from_json(value: &Json) -> Result<Self, Error> {
        if value
            .get("Type")
            .is_some_and(|kind| number(kind) != Some(0.0))
        {
            return Err(Error::InvalidSave(
                "top-level Type must be 0 for a circuit save".to_owned(),
            ));
        }

        let experiment_value = value.get("Experiment");
        if let Some(experiment) = experiment_value {
            object(experiment, "Experiment")?;
        }
        let status_value = experiment_value
            .and_then(|experiment| experiment.get("StatusSave"))
            .or_else(|| value.get("StatusSave"))
            .ok_or_else(|| invalid("missing StatusSave"))?;
        let camera_value = experiment_value
            .and_then(|experiment| experiment.get("CameraSave"))
            .or_else(|| value.get("CameraSave"))
            .ok_or_else(|| invalid("missing CameraSave"))?;

        let status = parse_embedded_json(status_value, "StatusSave")?;
        let camera = parse_camera(&parse_embedded_json(camera_value, "CameraSave")?)?;
        let circuit = parse_status(&status)?;

        let fallback_subject = experiment_value
            .and_then(|experiment| experiment.get("Subject"))
            .or_else(|| value.get("Subject"))
            .map(|subject| optional_string(Some(subject), "Experiment.Subject"))
            .transpose()?
            .flatten();
        let summary_value = value.get("Summary");
        let summary = match summary_value {
            Some(summary @ Json::Object(_)) => parse_summary(summary)?,
            Some(Json::Null) | None => Summary::new(fallback_subject),
            Some(_) => return Err(invalid("Summary must be an object or null")),
        };

        Ok(Self {
            experiment: circuit,
            camera,
            summary,
        })
    }

    /// Encodes this save file as UTF-8 Python-compatible JSON without a trailing newline.
    pub fn to_bytes(&self) -> Result<Vec<u8>, Error> {
        Ok(self.to_json()?.to_python_json().into_bytes())
    }

    /// Parses a save file from UTF-8 JSON bytes.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, Error> {
        let parsed: serde_json::Value = serde_json::from_slice(bytes)?;
        Self::from_json(&Json::from_serde(&parsed))
    }

    /// Writes this save file to `path`.
    pub fn save(&self, path: &Path) -> Result<(), Error> {
        std::fs::write(path, self.to_bytes()?)?;
        Ok(())
    }

    /// Reads and parses a save file from `path`.
    pub fn load(path: &Path) -> Result<Self, Error> {
        Self::from_bytes(&std::fs::read(path)?)
    }
}

fn validate_number(value: f64, field: &str) -> Result<(), Error> {
    if value.is_finite() {
        Ok(())
    } else {
        Err(Error::InvalidNumber(field.to_owned()))
    }
}

fn validate_position(position: Position, field: &str) -> Result<(), Error> {
    validate_number(position.x, &format!("{field}.x"))?;
    validate_number(position.y, &format!("{field}.y"))?;
    validate_number(position.z, &format!("{field}.z"))
}

fn validate_rotation(rotation: Rotation, field: &str) -> Result<(), Error> {
    validate_number(rotation.x, &format!("{field}.x"))?;
    validate_number(rotation.y, &format!("{field}.y"))?;
    validate_number(rotation.z, &format!("{field}.z"))
}

fn current_time_millis() -> i64 {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_millis());
    i64::try_from(millis).unwrap_or(i64::MAX)
}

fn status_json(experiment: &CircuitExperiment) -> Json {
    let elements = experiment
        .elements()
        .map(|(_, element)| element_to_json(element))
        .collect();

    let wires = experiment
        .wires()
        .filter_map(|(source, target, info)| {
            let source_element = experiment.element(source.element)?;
            let target_element = experiment.element(target.element)?;
            Some(Json::Object(vec![
                (
                    "Source".to_owned(),
                    Json::Str(source_element.meta.identifier.clone()),
                ),
                ("SourcePin".to_owned(), Json::Int(i64::from(source.label))),
                (
                    "Target".to_owned(),
                    Json::Str(target_element.meta.identifier.clone()),
                ),
                ("TargetPin".to_owned(), Json::Int(i64::from(target.label))),
                (
                    "ColorName".to_owned(),
                    Json::Str(info.color.as_plsav_str().to_owned()),
                ),
            ]))
        })
        .collect();

    Json::Object(vec![
        ("SimulationSpeed".to_owned(), Json::Float(1.0)),
        ("Elements".to_owned(), Json::Array(elements)),
        ("Wires".to_owned(), Json::Array(wires)),
    ])
}

/// Converts an element to its ordered `.plsav` element JSON representation.
///
/// The returned value contains the same fields and Python-compatible JSON values
/// used in `Experiment.StatusSave.Elements` by [`SaveFile::to_json`].
#[must_use]
pub fn element_to_json(element: &Element) -> Json {
    let properties = property_object(element.properties());
    let statistics = property_object(element.statistics());
    Json::Object(vec![
        (
            "ModelID".to_owned(),
            Json::Str(element.model_id().to_owned()),
        ),
        (
            "Identifier".to_owned(),
            Json::Str(element.meta.identifier.clone()),
        ),
        ("IsBroken".to_owned(), Json::Bool(false)),
        ("IsLocked".to_owned(), Json::Bool(false)),
        ("Properties".to_owned(), properties),
        ("Statistics".to_owned(), statistics),
        (
            "Position".to_owned(),
            Json::Str(element.meta.position.to_plsav_string()),
        ),
        (
            "Rotation".to_owned(),
            Json::Str(element.meta.rotation.to_plsav_string()),
        ),
        ("DiagramCached".to_owned(), Json::Bool(false)),
        ("DiagramPosition".to_owned(), {
            // The Python element classes emit either three or four
            // components; only the switch models include "Z".
            let mut fields = vec![
                ("X".to_owned(), Json::Int(0)),
                ("Y".to_owned(), Json::Int(0)),
            ];
            if element.kind.diagram_has_z() {
                fields.push(("Z".to_owned(), Json::Int(0)));
            }
            fields.push(("Magnitude".to_owned(), Json::Int(0)));
            Json::Object(fields)
        }),
        ("DiagramRotation".to_owned(), Json::Int(0)),
        (
            "Label".to_owned(),
            element
                .meta
                .label
                .as_ref()
                .map_or(Json::Null, |label| Json::Str(label.clone())),
        ),
    ])
}

fn camera_json(camera: &CameraSave) -> Json {
    Json::Object(vec![
        ("Mode".to_owned(), Json::Int(camera.mode)),
        ("Distance".to_owned(), Json::Float(camera.distance)),
        (
            "VisionCenter".to_owned(),
            Json::Str(camera.vision_center.to_plsav_string()),
        ),
        (
            "TargetRotation".to_owned(),
            Json::Str(camera.target_rotation.to_plsav_string()),
        ),
    ])
}

fn summary_json(summary: &Summary) -> Json {
    let description = summary.description.as_ref().map_or(Json::Null, |text| {
        Json::Array(
            text.split('\n')
                .map(|line| Json::Str(line.to_owned()))
                .collect(),
        )
    });
    let mut tags = summary.tags.clone();
    tags.sort_by(|left, right| left.as_str().cmp(right.as_str()));
    let mut tag_values = Vec::with_capacity(tags.len() + 1);
    tag_values.push(Json::Str("Type-0".to_owned()));
    tag_values.extend(
        tags.into_iter()
            .map(|tag| Json::Str(tag.as_str().to_owned())),
    );
    let subject = summary
        .subject
        .as_ref()
        .map_or(Json::Null, |text| Json::Str(text.clone()));

    Json::Object(vec![
        ("Type".to_owned(), Json::Int(0)),
        ("ParentID".to_owned(), Json::Null),
        ("ParentName".to_owned(), Json::Null),
        ("ParentCategory".to_owned(), Json::Null),
        ("ContentID".to_owned(), Json::Null),
        ("Editor".to_owned(), Json::Null),
        ("Coauthors".to_owned(), Json::Array(Vec::new())),
        ("Description".to_owned(), description),
        ("LocalizedDescription".to_owned(), Json::Null),
        ("Tags".to_owned(), Json::Array(tag_values)),
        ("ModelID".to_owned(), Json::Null),
        ("ModelName".to_owned(), Json::Null),
        ("ModelTags".to_owned(), Json::Array(Vec::new())),
        ("Version".to_owned(), Json::Int(0)),
        ("Language".to_owned(), Json::Null),
        ("Visits".to_owned(), Json::Int(0)),
        ("Stars".to_owned(), Json::Int(0)),
        ("Supports".to_owned(), Json::Int(0)),
        ("Remixes".to_owned(), Json::Int(0)),
        ("Comments".to_owned(), Json::Int(0)),
        ("Price".to_owned(), Json::Int(0)),
        ("Popularity".to_owned(), Json::Int(0)),
        ("CreationDate".to_owned(), Json::Int(summary.creation_date)),
        ("UpdateDate".to_owned(), Json::Int(0)),
        ("SortingDate".to_owned(), Json::Int(0)),
        ("ID".to_owned(), Json::Null),
        ("Category".to_owned(), Json::Null),
        ("Subject".to_owned(), subject),
        ("LocalizedSubject".to_owned(), Json::Null),
        ("Image".to_owned(), Json::Int(0)),
        ("ImageRegion".to_owned(), Json::Int(0)),
        (
            "User".to_owned(),
            Json::Object(vec![
                ("ID".to_owned(), Json::Null),
                ("Nickname".to_owned(), Json::Null),
                ("Signature".to_owned(), Json::Null),
                ("Avatar".to_owned(), Json::Int(0)),
                ("AvatarRegion".to_owned(), Json::Int(0)),
                ("Decoration".to_owned(), Json::Int(0)),
                ("Verification".to_owned(), Json::Null),
            ]),
        ),
        ("Visibility".to_owned(), Json::Int(0)),
        ("Settings".to_owned(), Json::Object(Vec::new())),
        ("Multilingual".to_owned(), Json::Bool(false)),
    ])
}

fn property_object(properties: Vec<(&'static str, PropValue)>) -> Json {
    Json::Object(
        properties
            .into_iter()
            .map(|(name, value)| (name.to_owned(), property_json(value)))
            .collect(),
    )
}

fn property_json(value: PropValue) -> Json {
    match value {
        PropValue::Null => Json::Null,
        PropValue::Bool(value) => Json::Bool(value),
        PropValue::Int(value) => Json::Int(value),
        PropValue::Num(value) => Json::Float(value),
        PropValue::Str(value) => Json::Str(value),
    }
}

fn parse_status(value: &Json) -> Result<CircuitExperiment, Error> {
    let elements_value = required(value, "Elements", "StatusSave")?;
    let element_values = array(elements_value, "StatusSave.Elements")?;
    let mut experiment = CircuitExperiment::new();
    for element_value in element_values {
        let element = element_from_json(element_value)?;
        experiment.add_element(element)?;
    }

    let wire_values = array(required(value, "Wires", "StatusSave")?, "StatusSave.Wires")?;
    for wire_value in wire_values {
        parse_wire(wire_value, &mut experiment)?;
    }
    Ok(experiment)
}

/// Parses one `.plsav` element JSON value into a model element.
///
/// Unknown model identifiers and malformed element fields are returned as
/// [`Error`] values rather than being silently ignored.
pub fn element_from_json(value: &Json) -> Result<Element, Error> {
    let model_id = string(required(value, "ModelID", "element")?, "element.ModelID")?;
    let mut kind = ElementKind::default_for(model_id)
        .ok_or_else(|| Error::UnknownModelId(model_id.to_owned()))?;
    let identifier = string(
        required(value, "Identifier", "element")?,
        "element.Identifier",
    )?;
    let position = Position::from_plsav_str(string(
        required(value, "Position", "element")?,
        "element.Position",
    )?)?;
    let rotation = Rotation::from_plsav_str(string(
        required(value, "Rotation", "element")?,
        "element.Rotation",
    )?)?;
    let label = optional_string(value.get("Label"), "element.Label")?;
    let property_entries = object(
        required(value, "Properties", "element")?,
        "element.Properties",
    )?;
    let recognized_properties = kind
        .properties(true)
        .into_iter()
        .map(|(name, _)| name)
        .collect::<Vec<_>>();
    let properties = property_entries
        .iter()
        .filter(|(name, _)| recognized_properties.contains(&name.as_str()))
        .map(|(name, value)| Ok((name.clone(), parse_prop_value(value, name)?)))
        .collect::<Result<Vec<_>, Error>>()?;
    let locked = properties
        .iter()
        .find_map(|(name, value)| (name == "锁定").then_some(value))
        .map_or(Ok(true), |value| {
            value
                .as_bool()
                .ok_or_else(|| invalid("element.Properties.锁定 must be boolean or numeric"))
        })?;
    let apply_properties = properties
        .iter()
        .map(|(name, value)| (name.as_str(), value.clone()))
        .collect::<Vec<_>>();
    kind.apply_properties(&apply_properties)?;

    Ok(Element::with_meta(
        ElementMeta {
            identifier: identifier.to_owned(),
            position,
            rotation,
            locked,
            label,
        },
        kind,
    ))
}

fn parse_prop_value(value: &Json, name: &str) -> Result<PropValue, Error> {
    match value {
        Json::Null => Ok(PropValue::Null),
        Json::Bool(value) => Ok(PropValue::Bool(*value)),
        Json::Int(value) => Ok(PropValue::Int(*value)),
        Json::Float(value) => Ok(PropValue::Num(*value)),
        Json::Str(value) => Ok(PropValue::Str(value.clone())),
        Json::Array(_) | Json::Object(_) => Err(invalid(format!(
            "element property {name:?} must be a JSON scalar"
        ))),
    }
}

fn parse_wire(value: &Json, experiment: &mut CircuitExperiment) -> Result<(), Error> {
    let source_id = string(required(value, "Source", "wire")?, "wire.Source")?;
    let source_label = pin_label(required(value, "SourcePin", "wire")?, "wire.SourcePin")?;
    let target_id = string(required(value, "Target", "wire")?, "wire.Target")?;
    let target_label = pin_label(required(value, "TargetPin", "wire")?, "wire.TargetPin")?;
    let color_name = string(required(value, "ColorName", "wire")?, "wire.ColorName")?;
    let color = WireColor::from_plsav_str(color_name)
        .ok_or_else(|| invalid(format!("unknown wire colour {color_name:?}")))?;

    let source = experiment
        .element_by_id(source_id)
        .ok_or_else(|| invalid(format!("wire source {source_id:?} does not exist")))?;
    let target = experiment
        .element_by_id(target_id)
        .ok_or_else(|| invalid(format!("wire target {target_id:?} does not exist")))?;
    let source_pin = resolve_pin(experiment, source, source_label, "source")?;
    let target_pin = resolve_pin(experiment, target, target_label, "target")?;
    experiment
        .add_wire(source_pin, target_pin, color)
        .map_err(|error| invalid(format!("invalid wire: {error}")))
}

fn resolve_pin(
    experiment: &CircuitExperiment,
    element_index: crate::model::experiment::ElementIdx,
    label: u8,
    endpoint: &str,
) -> Result<PinId, Error> {
    let element = experiment
        .element(element_index)
        .ok_or_else(|| invalid(format!("wire {endpoint} element does not exist")))?;
    if !element.pins().iter().any(|pin| pin.label == label) {
        return Err(invalid(format!(
            "wire {endpoint} pin label {label} does not exist"
        )));
    }
    Ok(PinId {
        element: element_index,
        label,
    })
}

fn parse_camera(value: &Json) -> Result<CameraSave, Error> {
    Ok(CameraSave {
        mode: integer(required(value, "Mode", "CameraSave")?, "CameraSave.Mode")?,
        distance: number(required(value, "Distance", "CameraSave")?)
            .ok_or_else(|| invalid("CameraSave.Distance must be numeric"))?,
        vision_center: Position::from_plsav_str(string(
            required(value, "VisionCenter", "CameraSave")?,
            "CameraSave.VisionCenter",
        )?)?,
        target_rotation: Rotation::from_plsav_str(string(
            required(value, "TargetRotation", "CameraSave")?,
            "CameraSave.TargetRotation",
        )?)?,
    })
}

fn parse_summary(value: &Json) -> Result<Summary, Error> {
    let subject = optional_string(value.get("Subject"), "Summary.Subject")?;
    let description = match value.get("Description") {
        None | Some(Json::Null) => None,
        Some(Json::Str(text)) => Some(text.clone()),
        Some(Json::Array(lines)) => {
            let lines = lines
                .iter()
                .map(|line| string(line, "Summary.Description[]").map(str::to_owned))
                .collect::<Result<Vec<_>, _>>()?;
            Some(lines.join("\n"))
        }
        Some(_) => {
            return Err(invalid(
                "Summary.Description must be a string, array, or null",
            ));
        }
    };
    let tags = match value.get("Tags") {
        None | Some(Json::Null) => Vec::new(),
        Some(Json::Array(values)) => values
            .iter()
            .map(|tag| string(tag, "Summary.Tags[]"))
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .filter(|name| !name.starts_with("Type-"))
            .filter_map(Tag::from_str)
            .collect(),
        Some(_) => return Err(invalid("Summary.Tags must be an array or null")),
    };
    let creation_date = value
        .get("CreationDate")
        .map(|date| integer(date, "Summary.CreationDate"))
        .transpose()?
        .unwrap_or_else(current_time_millis);

    Ok(Summary {
        subject,
        description,
        tags,
        creation_date,
    })
}

fn parse_embedded_json(value: &Json, field: &str) -> Result<Json, Error> {
    let text = string(value, field)?;
    let parsed: serde_json::Value = serde_json::from_str(text)?;
    Ok(Json::from_serde(&parsed))
}

fn object<'a>(value: &'a Json, context: &str) -> Result<&'a [(String, Json)], Error> {
    match value {
        Json::Object(entries) => Ok(entries),
        _ => Err(invalid(format!("{context} must be an object"))),
    }
}

fn array<'a>(value: &'a Json, context: &str) -> Result<&'a [Json], Error> {
    match value {
        Json::Array(values) => Ok(values),
        _ => Err(invalid(format!("{context} must be an array"))),
    }
}

fn required<'a>(value: &'a Json, key: &str, context: &str) -> Result<&'a Json, Error> {
    value
        .get(key)
        .ok_or_else(|| invalid(format!("{context} is missing {key}")))
}

fn string<'a>(value: &'a Json, context: &str) -> Result<&'a str, Error> {
    match value {
        Json::Str(value) => Ok(value),
        _ => Err(invalid(format!("{context} must be a string"))),
    }
}

fn optional_string(value: Option<&Json>, context: &str) -> Result<Option<String>, Error> {
    match value {
        None | Some(Json::Null) => Ok(None),
        Some(Json::Str(value)) => Ok(Some(value.clone())),
        Some(_) => Err(invalid(format!("{context} must be a string or null"))),
    }
}

fn number(value: &Json) -> Option<f64> {
    match value {
        Json::Int(value) => Some(*value as f64),
        Json::Float(value) => Some(*value),
        _ => None,
    }
}

fn integer(value: &Json, context: &str) -> Result<i64, Error> {
    match value {
        Json::Int(value) => Ok(*value),
        Json::Float(value)
            if value.is_finite()
                && value.fract() == 0.0
                && *value >= i64::MIN as f64
                && *value < i64::MAX as f64 =>
        {
            Ok(*value as i64)
        }
        _ => Err(invalid(format!("{context} must be an integer"))),
    }
}

fn pin_label(value: &Json, context: &str) -> Result<u8, Error> {
    u8::try_from(integer(value, context)?)
        .map_err(|_| invalid(format!("{context} is out of range")))
}

fn invalid(message: impl Into<String>) -> Error {
    Error::InvalidSave(message.into())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use crate::model::coords::Position;
    use crate::model::element::catalog::{ParamsSwitchState, ParamsSwitchStatePdtSwitchState};
    use crate::model::element::{Element, ElementKind, ElementMeta};
    use crate::model::enums::{PdtSwitchState, SwitchState, WireColor};
    use crate::model::error::Error;
    use crate::model::experiment::CircuitExperiment;
    use crate::model::pyjson::Json;

    use super::{SaveFile, Summary};

    #[test]
    fn every_golden_save_round_trips_with_tolerant_json_comparison() {
        let golden_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
        let mut count = 0;
        let mut mismatches = Vec::new();
        for entry in std::fs::read_dir(&golden_dir).expect("read golden directory") {
            let path = entry.expect("golden entry").path();
            if path.extension().and_then(|extension| extension.to_str()) != Some("plsav") {
                continue;
            }
            let original_text = std::fs::read_to_string(&path).expect("read golden save");
            let original = Json::parse(&original_text).expect("parse golden JSON");
            let loaded = SaveFile::load(&path).expect("load golden save");
            let regenerated_text =
                String::from_utf8(loaded.to_bytes().expect("serialize regenerated save"))
                    .expect("UTF-8 save output");
            let regenerated = Json::parse(&regenerated_text).expect("parse regenerated JSON");
            if let Some(difference) = first_difference(&original, &regenerated) {
                mismatches.push(format!("{} at {difference}", path.display()));
            }
            count += 1;
        }
        assert!(count > 0, "no .plsav golden files found");
        assert!(
            mismatches.is_empty(),
            "golden mismatches:\n{}",
            mismatches.join("\n")
        );
    }

    #[test]
    fn empty_experiment_round_trips_counts_and_subject() {
        let save = SaveFile::new(
            CircuitExperiment::new(),
            Summary::new(Some("empty round trip".to_owned())),
        );
        let loaded = SaveFile::from_bytes(&save.to_bytes().expect("serialize empty save"))
            .expect("read empty save");
        assert_eq!(loaded.experiment.len(), 0);
        assert_eq!(loaded.experiment.wire_count(), 0);
        assert_eq!(loaded.summary.subject.as_deref(), Some("empty round trip"));
    }

    #[test]
    fn loads_legacy_root_level_experiment_fields() {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/empty.plsav");
        let text = std::fs::read_to_string(fixture).expect("read golden save");
        let mut legacy = Json::parse(&text).expect("parse golden JSON");
        let root = match &mut legacy {
            Json::Object(entries) => entries,
            _ => panic!("golden save must be an object"),
        };
        let nested = root
            .iter()
            .find(|(name, _)| name == "Experiment")
            .map(|(_, value)| value.clone())
            .expect("nested experiment envelope");
        let nested_entries = match nested {
            Json::Object(entries) => entries,
            _ => panic!("experiment envelope must be an object"),
        };
        for field in ["Subject", "StatusSave", "CameraSave"] {
            let value = nested_entries
                .iter()
                .find(|(name, _)| name == field)
                .map(|(_, value)| value.clone())
                .expect("legacy experiment field");
            root.push((field.to_owned(), value));
        }
        root.retain(|(name, _)| name != "Experiment");
        if let Some((_, summary)) = root.iter_mut().find(|(name, _)| name == "Summary") {
            *summary = Json::Null;
        }

        let loaded = SaveFile::from_json(&legacy).expect("load legacy root-level save");
        assert!(loaded.experiment.is_empty());
        assert_eq!(loaded.summary.subject.as_deref(), Some("empty"));
    }

    #[test]
    fn non_finite_camera_distance_returns_invalid_number() {
        let mut save = SaveFile::new(CircuitExperiment::new(), Summary::new(None));
        save.camera.distance = f64::NAN;

        assert!(matches!(
            save.to_bytes(),
            Err(Error::InvalidNumber(field)) if field == "camera.distance"
        ));
    }

    #[test]
    fn non_finite_element_position_returns_invalid_number() {
        let mut experiment = CircuitExperiment::new();
        let mut meta = ElementMeta::with_identifier("infinite-position", Position::default());
        meta.position.x = f64::INFINITY;
        experiment
            .add_element(Element::with_meta(
                meta,
                ElementKind::SimpleSwitch(ParamsSwitchState {
                    switch_state: SwitchState::Off,
                }),
            ))
            .expect("add element with invalid position for serialization test");
        let save = SaveFile::new(experiment, Summary::new(None));

        assert!(matches!(
            save.to_bytes(),
            Err(Error::InvalidNumber(field)) if field == "element.position.x"
        ));
    }

    #[test]
    fn switch_properties_identifiers_positions_and_wire_colour_round_trip() {
        let mut experiment = CircuitExperiment::new();
        let mut simple_meta =
            ElementMeta::with_identifier("simple-switch", Position::new(1.0, 2.0, 3.0));
        simple_meta.rotation = crate::model::coords::Rotation::new(10.0, 20.0, 30.0);
        let simple = experiment
            .add_element(Element::with_meta(
                simple_meta,
                ElementKind::SimpleSwitch(ParamsSwitchState {
                    switch_state: SwitchState::On,
                }),
            ))
            .expect("add simple switch");
        let mut spdt_meta =
            ElementMeta::with_identifier("spdt-switch", Position::new(4.0, 5.0, 6.0));
        spdt_meta.rotation = crate::model::coords::Rotation::new(0.0, 0.0, 180.0);
        let spdt = experiment
            .add_element(Element::with_meta(
                spdt_meta,
                ElementKind::SPDTSwitch(ParamsSwitchStatePdtSwitchState {
                    switch_state: PdtSwitchState::Left,
                }),
            ))
            .expect("add SPDT switch");
        experiment
            .add_wire(
                experiment.pin(simple, "red").expect("simple red pin"),
                experiment.pin(spdt, "l").expect("SPDT left pin"),
                WireColor::Red,
            )
            .expect("add wire");

        let loaded = SaveFile::from_bytes(
            &SaveFile::new(experiment, Summary::new(Some("switches".to_owned())))
                .to_bytes()
                .expect("serialize switch save"),
        )
        .expect("read switch save");
        let restored_simple = loaded
            .experiment
            .element_by_id("simple-switch")
            .and_then(|index| loaded.experiment.element(index))
            .expect("restored simple switch");
        assert_eq!(restored_simple.meta.position, Position::new(1.0, 2.0, 3.0));
        assert!(matches!(
            restored_simple.kind,
            ElementKind::SimpleSwitch(ParamsSwitchState {
                switch_state: SwitchState::On
            })
        ));
        let restored_spdt = loaded
            .experiment
            .element_by_id("spdt-switch")
            .and_then(|index| loaded.experiment.element(index))
            .expect("restored SPDT switch");
        assert_eq!(restored_spdt.meta.position, Position::new(4.0, 5.0, 6.0));
        assert!(matches!(
            restored_spdt.kind,
            ElementKind::SPDTSwitch(ParamsSwitchStatePdtSwitchState {
                switch_state: PdtSwitchState::Left
            })
        ));
        assert_eq!(loaded.experiment.wire_count(), 1);
        assert_eq!(
            loaded
                .experiment
                .wires()
                .next()
                .expect("restored wire")
                .2
                .color,
            WireColor::Red
        );
    }

    #[test]
    fn tolerant_comparator_preserves_large_integer_precision() {
        let exact_integer = Json::Int(9_007_199_254_740_993);
        let rounded_float = Json::Float(9_007_199_254_740_992.0);
        assert_eq!(
            first_difference(&exact_integer, &rounded_float),
            Some("$".to_owned())
        );

        assert_eq!(
            first_difference(&Json::Int(9_007_199_254_740_992), &rounded_float),
            None
        );
        assert_eq!(first_difference(&Json::Int(42), &Json::Int(42)), None);
    }

    fn first_difference(left: &Json, right: &Json) -> Option<String> {
        first_difference_at(left, right, None, "$".to_owned())
    }

    fn int_matches_float(integer: i64, float: f64) -> bool {
        float.is_finite()
            && float.fract() == 0.0
            && float >= i64::MIN as f64
            && float < i64::MAX as f64
            && float as i64 == integer
    }

    fn first_difference_at(
        left: &Json,
        right: &Json,
        key: Option<&str>,
        path: String,
    ) -> Option<String> {
        if key == Some("CreationDate") {
            return None;
        }
        if matches!(key, Some("StatusSave" | "CameraSave")) {
            if let (Json::Str(left), Json::Str(right)) = (left, right) {
                let Some(left) = Json::parse(left) else {
                    return Some(format!("{path}: invalid embedded JSON on left"));
                };
                let Some(right) = Json::parse(right) else {
                    return Some(format!("{path}: invalid embedded JSON on right"));
                };
                return first_difference_at(&left, &right, None, path);
            }
        }
        if matches!(
            key,
            Some("Position" | "Rotation" | "VisionCenter" | "TargetRotation")
        ) {
            if let (Json::Str(left), Json::Str(right)) = (left, right) {
                return match (coordinate_values(left), coordinate_values(right)) {
                    (Some(left), Some(right)) if left == right => None,
                    _ => Some(path),
                };
            }
        }

        match (left, right) {
            (Json::Null, Json::Null) => None,
            (Json::Bool(left), Json::Bool(right)) if left == right => None,
            (Json::Int(left), Json::Int(right)) if left == right => None,
            (Json::Int(left), Json::Float(right)) if int_matches_float(*left, *right) => None,
            (Json::Float(left), Json::Int(right)) if int_matches_float(*right, *left) => None,
            (Json::Float(left), Json::Float(right)) if left == right => None,
            (Json::Str(left), Json::Str(right)) if left == right => None,
            (Json::Array(left), Json::Array(right)) => {
                if left.len() != right.len() {
                    return Some(format!(
                        "{path}: array lengths differ ({} vs {})",
                        left.len(),
                        right.len()
                    ));
                }
                left.iter()
                    .zip(right)
                    .enumerate()
                    .find_map(|(index, (left, right))| {
                        first_difference_at(left, right, None, format!("{path}[{index}]"))
                    })
            }
            (Json::Object(left), Json::Object(right)) => {
                for (name, left_value) in left {
                    if name == "CreationDate" {
                        continue;
                    }
                    let Some((_, right_value)) = right
                        .iter()
                        .rev()
                        .find(|(right_name, _)| right_name == name)
                    else {
                        return Some(format!("{path}.{name}: key is missing"));
                    };
                    if let Some(difference) = first_difference_at(
                        left_value,
                        right_value,
                        Some(name),
                        format!("{path}.{name}"),
                    ) {
                        return Some(difference);
                    }
                }
                right
                    .iter()
                    .find(|(name, _)| {
                        name != "CreationDate"
                            && left.iter().all(|(left_name, _)| left_name != name)
                    })
                    .map(|(name, _)| format!("{path}.{name}: unexpected key"))
            }
            _ => Some(path),
        }
    }

    fn coordinate_values(text: &str) -> Option<[f64; 3]> {
        let mut values = text.split(',').map(str::parse::<f64>);
        let parsed = [
            values.next()?.ok()?,
            values.next()?.ok()?,
            values.next()?.ok()?,
        ];
        values.next().is_none().then_some(parsed)
    }
}
