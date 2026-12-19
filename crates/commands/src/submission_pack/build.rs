//! The Submission Pack's setup, plan and build. Everything is made in memory first (the project is only read), the names
//! are checked against the folder, and only then are the files written, each one new (a file that exists refuses the
//! whole build, named, before anything is written). The pack is then recorded as the submission the next one compares
//! against.
use super::changes::{self, Compared};
use super::narrative::{self, ComparedFacts, Facts, HealthFacts, MilestoneFact};
use super::record::{self, Record, RecordedFile};
use super::settings::{self, PackSettings, file_safe};
use super::{BuildRequest, Built, FileEntry, Notes, Setup, SubmissionLine, Warning};
use crate::report_page::{self, Paper};
use crate::schedule_health::{self, report::{Contents, ExportFormat, Report as Health, State, date_text}};
use crate::schedule_reports::{self, Options, Report, ReportKind};
use crate::shared_records::RecordStore;
use crate::xer_export::Mode;
use crate::{Result, Session};
use sam_domain::sha256;
use sam_storage::Workspace;
use std::path::{Path, PathBuf};

/// What a file of the pack is made from.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Kind {
    Xer,
    Health,
    ChangesPdf,
    ChangesXlsx,
    Layout(usize),
    Reports,
    Narrative,
    WindowAnalysis,
}

struct Planned {
    name: String,
    kind: Kind,
}

fn now_text() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M").to_string()
}

fn iso_day(text: &str) -> String {
    text.get(..10).unwrap_or(text).to_owned()
}

/// "1.9 MB", "420 KB", "88 KB", "312 bytes".
pub fn size_text(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{} KB", (bytes as f64 / 1024.0).round() as u64)
    } else {
        format!("{bytes} bytes")
    }
}

fn open_store(workspace: &Path) -> Option<Workspace> {
    Workspace::open_read_only(workspace).ok()
}

/// The project's Check Schedule settings: the workspace's saved ones, else the project's, else the defaults (the same
/// choice Schedule Health's window makes).
fn health_report(session: &Session, records: &RecordStore, store: Option<&Workspace>) -> Result<Health> {
    let project = session.document().input.project.id.clone();
    let fallback = session.state().check_schedule.clone().unwrap_or_default();
    let saved = match store {
        Some(store) => store.check_schedule_settings(&project)?.map(|(s, _)| s),
        None => None,
    };
    schedule_health::run_with(session, &saved.unwrap_or(fallback), Some(records))
}

/// "9 of 14 pass; 5 fail, with how each is fixed and the items marked deliberate".
fn health_note(h: &Health) -> String {
    let s = &h.summary;
    let total = h.checks.len();
    let mut text = format!("{} of {total} pass", s.pass);
    if s.fail > 0 {
        text.push_str(&format!("; {} fail, with how each is fixed and the items marked deliberate", s.fail));
    } else {
        text.push_str(", with the review items and the items marked deliberate");
    }
    if s.not_counted > 0 {
        text.push_str(&format!("; {} not counted", s.not_counted));
    }
    text
}

fn short_of(name: &str) -> String {
    changes::short(name)
}

/// The next pack's number: one more than the highest recorded, keeping the letters of the newest ("UP").
fn next_name(records: &[Record], data_date: &str) -> String {
    let split = |n: &str| -> Option<(String, u32)> {
        let s = short_of(n);
        let letters: String = s.chars().take_while(|c| c.is_alphabetic()).collect();
        let digits: String = s.chars().skip(letters.chars().count()).take_while(char::is_ascii_digit).collect();
        digits.parse().ok().map(|d| (letters, d))
    };
    let newest_letters = records.iter().find_map(|r| split(&r.name)).map(|(l, _)| l).unwrap_or_else(|| "UP".to_owned());
    let next = records.iter().filter_map(|r| split(&r.name)).map(|(_, d)| d).max().map_or(1, |d| d + 1);
    let month = chrono::NaiveDate::parse_from_str(&iso_day(data_date), "%Y-%m-%d").map(|d| d.format("%B %Y").to_string()).unwrap_or_default();
    if month.is_empty() { format!("{newest_letters}{next:02}") } else { format!("{newest_letters}{next:02}, {month}") }
}

