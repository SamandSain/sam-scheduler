//! Test-only failure points for the save. This file is compiled only when the `fault-injection`
//! feature is on, which no normal build enables. A point fires only when it is armed, either by a
//! test on the same thread (`arm`) or by a test build's environment (`SAM_FAULT_POINT` names the
//! point, `SAM_FAULT_MODE` is `error` to fail the step or `exit` to stop the process at that point
//! without running any cleanup, as a killed process would).
use std::cell::RefCell;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Error,
    Exit,
}

thread_local! {
    static ARMED: RefCell<Option<(String, Mode)>> = const { RefCell::new(None) };
}

pub fn arm(point: &str, mode: Mode) {
    ARMED.with(|armed| *armed.borrow_mut() = Some((point.to_owned(), mode)));
}

pub fn disarm() {
    ARMED.with(|armed| *armed.borrow_mut() = None);
}

fn armed() -> Option<(String, Mode)> {
    if let Some(found) = ARMED.with(|armed| armed.borrow().clone()) {
        return Some(found);
    }
    let point = std::env::var("SAM_FAULT_POINT").ok()?;
    let mode = if std::env::var("SAM_FAULT_MODE").is_ok_and(|mode| mode == "exit") { Mode::Exit } else { Mode::Error };
    Some((point, mode))
}

pub fn hit(point: &str) -> Result<(), String> {
    match armed() {
        Some((armed, mode)) if armed == point => match mode {
            Mode::Error => Err(format!("Injected fault at {point}.")),
            Mode::Exit => {
                eprintln!("sam fault injection: stopping the process at {point}.");
                std::process::exit(86)
            }
        },
        _ => Ok(()),
    }
}
