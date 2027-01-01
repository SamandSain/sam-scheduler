//! Check a schedule in the browser: a person drops an MPP, XER or XML
//! file on a page and gets the 14 checks of Schedule Health, what to fix first and a report to print. This program runs inside the
//! page, in a worker of its own (web/worker.js). It has no way to send anything: it is handed bytes and answers with text.
use sam_commands::{Session, schedule_health::{self, report::{self, Check, Contents, ExportFormat, Report, State}}};
use sam_domain::workspace::{ProjectDocument, ProjectState};
use sam_exchange::{TextEncoding, project_import::ImportContext};
use sam_lang::{tr, trs};
use serde_json::{Value, json};

/// The most items of one check the page lists; the report has them all.
const LISTED: usize = 50;

/// What the page itself says, so it speaks the language the results are in.
const PAGE: &[&str] = &[
    "Check your schedule", "Drop an MPP, XER or XML file and see the 14 standard checks, what to fix first, and a report to print.", "Drop your file here", "Choose a File", "MPP, XER, or XML from a planning program",
    "It stays on your computer. Nothing is uploaded.", "How do I know?", "The check runs inside this page, and your browser lets the page load nothing but the check itself. It works with the network unplugged. The code is open.",
    "Reading the check...", "Checking...", "Check", "Found", "Target", "Result", "Fix these first", "Nothing fails", "Print the Report", "Save the Report", "Save as Excel", "Check Another File", "Open SAM in Your Browser",
    "Open This Schedule in SAM", "SAM Cloud shows you when a check starts to fail", "Every project on one page: when it finishes, how that moved, and which checks newly fail. Open your schedules on any computer, backed up every night.", "Save to SAM Cloud", "Get SAM Cloud", "This file could not be checked", "Which project?", "This file holds several projects. Choose the one to check.", "Language", "More are in the report.", "How to fix it",
    "Try the example", "Data date", "Finish", "Activities",
];

struct File { documents: Vec<ProjectDocument> }

fn context() -> ImportContext {
    ImportContext { automatic_scheduling: false, level_during_scheduling: false, recalculate_assignment_costs: false, admin_use_assigned_calendar_conversions: true }
}

/// The projects of a file, by what it holds and not by what it is called: an.mpp or MPX, an XER, or either kind of planning XML, packed or not.
fn read(bytes: Vec<u8>) -> Result<File, String> {
    let bytes = sam_exchange::xer_zip::unpack_if_zip(bytes)?;
    let start: String = String::from_utf8_lossy(&bytes[..bytes.len().min(2000)]).trim_start_matches('\u{feff}').trim_start().to_owned();
    let documents = if let Some(format) = sam_commands::msp_exchange::program_format(&bytes) {
        vec![sam_commands::msp_exchange::import_check(format, bytes, context())?.0.document]
    } else if start.starts_with("ERMHDR") {
        let (encoding, _) = TextEncoding::Windows1252.for_import(&bytes);
        sam_exchange::check_incoming_xer(&bytes, Some(encoding))?;
        let previews = sam_exchange::project_import::preview_workspace(bytes, encoding, context())?;
        for preview in &previews { sam_exchange::require_whole_file(&preview.report.notes)?; }
        previews.into_iter().map(|preview| preview.document).collect()
    } else if start.starts_with('<') {
        sam_exchange::xml_import::preview_packet(bytes, context())?.into_iter().map(|preview| preview.document).collect()
    } else {
        return Err("This is not an MPP, XER or XML schedule. Export one from your planning program and try again.".into());
    };
    if documents.is_empty() { return Err("The file holds no project.".into()); }
    Ok(File { documents })
}

