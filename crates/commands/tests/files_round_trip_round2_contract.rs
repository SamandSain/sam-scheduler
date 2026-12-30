//  - a project read from Microsoft Project XML or MPX writes its assignments when exported to Microsoft Project XML again;
//  - every public XER fixture in the repository round-trips through XML and Microsoft Project XML (the export reads back);
//  - bad Text1 / Text2 / Text3 in a SAM MPX and bad Units in MPX and Microsoft Project XML are named, not taken silently;
//  - an export into a folder that does not exist says so.
// Written for the end-of-build test pass; not run while building.
#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
#[allow(dead_code)]
mod integration { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/integration.rs")); }

use integration::*;
use sam_commands::xer_export::Mode;
use sam_exchange::msp_xml::{Format, MspVersion};
use sam_exchange::TextEncoding;
use std::path::{Path, PathBuf};

const COURSE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/course-mgcc");
const FILES: [&str; 3] = ["MGCC update 0 baseline.xer", "MGCC update 1.xer", "MGCC update 2.xer"];

fn course(name: &str) -> Vec<u8> {
    let path = PathBuf::from(COURSE).join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn imported(bytes: &[u8]) -> Bench {
    let mut bench = Bench::empty();
    let path = bench.fresh_path("import", "xer");
    std::fs::write(&path, bytes).unwrap();
    let ids = bench.import_xer(&path);
    bench.id = ids.first().cloned().expect("the file imported a project");
    bench
}

/// The check, then the save into a fresh workspace, as File > Import does; the project as a bench.
fn msp_bench(format: Format, bytes: Vec<u8>) -> Bench {
    let (_, mut session) = sam_commands::msp_exchange::import_check(format, bytes, context())
.unwrap_or_else(|e| panic!("SAM refused its own file: {e}"));
    let mut bench = Bench::empty();
    session.save(&mut bench.write()).unwrap_or_else(|e| panic!("the import save refused: {e}"));
    bench.id = session.document().input.project.id.clone();
    bench
}

/// A project read from Microsoft Project XML (or MPX) exports its assignments to Microsoft Project XML again: the report
/// said "4 assignments name a task or resource the file does not hold" and the file held none.
#[test]
fn a_project_read_from_microsoft_project_files_writes_its_assignments_again() {
    for name in FILES {
        let first = imported(&course(name));
        let xml = first.fresh_path("first", "xml");
        let mpx = first.fresh_path("first", "mpx");
        assert_eq!(first.open().export_msp(&xml).unwrap().assignments, 4, "{name}");
        assert_eq!(first.open().export_mpx(&mpx, false).unwrap().assignments, 4, "{name}");
        for (format, file) in [(Format::Xml, xml), (Format::Mpx, mpx)] {
            let again = msp_bench(format, std::fs::read(&file).unwrap());
            let out = again.fresh_path("again", "xml");
            let report = again.open().export_msp(&out).unwrap();
            assert_eq!(report.assignments, 4, "{name} {format:?}: the second Microsoft Project XML holds the assignments");
            assert_eq!(report.assignments_left_out, 0, "{name} {format:?}: {}", report.assignments_left_out_reason);
            let text = String::from_utf8_lossy(&std::fs::read(&out).unwrap()).into_owned();
            // The pause of a started activity nobody is assigned to stands in a row of nobody, as that program writes it.
            assert_eq!(text.matches("<Assignment>").count() - text.matches("<ResourceUID>-65535</ResourceUID>").count(), 4, "{name} {format:?}");
            if format == Format::Xml {
                let tasks = text.split_once("<Tasks>").unwrap().1.split_once("</Tasks>").unwrap().0;
                assert_eq!(tasks.matches("sam_resource_assignment_v1").count(), 4, "{name}: all four saved records survive a second export");
            }
            // And that file reads back with the assignments.
            let (preview, _) = sam_commands::msp_exchange::import_check(Format::Xml, std::fs::read(&out).unwrap(), context())
.unwrap_or_else(|e| panic!("{name} {format:?}: the second file does not read back: {e}"));
            assert_eq!(preview.report.assignments, 4, "{name} {format:?}");
        }
    }
}

fn collect(dir: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            collect(&path, found);
        } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("xer")) {
            found.push(path);
        }
    }
}

/// Every public XER fixture folder of the repository: the command tests', the exchange tests', the desktop's, the root
/// tests' and the end suite's.
fn public_fixtures() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    for folder in ["tests/fixtures", "../exchange/tests/fixtures", "../../tests/fixtures", "../../apps/desktop/tests/fixtures", "../../test-support/integration"] {
        collect(&root.join(folder), &mut files);
    }
    assert!(files.len() > 20, "the public fixtures were not found ({} files)", files.len());
    files
}

