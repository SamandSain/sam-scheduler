use sam_compare::project_changes::{ChangeStatus, compare_documents, parse_document};
use std::{fs::File, io::Read};

pub const HELP: &str = "\nProject input changes:\n  sam-scheduler compare-projects BEFORE_SAM AFTER_SAM\nPrints a complete JSON input-change report; inputs are native .sam.json documents.\nExit: 0 unchanged; 1 changed; 2 invalid input/I/O. No calculation or delay causation assessment.";

pub fn run(before: &str, after: &str) -> Result<u8, String> {
    let load = |path: &str| {
        let mut bytes = vec![];
        File::open(path)
.map_err(|e| format!("{path}: {e}"))?
.take(sam_compare::project_changes::MAX_DOCUMENT_BYTES as u64 + 1)
.read_to_end(&mut bytes)
.map_err(|e| format!("{path}: {e}"))?;
        let doc = parse_document(&bytes).map_err(|e| format!("{path}: {e}"))?;
        sam_commands::validate(&doc).map_err(|e| format!("{path}: {e}"))?;
        Ok::<_, String>(doc)
    };
    let report = compare_documents(&load(before)?, &load(after)?)?;
    super::print_json(&report)?;
    Ok(if report.status == ChangeStatus::Unchanged {
        0
    } else {
        1
    })
}