/// The recorded submission a request names (its short name or its full name), the newest when several match.
fn find_record<'a>(records: &'a [Record], wanted: &str) -> Option<&'a Record> {
    records.iter().find(|r| r.name.eq_ignore_ascii_case(wanted) || short_of(&r.name).eq_ignore_ascii_case(wanted))
}

fn folder_of(workspace: &Path) -> PathBuf {
    workspace.parent().map(Path::to_path_buf).unwrap_or_default()
}

/// Everything the window shows before a build.
pub fn setup(session: &Session, workspace: &Path) -> Result<Setup> {
    setup_with(session, workspace, &RecordStore::local(workspace))
}

/// `setup` for a project whose records are in `records` (a shared project's are the team's, on the server).
pub fn setup_with(session: &Session, workspace: &Path, records_store: &RecordStore) -> Result<Setup> {
    let doc = session.document();
    let project_id = doc.input.project.id.clone();
    let data_date = iso_day(&doc.input.project.data_date);
    let records = record::list_in(records_store, &project_id)?;
    let saved = std::fs::metadata(workspace).and_then(|m| m.modified()).ok().map(|t| chrono::DateTime::<chrono::Local>::from(t).format("%d-%b-%y %H:%M").to_string());
    let update_line = match saved {
        Some(saved) => format!("{project_id}, data date {} (saved {saved})", date_text(&data_date)),
        None => format!("{project_id}, data date {}", date_text(&data_date)),
    };
    let submissions: Vec<SubmissionLine> = records
.iter()
.map(|r| SubmissionLine {
            name: short_of(&r.name),
            line: format!("{} submission, data date {} (packed {})", short_of(&r.name), date_text(&r.data_date), date_text(&r.packed_at)),
        })
.collect();
    let mut pack_settings = settings::load_in(records_store, &project_id)?;
    let name = next_name(&records, &data_date);
    // "Submission Packs", never "Submissions": Windows folder names ignore case, and SAM keeps its own records in
    // `submissions` beside the workspace; a planner's pack folder holds only the pack.
    let folder = folder_of(workspace)
.join("Submission Packs")
.join(file_safe(&project_id))
.join(file_safe(&short_of(&name)))
.display()
.to_string();
    if pack_settings.report_options.is_empty() {
        pack_settings.reports = false;
    }
    let store = open_store(workspace);
    let health = health_report(session, records_store, store.as_ref()).ok();
    let analyses = window_analyses_of(workspace, &project_id);
    let reports_note = pack_settings.report_options.iter().map(|o| report_title(o.kind)).collect::<Vec<_>>().join(", ");
    let notes = Notes {
        health: health.as_ref().map(health_note).unwrap_or_else(|| "the 14 standard schedule checks".to_owned()),
        changes: "every activity, relationship, duration, constraint and calendar change".into(),
        reports: reports_note,
        narrative: "the facts filled in: finish movement, critical path, health, milestones; you write the rest".into(),
        window_analysis: if analyses.is_empty() { "when one is saved for this project".into() } else { analyses.join(", ") },
    };
    let health_warning = health.as_ref().filter(|h| h.summary.fail > 0).map(|h| Warning {
        headline: format!("Schedule Health: {} {} fail.", h.summary.fail, if h.summary.fail == 1 { "check" } else { "checks" }),
        text: "The pack can still be built; its health report says which fail, why, and what was marked deliberate.".into(),
    });
    Ok(Setup {
        title: format!("{project_id} {}", doc.name),
        project_id,
        update_line,
        default_request: BuildRequest { name, compared_with: submissions.first().map(|s| s.name.clone()), settings: pack_settings, folder, layout_files: vec![] },
        submissions,
        xer_versions: sam_exchange::xer_version::VERSIONS.iter().map(|v| (*v).to_owned()).collect(),
        notes,
        health_warning,
        window_analyses: analyses,
    })
}

fn report_title(kind: ReportKind) -> &'static str {
    kind.title()
}

fn window_analyses_of(workspace: &Path, project_id: &str) -> Vec<String> {
    crate::window_analysis::saved::list_in(&RecordStore::local(workspace)).unwrap_or_default().into_iter().filter(|l| l.project_id == project_id).map(|l| l.name).collect()
}