/// The calculated values a Schedule shows, by activity: the dates, and the float, as a comparison key.
fn calculated(session: &sam_commands::Session) -> std::collections::BTreeMap<String, Vec<String>> {
    let fields = ["early_start_date", "early_end_date", "late_start_date", "late_end_date", "total_float_hr_cnt"];
    session.state().displayed_calculation().expect("Schedule's results are shown").activities.iter()
.map(|r| (r.key.activity.clone(), fields.iter().map(|f| r.values.get(*f).cloned().unwrap_or_default()).collect()))
.collect()
}

/// The rows of one table of an XER as field maps.
fn table_rows(bytes: Vec<u8>, table: &str) -> Vec<std::collections::BTreeMap<String, String>> {
    let Ok(xer) = sam_exchange::XerDocument::parse(bytes, TextEncoding::Windows1252) else { return Vec::new() };
    xer.table(table)
.map(|t| t.rows.iter().map(|row| t.fields.iter().cloned().zip(row.iter().cloned()).collect()).collect())
.unwrap_or_default()
}

/// Whether the calculated XER export rewrites a duration the reference rewrites too (the decided duration classes): the
/// completed Level of Effort the Schedule finished, or the original duration of an activity that is neither a Level of Effort
/// nor a WBS Summary (it derives its own). (The Remaining Duration of an unfinished activity is no longer a class: Schedule carries the
/// reference's own, an In Progress Fixed Units or Fixed Units/Time activity's remaining units over its rate after the curve spread them,
/// back from the export calculates from the new duration and its dates differ from the first Schedule's; the XML carries what the
/// calculated XER carries, which the other half of this test checks.
fn rewrites_durations(_session: &sam_commands::Session, original: &[u8], calculated_xer: &[u8]) -> bool {
    let hours = |row: &std::collections::BTreeMap<String, String>, field: &str| row.get(field).and_then(|v| v.trim().parse::<f64>().ok());
    let first: std::collections::BTreeMap<String, std::collections::BTreeMap<String, String>> =
        table_rows(original.to_vec(), "TASK").into_iter().map(|r| (r.get("task_code").cloned().unwrap_or_default(), r)).collect();
    for row in table_rows(calculated_xer.to_vec(), "TASK") {
        let code = row.get("task_code").cloned().unwrap_or_default();
        if row.get("status_code").is_some_and(|s| s == "TK_Complete") {
            // A Level of Effort this Schedule completes keeps the early dates of its span (the reference's own result, calcfix2
            // loe_finished_by_successors A1130), and has none once the file that holds it complete is calculated (8 of 8 reference
            // exports of a completed one): the same schedule reads differently by that one rule.
            if row.get("task_type").is_some_and(|t| t == "TT_LOE") && first.get(&code).is_some_and(|r| r.get("status_code").is_some_and(|s| s != "TK_Complete")) {
                return true;
            }
            continue;
        }
        let kind = row.get("task_type").map(String::as_str).unwrap_or_default();
        if !matches!(kind, "TT_LOE" | "TT_WBS")
            && let (Some(now), Some(was)) = (hours(&row, "target_drtn_hr_cnt"), first.get(&code).and_then(|r| hours(r, "target_drtn_hr_cnt")))
            && (now - was).abs() > 1.0 / 120.0
        {
            return true;
        }
    }
    // A resource curve spreads an In Progress assignment's units at Schedule, from the elapsed share of the duration; a file that
    // already holds the spread units (the reference's own results) is spread again from the new remaining duration when it is
    // read back and scheduled, so its dates move (updprog rsn-dt compat-sched A1030, 71.3 h kept, 29.7 units then 2.8).
    let spread: std::collections::BTreeMap<String, f64> = table_rows(original.to_vec(), "TASKRSRC").into_iter()
.filter_map(|r| Some((r.get("taskrsrc_id")?.clone(), hours(&r, "act_reg_qty")?))).collect();
    table_rows(calculated_xer.to_vec(), "TASKRSRC").iter().any(|r| {
        let (Some(id), Some(now)) = (r.get("taskrsrc_id"), hours(r, "act_reg_qty")) else { return false };
        r.get("act_end_date").is_none_or(String::is_empty) && spread.get(id).is_some_and(|was| (now - was).abs() > 1e-6)
    })
}

