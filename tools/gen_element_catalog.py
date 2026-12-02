"""Generate the Rust circuit-element catalog from the Python reference fixtures.

Inputs (both produced by tools/introspect_elements.py and tools/probe_elements.py):
    tests/fixtures/elements.json        class/ModelID/pins/params/as_dict baseline
    tests/fixtures/element-probes.json  constructor param -> serialised key mapping

Output:
    src/model/element/catalog.rs        ElementKind, payload structs, encoders, defaults

The generated file is committed as normal source. Regenerate only when
docs/DESIGN.md's element contract changes, and always re-run the catalog test.
"""

from __future__ import annotations

import json
import pathlib
import re

ROOT = pathlib.Path(__file__).resolve().parent.parent
ELEMENTS = ROOT / "tests" / "fixtures" / "elements.json"
PROBES = ROOT / "tests" / "fixtures" / "element-probes.json"
OUT = ROOT / "src" / "model" / "element" / "catalog.rs"

STANDARD = {"position", "rotation", "identifier", "lock_status", "label"}

# Human-chosen names for the recurring payload shapes.
PAYLOAD_NAMES = {
    ("high_level", "low_level"): "Levels",
    ("ranges", "response_factor", "shifting"): "SensorSpec",
    ("capacitance", "internal_resistance", "is_ideal", "peak_voltage"): "CapacitorSpec",
    ("inductance", "internal_resistance", "is_ideal", "rated_current"): "InductorSpec",
    ("internal_resistance", "voltage"): "VoltageSourceSpec",
    ("gain", "max_voltage", "min_voltage"): "OpAmpSpec",
    ("gain", "is_PNP", "max_power"): "TransistorSpec",
    ("beta", "max_power", "threshold"): "MosfetSpec",
    ("coil_inductance", "coil_resistance", "pull_in_current", "rated_current"): "RelaySpec",
    ("input_num",): "InputSpec",
}

ENUM_MEMBERS = {"OFF": "Off", "ON": "On", "LEFT": "Left", "RIGHT": "Right"}

# Parameters the differential probe cannot see because the reference constructor derives
# them from another argument (default `None`). Keyed by class, then serialised key:
# (parameter name, Rust type, effective default).
FORCED_FIELDS = {
    "SchmittTrigger": {"低电平": ("low_level", "f64", 1.5)},
}


def rust_ident(name: str) -> str:
    return re.sub(r"[^A-Za-z0-9_]", "", name)


def snake(name: str) -> str:
    if name == "is_PNP":
        return "is_pnp"
    return name[0].lower() + name[1:] if name else name


def pascal(name: str) -> str:
    return "".join(part[:1].upper() + part[1:] for part in name.split("_") if part)


def variant_name(class_name: str) -> str:
    return class_name


def rust_type(default_repr: str) -> str:
    if "PDTSwitchState" in default_repr:
        return "PdtSwitchState"
    if "SwitchState" in default_repr:
        return "SwitchState"
    if default_repr in {"True", "False"}:
        return "bool"
    if default_repr == "None":
        return "Option<f64>"
    if re.fullmatch(r"-?\d+", default_repr):
        return "f64"
    return "f64"


def float_lit(value: float) -> str:
    if value != value:
        return "f64::NAN"
    if value in (float("inf"), float("-inf")):
        return "f64::INFINITY" if value > 0 else "f64::NEG_INFINITY"
    text = repr(value)
    return text if ("." in text or "e" in text or "inf" in text or "nan" in text) else text + ".0"


def prop_expr(key: str, source: str | None, default: object, is_bool_param: bool) -> str:
    """Rust expression producing a PropValue for one serialised property."""
    if source is not None:
        field = "default_state" if source == "switch_state" else snake(source)
        src = source
        if src == "switch_state":
            return 'PropValue::Int(match state { SwitchState::Off => 0, SwitchState::On => 1 })'
        return f"PropValue::Num(*{field})"
    if isinstance(default, bool):
        return f"PropValue::Bool({str(default).lower()})"
    if isinstance(default, (int, float)):
        return f"PropValue::Num({float_lit(float(default))})"
    if isinstance(default, str):
        return f"PropValue::Str({default!r})"
    if default is None:
        return "PropValue::Null"
    raise ValueError(f"unsupported constant {default!r}")


