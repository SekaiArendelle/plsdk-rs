from __future__ import annotations

import json
import sys
from pathlib import Path

import pytest

PYTHON_ROOT = Path(__file__).resolve().parents[1]
REPOSITORY_ROOT = PYTHON_ROOT.parent
sys.path.insert(0, str(PYTHON_ROOT))

from plsdk import Experiment, PlsdkError  # noqa: E402
from plsdk.elements import MODEL_IDS, SimpleSwitch  # noqa: E402


def _status(path: Path) -> dict:
    outer = json.loads(path.read_text(encoding="utf-8"))
    return json.loads(outer["Experiment"]["StatusSave"])


def test_add_wire_save_load_roundtrip(tmp_path: Path) -> None:
    left = SimpleSwitch(position=(0.0, 0.0, 0.0))
    right = SimpleSwitch(position=(1.0, 0.0, 0.0))
    with Experiment() as experiment:
        experiment.add_element(left)
        experiment.add_element(right)
        experiment.add_wire(left["Identifier"], 0, right["Identifier"], 1, color="red")
        assert experiment.element_count == 2
        assert experiment.wire_count == 1

        saved = tmp_path / "roundtrip.plsav"
        experiment.save(saved)

    with Experiment.load(saved) as loaded:
        assert loaded.element_count == 2
        assert loaded.wire_count == 1
        resaved = tmp_path / "roundtrip-again.plsav"
        loaded.save(resaved)

    assert _status(saved)["Wires"] == _status(resaved)["Wires"]


def test_load_golden_switches_has_expected_counts_and_subject() -> None:
    golden = REPOSITORY_ROOT / "tests" / "golden" / "switches.plsav"
    with Experiment.load(golden) as experiment:
        assert experiment.element_count == 3
        assert experiment.wire_count == 3
        assert experiment.subject == "switches"


def test_unknown_model_id_raises_plsdk_error() -> None:
    assert "Simple Switch" in MODEL_IDS
    with Experiment() as experiment:
        with pytest.raises(PlsdkError, match="Unknown model identifier"):
            experiment.add_element(
                {
                    "ModelID": "not a model",
                    "Identifier": "unknown-model-id",
                    "Position": "0,0,0",
                    "Rotation": "0,0,0",
                    "Properties": {},
                    "Label": None,
                }
            )


def test_unknown_wire_identifier_raises_plsdk_error() -> None:
    element = SimpleSwitch()
    with Experiment() as experiment:
        experiment.add_element(element)
        with pytest.raises(PlsdkError):
            experiment.add_wire(element["Identifier"], 0, "missing-element", 0)


def test_double_close_is_safe() -> None:
    experiment = Experiment()
    experiment.close()
    experiment.close()
    with pytest.raises(RuntimeError, match="closed"):
        _ = experiment.element_count


def test_context_manager_releases_handle() -> None:
    with Experiment() as experiment:
        assert experiment._handle is not None
    assert experiment._handle is None
    with pytest.raises(RuntimeError, match="closed"):
        _ = experiment.wire_count


def test_context_manager_releases_handle_when_body_raises() -> None:
    experiment = Experiment()
    with pytest.raises(ZeroDivisionError):
        with experiment:
            raise ZeroDivisionError
    assert experiment._handle is None


def test_load_missing_file_raises_plsdk_error(tmp_path: Path) -> None:
    with pytest.raises(PlsdkError):
        Experiment.load(tmp_path / "does-not-exist.plsav")


def test_save_into_missing_directory_raises_plsdk_error(tmp_path: Path) -> None:
    with Experiment() as experiment:
        with pytest.raises(PlsdkError):
            experiment.save(tmp_path / "missing" / "out.plsav")


def test_factories_emit_the_plsav_shape() -> None:
    from plsdk.elements import Resistor

    switch = SimpleSwitch(position=(1.0, 2.0, 3.0), switch_state=1)
    # .plsav stores coordinates as x,z,y.
    assert switch["Position"] == "1.0,3.0,2.0"
    assert switch["Properties"]["开关"] == 1
    assert "Z" in switch["DiagramPosition"]

    resistor = Resistor()
    assert resistor["Position"] == "0.0,0.0,0.0"
    assert "Z" not in resistor["DiagramPosition"]
    assert resistor["ModelID"] == "Resistor"


def test_unbound_constructor_parameters_are_not_offered() -> None:
    import inspect

    from plsdk.elements import SimpleInstrument

    parameters = inspect.signature(SimpleInstrument).parameters
    # `volume` is a constant in the reference fixture, so the factory must not accept
    # it and silently ignore the caller's value.
    assert "volume" not in parameters
    assert "bpm" in parameters