/// A fixture that imports and schedules keeps its calculated dates through SAM's own XML: Schedule, export, read the XML
/// calendar came back as Monday to Friday 08:00 to 16:00 and lost its exceptions; 62 files calculated other dates). A file that
/// reads back must also schedule (F5).
#[test]
fn every_public_fixture_keeps_its_calculated_dates_through_compat_xml() {
    let files = public_fixtures();
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let dir = test_temp::TempDir::new();
    let (mut compared, mut failures, mut both_flags) = (0usize, Vec::<String>::new(), 0usize);
    let (mut drifted, mut rewritten) = (Vec::<String>::new(), 0usize);
    for (n, file) in files.iter().enumerate() {
        let shown = file.strip_prefix(root).unwrap_or(file).display().to_string();
        let Ok(preview) = sam_commands::preview_xer(file, TextEncoding::Windows1252, context()) else { continue };
        let Ok(mut session) = sam_commands::Session::new(preview.document) else { continue };
        // A file that does not schedule in SAM has no dates to keep.
        if session.schedule().is_err() || session.state().displayed_calculation().is_none() {
            continue;
        }
        // The reference is the same project through SAM's calculated XER export (calculated export rewrites the durations of
        // Resource Dependent, Level of Effort, WBS Summary and Task Dependent activities with an Expected Finish; that is the
        // reference behaviour, so the XML must give what the XER gives, not the file's own first dates).
        let xer_path = dir.path().join(format!("calculated-{n}.xer"));
        let original = calculated(&session);
        let Ok(approval) = session.preview_xer_export(&xer_path, EXPORT_DATE, CURRENCY, None, Mode::Calculated) else { continue };
        if session.commit_xer_export(&xer_path, EXPORT_DATE, CURRENCY, None, Mode::Calculated, &approval.approval_sha256).is_err() {
            continue;
        }
        let Ok(again) = sam_commands::preview_xer(&xer_path, TextEncoding::Windows1252, context()) else { continue };
        let Ok(mut again) = sam_commands::Session::new(again.document) else { continue };
        if again.schedule().is_err() || again.state().displayed_calculation().is_none() {
            continue;
        }
        let before = calculated(&again);
        let Ok(export) = session.export_xml_bytes() else { continue };
        if export.bytes.len() * 4 / 3 > sam_exchange::xml_import::MAX_XML_SOURCE_BYTES / 2 {
            continue;
        }
        let path = dir.path().join(format!("calculated-{n}.xml"));
        std::fs::write(&path, &export.bytes).unwrap();
        let previews = match sam_commands::xml_exchange::import_packet_check(&path, context()) {
            Ok(previews) => previews,
            Err(e) => {
                failures.push(format!("{shown}: SAM's own XML does not read back: {e}"));
                continue;
            }
        };
        let [read] = previews.as_slice() else { continue };
        let mut back = match sam_commands::Session::new(read.document.clone()) {
            Ok(back) => back,
            Err(e) => {
                failures.push(format!("{shown}: the XML read back is no project: {e}"));
                continue;
            }
        };
        if let Err(e) = back.schedule() {
            failures.push(format!("{shown}: the XML read back does not schedule: {e}"));
            continue;
        }
        // The two deliberate differences. First: a file with both out-of-sequence flags set reads back as Retained Logic alone, because
        // the XML names one mode, as the reference's own XML does (decided 19 Dec 2026: SAM writes no element of its own into this
        // format). Its dates may differ; every other file must keep them.
        if session.document().settings.progress_override_flag {
            assert!(!back.document().settings.progress_override_flag, "{shown}: the XML holds one mode");
            both_flags += 1;
            continue;
        }
        // Second: a Total Float option this XML has no value for (FT_Start, FT_Total) reads back as Finish Float, which places the
        // Total Float of an As Late As Possible Resource Dependent activity differently (0.4.8). The export says so.
        if session.document().settings.float_type_code.is_some() && export.report.not_written.iter().any(|n| n.contains("Total Float option")) {
            assert!(back.document().settings.float_type_code.is_none(), "{shown}: the XML holds no such option");
            continue;
        }
        let after = calculated(&back);
        compared += 1;
        let differing: Vec<String> = before.iter()
.filter(|(id, values)| after.get(*id) != Some(*values))
.map(|(id, values)| format!("{id} {values:?} -> {:?}", after.get(id)))
.collect();
        // And against the schedule as the file first gave it: what Schedule showed before the export must
        // be what Schedule shows after the XML is read back.
        let mut from_original: Vec<String> = original.iter()
.filter(|(id, values)| after.get(*id) != Some(*values))
.map(|(id, values)| format!("{id} {values:?} -> {:?}", after.get(id)))
.collect();
        // A file whose dates move because the calculated export rewrites a duration, as the reference does, is the decided class.
        if !from_original.is_empty()
            && rewrites_durations(&session, &std::fs::read(file).unwrap_or_default(), &std::fs::read(&xer_path).unwrap_or_default())
        {
            rewritten += 1;
            from_original.clear();
        }
        if !from_original.is_empty() {
            drifted.push(format!("{shown}: {} activities, for example {}", from_original.len(), from_original[0]));
        }
        if !differing.is_empty() || before.len() != after.len() {
            failures.push(format!("{shown}: {} of {} activities calculate other dates after the XML round trip, for example {}",
                differing.len(), before.len(), differing.first().cloned().unwrap_or_default()));
        }
    }
    assert!(failures.is_empty(), "{} of {compared} compared fixtures:\n{}", failures.len(), failures.join("\n"));
    assert!(drifted.is_empty(), "{} of {compared} compared fixtures calculate other dates after the XML than Schedule showed first:\n{}", drifted.len(), drifted.join("\n"));
    assert!(rewritten <= 40, "{rewritten} fixtures have a duration the calculated export rewrites; only the decided classes are expected to");
    assert!(compared > 100, "too few fixtures were compared: {compared}");
    assert!(both_flags <= 5, "{both_flags} fixtures have both out-of-sequence flags; only the few calcfix ones are expected to");
}