/// The files the request asks for, by name, in the order they are listed.
fn planned(project_id: &str, request: &BuildRequest, compared: Option<&str>) -> Vec<Planned> {
    let s = &request.settings;
    let pid = file_safe(project_id);
    let mut out = vec![];
    let mut add = |name: String, kind: Kind| out.push(Planned { name, kind });
    if s.xer {
        add(format!("{pid}.xer"), Kind::Xer);
    }
    if s.health {
        add(format!("{pid} Schedule Health.pdf"), Kind::Health);
    }
    if s.changes
        && let Some(c) = compared
    {
        let c = file_safe(c);
        add(format!("{pid} Changes since {c}.pdf"), Kind::ChangesPdf);
        add(format!("{pid} Changes since {c}.xlsx"), Kind::ChangesXlsx);
    }
    if s.layouts {
        for (n, (file, _)) in request.layout_files.iter().enumerate() {
            add(file.clone(), Kind::Layout(n));
        }
    }
    if s.reports && !s.report_options.is_empty() {
        add(format!("{pid} Reports.pdf"), Kind::Reports);
    }
    if s.narrative {
        add(format!("{pid} Narrative draft.docx"), Kind::Narrative);
    }
    if s.window_analysis {
        add(format!("{pid} Window Analysis.xlsx"), Kind::WindowAnalysis);
    }
    out
}

/// The file a printed layout is saved as: "<project ID> - <layout name>.pdf".
pub fn layout_file_name(project_id: &str, layout: &str) -> String {
    format!("{} - {}.pdf", file_safe(project_id), file_safe(layout))
}

/// The layouts a pack asks for, split by what the project still has: those that exist (in the project's own order) and
/// those remembered by name that no longer exist. Empty names mean the layout the Activities view shows (nothing to split).
pub fn layouts_chosen(session: &Session, settings: &PackSettings) -> (Vec<String>, Vec<String>) {
    let saved = &session.state().activity_layouts.saved;
    let kept = saved.keys().filter(|n| settings.layout_names.contains(n)).cloned().collect();
    let dropped = settings.layout_names.iter().filter(|n| !saved.contains_key(*n)).cloned().collect();
    (kept, dropped)
}

fn contents_name(request: &BuildRequest) -> String {
    format!("{} contents.txt", file_safe(&short_of(&request.name)))
}

fn zip_name(project_id: &str, request: &BuildRequest) -> String {
    format!("{} {}.zip", file_safe(project_id), file_safe(&short_of(&request.name)))
}

fn check_request(request: &BuildRequest) -> Result<()> {
    if request.name.trim().is_empty() {
        return Err("Name the pack (for example UP04, May 2027).".into());
    }
    if request.folder.trim().is_empty() {
        return Err("Choose the folder to save the pack to.".into());
    }
    if request.settings.xer && !sam_exchange::xer_version::is_known(&request.settings.xer_version) {
        return Err(format!("XER version {} is not one of the supported export versions ({}).", request.settings.xer_version, sam_exchange::xer_version::VERSIONS.join(", ")));
    }
    let mut seen = std::collections::BTreeSet::new();
    for (name, _) in &request.layout_files {
        if name.contains(['\\', '/', ':']) || name.trim().is_empty() {
            return Err(format!("\"{name}\" is not a file name for a layout PDF."));
        }
        if !seen.insert(name.to_ascii_lowercase()) {
            return Err(format!("Two layouts would be saved as {name}. Name them differently."));
        }
    }
    Ok(())
}

/// Two files of one pack may not share a name (compared without regard to case, as Windows folders do).
fn check_names_apart(plan: &[Planned]) -> Result<()> {
    let mut seen: std::collections::BTreeMap<String, &str> = std::collections::BTreeMap::new();
    for p in plan {
        if let Some(first) = seen.insert(p.name.to_ascii_lowercase(), &p.name) {
            return Err(format!("Two files of the pack would both be saved as {first}. Name the layouts or the pack differently."));
        }
    }
    Ok(())
}

/// The compared submission a request names; none when it asks for none, a plain error when it names one not recorded.
fn compared_record(records_store: &RecordStore, project_id: &str, request: &BuildRequest) -> Result<Option<Record>> {
    let Some(name) = request.compared_with.as_deref().filter(|n| !n.trim().is_empty()) else { return Ok(None) };
    let records = record::list_in(records_store, project_id)?;
    match find_record(&records, name) {
        Some(r) => Ok(Some(r.clone())),
        None => Err(format!("No submission named {name} is recorded for {project_id}. Choose one of the recorded submissions, or none for the first submission.")),
    }
}