def load() -> tuple[dict, dict]:
    elements = {e["class"]: e for e in json.loads(ELEMENTS.read_text(encoding="utf-8"))}
    probes = json.loads(PROBES.read_text(encoding="utf-8"))["elements"]
    return elements, probes


def build_entries() -> list[dict]:
    elements, probes = load()
    entries = []
    for class_name, probe in probes.items():
        baseline = probe.get("baseline")
        element = elements.get(class_name)
        if not isinstance(baseline, dict) or element is None or not probe.get("model_id"):
            continue

        params = [p for p in element["params"] if p["name"] not in STANDARD]
        # Params whose perturbation changed the serialised payload, and the keys they feed.
        active: list[tuple[str, list[str]]] = []
        for p in params:
            info = probe["params"].get(p["name"], {})
            keys = list((info.get("changes") or {}).keys())
            if keys:
                active.append((p["name"], keys))

        props = baseline.get("Properties", {})
        # A parameter that changes several keys (because construction normalises the
        # others) can steal a key that another parameter owns outright. Prefer the
        # most specific parameter: the one whose perturbation changes the fewest keys.
        candidates: dict[str, list[tuple[int, str]]] = {}
        for pname, keys in active:
            for k in keys:
                candidates.setdefault(k.split(".", 1)[1], []).append((len(keys), pname))
        key_to_param = {
            key: min(options, key=lambda option: (option[0], option[1]))[1]
            for key, options in candidates.items()
        }

        param_map = {p["name"]: p for p in params}
        for key, (pname, _ty, default) in FORCED_FIELDS.get(class_name, {}).items():
            param_map[pname] = {"name": pname, "default": repr(default), "required": False}
            if pname not in [a[0] for a in active]:
                active.append((pname, [key]))
            key_to_param[key] = pname

        entries.append(
            {
                "class": class_name,
                "variant": variant_name(class_name),
                "model_id": probe["model_id"],
                "zh_name": element.get("zh_name"),
                "pins": element.get("pins") if isinstance(element.get("pins"), list) else [],
                "params": param_map,
                "active": [a[0] for a in active],
                "properties": list(props.items()),
                "key_to_param": key_to_param,
                "statistics": list((baseline.get("Statistics") or {}).items()),
                "has_label": "Label" in baseline,
                "diagram_has_z": "Z" in (baseline.get("DiagramPosition") or {}),
            }
        )
    return entries


def payload_structs(entries: list[dict]) -> list[tuple[str, list[tuple[str, str]]]]:
    shapes: dict[tuple[tuple[str, str], ...], list[tuple[str, str]]] = {}
    used: dict[str, tuple[tuple[str, str], ...]] = {}
    for e in entries:
        if not e["active"]:
            continue
        fields = []
        for pname in e["active"]:
            info = e["params"][pname]
            default = info["default"] if not info["required"] else "0.0"
            fields.append((snake(pname), rust_type(str(default))))
        shape = tuple(sorted(fields))
        if shape in shapes:
            continue
        base = PAYLOAD_NAMES.get(tuple(p for p, _ in shape))
        name = base
        if name is None:
            name = "Params" + "".join(pascal(p) for p, _ in shape)
        if name in used and used[name] != shape:
            suffix = "".join(sorted({pascal(ty) for _, ty in shape}))
            name = f"{name}{suffix}"
        used[name] = shape
        shapes[shape] = fields

    return [(name, shapes[shape]) for name, shape in used.items()]


def struct_for(entry: dict, structs: list[tuple[str, list[tuple[str, str]]]]) -> str | None:
    if not entry["active"]:
        return None
    fields = []
    for pname in entry["active"]:
        info = entry["params"][pname]
        default = info["default"] if not info["required"] else "0.0"
        fields.append((snake(pname), rust_type(str(default))))
    shape = tuple(sorted(fields))
    for name, candidate in structs:
        if tuple(sorted(candidate)) == shape:
            return name
    raise LookupError(f"no payload struct for {entry['class']}")