#[test]
fn a_calculated_assignment_with_more_remaining_than_planned_work_schedules_after_import() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fuzzfix1/fz-s1547402.xer");
    let preview = sam_commands::preview_xer(&path, TextEncoding::Windows1252, context()).unwrap();
    let mut session = sam_commands::Session::new(preview.document).unwrap();
    session.schedule().unwrap();
    let (xml, _) = session.export_msp_version_bytes(MspVersion::Xml2010).unwrap();
    let text = std::str::from_utf8(&xml).unwrap();
    let (_, declarations) = text.split_once("<ExtendedAttributes>").unwrap();
    let (declarations, body) = declarations.split_once("</ExtendedAttributes>").unwrap();
    let declarations = declarations.lines().map(str::trim).collect::<String>();
    let fields = [
        ("188743731", "Text1", "Activity ID"),
        ("188743734", "Text2", "SAM Types"),
        ("188743737", "Text3", "SAM Settings"),
        ("188743740", "Text4", "SAM Assignment"),
    ];
    for (id, name, alias) in fields {
        let declaration = format!("<FieldID>{id}</FieldID><FieldName>{name}</FieldName><Alias>{alias}</Alias>");
        assert!(declarations.contains(&declaration), "{name}");
        assert!(body.contains(&format!("<FieldID>{id}</FieldID>")), "{name}");
    }
    assert!(!body.split_once("<Assignments>").unwrap().1.contains("<ExtendedAttribute>"));
    let (_, mut back) = sam_commands::msp_exchange::import_check(Format::Xml, xml, context()).unwrap();
    let activity = back.document().input.activities.iter().find(|a| a.id == "A1030").unwrap();
    let row = sam_domain::assignments::ResourceAssignment::read(&activity.resources[0]).unwrap();
    assert_eq!(row.planned_units_hours, "4");
    assert_eq!(row.remaining_units_hours, "13.5");
    sam_engine::validate_fixed_duration_assignment(activity, &row).unwrap();
    let projected = sam_commands::resource_copy::schedule_projection(back.document()).unwrap();
    assert_eq!(projected.directory.len(), back.document().resource_directory.len());
    assert!(!projected.directory.is_empty());
    let scheduled = projected.input.activities.iter().find(|a| a.id == "A1030").unwrap();
    assert_eq!(scheduled.resources, activity.resources);
    back.schedule().unwrap();
}

#[test]
fn inherited_holidays_and_short_days_survive_xml_as_dated_exceptions() {
    for (file, activity, late_start, float) in [
        ("fz-s2419053.xer", "A1000", "2027-05-19 18:30", "-20"),
        ("fz-s5760197.xer", "1", "2027-06-11 16:30", "-76.5"),
    ] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fuzzfix1").join(file);
        let preview = sam_commands::preview_xer(&path, TextEncoding::Windows1252, context()).unwrap();
        let mut session = sam_commands::Session::new(preview.document).unwrap();
        session.schedule().unwrap();
        let (xml, _) = session.export_msp_version_bytes(MspVersion::Xml2010).unwrap();
        let (_, mut back) = sam_commands::msp_exchange::import_check(Format::Xml, xml, context()).unwrap();
        back.schedule().unwrap();
        let values = calculated(&back);
        assert_eq!(values[activity][2], late_start, "{file}");
        assert_eq!(values[activity][4], float, "{file}");
    }
}

/// Only exact classes with a demonstrated format limit and its reason belong here. No such date or float
/// difference has been established. A lost link or assignment cannot excuse unrelated tasks of the same type.
const MSP_CANNOT_CARRY: [(&str, &str); 0] = [];

/// What the calculated XER holds about each activity, for naming the class of a difference.
fn msp_class_of(row: Option<&std::collections::BTreeMap<String, String>>, field: &str) -> String {
    let get = |k: &str| row.and_then(|r| r.get(k)).cloned().unwrap_or_default();
    format!("{}/{}/{}/first differing {field}", get("task_type"), get("status_code"), get("cstr_type"))
}

