#!/usr/bin/env python3
"""Generate compact Python element factories from the reference fixture."""

from __future__ import annotations

import argparse
import ast
import json
import keyword
import pprint
import re
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_FIXTURE = ROOT / "tests" / "fixtures" / "elements.json"
DEFAULT_OUTPUT = ROOT / "python" / "plsdk" / "elements.py"

_COMMON_PARAMETERS = {"position", "rotation", "identifier", "label", "lock_status"}

# Fixture parameter names are English while the serialized property names are
# localized. These aliases cover the catalog's common property vocabulary; a
# unique fixture-default/property-value match handles other direct properties.
_PROPERTY_ALIASES: dict[str, tuple[str, ...]] = {
    "switch_state": ("开关",),
    "high_level": ("高电平",),
    "low_level": ("低电平",),
    "resistance": ("电阻",),
    "capacitance": ("电容",),
    "inductance": ("电感",),
    "voltage": ("电压",),
    "current": ("电流",),
    "ranges": ("量程",),
    "shifting": ("偏移",),
    "response_factor": ("响应系数",),
    "frequency": ("频率",),
    "amplitude": ("振幅", "幅值"),
    "phase": ("相位",),
    "initial_phase": ("初相", "初始相位"),
    "duty_cycle": ("占空比",),
    "pulse_width": ("脉宽",),
    "inductance_mutual": ("互感",),
    "resistance_internal": ("内阻",),
    "voltage_internal": ("内电压",),
    "count": ("计数",),
    "bits": ("位数",),
    "interval": ("间隔",),
    "period": ("周期",),
    "gain": ("增益",),
    "threshold": ("阈值",),
    "temperature": ("温度",),
    "power": ("功率",),
    "mass": ("质量",),
    "length": ("长度",),
    "width": ("宽度",),
    "height": ("高度",),
}


def _default_value(param: dict[str, Any]) -> Any:
    raw = param.get("default")
    if raw is None:
        return None
    if not isinstance(raw, str):
        return raw
    if raw.startswith("Rotation(") and raw.endswith(")"):
        values = [part.strip() for part in raw[len("Rotation(") : -1].split(",")]
        return tuple(float(value) for value in values)
    enum = re.fullmatch(r"[A-Za-z_][A-Za-z_0-9]*\.([A-Z][A-Z0-9_]*)", raw)
    if enum:
        return {"OFF": 0, "ON": 1, "LEFT": 1, "RIGHT": 2}.get(enum.group(1), 0)
    try:
        return ast.literal_eval(raw)
    except (ValueError, SyntaxError):
        return raw


def _property_bindings(element: dict[str, Any]) -> dict[str, str]:
    properties = element["as_dict"].get("Properties") or {}
    params = element.get("params") or []
    bindings: dict[str, str] = {}
    locked_key = next((key for key in properties if "锁定" in key), None)
    if locked_key:
        bindings["lock_status"] = locked_key

    for param in params:
        name = param.get("name")
        if not name or name in _COMMON_PARAMETERS:
            continue
        candidates = [key for key in properties if key not in bindings.values()]
        aliases = _PROPERTY_ALIASES.get(name, ())
        alias_matches = [key for key in candidates if any(alias in key for alias in aliases)]
        if len(alias_matches) == 1:
            bindings[name] = alias_matches[0]
            continue

        value = _default_value(param)
        if value is not None:
            exact_matches = [key for key in candidates if properties[key] == value]
            if len(exact_matches) == 1:
                bindings[name] = exact_matches[0]
    return bindings


def _python_default(value: Any) -> str:
    return repr(value)


def _collect(fixture: list[dict[str, Any]]) -> tuple[dict[str, Any], dict[str, Any]]:
    specs: dict[str, Any] = {}
    factories: dict[str, Any] = {}
    for element in fixture:
        model_id = element.get("model_id")
        data = element.get("as_dict")
        class_name = element.get("class")
        if (
            not model_id
            or not isinstance(data, dict)
            or element.get("instantiate_error") is not None
            or not isinstance(class_name, str)
            or not class_name.isidentifier()
            or keyword.iskeyword(class_name)
        ):
            continue
        props = data.get("Properties")
        diagram_position = data.get("DiagramPosition")
        if not isinstance(props, dict) or not isinstance(diagram_position, dict):
            continue
        parameters: list[tuple[str, Any]] = []
        bindings = _property_bindings(element)
        for param in element.get("params") or []:
            name = param.get("name")
            # Only expose parameters that actually drive a serialised property. A
            # parameter the fixture shows as constant (e.g. SimpleInstrument.volume)
            # cannot be honoured, and silently ignoring a caller's keyword is worse than
            # not offering it.
            if (
                name
                and name not in _COMMON_PARAMETERS
                and name in bindings
                and name.isidentifier()
                and not keyword.iskeyword(name)
            ):
                parameters.append((name, _default_value(param)))
        specs[class_name] = {
            "model_id": model_id,
            "properties": props,
            "diagram_position": diagram_position,
            "parameters": parameters,
            "bindings": bindings,
        }
        factories[model_id] = class_name
    return specs, factories


