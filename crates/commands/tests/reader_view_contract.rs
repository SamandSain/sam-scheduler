//! What reaches somebody who may not see costs: a project from a file, with dates and a baseline, in which every amount is one
//! that cannot be mistaken. None of it may be left anywhere, however it is packed, and the project still opens with its dates.
use sam_commands::{Session, reader_view};
use sam_domain::{baselines::BaselineSlot, privileges::{Visibility, redact_value}, workspace::{CalculatedSchedule, ProjectDocument, ProjectState, XerSource}};
use sam_exchange::{TextEncoding, project_import::{self, ImportContext}, xml_import};
use sam_storage::Workspace;
use serde_json::Value;
use std::path::PathBuf;

const AMOUNT: &str = "31337.42";

fn fixture(name: &str) -> String { String::from_utf8_lossy(&std::fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/baselinexml").join(name)).unwrap()).into_owned() }

fn ctx() -> ImportContext { ImportContext { automatic_scheduling: false, level_during_scheduling: false, recalculate_assignment_costs: false, admin_use_assigned_calendar_conversions: true } }

/// The XER with `AMOUNT` in every cell of it that holds an amount.
fn xer() -> String {
    let (mut columns, mut planted) = (Vec::new(), 0);
    let lines: Vec<String> = fixture("compat-25.12-bl1.xer").lines().map(|line| {
        if let Some(names) = line.strip_prefix("%F\t") { columns = names.split('\t').map(str::to_owned).collect(); }
        let Some(values) = line.strip_prefix("%R\t") else { return line.to_owned() };
        let cells: Vec<String> = values.split('\t').zip(&columns).map(|(value, column)| {
            let amount = column.contains("cost") && value.contains('.') && value.parse::<f64>().is_ok_and(|n| n != 0.);
            if amount { planted += 1; AMOUNT.into() } else { value.to_owned() }
        }).collect();
        format!("%R\t{}", cells.join("\t"))
    }).collect();
    assert!(planted > 5, "the file has amounts: {planted}");
    lines.join("\r\n") + "\r\n"
}

/// The XML with `AMOUNT` as every cost and price in it.
fn xml() -> String {
    // Its roles have a field that SAM does not know, and it schedules no file like that.
    let (mut role, mut code) = (false, false);
    let text = fixture("compat-25.12-bl1.xml");
    let known = text.lines().filter(|line| {
        match line.trim() { "<Role>" => role = true, "</Role>" => role = false, "<Code>" => code = role, _ => {} }
        let left_out = code;
        if line.trim() == "</Code>" { code = false; }
        !left_out
    });
    let mut planted = 0;
    let lines: Vec<String> = known.map(|line| {
        let Some((open, rest)) = line.split_once('>') else { return line.to_owned() };
        let Some((value, close)) = rest.split_once("</") else { return line.to_owned() };
        let name = open.trim_start().trim_start_matches('<');
        // Not the switches (0 or 1) and percents that have the word in their name.
        let amount = (name.contains("Cost") || name.contains("Price")) && !["Calculate", "Percent", "Type", "Id"].iter().any(|word| name.contains(word));
        if amount && value.parse::<f64>().is_ok_and(|n| n > 1.) { planted += 1; format!("{open}>{AMOUNT}</{close}") } else { line.to_owned() }
    }).collect();
    assert!(planted > 5, "the file has amounts: {planted}");
    lines.join("\r\n") + "\r\n"
}

/// Every text in `value` that has `AMOUNT` in it, with files and projects inside it opened.
fn left(value: &Value, at: &str, found: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            if map.contains_key("bytes") && let Ok(source) = serde_json::from_value::<XerSource>(value.clone()) {
                assert_eq!(sam_domain::sha256(&source.bytes), source.sha256, "{at}");
                let text = String::from_utf8_lossy(&source.bytes).into_owned();
                if text.contains("31337") { found.push(format!("{at} (file)")); }
                if text.contains("SAMXML") { found.push(format!("{at} (the original XML)")); }
                return;
            }
            for (key, inner) in map { left(inner, &format!("{at}/{key}"), found); }
        }
        Value::Array(rows) => for (n, inner) in rows.iter().enumerate() { left(inner, &format!("{at}/{n}"), found); },
        Value::String(text) => match serde_json::from_str::<Value>(text) {
            Ok(inner) if inner.is_object() || inner.is_array() => left(&inner, &format!("{at} (text)"), found),
            _ => if text.contains("31337") { found.push(at.into()); },
        },
        Value::Number(number) => if number.to_string().contains("31337") { found.push(at.into()); },
        _ => {}
    }
}