/// Round 6, R-E: every public fixture that schedules keeps its calculated dates and float through SAM's Microsoft Project
/// XML: Schedule, export, read the file back as File > Import does, Schedule again, and each activity has the same dates and
/// float as the calculated XER of the same schedule gives. The differences are grouped by class (activity type, status,
/// constraint, and the field that differs first) and each class is either fixed or named in MSP_CANNOT_CARRY with its reason.
#[test]
fn every_public_fixture_keeps_its_calculated_dates_through_microsoft_project_xml() {
    let files = public_fixtures();
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let dir = test_temp::TempDir::new();
    let fields = ["early_start_date", "early_end_date", "late_start_date", "late_end_date", "total_float_hr_cnt"];
    let mut compared = 0usize;
    let mut failures = Vec::<String>::new();
    let mut classes: std::collections::BTreeMap<String, (usize, String)> = std::collections::BTreeMap::new();
    let mut files_with: std::collections::BTreeMap<String, std::collections::BTreeSet<String>> = std::collections::BTreeMap::new();
    for (n, file) in files.iter().enumerate() {
        let shown = file.strip_prefix(root).unwrap_or(file).display().to_string();
        let Ok(preview) = sam_commands::preview_xer(file, TextEncoding::Windows1252, context()) else { continue };
        let Ok(mut session) = sam_commands::Session::new(preview.document) else { continue };
        if session.schedule().is_err() || session.state().displayed_calculation().is_none() {
            continue;
        }
        let xer_path = dir.path().join(format!("msp-calculated-{n}.xer"));
        let Ok(approval) = session.preview_xer_export(&xer_path, EXPORT_DATE, CURRENCY, None, Mode::Calculated) else { continue };
        if session.commit_xer_export(&xer_path, EXPORT_DATE, CURRENCY, None, Mode::Calculated, &approval.approval_sha256).is_err() {
            continue;
        }
        let Ok(again) = sam_commands::preview_xer(&xer_path, TextEncoding::Windows1252, context()) else { continue };
        let Ok(mut again) = sam_commands::Session::new(again.document) else { continue };
        if again.schedule().is_err() || again.state().displayed_calculation().is_none() {
            continue;
        }
        let before = calculated(&again);
        let Ok((bytes, _)) = session.export_msp_version_bytes(MspVersion::Xml2010) else { continue };
        let read = match sam_commands::msp_exchange::import_check(Format::Xml, bytes, context()) {
            Ok((_, read)) => read,
            Err(e) => {
                failures.push(format!("{shown}: SAM's own Microsoft Project XML does not read back: {e}"));
                continue;
            }
        };
        let mut back = read;
        if let Err(e) = back.schedule() {
            failures.push(format!("{shown}: the Microsoft Project XML read back does not schedule: {e}"));
            continue;
        }
        // SAM Settings carries both progress flags independently.
        let after = calculated(&back);
        compared += 1;
        let rows: std::collections::BTreeMap<String, std::collections::BTreeMap<String, String>> =
            table_rows(std::fs::read(&xer_path).unwrap_or_default(), "TASK").into_iter().map(|r| (r.get("task_code").cloned().unwrap_or_default(), r)).collect();
        if before.len() != after.len() {
            failures.push(format!("{shown}: {} activities calculate, {} after the Microsoft Project XML", before.len(), after.len()));
        }
        for (id, values) in &before {
            let Some(now) = after.get(id) else {
                failures.push(format!("{shown}: activity {id} is missing after import"));
                continue;
            };
            if now == values {
                continue;
            }
            let at = fields.iter().zip(values.iter().zip(now.iter())).find(|(_, (a, b))| a != b).map(|(f, _)| *f).unwrap_or("");
            let class = msp_class_of(rows.get(id), at);
            let entry = classes.entry(class.clone()).or_insert((0, format!("{shown} {id} {values:?} -> {now:?}")));
            entry.0 += 1;
            files_with.entry(class).or_default().insert(shown.clone());
        }
    }
    let mut unexplained = Vec::<String>::new();
    for (class, (count, example)) in &classes {
        if MSP_CANNOT_CARRY.iter().any(|(named, reason)| *named == class.as_str() && !reason.trim().is_empty()) {
            continue;
        }
        unexplained.push(format!("{class}: {count} activities in {} files, for example {example}", files_with[class].len()));
    }
    assert!(failures.is_empty() && unexplained.is_empty(),
        "{} failures and {} classes of difference after the Microsoft Project XML round trip ({compared} fixtures compared):\n{}\n{}",
        failures.len(), unexplained.len(), failures.join("\n"), unexplained.join("\n"));
    assert!(compared > 100, "too few fixtures were compared: {compared}");
}

