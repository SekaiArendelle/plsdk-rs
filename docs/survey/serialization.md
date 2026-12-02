# Save-file and JSON serialization contract

## Scope (files + line ranges read)
- `physicslab/coordinate_system.py`: 1–361.
- `physicslab/_status_save.py`: requested path not found; glob found no root-level file. **UNVERIFIED:** any non-circuit `StatusSave` contract.
- `physicslab/_camera_save.py`: 1–105; `physicslab/_experiment.py`: 1–85; `physicslab/_summary.py`: 1–579; `physicslab/_typing.py`: 1–25; `physicslab/utils.py`: 1–63.
- `physicslab/circuit/_status_save.py`: 1–201; `physicslab/circuit/experiment.py`: 1–312, 313–402 (load helpers), 1083–1329 (file/name/app load).
- Supporting reads: `physicslab/circuit/base.py` 1–229 (element/pin contract); `physicslab/enums.py` 64–74 (wire colors); `physicslab/vendor/undirected_graph.py` 345–378 (iteration order).

## Reference data (tables, exact literals)

### Coordinate strings and numeric formatting
- `Position.as_postion_str_in_plsav()` and `Rotation.as_rotation_str_in_plsav()` return `f"{x},{z},{y}"` (exact delimiter/order; method spelling `as_postion...` is as implemented). The other vector serializers use the same order. No precision or format specifier is applied: f-string conversion uses Python's ordinary `str` for each value (integer inputs remain integer text; float inputs use Python float text, including possible `.0`, exponent notation, or `-0.0`). (coordinate_system.py 19–35, 51–54, 82–123, 152–193, 222–263, 294–335)
- Parsers split on comma into exactly three tokens, interpret tokens as `x,z,y`, convert each with `float()`, then construct `(x,y,z)`. They accept numeric text as Python `float()` does; malformed input is wrapped in `ValueError`. (coordinate_system.py 56–79, 126–149)

### JSON encoding and circuit status
- `CircuitStatusSave.as_dict()` inserts keys in this order: `SimulationSpeed` = `1.0`; `Elements` = element dictionaries in insertion order; `Wires` = graph-edge iteration order. Each wire object key order is `Source`, `SourcePin`, `Target`, `TargetPin`, `ColorName`. (circuit/_status_save.py 182–197)
- Wire references are element `Identifier` strings plus numeric `SourcePin` / `TargetPin` labels. `ColorName` is exactly `f"{wire_info.color.value}色导线"`; enum values and resulting strings: `black="黑"` → `黑色导线`, `blue="蓝"` → `蓝色导线`, `red="红"` → `红色导线`, `green="绿"` → `绿色导线`, `yellow="黄"` → `黄色导线`. (circuit/_status_save.py 187–195; enums.py 64–73)
- Element schema (`CircuitElementData` declaration order): `ModelID`, `IsBroken`, `IsLocked`, `Identifier`, `Properties`, `Statistics`, `Position`, `Rotation`, `DiagramCached`, `DiagramPosition`, `DiagramRotation`, `Label`. **UNVERIFIED:** concrete element dictionary insertion order/content; subclass serializers were not read. (_typing.py 11–25; circuit/base.py 108–113)
- Circuit status and camera nested strings each call `json.dumps(data)` with defaults: `ensure_ascii=True`, separators `(', ', ': ')`, no indentation, no key sorting; default `allow_nan=True`. The outer file uses `json.dump(..., ensure_ascii=True)`, with the same default separators/no sort/no indentation. `save_to` opens UTF-8 with `newline="\n"`; it appends no explicit final newline. (circuit/_status_save.py 199–201; _camera_save.py 94–105; circuit/experiment.py 293–300)
- In the outer JSON, `StatusSave` and `CameraSave` are JSON **strings**, not objects. Inner quotes, backslashes and Unicode escapes are escaped again by the outer encoder. Python dict insertion order determines emitted key order in these calls.

### CameraSave
- Modes / numeric values: `circuit_mode=0`, `electromagnetism_mode=1`, `celestial_mode=2`. `as_dict()` keys, in order: `Mode` (enum `.value`), `Distance`, `VisionCenter` (Position string), `TargetRotation` (Rotation string). (_camera_save.py 9–16, 94–101)
- Circuit default: mode `0`, distance `2.7`, center `(-0.1715205,-0.7228146,1.08)` → `"-0.1715205,1.08,-0.7228146"`, rotation `(50,0,0)` → `"50,0,0"`. (circuit/experiment.py 33–41)

### CircuitExperiment.as_plsav_dict()
- Top-level keys, exact order: `Type`, `Experiment`, `ID`, `Summary`, `CreationDate`, `InternalName`, `Speed`, `SpeedMinimum`, `SpeedMaximum`, `SpeedReal`, `Paused`, `Version`, `CameraSnapshot`, `Plots`, `Widgets`, `WidgetGroups`, `Bookmarks`, `Interfaces`.
- `Type=0`; nested `Experiment` keys/order: `ID`, `Type`, `Components`, `Subject`, `StatusSave`, `CameraSave`, `Version`, `CreationDate`, `Paused`, `Summary`, `Plots`. Nested values include `Version=2405`; top-level speed values: `Speed=1.0`, `SpeedMinimum=0.0002`, `SpeedMaximum=2.0`, `SpeedReal=0.0`. Other literal defaults: `ID=None`, nested `Paused=False`, nested `Summary=None`, nested `Plots=None`; outer `ID=None`, `CreationDate=0`, `Paused=False`, `Version=0`, `CameraSnapshot=None`, `Plots=[]`, `Widgets=[]`, `WidgetGroups=[]`, `Bookmarks={}`, `Interfaces={"Play-Expanded": False, "Chart-Expanded": False}`. (circuit/experiment.py 258–291)