/// The names of all files a build would write (and the layouts left to the desktop), for Preview Contents.
pub fn plan(session: &Session, workspace: &Path, request: &BuildRequest) -> Result<Vec<String>> {
    plan_with(session, &RecordStore::local(workspace), request)
}

/// `plan` for a project whose records are in `records_store`.
pub fn plan_with(session: &Session, records_store: &RecordStore, request: &BuildRequest) -> Result<Vec<String>> {
    check_request(request)?;
    let project_id = session.document().input.project.id.clone();
    let compared = compared_record(records_store, &project_id, request)?;
    let short = compared.as_ref().map(|r| short_of(&r.name));
    let mut out: Vec<String> = planned(&project_id, request, short.as_deref()).into_iter().map(|p| p.name).collect();
    if request.settings.layouts && request.layout_files.is_empty() {
        let (kept, _) = layouts_chosen(session, &request.settings);
        let which = if kept.is_empty() { String::new() } else { format!(": {}", kept.join(", ")) };
        out.push(format!("Layouts printed to PDF{which} (printed by the desktop)"));
    }
    out.push(contents_name(request));
    if request.settings.zip {
        out.push(zip_name(&project_id, request));
    }
    Ok(out)
}

struct Made {
    name: String,
    bytes: Vec<u8>,
}

fn reports_pdf(session: &Session, workspace: &Path, records: &RecordStore, project_id: &str, options: &[Options]) -> Result<Vec<u8>> {
    let mut pages = vec![];
    for o in options {
        let report = schedule_reports::run_with(session, o, Some(workspace), Some(records)).map_err(|e| format!("{}: {e}", report_title(o.kind)))?;
        pages.extend(schedule_reports::pages(&report, o));
    }
    let paper = options.first().map(|o| o.paper).unwrap_or_default();
    Ok(report_page::pdf(&report_page::lay_out(&pages, paper), &format!("{project_id} Reports")))
}

/// The facts the narrative states, each from the project or the pack's own files.
fn facts(session: &Session, workspace: &Path, records: &RecordStore, request: &BuildRequest, health: Option<&Health>, compared: Option<(&Compared, usize)>) -> Facts {
    let doc = session.document();
    let state = session.state();
    let current = state.calculation.as_ref().filter(|c| crate::current(&state.document, c).unwrap_or(false));
    let finish = changes::finish_of(current, doc);
    let compared_facts = compared.map(|(c, count)| {
        let their = changes::finish_of(c.dates.as_ref(), &c.document);
        let movement = match (&their, &finish) {
            (Some(from), Some(to)) => changes::moved_days(doc, from, to),
            _ => None,
        };
        ComparedFacts { name: short_of(&c.name), data_date: c.data_date.clone(), finish: their, movement, changes: count }
    });
    let critical = schedule_reports::run_with(session, &Options::new(ReportKind::CriticalActivities), Some(workspace), Some(records)).ok();
    let (path, path_basis) = match critical {
        Some(Report::CriticalActivities(r)) => (r.longest_path.iter().take(5).map(|a| (a.activity_id.clone(), a.name.clone(), iso_day(&a.finish))).collect(), r.path_basis),
        _ => (vec![], String::new()),
    };
    let milestones = match schedule_reports::run_with(session, &Options::new(ReportKind::Milestones), Some(workspace), Some(records)) {
        Ok(Report::Milestones(r)) => r.rows.into_iter().map(|m| MilestoneFact { id: m.activity_id, name: m.name, forecast: m.forecast_date, baseline: m.baseline_date, status: m.status }).collect(),
        _ => vec![],
    };
    let health_facts = health.filter(|_| request.settings.health).map(|h| HealthFacts {
        line: h.summary.line.clone(),
        fails: h.checks.iter().filter(|c| c.state == State::Fail).map(|c| c.headline.clone()).collect(),
        deliberate_line: h.deliberate_line.clone(),
    });
    Facts {
        project_name: doc.name.clone(),
        project_id: doc.input.project.id.clone(),
        pack_name: request.name.clone(),
        data_date: iso_day(&doc.input.project.data_date),
        finish,
        compared: compared_facts,
        path,
        path_basis,
        health: health_facts,
        milestones,
    }
}

