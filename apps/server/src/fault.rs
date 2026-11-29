//! Test-only failure points for the shared save. Compiled only with the `fault-injection` feature,
//! which no normal build enables. A point fires only when the server was started with
//! `SAM_FAULT_POINT` naming it. `SAM_FAULT_MODE=exit` stops the process there without any cleanup,
//! as a killed server would; otherwise the step fails with a server error. `SAM_FAULT_SKIP=n`
//! lets the first n hits of the point pass, so a fault can fall on a later save.
use crate::error::Failure;
use std::sync::atomic::{AtomicU32, Ordering};

static HITS: AtomicU32 = AtomicU32::new(0);

pub(crate) fn hit(point: &str) -> Result<(), Failure> {
    let Ok(armed) = std::env::var("SAM_FAULT_POINT") else { return Ok(()) };
    if armed != point {
        return Ok(());
    }
    let skip: u32 = std::env::var("SAM_FAULT_SKIP").ok().and_then(|n| n.parse().ok()).unwrap_or(0);
    if HITS.fetch_add(1, Ordering::SeqCst) < skip {
        return Ok(());
    }
    if std::env::var("SAM_FAULT_MODE").is_ok_and(|mode| mode == "exit") {
        eprintln!("sam fault injection: stopping the server at {point}.");
        std::process::exit(86);
    }
    Err(Failure::Invariant("Injected fault."))
}
