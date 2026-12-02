//! `plsdk` — end-to-end smoke tool for the library.
//!
//! ```text
//! plsdk show <file.plsav>        summarise a save file
//! plsdk demo <out.plsav>         build a small circuit and write it
//! ```
//!
//! The tool deliberately has no network commands: credentials stay out of the binary's
//! interface, and the live API is exercised only by `tests/live_api.rs`.

use std::path::Path;
use std::process::ExitCode;

use plsdk::model::element::catalog::{ParamsSwitchState, ParamsSwitchStatePdtSwitchState};
use plsdk::model::element::{Element, ElementKind};
use plsdk::model::enums::{PdtSwitchState, SwitchState, WireColor};
use plsdk::model::experiment::CircuitExperiment;
use plsdk::model::plsav::{SaveFile, Summary};
use plsdk::model::Position;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    match (args.next().as_deref(), args.next()) {
        (Some("show"), Some(path)) => show(Path::new(&path)),
        (Some("demo"), Some(path)) => demo(Path::new(&path)),
        _ => {
            eprintln!("usage: plsdk show <file.plsav> | plsdk demo <out.plsav>");
            ExitCode::from(2)
        }
    }
}

fn show(path: &Path) -> ExitCode {
    let save = match SaveFile::load(path) {
        Ok(save) => save,
        Err(error) => {
            eprintln!("failed to load {}: {error}", path.display());
            return ExitCode::FAILURE;
        }
    };

    println!(
        "subject: {}",
        save.summary.subject.as_deref().unwrap_or("<none>")
    );
    println!(
        "elements: {}  wires: {}",
        save.experiment.len(),
        save.experiment.wire_count()
    );
    for (index, element) in save.experiment.elements() {
        println!(
            "  [{:>3}] {:<28} {}  at {}",
            index.get(),
            element.model_id(),
            element.meta.identifier,
            element.meta.position.to_plsav_string()
        );
    }
    ExitCode::SUCCESS
}

fn demo(path: &Path) -> ExitCode {
    let mut experiment = CircuitExperiment::new();

    let switch = Element::new(
        ElementKind::SimpleSwitch(ParamsSwitchState {
            switch_state: SwitchState::On,
        }),
        Position::new(0.0, 0.0, 0.0),
    );
    let pdt = Element::new(
        ElementKind::SPDTSwitch(ParamsSwitchStatePdtSwitchState {
            switch_state: PdtSwitchState::Left,
        }),
        Position::new(1.0, 0.0, 0.0),
    );

    let switch_idx = match experiment.add_element(switch) {
        Ok(idx) => idx,
        Err(error) => {
            eprintln!("failed to add element: {error}");
            return ExitCode::FAILURE;
        }
    };
    let pdt_idx = match experiment.add_element(pdt) {
        Ok(idx) => idx,
        Err(error) => {
            eprintln!("failed to add element: {error}");
            return ExitCode::FAILURE;
        }
    };

    let (Some(red), Some(mid)) = (
        experiment.pin(switch_idx, "red"),
        experiment.pin(pdt_idx, "mid"),
    ) else {
        eprintln!("pin lookup failed");
        return ExitCode::FAILURE;
    };
    if let Err(error) = experiment.add_wire(red, mid, WireColor::Red) {
        eprintln!("failed to add wire: {error}");
        return ExitCode::FAILURE;
    }

    let save = SaveFile::new(experiment, Summary::new(Some("plsdk demo".to_owned())));
    if let Err(error) = save.save(path) {
        eprintln!("failed to write {}: {error}", path.display());
        return ExitCode::FAILURE;
    }
    println!(
        "wrote {} ({} elements, {} wires)",
        path.display(),
        save.experiment.len(),
        save.experiment.wire_count()
    );
    ExitCode::SUCCESS
}