def render(entries: list[dict], structs: list[tuple[str, list[tuple[str, str]]]]) -> str:
    out: list[str] = []
    w = out.append
    w("// @generated by tools/gen_element_catalog.py — do not edit by hand.")
    w("//!")
    w("//! Circuit element catalog: one enum variant per Physics-Lab-AR ModelID.")
    w("//!")
    w("//! Shared element metadata lives in [`ElementMeta`]; each variant carries only the")
    w("//! state that differs between instances. Encoders below reproduce the payload the")
    w("//! Python reference library writes into `Properties`/`Statistics`.")
    w("")
    w("use super::{PinSpec, PropValue};")
    w("use crate::model::enums::{PdtSwitchState, SwitchState};")
    w("use crate::model::error::Error;")
    w("")

    # Payload structs
    for name, fields in sorted(structs, key=lambda s: s[0]):
        w(f"/// Payload shared by elements with the same mutable parameter set.")
        w("#[derive(Debug, Clone, Copy, PartialEq)]")
        w(f"pub struct {name} {{")
        for field, ty in fields:
            w(f"    pub {field}: {ty},")
        w("}")
        w("")

    # Per-element pin tables
    for e in sorted(entries, key=lambda x: x["variant"]):
        pins = e["pins"]
        entries_src = ", ".join(
            f'PinSpec::new("{p["name"]}", {p["label"]})' for p in pins
        )
        w(
            f"const PINS_{e['variant'].upper()}: [PinSpec; {len(pins)}] = [{entries_src}];"
        )
    w("")

    # Enum
    w("/// The kind of a circuit element, one variant per ModelID.")
    w("///")
    w("/// Variant names mirror the reference library's class names, including the")
    w("/// `N_MOSFET`/`P_MOSFET` spellings, so the mapping stays mechanical.")
    w("#[allow(non_camel_case_types)]")
    w("#[derive(Debug, Clone, Copy, PartialEq)]")
    w("pub enum ElementKind {")
    for e in sorted(entries, key=lambda x: x["variant"]):
        payload = struct_for(e, structs)
        doc = f"    /// {e['model_id']}"
        w(doc)
        if payload:
            w(f"    {e['variant']}({payload}),")
        else:
            w(f"    {e['variant']},")
    w("}")
    w("")

    # model_id
    w("impl ElementKind {")
    w("    /// The `ModelID` this element serialises as.")
    w("    pub const fn model_id(&self) -> &'static str {")
    w("        match self {")
    for e in sorted(entries, key=lambda x: x["variant"]):
        pat = f"Self::{e['variant']}(_)" if struct_for(e, structs) else f"Self::{e['variant']}"
        w(f'            {pat} => "{e["model_id"]}",')
    w("        }")
    w("    }")
    w("")
    w("    /// The Chinese display name reported by the reference library.")
    w("    pub const fn zh_name(&self) -> &'static str {")
    w("        match self {")
    for e in sorted(entries, key=lambda x: x["variant"]):
        pat = f"Self::{e['variant']}(_)" if struct_for(e, structs) else f"Self::{e['variant']}"
        zh = e["zh_name"] or e["model_id"]
        w(f'            {pat} => "{zh}",')
    w("        }")
    w("    }")
    w("")

    # pins
    w("    /// The element's pins, in `pin_label` order.")
    w("    pub const fn pins(&self) -> &'static [PinSpec] {")
    w("        match self {")
    for e in sorted(entries, key=lambda x: x["variant"]):
        pat = f"Self::{e['variant']}(_)" if struct_for(e, structs) else f"Self::{e['variant']}"
        w(f"            {pat} => &{pins_const(e)},")
    w("        }")
    w("    }")
    w("")

    # diagram_has_z
    w("    /// Whether the reference serialiser includes a `Z` component in")
    w("    /// `DiagramPosition`.")
    w("    ///")
    w("    /// The Python element classes emit either three or four components; the wire")
    w("    /// format tolerates both, but parity tests compare structure.")
    w("    pub const fn diagram_has_z(&self) -> bool {")
    w("        match self {")
    for e in sorted(entries, key=lambda x: x["variant"]):
        pat = f"Self::{e['variant']}(_)" if struct_for(e, structs) else f"Self::{e['variant']}"
        w(f"            {pat} => {str(e['diagram_has_z']).lower()},")
    w("        }")
    w("    }")
    w("")

    # properties
    w("    /// Serialised `Properties`, in the reference library's key order.")
    w("    ///")
    w("    /// `locked` comes from [`ElementMeta::locked`] and is emitted last, except")
    w("    /// where the reference library places it earlier.")
    w("    pub fn properties(&self, locked: bool) -> Vec<(&'static str, PropValue)> {")
    w("        let mut out = Vec::new();")
    w("        match self {")
    for e in sorted(entries, key=lambda x: x["variant"]):
        payload = struct_for(e, structs)
        if payload:
            names = ", ".join(snake(p) for p in e["active"])
            pat = f"Self::{e['variant']}({payload} {{ {names} }})"
        else:
            pat = f"Self::{e['variant']}"
        w(f"            {pat} => {{")
        for key, default in e["properties"]:
            if key == "锁定":
                continue
            source = e["key_to_param"].get(key)
            baseline_type = (
                "bool" if isinstance(default, bool) else "num" if isinstance(default, (int, float)) else "other"
            )
            if source:
                field = snake(source)
                ty = rust_type(str(e["params"][source]["default"]))
                if ty == "SwitchState":
                    expr = (
                        f"PropValue::Int(match {field} {{ SwitchState::Off => 0, SwitchState::On => 1 }})"
                    )
                elif ty == "PdtSwitchState":
                    expr = (
                        f"PropValue::Int(match {field} {{ PdtSwitchState::Off => 0, "
                        f"PdtSwitchState::Left => 1, PdtSwitchState::Right => 2 }})"
                    )
                elif ty == "bool":
                    expr = (
                        f"PropValue::Int(i64::from(*{field}))"
                        if baseline_type == "num"
                        else f"PropValue::Bool(*{field})"
                    )
                else:
                    expr = f"PropValue::Num(*{field})"
            else:
                expr = prop_expr(key, None, default, False)
            w(f'                out.push(("{key}", {expr}));')
        w('                out.push(("锁定", PropValue::Int(i64::from(locked))));')
        w("            }")
    w("        }")
    w("        out")
    w("    }")
    w("")

    # statistics
    w("    /// Serialised `Statistics`, in the reference library's key order.")
    w("    pub fn statistics(&self) -> Vec<(&'static str, PropValue)> {")
    w("        let mut out = Vec::new();")
    w("        match self {")
    for e in sorted(entries, key=lambda x: x["variant"]):
        pat = f"Self::{e['variant']}(_)" if struct_for(e, structs) else f"Self::{e['variant']}"
        w(f"            {pat} => {{")
        for key, value in e["statistics"]:
            if isinstance(value, bool):
                expr = f"PropValue::Bool({str(value).lower()})"
            else:
                expr = f"PropValue::Num({float_lit(float(value))})"
            w(f'                out.push(("{key}", {expr}));')
        w("            }")
    w("        }")
    w("        out")
    w("    }")
    w("")

    # default_kind
    w("    /// The reference library's default construction for a ModelID.")
    w("    pub fn default_for(model_id: &str) -> Option<Self> {")
    w("        Some(match model_id {")
    for e in sorted(entries, key=lambda x: x["variant"]):
        payload = struct_for(e, structs)
        if payload:
            fields = " ".join(
                f"{snake(p)}: {default_field(e, p)},"
                for p in e["active"]
            )
            w(f'            "{e["model_id"]}" => Self::{e["variant"]}({payload} {{ {fields} }}),')
        else:
            w(f'            "{e["model_id"]}" => Self::{e["variant"]},')
    w("            _ => return None,")
    w("        })")
    w("    }")
    w("")

    # apply_properties
    w("    /// Applies `Properties` read from a save file to a value created by")
    w("    /// [`ElementKind::default_for`].")
    w("    ///")
    w("    /// Unknown keys are ignored so newer save files degrade gracefully; missing keys")
    w("    /// keep the default. The `锁定` key belongs to [`ElementMeta`] and is handled there.")
    w("    pub fn apply_properties(&mut self, props: &[(&str, PropValue)]) -> Result<(), Error> {")
    w("        fn find<'a>(props: &'a [(&str, PropValue)], key: &str) -> Option<&'a PropValue> {")
    w("            props.iter().find(|(k, _)| *k == key).map(|(_, v)| v)")
    w("        }")
    w("        match self {")
    for e in sorted(entries, key=lambda x: x["variant"]):
        payload = struct_for(e, structs)
        if not payload:
            continue
        names = ", ".join(snake(p) for p in e["active"])
        pat = f"Self::{e['variant']}({payload} {{ {names} }})"
        w(f"            {pat} => {{")
        for key in e["properties"]:
            k = key[0]
            if k == "锁定":
                continue
            source = e["key_to_param"].get(k)
            if not source:
                continue
            field = snake(source)
            ty = rust_type(str(e["params"][source]["default"]))
            if ty == "SwitchState":
                w(
                    f'                if let Some(v) = find(props, "{k}") {{ '
                    f'*{field} = SwitchState::from_i64(v.as_i64().ok_or_else(|| Error::InvalidSave('
                    f'format!("bad {k}: {{v:?}}")))?).ok_or_else(|| Error::InvalidSave('
                    f'format!("bad {k}: {{v:?}}")))?; }}'
                )
            elif ty == "PdtSwitchState":
                w(
                    f'                if let Some(v) = find(props, "{k}") {{ '
                    f'*{field} = PdtSwitchState::from_i64(v.as_i64().ok_or_else(|| Error::InvalidSave('
                    f'format!("bad {k}: {{v:?}}")))?).ok_or_else(|| Error::InvalidSave('
                    f'format!("bad {k}: {{v:?}}")))?; }}'
                )
            elif ty == "bool":
                w(
                    f'                if let Some(v) = find(props, "{k}") {{ '
                    f"*{field} = v.as_bool().or_else(|| v.as_i64().map(|n| n != 0))"
                    f".ok_or_else(|| Error::InvalidSave(format!(\"bad {k}: {{v:?}}\")))?; }}"
                )
            else:
                w(
                    f'                if let Some(v) = find(props, "{k}") {{ '
                    f"*{field} = v.as_f64()"
                    f".ok_or_else(|| Error::InvalidSave(format!(\"bad {k}: {{v:?}}\")))?; }}"
                )
        w("            }")
    w("            // Elements whose properties are entirely constant.")
    w("            _ => {}")
    w("        }")
    w("        Ok(())")
    w("    }")
    w("}")

    return "\n".join(out)


def default_field(entry: dict, param: str) -> str:
    info = entry["params"][param]
    default_repr = str(info["default"])
    ty = rust_type(default_repr)
    if ty == "bool":
        return default_repr.lower()
    if ty in {"SwitchState", "PdtSwitchState"}:
        member = default_repr.split(".")[1].split(":")[0]
        return f"{ty}::{ENUM_MEMBERS.get(member, member)}"
    return float_lit(float(info["default"]))


def pins_const(entry: dict) -> str:
    return f"PINS_{entry['variant'].upper()}"


def main() -> None:
    entries = build_entries()
    structs = payload_structs(entries)
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(render(entries, structs), encoding="utf-8")
    print(f"elements: {len(entries)}  payload structs: {len(structs)}  -> {OUT}")
    print(f"lines: {len(OUT.read_text(encoding='utf-8').splitlines())}")


if __name__ == "__main__":
    main()