def _render(specs: dict[str, Any], factories: dict[str, Any]) -> str:
    lines = [
        "# Generated by tools/gen_python_elements.py; do not edit by hand.",
        "from __future__ import annotations",
        "",
        "import uuid",
        "from typing import Any",
        "",
        "_ELEMENT_DATA = (",
        pprint.pformat(specs, width=100, sort_dicts=False),
        ")",
        "",
        "def _vector_string(values: Any, name: str) -> str:",
        "    try:",
        "        x, y, z = values",
        "    except (TypeError, ValueError) as exc:",
        "        raise ValueError(f\"{name} must contain exactly three numbers\") from exc",
        "    try:",
        "        return f\"{float(x)},{float(z)},{float(y)}\"",
        "    except (TypeError, ValueError) as exc:",
        "        raise ValueError(f\"{name} must contain exactly three numbers\") from exc",
        "",
        "def _make_element(",
        "    class_name: str,",
        "    *,",
        "    position: Any,",
        "    rotation: Any,",
        "    identifier: str | None,",
        "    label: str | None,",
        "    locked: bool,",
        "    overrides: dict[str, Any],",
        ") -> dict[str, Any]:",
        "    spec = _ELEMENT_DATA[class_name]",
        "    properties = dict(spec[\"properties\"]) ",
        "    bindings = spec[\"bindings\"]",
        "    lock_key = bindings.get(\"lock_status\")",
        "    if lock_key is not None:",
        "        properties[lock_key] = int(bool(locked))",
        "    for name, value in overrides.items():",
        "        key = bindings.get(name)",
        "        if key is not None:",
        "            properties[key] = value",
        "    return {",
        "        \"ModelID\": spec[\"model_id\"],",
        "        \"Identifier\": str(identifier if identifier is not None else uuid.uuid4()),",
        "        \"IsBroken\": False,",
        "        \"IsLocked\": False,",
        "        \"Properties\": properties,",
        "        \"Position\": _vector_string(position, \"position\"),",
        "        \"Rotation\": _vector_string(rotation, \"rotation\"),",
        "        \"DiagramCached\": False,",
        "        \"DiagramPosition\": dict(spec[\"diagram_position\"]),",
        "        \"DiagramRotation\": 0,",
        "        \"Label\": label,",
        "    }",
        "",
    ]
    for class_name, spec in specs.items():
        signature = [
            "position=(0.0, 0.0, 0.0)",
            "rotation=(0.0, 0.0, 180.0)",
            "identifier=None",
            "label=None",
            "locked=True",
        ]
        override_names: list[str] = []
        for param_name, default in spec["parameters"]:
            if param_name == "lock_status":
                continue
            signature.append(f"{param_name}={_python_default(default)}")
            override_names.append(param_name)
        args = ", ".join(signature)
        overrides = "{" + ", ".join(f"{name!r}: {name}" for name in override_names) + "}"
        lines.extend(
            [
                f"def {class_name}(*, {args}) -> dict[str, Any]:",
                f"    return _make_element({class_name!r}, position=position, rotation=rotation, ",
                f"                        identifier=identifier, label=label, locked=locked, overrides={overrides})",
                "",
            ]
        )
    model_mapping = {model_id: name for model_id, name in factories.items()}
    lines.extend(
        [
            "MODEL_IDS = {",
            *[f"    {model_id!r}: {class_name}," for model_id, class_name in model_mapping.items()],
            "}",
            "",
            "__all__ = [",
            *[f"    {name!r}," for name in specs],
            "    'MODEL_IDS',",
            "]",
            "",
        ]
    )
    return "\n".join(lines)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--fixture", type=Path, default=DEFAULT_FIXTURE)
    parser.add_argument("--output", type=Path, default=DEFAULT_OUTPUT)
    args = parser.parse_args()
    fixture = json.loads(args.fixture.read_text(encoding="utf-8"))
    specs, factories = _collect(fixture)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(_render(specs, factories), encoding="utf-8", newline="\n")


if __name__ == "__main__":
    main()
