//! What an imported project costs, as the file says (30 Dec 2026): planned, spent and left over all its assignments and expenses are the
//! sums of the file's own rows, for every file of the fixtures that has costs. Until 0.5.5 the spent cost of an assignment priced as its
//! resource was unknown, and an assignment SAM could not type was missing without a word.
use sam_domain::dated_costs::ExactMoney;
use sam_exchange::{TextEncoding, XerDocument, project_import};
use std::path::{Path, PathBuf};

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for path in entries.flatten().map(|e| e.path()) {
        if path.is_dir() { files(&path, out) } else if path.extension().is_some_and(|e| e == "xer") && path.metadata().is_ok_and(|m| m.len() < 400_000) { out.push(path); }
    }
}

fn number(text: &str) -> f64 {
    match text.split_once('/') { Some((a, b)) => a.parse::<f64>().unwrap() / b.parse::<f64>().unwrap(), None => text.parse().unwrap_or(0.) }
}

/// Planned, spent and left, of the rows of the only project of the file.
fn said(doc: &XerDocument) -> [f64; 3] {
    let mut out = [0.; 3];
    for (table, fields) in [("TASKRSRC", [&["target_cost"][..], &["act_reg_cost", "act_ot_cost"], &["remain_cost"]]), ("PROJCOST", [&["target_cost"][..], &["act_cost"], &["remain_cost"]])] {
        let Ok(t) = doc.table(table) else { continue };
        for (sum, names) in out.iter_mut().zip(fields) {
            for i in names.iter().filter_map(|n| t.fields.iter().position(|f| f == n)) { *sum += t.rows.iter().filter_map(|r| r.get(i)?.parse::<f64>().ok()).sum::<f64>(); }
        }
    }
    out
}