/// The same for SAM's own.mpp files, which hold what the XML holds: every public fixture comes back from one with the dates its XML
/// gives, and none makes the writer or the reader fail.
#[test]
fn every_public_fixture_keeps_its_dates_through_an_mpp() {
    let files = public_fixtures();
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let next = std::sync::atomic::AtomicUsize::new(0);
    let (compared, faults) = (std::sync::atomic::AtomicUsize::new(0), std::sync::Mutex::new(Vec::<String>::new()));
    let one = |file: &Path| -> Option<Result<(), String>> {
        let mut session = sam_commands::Session::new(sam_commands::preview_xer(file, TextEncoding::Windows1252, context()).ok()?.document).ok()?;
        session.schedule().ok()?;
        session.state().displayed_calculation()?;
        let (xml, _) = session.export_msp_version_bytes(MspVersion::Xml2010).ok()?;
        let read = |format, bytes| -> Result<_, String> {
            let (_, mut back) = sam_commands::msp_exchange::import_check(format, bytes, context())?;
            back.schedule()?;
            Ok(calculated(&back))
        };
        let from_xml = read(Format::Xml, xml).ok()?;
        Some((|| {
            let (mpp, _) = session.export_mpp_bytes()?;
            if mpp != session.export_mpp_bytes()?.0 { return Err("two exports of the same project differ".into()) }
            let from_mpp = read(Format::Mpp, mpp)?;
            let other: Vec<_> = from_xml.iter().filter(|(id, d)| from_mpp.get(*id) != Some(d)).map(|(id, d)| format!("{id} {d:?} is {:?}", from_mpp.get(id))).collect();
            if other.is_empty() && from_xml.len() == from_mpp.len() { Ok(()) } else { Err(format!("{} of {} differ, for example {}", other.len(), from_xml.len(), other.first().cloned().unwrap_or_default())) }
        })())
    };
    std::thread::scope(|s| for _ in 0..std::thread::available_parallelism().map_or(4, usize::from) {
        s.spawn(|| while let Some(file) = files.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
            let Some(found) = one(file) else { continue };
            compared.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if let Err(e) = found { faults.lock().unwrap().push(format!("{}: {e}", file.strip_prefix(root).unwrap_or(file).display())); }
        });
    });
    let (compared, faults) = (compared.into_inner(), faults.into_inner().unwrap());
    assert!(faults.is_empty(), "{} of {compared} fixtures:\n{}", faults.len(), faults.join("\n"));
    assert!(compared > 100, "too few fixtures were compared: {compared}");
}

/// A project planned backwards from its finish goes back into its file as it came, and with SAM's changes as one planned forwards.
#[test]
fn a_project_planned_from_its_finish_goes_out_planned_forwards_once_it_is_changed() {
    let (xml, _) = imported(&course("MGCC update 0 baseline.xer")).open().export_msp_version_bytes(MspVersion::Xml2010).unwrap();
    // The same project as Microsoft Project would hold it: nothing of SAM's own in it, and planned from its finish.
    let text = String::from_utf8(xml).unwrap().replace("<ScheduleFromStart>1<", "<ScheduleFromStart>0<").replace("SAM Types", "Kinds").replace("SAM Settings", "Rules").replace("SAM Assignment", "Rows");
    let read = |bytes: &[u8]| { let (_, mut back) = sam_commands::msp_exchange::import_check(Format::Xml, bytes.to_vec(), context()).unwrap(); back.schedule().unwrap(); back };
    let mut back = read(text.as_bytes());
    let same = String::from_utf8(back.export_msp_version_bytes(MspVersion::Xml2010).unwrap().0).unwrap();
    assert!(same.contains("<ScheduleFromStart>0<") && same.contains("<Alias>Kinds"), "nothing changed, so it is the file as it came");
    let link = back.document().input.relationships.iter().find(|r| r.relationship_type == "FS").unwrap().clone();
    let later = sam_domain::schedule::SignedHours::from_minutes(1_920);
    back.execute(sam_commands::Command::SetRelationshipPrecise { predecessor: link.predecessor, successor: link.successor, relationship_type: link.relationship_type, lag_hours: later }).unwrap();
    back.schedule().unwrap();
    let out = back.export_msp_version_bytes(MspVersion::Xml2010).unwrap().0;
    assert!(String::from_utf8_lossy(&out).contains("<ScheduleFromStart>1<"));
    assert_eq!(calculated(&read(&out)), calculated(&back));
}

