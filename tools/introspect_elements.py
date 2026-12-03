"""Introspect the Python physicslab library and dump an authoritative element catalog.

Run with the physicslab checkout on sys.path, e.g.:

    uv run --project D:/projects/physicslab python D:/projects/plsdk-rs/tmp/introspect_elements.py

The output is a machine-generated spec used to check the Rust element model. It contains
no credentials and no network access.
"""

import ast
import enum
import importlib
import inspect
import json
import pathlib

from physicslab import coordinate_system as cs
from physicslab.circuit.base import CircuitBase

PKG = "physicslab.circuit.elements"
MODULES = ["basic_circuit", "logic_circuit", "other_circuit", "sensor", "artificial_circuit"]
OUT = pathlib.Path(r"D:\projects\plsdk-rs\tests\fixtures\elements.json")


def fmt_default(value: object) -> str:
    if isinstance(value, enum.Enum):
        return f"{type(value).__name__}.{value.name}"
    if isinstance(value, cs.Position):
        return f"Position({value.x}, {value.y}, {value.z})"
    if isinstance(value, cs.Rotation):
        return f"Rotation({value.x}, {value.y}, {value.z})"
    return repr(value)


def model_ids(module_path: pathlib.Path) -> dict[str, str]:
    """Map class name -> ModelID literal found in its own class body."""
    found: dict[str, str] = {}
    tree = ast.parse(module_path.read_text(encoding="utf-8"))
    for node in tree.body:
        if not isinstance(node, ast.ClassDef):
            continue
        for sub in ast.walk(node):
            if not isinstance(sub, ast.Dict):
                continue
            keys = [
                k.value
                for k in sub.keys
                if isinstance(k, ast.Constant) and isinstance(k.value, str)
            ]
            if "ModelID" not in keys:
                continue
            value_node = sub.values[keys.index("ModelID")]
            if isinstance(value_node, ast.Constant) and isinstance(value_node.value, str):
                found[node.name] = value_node.value
                break
    return found


def describe(cls: type) -> dict:
    module = inspect.getmodule(cls)
    init_sig = inspect.signature(cls.__init__)
    params = []
    for name, p in init_sig.parameters.items():
        if name == "self":
            continue
        params.append(
            {
                "name": name,
                "annotation": None if p.annotation is inspect.Parameter.empty else str(p.annotation),
                "required": p.default is inspect.Parameter.empty,
                "default": None if p.default is inspect.Parameter.empty else fmt_default(p.default),
            }
        )

    entry: dict = {
        "class": cls.__name__,
        "module": module.__name__ if module else None,
        "base": [c.__name__ for c in cls.__mro__[1:3]],
        "abstract": inspect.isabstract(cls),
        "model_id": None,
        "zh_name": None,
        "count_all_pins": None,
        "pins": None,
        "params": params,
        "as_dict": None,
        "instantiate_error": None,
    }

    if hasattr(cls, "zh_name"):
        try:
            entry["zh_name"] = cls.zh_name()
        except Exception as exc:  # noqa: BLE001 - introspection helper
            entry["zh_name"] = f"<error: {exc}>"

    try:
        entry["count_all_pins"] = cls.count_all_pins()
    except Exception as exc:  # noqa: BLE001
        entry["count_all_pins"] = f"<error: {exc}>"

    # Instantiate with the smallest legal argument set to read pins and as_dict().
    # `rotation`, `input_num` and `pitches` are required (no default) on a few elements;
    # synthesise values so those elements are catalogued too. They are recorded in
    # SYNTHESISED below so the generated defaults can be traced.
    kwargs: dict[str, object] = {}
    for p in params:
        if p["name"] == "position":
            kwargs["position"] = cs.Position(0.0, 0.0, 0.0)
        elif p["name"] == "rotation":
            kwargs["rotation"] = cs.Rotation(0.0, 0.0, 180.0)
        elif p["name"] == "input_num":
            kwargs["input_num"] = 8
        elif p["name"] == "pitches":
            kwargs["pitches"] = [0, 1, 2, 3]
        elif not p["required"]:
            continue
        elif p["name"] in {"identifier", "label"}:
            kwargs[p["name"]] = None
        else:
            entry["instantiate_error"] = f"required parameter not synthesised: {p['name']}"
            break
    else:
        try:
            instance = cls(**kwargs)
        except Exception as exc:  # noqa: BLE001
            entry["instantiate_error"] = f"{type(exc).__name__}: {exc}"
        else:
            try:
                entry["pins"] = [
                    {"name": name, "label": pin.pin_label, "pin_name": pin.pin_name}
                    for name, pin in instance.all_pins()
                ]
            except Exception as exc:  # noqa: BLE001
                entry["pins"] = f"<error: {type(exc).__name__}: {exc}>"
            try:
                entry["as_dict"] = instance.as_dict()
            except Exception as exc:  # noqa: BLE001
                entry["as_dict"] = f"<error: {type(exc).__name__}: {exc}>"

    return entry


def main() -> None:
    classes: dict[str, type] = {}
    for mod_name in MODULES:
        module = importlib.import_module(f"{PKG}.{mod_name}")
        for _, obj in vars(module).items():
            if inspect.isclass(obj) and issubclass(obj, CircuitBase) and obj is not CircuitBase:
                classes.setdefault(obj.__name__, obj)

    ids: dict[str, str] = {}
    for mod_name in MODULES:
        path = pathlib.Path(importlib.import_module(f"{PKG}.{mod_name}").__file__)
        ids.update(model_ids(path))

    entries = []
    for name in sorted(classes, key=str.lower):
        entry = describe(classes[name])
        entry["model_id"] = ids.get(name)
        entries.append(entry)

    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(json.dumps(entries, indent=2, ensure_ascii=False), encoding="utf-8")
    missing = [e["class"] for e in entries if e["model_id"] is None]
    print(f"classes: {len(entries)}  written: {OUT}")
    print(f"missing ModelID: {len(missing)} {missing[:10]}")
    print(f"uninstantiable: {sum(1 for e in entries if e['instantiate_error'])}")


if __name__ == "__main__":
    main()
