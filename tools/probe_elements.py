"""Differentially probe every circuit element to map constructor params to JSON keys.

For each element class, instantiate it twice: once with defaults, once with one constructor
parameter perturbed. The diff of the two ``as_dict()`` payloads reveals which serialised key
that parameter feeds and how it is encoded (bool -> int, enum -> value, rounding, ...).

Output: tests/fixtures/element-probes.json - no credentials, no network.
"""

import enum
import importlib
import inspect
import json
import pathlib
import traceback

from physicslab import coordinate_system as cs
from physicslab.circuit.base import CircuitBase

PKG = "physicslab.circuit.elements"
MODULES = ["basic_circuit", "logic_circuit", "other_circuit", "sensor", "artificial_circuit"]
OUT = pathlib.Path(r"D:\projects\plsdk-rs\tests\fixtures\element-probes.json")


def collect() -> dict[str, type]:
    classes: dict[str, type] = {}
    for mod_name in MODULES:
        module = importlib.import_module(f"{PKG}.{mod_name}")
        for _, obj in vars(module).items():
            if inspect.isclass(obj) and issubclass(obj, CircuitBase) and obj is not CircuitBase:
                classes.setdefault(obj.__name__, obj)
    return classes


def perturbed(value: object) -> object | None:
    if isinstance(value, bool):
        return not value
    if isinstance(value, int):
        return value + 3
    if isinstance(value, float):
        return round(value * 1.7 + 0.25, 6)
    if isinstance(value, enum.Enum):
        members = list(type(value))
        return members[(members.index(value) + 1) % len(members)]
    if isinstance(value, str):
        return value + "x"
    if isinstance(value, (list, tuple)) and value:
        return type(value)(list(value)[::-1])
    return None


def flatten(value: object, prefix: str = "") -> dict[str, object]:
    out: dict[str, object] = {}
    if isinstance(value, dict):
        for k, v in value.items():
            out.update(flatten(v, f"{prefix}.{k}" if prefix else str(k)))
    elif isinstance(value, list):
        for i, v in enumerate(value):
            out.update(flatten(v, f"{prefix}[{i}]"))
    else:
        out[prefix] = value
    return out


IGNORED_PREFIXES = ("Identifier",)


def diff(a: dict, b: dict) -> dict[str, tuple[object, object]]:
    fa = {k: v for k, v in flatten(a).items() if not k.startswith(IGNORED_PREFIXES)}
    fb = {k: v for k, v in flatten(b).items() if not k.startswith(IGNORED_PREFIXES)}
    changed = {}
    for key in sorted(set(fa) | set(fb)):
        if fa.get(key, "<absent>") != fb.get(key, "<absent>"):
            changed[key] = (fa.get(key, "<absent>"), fb.get(key, "<absent>"))
    return changed


def base_kwargs(cls: type) -> tuple[dict[str, object] | None, str | None]:
    kwargs: dict[str, object] = {}
    for name, p in inspect.signature(cls.__init__).parameters.items():
        if name == "self" or not p.default is inspect.Parameter.empty:
            continue
        if name == "position":
            kwargs[name] = cs.Position(1.0, 2.0, 3.0)
        elif name == "rotation":
            kwargs[name] = cs.Rotation(0.0, 0.0, 180.0)
        elif name == "input_num":
            kwargs[name] = 8
        elif name == "pitches":
            kwargs[name] = [0, 1, 2, 3]
        elif name == "identifier":
            kwargs[name] = "00000000-0000-4000-8000-000000000000"
        elif name == "label":
            kwargs[name] = None
        else:
            return None, f"unspecified required parameter {name}"
    return kwargs, None


def main() -> None:
    classes = collect()
    report: dict[str, dict] = {}
    failures: list[str] = []

    for name in sorted(classes, key=str.lower):
        cls = classes[name]
        if not hasattr(cls, "as_dict"):
            continue
        kwargs, err = base_kwargs(cls)
        if err:
            failures.append(f"{name}: {err}")
            continue
        try:
            baseline = cls(**kwargs).as_dict()
        except Exception as exc:  # noqa: BLE001
            failures.append(f"{name}: baseline {type(exc).__name__}: {exc}")
            continue

        params: dict[str, dict] = {}
        for pname, p in inspect.signature(cls.__init__).parameters.items():
            if pname in {"self", "position", "rotation", "identifier", "label"}:
                continue
            if p.default is inspect.Parameter.empty:
                continue
            new_value = perturbed(p.default)
            if new_value is None:
                continue
            call_kwargs = dict(kwargs)
            call_kwargs[pname] = new_value
            try:
                variant = cls(**call_kwargs).as_dict()
            except Exception as exc:  # noqa: BLE001
                params[pname] = {"perturbed": repr(new_value), "error": f"{type(exc).__name__}: {exc}"}
                continue
            changed = diff(baseline, variant)
            params[pname] = {
                "default": repr(p.default),
                "perturbed": repr(new_value),
                "changes": {k: [repr(v[0]), repr(v[1])] for k, v in changed.items()},
            }

        report[name] = {
            "model_id": baseline.get("ModelID") if isinstance(baseline, dict) else None,
            "baseline": baseline,
            "params": params,
        }

    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(json.dumps({"elements": report, "failures": failures}, indent=2, ensure_ascii=False), encoding="utf-8")
    print(f"probed: {len(report)}  failures: {len(failures)}  -> {OUT}")
    for f in failures[:10]:
        print("  ", f)


if __name__ == "__main__":
    try:
        main()
    except Exception:  # noqa: BLE001
        traceback.print_exc()
        raise