/// Start to start and finish to finish between the same two activities: Microsoft Project holds one of them, SAM's own files bring back both,
/// also after work on the project in SAM.
#[test]
fn two_links_between_the_same_two_activities_come_back_from_sams_files() {
    let text = String::from_utf8_lossy(&course("MGCC update 1.xer")).into_owned();
    let last = "%R\t10021\t10004\t10018\t";
    let at = text.find(last).expect("the sample's last link");
    let more = ["20001\t10014\t10011\t1000\t1000\tPR_FF\t24", "20002\t10016\t10015\t1000\t1000\tPR_FF\t90.5", "20003\t10007\t10006\t1000\t1000\tPR_SS\t100"].map(|r| format!("%R\t{r}\t\t\t\t\r\n")).concat();
    let text = format!("{}{more}{}", &text[..at], &text[at..]);
    let dir = test_temp::TempDir::new();
    let file = dir.path().join("two links.xer");
    std::fs::write(&file, &text).unwrap();
    let mut first = sam_commands::Session::new(sam_commands::preview_xer(&file, TextEncoding::Windows1252, context()).unwrap().document).unwrap();
    first.schedule().unwrap();
    let links = |s: &sam_commands::Session| {
        let mut all: Vec<String> = s.document().input.relationships.iter().map(|r| format!("{} {} {} {}", r.predecessor, r.successor, r.relationship_type, r.lag_hours)).collect();
        all.sort();
        all
    };
    assert_eq!(links(&first).len(), 24);
    let read = |format, bytes| { let (_, mut back) = sam_commands::msp_exchange::import_check(format, bytes, context()).unwrap(); back.schedule().unwrap(); back };
    let (xml, report) = first.export_msp_version_bytes(MspVersion::Xml2010).unwrap();
    assert!(report.remarks.iter().any(|r| r.starts_with("3 links were left out")), "{:?}", report.remarks);
    for (format, bytes) in [(Format::Xml, xml), (Format::Mpp, first.export_mpp_bytes().unwrap().0)] {
        let mut back = read(format, bytes);
        assert_eq!((links(&back), calculated(&back)), (links(&first), calculated(&first)), "{format:?}");
        // An XER of it has both links too.
        let xer = dir.path().join(format!("{format:?}.xer"));
        let approval = back.preview_xer_export(&xer, EXPORT_DATE, CURRENCY, None, Mode::Calculated).unwrap();
        back.commit_xer_export(&xer, EXPORT_DATE, CURRENCY, None, Mode::Calculated, &approval.approval_sha256).unwrap();
        assert_eq!(table_rows(std::fs::read(&xer).unwrap(), "TASKPRED").len(), 24, "{format:?}: the XER");
        // One activity less, and the file is written again: what is left keeps both of its links.
        let gone = back.document().input.relationships.iter().find(|r| r.relationship_type == "FF" && r.lag_hours.minutes() == 5_430).unwrap().successor.clone();
        back.execute(sam_commands::Command::DeleteActivity { id: gone }).unwrap();
        back.schedule().unwrap();
        for (format, bytes) in [(Format::Xml, back.export_msp_version_bytes(MspVersion::Xml2010).unwrap().0), (Format::Mpp, back.export_mpp_bytes().unwrap().0)] {
            let again = read(format, bytes);
            assert_eq!((links(&again), calculated(&again)), (links(&back), calculated(&back)), "{format:?} written again");
        }
    }
}

/// Every public XER fixture of the repository (the command tests', the desktop's and the end suite's): what SAM writes as the standard behaviour
/// XML and as Microsoft Project XML, SAM reads back. A fixture an export legitimately refuses (a format that cannot carry it)
/// project that names no currency or calendar, 24-hour shifts, multiple float path settings).
#[test]
fn every_public_fixture_round_trips_through_compat_xml_and_microsoft_project_xml() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let files = public_fixtures();
    let dir = test_temp::TempDir::new();
    let (mut xml_read, mut msp_read, mut too_large, mut failures) = (0usize, 0usize, 0usize, Vec::<String>::new());
    for (n, file) in files.iter().enumerate() {
        let shown = file.strip_prefix(root).unwrap_or(file).display().to_string();
        // A fixture SAM refuses to import (some fixtures exist to be refused) is no round trip.
        let Ok(preview) = sam_commands::preview_xer(file, TextEncoding::Windows1252, context()) else { continue };
        let Ok(session) = sam_commands::Session::new(preview.document) else { continue };
        if let Ok(export) = session.export_xml_bytes() {
            let path = dir.path().join(format!("fixture-{n}.xml"));
            std::fs::write(&path, &export.bytes).unwrap();
            match sam_commands::xml_exchange::import_check(&path, context()) {
                Ok(_) => xml_read += 1,
                // A file over the retained-source slot (256 MiB) is written (it is valid XML for other programs) and SAM
                // says plainly it cannot keep it beside an editable project (xml_import_contract pins that limit); that is the one
                // deliberate exclusion, and only for a file really over the limit.
                Err(e) if e.contains("too large to keep beside an editable project")
                    && export.bytes.len() * 4 / 3 > sam_exchange::xml_import::MAX_XML_SOURCE_BYTES / 2 => too_large += 1,
                Err(e) => failures.push(format!("{shown}: SAM's own XML does not read back: {e}")),
            }
        }
        if let Ok((bytes, _)) = session.export_msp_version_bytes(MspVersion::Xml2010) {
            match sam_commands::msp_exchange::import_check(Format::Xml, bytes, context()) {
                Ok(_) => msp_read += 1,
                Err(e) => failures.push(format!("{shown}: SAM's own Microsoft Project XML does not read back: {e}")),
            }
        }
    }
    assert!(failures.is_empty(), "{} of {} fixtures:\n{}", failures.len(), files.len(), failures.join("\n"));
    assert!(xml_read > 10 && msp_read > 10, "too few round trips ran: {xml_read} XML, {msp_read} Microsoft Project XML");
    assert!(too_large <= 3, "{too_large} fixtures are over the retained-source limit; only the largest public fixtures are expected to be");
}