### Summary and tags
- `Summary.as_dict()` keys, exact order (all fields): `Type`, `ParentID`, `ParentName`, `ParentCategory`, `ContentID`, `Editor`, `Coauthors`, `Description`, `LocalizedDescription`, `Tags`, `ModelID`, `ModelName`, `ModelTags`, `Version`, `Language`, `Visits`, `Stars`, `Supports`, `Remixes`, `Comments`, `Price`, `Popularity`, `CreationDate`, `UpdateDate`, `SortingDate`, `ID`, `Category`, `Subject`, `LocalizedSubject`, `Image`, `ImageRegion`, `User`, `Visibility`, `Settings`, `Multilingual`. (_summary.py 441–478)
- `Description` is `None` or `introduction.split("\n")`; deserialization joins list items with `"\n"` and accepts a string unchanged. `Tags` is `[type_tag] + sorted(tag.value for tag in tags)`. (_experiment.py 14–19, 21–36, 39–53; _summary.py 441–478)
- Type-tag literals: circuit `"Type-0"`, celestial `"Type-3"`, electromagnetism `"Type-4"`. Loading tag lists drops every string beginning `"Type-"`, not only the current type tag. (_experiment.py 4–12, 55–85)

## Cross-cutting patterns
- `load_circuit_experiment_by_file_path` parses outer JSON, requires top-level `Type == 0`, builds Summary from a Summary dict or falls back to `Experiment.Subject` / top-level `Subject`; reads nested `StatusSave` and `CameraSave` strings from `Experiment` when present, otherwise legacy top-level strings. It decodes inner JSON, creates elements in array order, then resolves each wire by element `Identifier` and pin label, and maps `ColorName` by prefix match against enum values. (circuit/experiment.py 1083–1239; helpers 313–346)
- Deserialization/re-serialization is not a lossless round trip: the loader constructs a new experiment from subject, camera, description and tags, so other summary metadata and outer fields are not retained; summary defaults/timestamps are regenerated. By-name lookup scans `*.sav`, loads JSON, and compares `Summary.Subject` or legacy root `Subject`. (circuit/experiment.py 1112–1239; utils.py 24–63)

## Gotchas
- Byte identity depends on both JSON layers' spaces, ASCII escaping, escaping depth, field insertion order, and numeric rendering. A Rust serializer's default map ordering, whitespace, Unicode policy, escaping, exponent/float formatting, or trailing newline can differ.
- Element order follows the status list. Wire order and endpoint orientation follow `edges()`: it traverses adjacency keys and neighbor mappings, emitting an undirected edge at its first encounter; graph construction/insertion history can therefore affect array bytes. (circuit/_status_save.py 186–195; vendor/undirected_graph.py 345–366)
- Summary tags are a set but serialized sorted by `.value`; all other list/dict content (including `Coauthors`, `User`, `Settings`, `Properties`, `Statistics`) may retain caller/insertion order. Summary metadata includes arbitrary nested values.
- Dynamic time values break repeatability: `Summary.creation_date` is initialized as `int(time.time()*1000)`, and every `as_plsav_dict()` call independently samples nested `Experiment.CreationDate`; top-level `CreationDate` is fixed at `0`. (circuit/experiment.py 47–92, 258–291)
- No finite-float validation is visible for coordinate/camera numeric fields; combined with Python JSON's default `allow_nan=True`, NaN/Infinity may serialize as non-standard JSON tokens. Do not assume a strict Rust JSON serializer accepts these.
- `split("\n")` is literal LF splitting (CR in CRLF input remains part of a line); `float()` parsing then f-string output can normalize the original numeric spelling. `ColorName` writer adds exact suffix `色导线`, while loader only checks the enum-value prefix.
- **UNVERIFIED:** a separate root `physicslab/_status_save.py` serialization contract, because that requested path was absent; only circuit status serialization above is verified.

## Rust design implications
- Model the nested status/camera payloads as serialized JSON strings inside the outer object; match Python's spaces, ASCII escaping, field order and double escaping explicitly when byte parity matters.
- Preserve ordered element vectors and reproduce graph edge enumeration/orientation, or define a deliberate compatibility canonicalization and confirm it against the game before changing order.
- Implement Python-compatible coordinate string conversion and JSON number formatting (including integer-vs-float distinctions, negative zero, exponent thresholds, and non-finite handling) rather than relying on default Rust formatting.
- Keep tags deterministic via sorted enum values; preserve all explicitly ordered object fields and arbitrary nested map insertion order where input semantics require it.
- Treat timestamp generation and load/re-save metadata loss as separate semantics from deterministic serialization; add golden byte tests for representative Unicode, float, tags, wire-order, legacy-load and newline cases.