/// Checks the chosen project of a file: `{"choose": [...]}` when there are several and none is chosen, else the results.
pub fn check_bytes(bytes: Vec<u8>, chosen: Option<&str>) -> Result<(Value, Option<Report>), String> {
    let mut file = read(bytes)?;
    if file.documents.len() > 1 && chosen.is_none() {
        let choose: Vec<Value> = file.documents.iter().map(|doc| json!({ "id": doc.input.project.id, "name": doc.name, "activities": doc.input.activities.len() })).collect();
        return Ok((json!({ "choose": choose }), None));
    }
    let at = chosen.and_then(|id| file.documents.iter().position(|doc| doc.input.project.id == id)).unwrap_or(0);
    let mut session = Session::new(file.documents.swap_remove(at))?;
    // Dates as SAM calculates them. A schedule that cannot be calculated (a loop) still gets the checks that need none.
    let unscheduled = session.schedule().err();
    let report = schedule_health::run_state(session.state(), None, &[])?;
    Ok((shown(&report, session.state(), unscheduled), Some(report)))
}

/// The results in the words the page shows.
fn shown(report: &Report, state_of: &ProjectState, unscheduled: Option<String>) -> Value {
    let said = |text: &str| trs(text.to_owned());
    let finish = state_of.calculation.iter().flat_map(|calc| &calc.activities).filter_map(|a| a.values.get("early_end_date")).filter(|date| !date.is_empty()).max().map(|date| report::date_text(date));
    let state = |check: &Check| match check.state { State::Pass => "pass", State::Fail => "fail", State::NotCounted => "none" };
    let items = |check: &Check| -> Vec<Value> {
        let ties = check.relationships.iter().map(|r| json!([r.predecessor, format!("{} \u{2192} {} {}", r.predecessor_name, r.successor, r.successor_name), format!("{} {}", r.relationship_type, r.lag)]));
        check.activities.iter().map(|a| json!([a.id, a.name, schedule_health::said::item(&a.value)])).chain(ties).take(LISTED).collect()
    };
    let checks: Vec<Value> = report.checks.iter().map(|check| json!({
        "number": check.number, "name": tr(&check.name), "what": said(&check.what_counted), "found": said(&check.counted_text), "result": said(&check.result_text), "target": said(&check.target_text),
        "state": state(check), "state_text": tr(&check.state_text), "why": check.not_counted_reason.as_deref().map(said), "means": said(&check.means), "fix": said(&check.how_to_fix),
        "items": items(check), "more": (check.activities.len() + check.relationships.len()).saturating_sub(LISTED),
    })).collect();
    json!({
        "id": report.project.id, "name": report.project.name, "line": said(&report.summary.line), "activities": report.project.activities,
        "data_date": sam_lang::day(report.project.data_date_text.clone()), "finish": finish.map(sam_lang::day), "first": report.fix_first.numbers, "checks": checks, "unscheduled": unscheduled.map(trs), "footer": said(&report.footer),
    })
}

pub fn report_bytes(report: &Report, format: ExportFormat) -> Result<Vec<u8>, String> {
    schedule_health::export::to_bytes(report, format, &Contents::default())
}

/// Every text of the page in the language SAM speaks now.
pub fn page_words() -> Value { Value::Object(PAGE.iter().map(|text| ((*text).to_owned(), Value::String(tr(text).to_owned()))).collect()) }

#[cfg(target_arch = "wasm32")]
mod page {
    use super::*;
    use std::cell::RefCell;
    use wasm_bindgen::prelude::*;

    thread_local! { static LAST: RefCell<Option<Report>> = const { RefCell::new(None) }; }

    /// The languages the page can speak: `[["de", "Deutsch"],...]`, English first.
    #[wasm_bindgen]
    pub fn languages() -> String { json!(sam_lang::LANGUAGES.iter().map(|l| [l.code, l.name]).collect::<Vec<_>>()).to_string() }

    /// The language for a browser that says `locale`.
    #[wasm_bindgen]
    pub fn language_for(locale: &str) -> String { sam_lang::for_locale(locale).code.to_owned() }