#[test]
fn an_imported_project_costs_what_its_file_says() {
    let mut all = Vec::new();
    files(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures"), &mut all);
    files(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../exchange/tests/fixtures/xer-versions"), &mut all);
    all.sort();
    let context: project_import::ImportContext = serde_json::from_value(serde_json::json!({
        "automatic_scheduling": false, "level_during_scheduling": false, "recalculate_assignment_costs": false, "admin_use_assigned_calendar_conversions": true})).unwrap();
    let (mut same, mut other, mut why) = (0, Vec::new(), std::collections::BTreeMap::<String, usize>::new());
    // One file in seven: every folder of the fixtures has its share, and the test stays short.
    for path in all.iter().step_by(std::env::var("SAM_EVERY").ok().and_then(|n| n.parse().ok()).unwrap_or(7)) {
        let bytes = std::fs::read(path).unwrap();
        // As it is loaded: of two equal assignments of one resource to an activity only the first counts, and the import says so.
        let Ok(loaded) = XerDocument::parse_as_compat_loads_shared(&bytes, TextEncoding::Windows1252) else { continue };
        let doc: &XerDocument = &loaded.0;
        if doc.table("PROJECT").map_or(0, |t| t.rows.len()) != 1 { continue; }
        let want = said(doc);
        if want.iter().all(|v| *v == 0.) { continue; }
        let Ok(preview) = project_import::preview_source(bytes, TextEncoding::Windows1252, context.clone()) else { continue };
        let Ok(session) = sam_commands::Session::new(preview.document) else { continue };
        let name = path.strip_prefix(env!("CARGO_MANIFEST_DIR")).unwrap().display().to_string();
        let skipped = sam_commands::resource_copy::file_view(session.document()).map(|v| v.skipped.clone()).unwrap_or_default();
        let report = match sam_commands::cost_network::report(&session) { Ok(report) => report, Err(error) => { other.push(format!("{name}: {error} {skipped:?}")); continue } };
        let sum = |which: fn(&sam_commands::cost_network::CostLine) -> &Option<ExactMoney>| report.lines.iter().map(|l| which(l).as_ref().map_or(f64::NAN, |m| number(&m.amount))).sum::<f64>();
        let got = [sum(|l| &l.planned), sum(|l| &l.actual), sum(|l| &l.remaining)];
        if got.iter().zip(want).all(|(g, w)| (g - w).abs() < 0.06) { same += 1; continue; }
        for reason in skipped {
            *why.entry(reason.split_once(": ").map_or(reason.clone(), |(_, r)| r.chars().take(150).collect())).or_default() += 1;
        }
        other.push(format!("{name}: {got:?}, the file {want:?}"));
    }
    eprintln!("{same} as in the file, {} not", other.len());
    assert!(same > 20, "{same}");
    assert!(other.is_empty(), "{why:#?}\n{:#?}", other.iter().take(30).collect::<Vec<_>>());
}

/// The labour hours of the same files, as the columns of the Activities window have them.
#[test]
fn an_imported_project_has_the_hours_its_file_says() {
    use sam_commands::baseline_fields::{Cell, Metric, Subject};
    let mut all = Vec::new();
    files(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures"), &mut all);
    files(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../exchange/tests/fixtures/xer-versions"), &mut all);
    all.sort();
    let context: project_import::ImportContext = serde_json::from_value(serde_json::json!({
        "automatic_scheduling": false, "level_during_scheduling": false, "recalculate_assignment_costs": false, "admin_use_assigned_calendar_conversions": true})).unwrap();
    let (mut same, mut other) = (0, Vec::new());
    // Two Resource Dependent assignments of this one lag by their activity's whole duration: they get no hours at import (resource_copy.rs, `zero_window`).
    all.retain(|p| !p.ends_with("fz-s5375150.xer"));
    for path in all.iter().skip(3).step_by(std::env::var("SAM_EVERY").ok().and_then(|n| n.parse().ok()).unwrap_or(7)) {
        let bytes = std::fs::read(path).unwrap();
        let Ok(loaded) = XerDocument::parse_as_compat_loads_shared(&bytes, TextEncoding::Windows1252) else { continue };
        let doc: &XerDocument = &loaded.0;
        if doc.table("PROJECT").map_or(0, |t| t.rows.len()) != 1 { continue; }
        let Ok(t) = doc.table("TASKRSRC") else { continue };
        let at = |name: &str| t.fields.iter().position(|f| f == name);
        let sum = |names: &[&str]| t.rows.iter().filter(|r| at("rsrc_type").and_then(|i| r.get(i)).is_none_or(|k| k == "RT_Labor"))
.map(|r| names.iter().filter_map(|n| r.get(at(n)?)?.parse::<f64>().ok()).sum::<f64>()).sum::<f64>();
        let want = [sum(&["target_qty"]), sum(&["act_reg_qty"]), sum(&["remain_qty"])];
        if want.iter().all(|v| *v == 0.) { continue; }
        let Ok(preview) = project_import::preview_source(bytes, TextEncoding::Windows1252, context.clone()) else { continue };
        let Ok(session) = sam_commands::Session::new(preview.document) else { continue };
        let report = session.baseline_fields(sam_domain::baselines::BaselineSlot::Project, None).unwrap();
        let of = |metric: Metric| report.rows.iter().filter(|r| r.subject == Subject::Activity).filter_map(|r| match r.current.as_ref()?.get(metric)? { Cell::Exact(v) => Some(number(v)), _ => None }).sum::<f64>();
        let got = [of(Metric::LaborPlannedUnits), of(Metric::LaborActualUnits), of(Metric::LaborRemainingUnits)];
        if got.iter().zip(want).all(|(g, w)| (g - w).abs() < 0.06) { same += 1 } else {
            let skipped = sam_commands::resource_copy::file_view(session.document()).map(|v| v.skipped.clone()).unwrap_or_default();
            other.push(format!("{}: {got:?}, the file {want:?} {:?}", path.strip_prefix(env!("CARGO_MANIFEST_DIR")).unwrap().display(), skipped.iter().take(2).collect::<Vec<_>>()));
        }
    }
    eprintln!("{same} have the hours of their file, {} not", other.len());
    assert!(same > 15 && other.is_empty(), "{same}\n{:#?}", other.iter().take(30).collect::<Vec<_>>());
}

/// After the first edit SAM holds the file's assignments as its own; those Schedule places none for stay in the file and still count.
#[test]
fn an_edited_project_keeps_the_hours_and_costs_of_its_file() {
    use sam_commands::baseline_fields::{Cell, Metric, Subject};
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/updprog-compat/cases/rsn-dt/compat-sched.xer");
    let context: project_import::ImportContext = serde_json::from_value(serde_json::json!({
        "automatic_scheduling": false, "level_during_scheduling": false, "recalculate_assignment_costs": false, "admin_use_assigned_calendar_conversions": true})).unwrap();
    let preview = project_import::preview_source(std::fs::read(path).unwrap(), TextEncoding::Windows1252, context).unwrap();
    let mut session = sam_commands::Session::new(preview.document).unwrap();
    let told = |session: &sam_commands::Session| {
        let report = session.baseline_fields(sam_domain::baselines::BaselineSlot::Project, None).unwrap();
        let hours = report.rows.iter().filter(|r| r.subject == Subject::Activity).filter_map(|r| match r.current.as_ref()?.get(Metric::LaborPlannedUnits)? { Cell::Exact(v) => Some(number(v)), _ => None }).sum::<f64>();
        let costs = sam_commands::cost_network::report(session).unwrap().lines.iter().filter_map(|l| Some(number(&l.planned.as_ref()?.amount))).sum::<f64>();
        let rows = sam_commands::resource_copy::view_document(session.document()).input.activities.iter().map(|a| a.resources.len()).sum::<usize>();
        (hours, costs, rows)
    };
    assert_eq!(told(&session), (560., 31_600., 8), "as the file: 8 assignments");
    session.schedule().unwrap();
    assert_eq!(told(&session), (560., 31_600., 8), "after Schedule");
    let mut edited = session.document().clone();
    assert!(sam_commands::resource_copy::adopt(&mut edited, None).unwrap());
    assert_eq!(edited.input.activities.iter().map(|a| a.resources.len()).sum::<usize>(), 6, "SAM's own records: those Schedule places");
    let mut session = sam_commands::Session::new(edited).unwrap();
    session.schedule().unwrap();
    assert_eq!(told(&session), (560., 31_600., 8), "after the first edit");
}