fn nothing_is_left(name: &str, document: ProjectDocument) {
    let dir = std::env::temp_dir().join(format!("reader-view-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut store = Workspace::create(&dir.join("costs.db")).unwrap();
    let mut session = Session::new(document).unwrap();
    session.schedule().unwrap();
    session.save(&mut store).unwrap();
    let id = session.capture_baseline("Contract").unwrap();
    session.assign_baseline(BaselineSlot::Project, Some(&id)).unwrap();
    let state = session.state().clone();
    drop((session, store));
    std::fs::remove_dir_all(&dir).unwrap();
    let whole = serde_json::json!({"project": {"revision": 2, "state": state}});
    let mut found = Vec::new();
    left(&whole, "", &mut found);
    for part in ["(file)", "snapshot_json"] { assert!(found.iter().any(|at| at.contains(part)), "the amounts are in {part} to begin with: {found:?}"); }

    // Somebody who sees everything gets it as it is.
    let mut same = whole.clone();
    reader_view::finish(&mut same, &Visibility::full()).unwrap();
    assert_eq!(same, whole);

    let sees = Visibility { costs: false, ..Visibility::full() };
    let mut answer = whole.clone();
    redact_value(&mut answer, &sees);
    reader_view::finish(&mut answer, &sees).unwrap();
    found.clear();
    left(&answer, "", &mut found);
    assert!(found.is_empty(), "{found:#?}");

    // The project opens, with the dates it had, and so does its baseline under the name everybody else knows it by.
    let shown: ProjectState = serde_json::from_value(answer["project"]["state"].clone()).unwrap();
    let opened = Session::from_server_view(shown.clone(), 2).unwrap();
    // It opens where SAM checks a project it reads as well: the command line, an AI app, a copy saved to a file.
    let checked = Session::from_persisted_state(shown, 2).unwrap();
    assert!(checked.notices().is_empty() && checked.state().calculation.is_some(), "{:?}", checked.notices());
    assert!(!opened.dirty() && opened.notices().is_empty(), "{:?}", opened.notices());
    // The dates are the same, and what the assignments cost is not among them.
    let dates = |calculation: Option<CalculatedSchedule>| calculation.unwrap().activities.into_iter().map(|mut activity| { activity.values.remove(sam_domain::costs::RESULT_FIELD); activity }).collect::<Vec<_>>();
    assert!(opened.state().calculation.as_ref().unwrap().activities.iter().all(|activity| !activity.values.contains_key(sam_domain::costs::RESULT_FIELD)));
    assert_eq!(dates(opened.state().calculation.clone()), dates(state.calculation.clone()));
    assert_eq!(opened.state().baseline_assignments, state.baseline_assignments);
    let owner = &state.document.input.project.id;
    let (before, after) = (state.baselines[&id].read(&id, owner).unwrap(), opened.state().baselines[&id].read(&id, owner).unwrap());
    assert_eq!(dates(before.calculation), dates(after.calculation));
    assert_eq!(before.document.input.activities.len(), after.document.input.activities.len());
}

#[test]
fn a_project_from_an_xer_goes_out_without_its_costs() { nothing_is_left("xer", project_import::preview(xer().into_bytes(), TextEncoding::Utf8, ctx()).unwrap().document); }

#[test]
fn a_project_from_an_xml_goes_out_without_its_costs() { nothing_is_left("xml", xml_import::preview(xml().into_bytes(), ctx()).unwrap().document); }