/// An MPX with SAM's own header names what is wrong with Text1, Text2 and Text3 and a Units that is no percentage.
#[test]
fn bad_sam_text_fields_and_units_in_mpx_and_microsoft_project_xml_are_named() {
    let first = imported(&course("MGCC update 0 baseline.xer"));
    let mpx_file = first.fresh_path("sam", "mpx");
    first.open().export_mpx(&mpx_file, false).unwrap();
    let mpx = String::from_utf8(std::fs::read(&mpx_file).unwrap()).unwrap();
    // The last three fields of a task row (record 70 here) are SAM's Text1 (Activity ID), Text2 (calendar) and Text3 (types).
    let rewrite = |change: &dyn Fn(&mut Vec<String>)| -> Vec<u8> {
        let lines: Vec<String> = mpx.lines().map(|line| {
            if !line.starts_with("70,") {
                return line.to_owned();
            }
            let mut tail: Vec<String> = line.rsplitn(4, ',').map(str::to_owned).collect();
            tail.reverse();
            if tail.len() < 4 || tail[1].is_empty() {
                return line.to_owned();
            }
            let mut fields = tail[1..].to_vec();
            change(&mut fields);
            format!("{},{}", tail[0], fields.join(","))
        }).collect();
        (lines.join("\r\n") + "\r\n").into_bytes()
    };
    // Text1 that is no ID (the same text on every task): refused with the cause, not "empty or repeated".
    let same = rewrite(&|f| f[0] = "Hello world".into());
    let refused = sam_commands::msp_exchange::import_check(Format::Mpx, same, context()).err().expect("a repeated Text1 is refused");
    assert!(refused.contains("already used") && refused.contains("Text1") && !refused.contains("empty or repeated"), "{refused}");
    // Text2 that names no calendar and Text3 with a word SAM does not know: read, with a note naming the activity.
    let odd = rewrite(&|f| {
        f[1] = "No such calendar".into();
        f[2] = f[2].replacen("TT_", "TZ_", 1);
    });
    let (preview, _) = sam_commands::msp_exchange::import_check(Format::Mpx, odd, context()).expect("odd text is read with notes");
    let notes = preview.report.notes.join("\n");
    assert!(notes.contains("No such calendar") && notes.contains("is no calendar of the file"), "{notes}");
    assert!(notes.contains("TZ_") && notes.contains("does not know"), "{notes}");

    // Units that are no number, zero or far too large in Microsoft Project XML: read, with a note naming the activity.
    let xml_file = first.fresh_path("sam", "xml");
    first.open().export_msp(&xml_file).unwrap();
    let xml = String::from_utf8(std::fs::read(&xml_file).unwrap()).unwrap();
    for bad in ["abc", "0", "1000", "-1"] {
        let mut changed = String::new();
        let mut rest = xml.as_str();
        while let Some(at) = rest.find("<Units>") {
            let end = rest[at..].find("</Units>").expect("an unclosed Units element") + at;
            changed.push_str(&rest[..at]);
            changed.push_str(&format!("<Units>{bad}</Units>"));
            rest = &rest[end + "</Units>".len()..];
        }
        changed.push_str(rest);
        match sam_commands::msp_exchange::import_check(Format::Xml, changed.into_bytes(), context()) {
            Ok((preview, _)) => {
                let notes = preview.report.notes.join("\n");
                assert!(notes.contains("Units") && notes.contains("not usable") && notes.contains("Activity "), "Units {bad}: {notes}");
            }
            // A value the reader refuses outright (a negative number) is also named.
            Err(e) => assert!(e.contains("Units"), "Units {bad}: {e}"),
        }
    }
}

/// An XER export into a folder that does not exist says the folder does not exist, not "Choose a new filename", and
/// the Preview already says so, as the save would.
#[test]
fn an_export_into_a_missing_folder_names_the_folder() {
    let bench = imported(&course("MGCC update 0 baseline.xer"));
    let session = bench.open();
    let path = bench.dir.path().join("no-such-folder").join("out.xer");
    let obs = bench.read().obs().unwrap();
    let refused = session.preview_xer_export(&path, EXPORT_DATE, CURRENCY, Some(&obs), Mode::Inputs).unwrap_err();
    assert!(refused.contains("does not exist") && refused.contains("no-such-folder") && !refused.contains("Choose a new filename"), "{refused}");
    assert!(!path.exists());
}