fn xer_bytes(session: &Session, workspace: &Path, store: Option<&Workspace>, version: &str, dest: &Path, notes: &mut Vec<String>) -> Result<Vec<u8>> {
    let date = chrono::Local::now().format("%Y-%m-%d").to_string();
    let currency = store.and_then(|s| s.currency_dictionary().ok()).map(|s| s.dictionary.base).unwrap_or_else(|| "USD".to_owned());
    let obs = store.and_then(|s| s.obs().ok());
    let _ = workspace;
    match session.stage_xer_export_version(dest, &date, &currency, obs.as_ref(), Mode::Calculated, version) {
        Ok((_, bytes)) => Ok(bytes),
        Err(calculated) => match session.stage_xer_export_version(dest, &date, &currency, obs.as_ref(), Mode::Inputs, version) {
            Ok((_, bytes)) => {
                notes.push(format!("The schedule file holds the project's inputs without calculated dates, because the calculated export was refused: {calculated}"));
                Ok(bytes)
            }
            Err(_) => Err(calculated),
        },
    }
}

fn contents_text(project_id: &str, project_name: &str, data_date: &str, request: &BuildRequest, compared: Option<&Record>, files: &[FileEntry], health: Option<&Health>, desktop_layouts: Option<&str>) -> String {
    let mut t = String::new();
    t.push_str(&format!("Submission Pack {}\r\n", request.name));
    t.push_str(&format!("Project: {project_id} {project_name}\r\n"));
    t.push_str(&format!("Data date: {}\r\n", date_text(data_date)));
    t.push_str(&format!("Packed: {}\r\n", now_text()));
    match compared {
        Some(r) => t.push_str(&format!("Compared with: {}, data date {}\r\n", r.name, date_text(&r.data_date))),
        None => t.push_str("Compared with: nothing (the first submission)\r\n"),
    }
    if let Some(h) = health {
        t.push_str(&format!("Schedule Health: {}\r\n", h.summary.line));
    }
    t.push_str("\r\nFile\tSize\tSHA-256\r\n");
    for f in files {
        t.push_str(&format!("{}\t{}\t{}\r\n", f.name, f.size_text, f.sha256));
    }
    if let Some(which) = desktop_layouts {
        t.push_str(&format!("\r\nLayouts printed to PDF: {which}, printed by the desktop (this pack was built from the command line, which does not draw them).\r\n"));
    }
    t
}

fn entry(name: &str, bytes: &[u8]) -> FileEntry {
    FileEntry { name: name.to_owned(), bytes: bytes.len() as u64, size_text: size_text(bytes.len() as u64), sha256: sha256(bytes) }
}

/// Builds the pack and records it.
pub fn build(session: &Session, workspace: &Path, request: &BuildRequest) -> Result<Built> {
    build_with(session, workspace, &RecordStore::local(workspace), request)
}

