"""Generate the golden `.plsav` corpus used by the Rust parity tests.

Run against the Python reference implementation:

    uv run --project D:/projects/physicslab python tools/generate_golden.py

The generated files are committed. Every element gets a fixed identifier and the
timestamps are zeroed afterwards, so the corpus is byte-stable and diffs stay meaningful.
"""

from __future__ import annotations

import json
import pathlib
import uuid

from physicslab import coordinate_system as cs
from physicslab.circuit import experiment as ce
from physicslab.circuit.elements.artificial_circuit import *
from physicslab.circuit.elements.basic_circuit import *
from physicslab.circuit.elements.logic_circuit import *
from physicslab.circuit.elements.other_circuit import *
from physicslab.enums import ColorOfWire, PDTSwitchState, SwitchState

OUT_DIR = pathlib.Path(__file__).resolve().parent.parent / "tests" / "golden"
NS = uuid.UUID("00000000-0000-4000-8000-000000000000")


def ident(name: str) -> str:
    """Stable UUID for a named element."""
    return str(uuid.uuid5(NS, name))


def save(exp: ce.CircuitExperiment, name: str) -> None:
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    path = OUT_DIR / f"{name}.plsav"
    exp.save_to(path)

    data = json.loads(path.read_text(encoding="utf-8"))
    data["CreationDate"] = 0
    data["Experiment"]["CreationDate"] = 0
    path.write_text(json.dumps(data, ensure_ascii=True), encoding="utf-8")
    print(f"{name:16} elements={exp.get_elements_count():2} wires={exp.get_wires_count():2} bytes={path.stat().st_size}")


def empty() -> None:
    save(ce.crt_circuit_experiment("empty"), "empty")


def switches() -> None:
    e = ce.crt_circuit_experiment("switches")
    s1 = SimpleSwitch(position=cs.Position(0.0, 0.0, 0.0), identifier=ident("s1"))
    s2 = SPDTSwitch(
        position=cs.Position(0.0, 1.0, 0.0),
        switch_state=PDTSwitchState.LEFT,
        identifier=ident("s2"),
    )
    s3 = DPDTSwitch(
        position=cs.Position(0.5, -1.0, 0.25),
        identifier=ident("s3"),
    )
    e.crt_elements(s1, s2, s3)
    e.crt_a_wire(s1.red, s2.l, color=ColorOfWire.red)
    e.crt_a_wire(s1.black, s2.mid, color=ColorOfWire.black)
    e.crt_a_wire(s2.r, s3.l_low, color=ColorOfWire.green)
    save(e, "switches")


def passive() -> None:
    e = ce.crt_circuit_experiment("passive")
    battery = BatterySource(position=cs.Position(0.0, 0.0, 0.0), identifier=ident("battery"))
    resistor = Resistor(position=cs.Position(1.0, 0.0, 0.0), identifier=ident("resistor"))
    capacitor = BasicCapacitor(position=cs.Position(2.0, 0.0, 0.0), identifier=ident("capacitor"))
    inductor = BasicInductor(position=cs.Position(3.0, 0.0, 0.0), identifier=ident("inductor"))
    ammeter = SimpleAmmeter(position=cs.Position(4.0, 0.0, 0.0), identifier=ident("ammeter"))
    voltmeter = SimpleVoltmeter(position=cs.Position(5.0, 0.0, 0.0), identifier=ident("voltmeter"))
    e.crt_elements(battery, resistor, capacitor, inductor, ammeter, voltmeter)
    e.crt_a_wire(battery.red, resistor.red)
    e.crt_a_wire(resistor.black, capacitor.red, color=ColorOfWire.yellow)
    e.crt_a_wire(capacitor.black, inductor.red)
    e.crt_a_wire(inductor.black, ammeter.l)
    e.crt_a_wire(ammeter.r, voltmeter.l, color=ColorOfWire.green)
    e.crt_a_wire(voltmeter.r, battery.black)
    save(e, "passive")


def logic() -> None:
    e = ce.crt_circuit_experiment("logic")
    i1 = LogicInput(position=cs.Position(0.0, 0.0, 0.0), identifier=ident("i1"))
    i2 = LogicInput(position=cs.Position(0.0, 1.0, 0.0), identifier=ident("i2"))
    gate = AndGate(position=cs.Position(1.0, 0.5, 0.0), identifier=ident("gate"))
    out = LogicOutput(position=cs.Position(2.0, 0.5, 0.0), identifier=ident("out"))
    e.crt_elements(i1, i2, gate, out)
    e.crt_a_wire(i1.o, gate.i_up)
    e.crt_a_wire(i2.o, gate.i_low, color=ColorOfWire.red)
    e.crt_a_wire(gate.o, out.i)
    save(e, "logic")


def awkward_floats() -> None:
    e = ce.crt_circuit_experiment("floats")
    positions = [
        cs.Position(0.1 + 0.2, 1e-7, -0.0),
        cs.Position(123456789.123456, -1.5e-9, 3.0),
        cs.Position(0.0, 0.0, 0.0),
    ]
    rotations = [
        cs.Rotation(0.0, 0.0, 180.0),
        cs.Rotation(90.0, 45.0, -30.0),
        cs.Rotation(180.0, 180.0, 180.0),
    ]
    for i, (pos, rot) in enumerate(zip(positions, rotations)):
        e.crt_a_element(SimpleSwitch(position=pos, rotation=rot, identifier=ident(f"f{i}")))
    save(e, "floats")


def main() -> None:
    empty()
    switches()
    passive()
    logic()
    awkward_floats()


if __name__ == "__main__":
    main()