    /// Speaks `code`; `text` is its language file, fetched beside the program (none for English). Returns the page's words.
    #[wasm_bindgen]
    pub fn speak(code: &str, text: Option<String>) -> String {
        if let Some(text) = text { sam_lang::learn(code, &text); }
        sam_lang::speak(code);
        page_words().to_string()
    }

    #[wasm_bindgen]
    pub fn check(bytes: Vec<u8>, chosen: Option<String>) -> Result<String, JsValue> {
        LAST.with(|last| last.borrow_mut().take());
        let (answer, report) = check_bytes(bytes, chosen.as_deref()).map_err(|error| JsValue::from_str(&trs(error)))?;
        LAST.with(|last| *last.borrow_mut() = report);
        Ok(answer.to_string())
    }

    /// The report of the last check as a page to print ("html") or a workbook ("xlsx").
    #[wasm_bindgen]
    pub fn report(format: &str) -> Result<Vec<u8>, JsValue> {
        let format = if format == "xlsx" { ExportFormat::Xlsx } else { ExportFormat::Html };
        LAST.with(|last| last.borrow().as_ref().map(|report| report_bytes(report, format))).unwrap_or_else(|| Err("Check a file first.".into())).map_err(|error| JsValue::from_str(&error))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> Vec<u8> {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../crates/commands/tests/fixtures/course-mgcc");
        let mut files: Vec<_> = std::fs::read_dir(folder).unwrap().filter_map(|entry| entry.ok().map(|e| e.path())).filter(|path| path.extension().is_some_and(|end| end == "xer")).collect();
        files.sort();
        std::fs::read(files.first().expect("an example schedule")).unwrap()
    }

    #[test]
    fn a_file_is_checked_and_its_report_can_be_printed() {
        let (answer, report) = check_bytes(example(), None).unwrap();
        assert_eq!(answer["checks"].as_array().unwrap().len(), 14, "{answer}");
        assert!(answer["unscheduled"].is_null() && answer["line"].as_str().unwrap().contains("checks pass"), "{answer}");
        let failing: Vec<&Value> = answer["checks"].as_array().unwrap().iter().filter(|check| check["state"] == "fail").collect();
        assert_eq!(answer["first"].as_array().unwrap().len(), failing.len());
        assert!(failing.iter().all(|check| !check["fix"].as_str().unwrap().is_empty()));
        let report = report.unwrap();
        assert!(String::from_utf8(report_bytes(&report, ExportFormat::Html).unwrap()).unwrap().starts_with("<!doctype html>"));
        assert!(report_bytes(&report, ExportFormat::Xlsx).unwrap().starts_with(b"PK"));
        println!("{}", serde_json::to_string_pretty(&answer).unwrap());
    }

    #[test]
    fn an_mpp_is_checked_like_the_xer_it_was_made_from() {
        let mut session = Session::new(read(example()).unwrap().documents.swap_remove(0)).unwrap();
        session.schedule().unwrap();
        let (answer, _) = check_bytes(session.export_mpp_bytes().unwrap().0, None).unwrap();
        let (xer, _) = check_bytes(example(), None).unwrap();
        assert_eq!(answer["activities"], xer["activities"]);
        assert_eq!(answer["finish"], xer["finish"]);
        let states = |of: &Value| of["checks"].as_array().unwrap().iter().map(|check| check["state"].clone()).collect::<Vec<_>>();
        println!("xer {:?}\nmpp {:?}", states(&xer), states(&answer));
        assert_eq!(states(&answer).len(), 14);
    }

    #[test]
    fn a_file_that_is_no_schedule_says_so() {
        assert!(check_bytes(b"%PDF-1.7".to_vec(), None).unwrap_err().starts_with("This is not an MPP"));
        assert!(check_bytes(Vec::new(), None).is_err());
        let cut = example();
        assert!(check_bytes(cut[..cut.len() / 2].to_vec(), None).is_err(), "half a file is refused, not checked");
    }
}