/// `build` for a project whose records are in `records_store`: the compared submission, the pack settings' reports, the
/// health marks and the new record all go through it (a shared project's are the team's, on the server).
pub fn build_with(session: &Session, workspace: &Path, records_store: &RecordStore, request: &BuildRequest) -> Result<Built> {
    check_request(request)?;
    // r29: a submission is the schedule as SAM calculated it. The screens keep the last Schedule's dates after an edit until
    // the next Schedule (r28 walk D2), and the layout prints what they show, so a project with changes since its last
    // Schedule is refused here rather than packed with those dates.
    let state = session.state();
    if !state.calculation.as_ref().is_some_and(|c| crate::current(&state.document, c).unwrap_or(false)) {
        return Err("The project has changes since its last Schedule (or has not been scheduled in SAM). Schedule it (F9) first, so the pack is the schedule as calculated.".into());
    }
    let doc = session.document();
    let project_id = doc.input.project.id.clone();
    let data_date = iso_day(&doc.input.project.data_date);
    let compared_rec = compared_record(records_store, &project_id, request)?;
    let short_compared = compared_rec.as_ref().map(|r| short_of(&r.name));
    let plan = planned(&project_id, request, short_compared.as_deref());
    check_names_apart(&plan)?;
    let folder = PathBuf::from(request.folder.trim());
    // A file that exists refuses the whole build, named, before anything is made or written.
    let contents_file = contents_name(request);
    let mut names: Vec<String> = plan.iter().map(|p| p.name.clone()).collect();
    names.push(contents_file.clone());
    if request.settings.zip {
        names.push(zip_name(&project_id, request));
    }
    for name in &names {
        let path = folder.join(name);
        if path.exists() {
            return Err(format!("{} already exists, so the pack was not built. Choose another folder, or move or rename that file.", path.display()));
        }
    }
    if record::exists_in(records_store, &project_id, &request.name)? {
        return Err(format!("{} is already recorded as a submission. Choose another name for the pack.", request.name));
    }
    let mut notes: Vec<String> = vec![];
    let store = open_store(workspace);
    let health = health_report(session, records_store, store.as_ref()).ok();
    let compared = match &compared_rec {
        Some(r) => Some(changes::load_compared(r, session, records_store)?),
        None => None,
    };
    let change_rows = match &compared {
        Some(c) => Some(changes::list(&c.document, doc)?),
        None => None,
    };
    let mut made: Vec<Made> = vec![];
    let mut xer_for_record: Option<Vec<u8>> = None;
    let printed = crate::printed_pages::printed_today();
    let project_line = format!("{} \u{00B7} {project_id}", doc.name);
    for p in &plan {
        let bytes = match &p.kind {
            Kind::Xer => {
                let bytes = xer_bytes(session, workspace, store.as_ref(), &request.settings.xer_version, &folder.join(&p.name), &mut notes)?;
                xer_for_record = Some(bytes.clone());
                bytes
            }
            Kind::Health => {
                let h = health.as_ref().ok_or_else(|| health_report(session, records_store, store.as_ref()).err().unwrap_or_else(|| "Schedule Health could not be run.".into()))?;
                schedule_health::export::to_bytes(h, ExportFormat::Pdf, &Contents::default())?
            }
            Kind::ChangesPdf | Kind::ChangesXlsx => {
                let (Some(c), Some(rows)) = (&compared, &change_rows) else { continue };
                let pages = changes::pages(&project_line, &project_id, &data_date, c, rows, &printed);
                if p.kind == Kind::ChangesPdf {
                    let title = format!("{project_id} Changes since {}", short_of(&c.name));
                    report_page::pdf(&report_page::lay_out(&pages, Paper::default()), &title)
                } else {
                    report_page::xlsx(&pages)?
                }
            }
            Kind::Layout(n) => request.layout_files[*n].1.clone(),
            Kind::Reports => reports_pdf(session, workspace, records_store, &project_id, &request.settings.report_options)?,
            Kind::Narrative => {
                let f = facts(session, workspace, records_store, request, health.as_ref(), compared.as_ref().zip(change_rows.as_ref().map(Vec::len)));
                narrative::docx(&f)?
            }
            Kind::WindowAnalysis => window_analysis_xlsx(workspace, &project_id, &request.settings)?,
        };
        made.push(Made { name: p.name.clone(), bytes });
    }
    // The record needs the schedule file even when the pack does not carry it.
    let xer_copy = match xer_for_record {
        Some(b) => b,
        None => {
            let temp = folder.join(format!("{project_id}.xer.record"));
            xer_bytes(session, workspace, store.as_ref(), &request.settings.xer_version, &temp, &mut notes)?
        }
    };
    let mut entries: Vec<FileEntry> = made.iter().map(|m| entry(&m.name, &m.bytes)).collect();
    let desktop_layouts = request.settings.layouts && request.layout_files.is_empty();
    let (kept_layouts, dropped_layouts) = layouts_chosen(session, &request.settings);
    let layouts_text = if kept_layouts.is_empty() { "the layout the Activities view shows".to_owned() } else { kept_layouts.join(", ") };
    let contents = contents_text(&project_id, &doc.name, &data_date, request, compared_rec.as_ref(), &entries, health.as_ref(), desktop_layouts.then_some(layouts_text.as_str())).into_bytes();
    // The pack's files in listing order, then contents.txt; the zip holds all of them.
    let contents_entry = entry(&contents_file, &contents);
    let mut zip_bytes = None;
    if request.settings.zip {
        let mut parts: Vec<(&str, &[u8])> = made.iter().map(|m| (m.name.as_str(), m.bytes.as_slice())).collect();
        parts.push((contents_file.as_str(), contents.as_slice()));
        zip_bytes = Some(zip_of(&parts)?);
    }
    // Write: every file new; on a failure the files this build wrote are taken away again.
    std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let mut written: Vec<PathBuf> = vec![];
    let mut write = |name: &str, bytes: &[u8]| -> Result<()> {
        let path = folder.join(name);
        crate::write_new(&path, bytes)?;
        written.push(path);
        Ok(())
    };
    let outcome = (|| -> Result<()> {
        for m in &made {
            write(&m.name, &m.bytes)?;
        }
        write(&contents_file, &contents)?;
        if let Some(z) = &zip_bytes {
            write(&zip_name(&project_id, request), z)?;
        }
        Ok(())
    })();
    if let Err(e) = outcome {
        for path in &written {
            let _ = std::fs::remove_file(path);
        }
        return Err(e);
    }
    if let Some(z) = &zip_bytes {
        entries.push(entry(&zip_name(&project_id, request), z));
    }
    // The record: the next pack compares against it.
    let mut recorded_files: Vec<RecordedFile> = entries.iter().map(|f| RecordedFile { name: f.name.clone(), bytes: f.bytes, sha256: f.sha256.clone() }).collect();
    recorded_files.push(RecordedFile { name: contents_entry.name.clone(), bytes: contents_entry.bytes, sha256: contents_entry.sha256.clone() });
    let record = Record {
        version: record::RECORD_VERSION,
        name: request.name.trim().to_owned(),
        project_id: project_id.clone(),
        data_date: data_date.clone(),
        packed_at: now_text(),
        folder: folder.display().to_string(),
        files: recorded_files,
        xer_copy: String::new(),
        health: health.as_ref().map(|h| h.summary.line.clone()).unwrap_or_default(),
    };
    record::save_in(records_store, &record, &xer_copy)?;
    // Notes a reader should see.
    if desktop_layouts {
        notes.push(format!("The layouts ({layouts_text}) are printed to PDF by the desktop; this pack lists them as printed by the desktop in contents.txt."));
    }
    if request.settings.layouts {
        for name in &dropped_layouts {
            notes.push(format!("The layout \"{name}\" is no longer one of this project's layouts, so it was left out of the pack."));
        }
    }
    if request.settings.changes && compared_rec.is_none() {
        notes.push("This is the first submission, so there is no changes file; the narrative says so.".into());
    }
    if let Some(h) = health.as_ref().filter(|h| h.summary.fail > 0) {
        notes.push(format!("Schedule Health: {} fail; the health report says which, why, and what was marked deliberate.", h.summary.fail_text));
    }
    let total: u64 = entries.iter().map(|f| f.bytes).sum::<u64>() + contents_entry.bytes;
    let short = short_of(&request.name);
    let count = entries.len() + 1;
    let summary = format!("{} \u{00B7} {count} files \u{00B7} {} \u{00B7} every file's SHA-256 is in {contents_file}", folder.display(), size_text(total));
    let recorded = format!("Recorded as submission {short}. The next pack compares against it, and Window Analysis can use it as an update.");
    let mut files = entries;
    files.push(contents_entry);
    Ok(Built { folder: folder.display().to_string(), files, summary, recorded, notes })
}

fn zip_of(parts: &[(&str, &[u8])]) -> Result<Vec<u8>> {
    use std::io::Write;
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).last_modified_time(zip::DateTime::default());
    for (name, bytes) in parts {
        zip.start_file(*name, options).map_err(|e| e.to_string())?;
        zip.write_all(bytes).map_err(|e| e.to_string())?;
    }
    Ok(zip.finish().map_err(|e| e.to_string())?.into_inner())
}

fn window_analysis_xlsx(workspace: &Path, project_id: &str, s: &PackSettings) -> Result<Vec<u8>> {
    let all = window_analyses_of(workspace, project_id);
    let name = match &s.window_analysis_file {
        Some(n) if !n.trim().is_empty() => n.clone(),
        _ => all.first().cloned().ok_or("No Window Analysis is saved for this project. Save one in Window Analysis, or leave it out of the pack.")?,
    };
    let (_, report, _) = crate::window_analysis::saved::load_in(&RecordStore::local(workspace), &name, Some(workspace))?;
    let report = report.ok_or_else(|| format!("The Window Analysis \"{name}\" has been saved but never run, so there is nothing to put in the pack. Run it first."))?;
    crate::window_analysis::export::to_xlsx(&report)
}
