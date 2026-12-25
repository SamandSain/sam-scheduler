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
use sam_lang::tr;
use crate::schedule_health::{self, report::{Contents, ExportFormat, Report as Health, State, date_text}};
use crate::schedule_reports::{self, Options, Report, ReportKind};
use crate::shared_records::RecordStore;
use crate::xer_export::Mode;
use crate::{Result, Session};
use sam_domain::sha256;
#[cfg(feature = "local-store")]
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

/// The time the pack was made, UTC and labelled, the same rule as every other time a saved record carries.
fn now_text() -> String {
    chrono::Utc::now().format("%Y-%m-%d %H:%M UTC").to_string()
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

/// The local workspace a pack reads its saved settings from. A build without the local store (the browser) has none: the
/// project's own settings and the standard defaults stand in.
#[cfg(feature = "local-store")]
type Store = Workspace;
#[cfg(not(feature = "local-store"))]
#[allow(dead_code)]
struct Store;

#[cfg(feature = "local-store")]
fn open_store(workspace: Option<&Path>) -> Option<Store> {
    Workspace::open_read_only(workspace?).ok()
}

#[cfg(not(feature = "local-store"))]
fn open_store(_workspace: Option<&Path>) -> Option<Store> {
    None
}

/// The project's Check Schedule settings: the workspace's saved ones, else the project's, else the defaults (the same
/// choice Schedule Health's window makes).
#[cfg(feature = "local-store")]
fn health_report(session: &Session, records: &RecordStore, store: Option<&Store>) -> Result<Health> {
    let project = session.document().input.project.id.clone();
    let fallback = session.state().check_schedule.clone().unwrap_or_default();
    let saved = match store {
        Some(store) => store.check_schedule_settings(&project)?.map(|(s, _)| s),
        None => None,
    };
    schedule_health::run_with(session, &saved.unwrap_or(fallback), Some(records))
}

#[cfg(not(feature = "local-store"))]
fn health_report(session: &Session, records: &RecordStore, _store: Option<&Store>) -> Result<Health> {
    let fallback = session.state().check_schedule.clone().unwrap_or_default();
    schedule_health::run_with(session, &fallback, Some(records))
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
    setup_core(session, Some(workspace), records_store)
}

/// `setup` for a project with no local workspace (a shared project in the browser): its records are the team's, and the
/// folder shown is only a label, because the pack leaves as one.zip download.
pub fn setup_in_memory(session: &Session, records_store: &RecordStore) -> Result<Setup> {
    setup_core(session, None, records_store)
}

fn setup_core(session: &Session, workspace: Option<&Path>, records_store: &RecordStore) -> Result<Setup> {
    let doc = session.document();
    let project_id = doc.input.project.id.clone();
    let data_date = iso_day(&doc.input.project.data_date);
    let records = record::list_in(records_store, &project_id)?;
    let saved = workspace.and_then(|w| std::fs::metadata(w).and_then(|m| m.modified()).ok()).map(|t| chrono::DateTime::<chrono::Local>::from(t).format("%d-%b-%y %H:%M").to_string());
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
    let folder = workspace
.map(folder_of)
.unwrap_or_default()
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

pub(super) fn window_analyses_of(workspace: Option<&Path>, project_id: &str) -> Vec<String> {
    // Saved Window Analyses are kept in a local workspace's own records; a project without one has none to list.
    let Some(workspace) = workspace else { return vec![] };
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
    // The pack is recorded under this name, so the record's own rule (1 to 256 characters, no hidden direction or control
    // characters, no outer spaces) is checked now, at the preview and before any file is written.
    crate::shared_records::check_name(crate::shared_records::Kind::Submission, &request.name).map_err(|e| format!("The pack name {:?} cannot be used: {e} Nothing was written.", request.name))?;
    if request.folder.trim().is_empty() {
        return Err("Choose the folder to save the pack to.".into());
    }
    if request.settings.xer && !sam_exchange::xer_version::is_known(&request.settings.xer_version) {
        return Err(format!("XER version {} is not one of the supported export versions ({}).", request.settings.xer_version, sam_exchange::xer_version::accepted_words()));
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

/// file, or a name Windows does not accept such as PRN or fold:ads, passed the Preview and the build then failed in the
/// operating system's words). A folder that does not exist yet is fine: the build makes it.
fn check_folder(folder: &Path) -> Result<()> {
    if folder.exists() && !folder.is_dir() {
        return Err(format!("{} is a file, not a folder. Choose a folder for the pack. Nothing was built.", folder.display()));
    }
    for part in folder.components() {
        if let std::path::Component::Normal(name) = part {
            let name = name.to_string_lossy();
            if name.contains(['<', '>', ':', '"', '|', '?', '*']) {
                return Err(format!("\"{name}\" is not a folder name Windows accepts: it holds one of < > : \" | ? *. Choose another folder. Nothing was built."));
            }
            let stem = name.split('.').next().unwrap_or("").to_ascii_uppercase();
            let device_number = stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && matches!(stem.as_bytes()[3], b'1'..=b'9');
            if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || device_number {
                return Err(format!("\"{name}\" is a name Windows keeps for a device, so it cannot be a folder. Choose another folder. Nothing was built."));
            }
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
///
/// A Preview that passes means the build will pass: this runs every check the folder build runs (the request, the
/// project's Schedule, a file that already exists in the folder, a Window Analysis that is not saved, the recorded
/// name, the comparison) by making the files in memory, and writes and records nothing.
pub fn plan(session: &Session, workspace: &Path, request: &BuildRequest) -> Result<Vec<String>> {
    let records_store = RecordStore::local(workspace);
    let names = plan_with(session, &records_store, request)?;
    let folder = PathBuf::from(request.folder.trim());
    check_folder(&folder)?;
    let mut check_names = |files: &[String]| -> Result<()> {
        for name in files {
            let path = folder.join(name);
            sam_domain::safe_files::check_output_path(&path)?;
            if path.exists() {
                return Err(format!("{} already exists, so the pack was not built. Choose another folder, or move or rename that file.", path.display()));
            }
        }
        Ok(())
    };
    assemble(session, Some(workspace), &records_store, request, Some(&folder), None, &mut check_names)?;
    Ok(names)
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

fn reports_pdf(session: &Session, workspace: Option<&Path>, records: &RecordStore, project_id: &str, options: &[Options]) -> Result<Vec<u8>> {
    let mut pages = vec![];
    for o in options {
        let report = schedule_reports::run_with(session, o, workspace, Some(records)).map_err(|e| format!("{}: {e}", report_title(o.kind)))?;
        pages.extend(schedule_reports::pages(&report, o));
    }
    let paper = options.first().map(|o| o.paper).unwrap_or_default();
    Ok(report_page::pdf(&report_page::lay_out(&pages, paper), &sam_lang::trs(format!("{project_id} Reports"))))
}

/// The facts the narrative states, each from the project or the pack's own files.
fn facts(session: &Session, workspace: Option<&Path>, records: &RecordStore, request: &BuildRequest, health: Option<&Health>, compared: Option<(&Compared, usize)>) -> Facts {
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
    let critical = schedule_reports::run_with(session, &Options::new(ReportKind::CriticalActivities), workspace, Some(records)).ok();
    let (path, path_basis) = match critical {
        Some(Report::CriticalActivities(r)) => (r.longest_path.iter().take(5).map(|a| (a.activity_id.clone(), a.name.clone(), iso_day(&a.finish))).collect(), r.path_basis),
        _ => (vec![], String::new()),
    };
    let milestones = match schedule_reports::run_with(session, &Options::new(ReportKind::Milestones), workspace, Some(records)) {
        Ok(Report::Milestones(r)) => r.rows.into_iter().map(|m| MilestoneFact { id: m.activity_id, name: m.name, forecast: m.forecast_date, baseline: m.baseline_date, status: m.status }).collect(),
        _ => vec![],
    };
    let health_facts = health.filter(|_| request.settings.health).map(|h| HealthFacts {
        line: h.summary.line.clone(),
        fails: h.checks.iter().filter(|c| c.state == State::Fail).map(schedule_health::said::headline).collect(),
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

/// The pack's schedule file as bytes, the calculated export first; when that is refused the project's inputs without the
/// calculated dates, with a note. `dest` is the file the folder version will write it to (its export refuses a file that
/// exists); the in-memory build has none.
fn xer_bytes(session: &Session, store: Option<&Store>, version: &str, dest: Option<&Path>, base_currency: Option<&str>, notes: &mut Vec<String>) -> Result<Vec<u8>> {
    let date = chrono::Local::now().format("%Y-%m-%d").to_string();
    #[cfg(feature = "local-store")]
    let currency = base_currency.map(str::to_owned).or_else(|| store.and_then(|s| s.currency_dictionary().ok()).map(|s| s.dictionary.base)).unwrap_or_else(|| "USD".to_owned());
    #[cfg(feature = "local-store")]
    let obs = store.and_then(|s| s.obs().ok());
    #[cfg(not(feature = "local-store"))]
    let currency = {
        let _ = store;
        base_currency.map(str::to_owned).unwrap_or_else(|| "USD".to_owned())
    };
    #[cfg(not(feature = "local-store"))]
    let obs: Option<sam_domain::obs::Directory> = None;
    let stage = |mode: Mode| -> Result<Vec<u8>> {
        match dest {
            // The folder version makes the pack's folder when it writes, so a folder that is not there yet is fine here
            //; no file can exist in it.
            Some(dest) if dest.parent().is_none_or(|folder| folder.as_os_str().is_empty() || folder.is_dir()) => {
                session.stage_xer_export_version(dest, &date, &currency, obs.as_ref(), mode, version).map(|(_, bytes)| bytes)
            }
            _ => {
                crate::validate(session.document())?;
                session.staged_export(&date, &currency, obs.as_ref(), mode, version).map(|(export, _)| export.bytes)
            }
        }
    };
    match stage(Mode::Calculated) {
        Ok(bytes) => Ok(bytes),
        Err(calculated) => match stage(Mode::Inputs) {
            Ok(bytes) => {
                notes.push(format!("The schedule file holds the project's inputs without calculated dates, because the calculated export was refused: {calculated}"));
                Ok(bytes)
            }
            Err(_) => Err(calculated),
        },
    }
}

/// One line of contents.txt, in the language SAM speaks.
fn line(text: String) -> String {
    format!("{}\r\n", sam_lang::trs(text))
}

fn contents_text(project_id: &str, project_name: &str, data_date: &str, request: &BuildRequest, compared: Option<&Record>, files: &[FileEntry], health: Option<&Health>, desktop_layouts: Option<&str>, zip_file: Option<&str>) -> String {
    let mut t = String::new();
    t.push_str(&line(format!("Submission Pack {}", request.name)));
    t.push_str(&line(format!("Project: {project_id} {project_name}")));
    t.push_str(&line(format!("Data date: {}", date_text(data_date))));
    t.push_str(&line(format!("Packed: {}", now_text())));
    match compared {
        Some(r) => t.push_str(&line(format!("Compared with: {}, data date {}", r.name, date_text(&r.data_date)))),
        None => t.push_str(&line("Compared with: nothing (the first submission)".to_owned())),
    }
    if let Some(h) = health {
        t.push_str(&line(format!("Schedule Health: {}", h.summary.line)));
    }
    t.push_str(&format!("\r\n{}\t{}\tSHA-256\r\n", tr("File"), tr("Size")));
    for f in files {
        t.push_str(&format!("{}\t{}\t{}\r\n", f.name, f.size_text, f.sha256));
    }
    if let Some(zip) = zip_file {
        t.push_str(&format!("\r\n{zip}\t{}\r\n", tr("holds every file above and this list (a zip cannot list its own size or SHA-256)")));
    }
    if let Some(which) = desktop_layouts {
        t.push_str("\r\n");
        t.push_str(&line(format!("Layouts not printed: {which}. Only the desktop draws a layout, and this pack was built from the command line, so it holds no layout PDF. Open the project in SAM and use Tools > Submission Pack to print each layout to its own PDF.")));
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

/// Every file of a pack, made but not yet written or recorded: the folder version writes them, the in-memory version
/// hands them over.
struct Assembled {
    project_id: String,
    data_date: String,
    /// The pack's files in listing order (without contents.txt and the zip).
    made: Vec<Made>,
    contents_file: String,
    contents: Vec<u8>,
    contents_entry: FileEntry,
    zip: Option<(String, Vec<u8>)>,
    /// The entries of `made` (the zip's is added once it is written).
    entries: Vec<FileEntry>,
    xer_copy: Vec<u8>,
    health: Option<Health>,
    compared: Option<Record>,
    desktop_layouts: bool,
    layouts_text: String,
    dropped_layouts: Vec<String>,
    notes: Vec<String>,
}

/// The checks of a build and then every file, in memory. `folder` is where the folder version writes; `check_names` sees
/// the names of the files about to be made (the pack's, contents.txt and the zip) before anything is made, and may refuse
/// (the folder version refuses a file that exists). Nothing is written and nothing is recorded here.
fn assemble(session: &Session, workspace: Option<&Path>, records_store: &RecordStore, request: &BuildRequest, folder: Option<&Path>, base_currency: Option<&str>, check_names: &mut dyn FnMut(&[String]) -> Result<()>) -> Result<Assembled> {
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
    let contents_file = contents_name(request);
    let mut names: Vec<String> = plan.iter().map(|p| p.name.clone()).collect();
    names.push(contents_file.clone());
    if request.settings.zip {
        names.push(zip_name(&project_id, request));
    }
    // The folder version: a file that exists refuses the whole build, named, before anything is made or written.
    check_names(&names)?;
    if record::exists_in(records_store, &project_id, &request.name)? {
        return Err(format!("{} is already recorded as a submission. Choose another name for the pack.", request.name));
    }
    let mut notes: Vec<String> = vec![];
    let _ = report_page::take_missing_letters_note();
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
                let dest = folder.map(|f| f.join(&p.name));
                let bytes = xer_bytes(session, store.as_ref(), &request.settings.xer_version, dest.as_deref(), base_currency, &mut notes)?;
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
                    let title = sam_lang::trs(format!("{project_id} Changes since {}", short_of(&c.name)));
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
            let temp = folder.map(|f| f.join(format!("{project_id}.xer.record")));
            xer_bytes(session, store.as_ref(), &request.settings.xer_version, temp.as_deref(), base_currency, &mut notes)?
        }
    };
    let entries: Vec<FileEntry> = made.iter().map(|m| entry(&m.name, &m.bytes)).collect();
    let desktop_layouts = request.settings.layouts && request.layout_files.is_empty();
    let (kept_layouts, dropped_layouts) = layouts_chosen(session, &request.settings);
    let layouts_text = if kept_layouts.is_empty() { tr("the layout the Activities view shows").to_owned() } else { kept_layouts.join(", ") };
    let zip_listed = request.settings.zip.then(|| zip_name(&project_id, request));
    let contents = contents_text(&project_id, &doc.name, &data_date, request, compared_rec.as_ref(), &entries, health.as_ref(), desktop_layouts.then_some(layouts_text.as_str()), zip_listed.as_deref()).into_bytes();
    // The pack's files in listing order, then contents.txt; the zip holds all of them.
    let contents_entry = entry(&contents_file, &contents);
    let mut zip = None;
    if request.settings.zip {
        let mut parts: Vec<(&str, &[u8])> = made.iter().map(|m| (m.name.as_str(), m.bytes.as_slice())).collect();
        parts.push((contents_file.as_str(), contents.as_slice()));
        zip = Some((zip_name(&project_id, request), zip_of(&parts)?));
    }
    Ok(Assembled { project_id, data_date, made, contents_file, contents, contents_entry, zip, entries, xer_copy, health, compared: compared_rec, desktop_layouts, layouts_text, dropped_layouts, notes })
}

/// Records the pack as the submission the next one compares against, and says what was made. `where_` is the folder the
/// files were written to (or the label the in-memory build was given).
fn record_and_report(records_store: &RecordStore, request: &BuildRequest, where_: &str, a: Assembled) -> Result<Built> {
    let Assembled { project_id, data_date, made: _, contents_file, contents: _, contents_entry, zip, mut entries, xer_copy, health, compared, desktop_layouts, layouts_text, dropped_layouts, mut notes } = a;
    if let Some((name, z)) = &zip {
        entries.push(entry(name, z));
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
        folder: where_.to_owned(),
        files: recorded_files,
        xer_copy: String::new(),
        health: health.as_ref().map(|h| h.summary.line.clone()).unwrap_or_default(),
    };
    record::save_in(records_store, &record, &xer_copy)?;
    // Notes a reader should see.
    if desktop_layouts {
        notes.push(format!("No layout PDF was written: the command line cannot draw a layout. The layouts ({layouts_text}) are listed in contents.txt as not printed; open the project in SAM and use Tools > Submission Pack to print each to its own PDF."));
    }
    if request.settings.layouts {
        for name in &dropped_layouts {
            notes.push(format!("The layout \"{name}\" is no longer one of this project's layouts, so it was left out of the pack."));
        }
    }
    if request.settings.changes && compared.is_none() {
        notes.push("This is the first submission, so there is no changes file; the narrative says so.".into());
    }
    if let Some(h) = health.as_ref().filter(|h| h.summary.fail > 0) {
        notes.push(format!("Schedule Health: {}; the health report says which, why, and what was marked deliberate.", h.summary.fail_text));
    }
    if let Some(note) = report_page::take_missing_letters_note() {
        notes.push(note);
    }
    let total: u64 = entries.iter().map(|f| f.bytes).sum::<u64>() + contents_entry.bytes;
    let short = short_of(&request.name);
    let count = entries.len() + 1;
    let summary = format!("{where_} \u{00B7} {count} files \u{00B7} {} \u{00B7} every file's SHA-256 is in {contents_file}", size_text(total));
    let recorded = format!("Recorded as submission {short}. The next pack compares against it, and Window Analysis can use it as an update.");
    let mut files = entries;
    files.push(contents_entry);
    Ok(Built { folder: where_.to_owned(), files, summary, recorded, notes })
}

/// `build` for a project whose records are in `records_store`: the compared submission, the pack settings' reports, the
/// health marks and the new record all go through it (a shared project's are the team's, on the server).
pub fn build_with(session: &Session, workspace: &Path, records_store: &RecordStore, request: &BuildRequest) -> Result<Built> {
    let folder = PathBuf::from(request.folder.trim());
    check_folder(&folder)?;
    let mut check_names = |names: &[String]| -> Result<()> {
        for name in names {
            let path = folder.join(name);
            sam_domain::safe_files::check_output_path(&path)?;
            if path.exists() {
                return Err(format!("{} already exists, so the pack was not built. Choose another folder, or move or rename that file.", path.display()));
            }
        }
        Ok(())
    };
    let pack = assemble(session, Some(workspace), records_store, request, Some(&folder), None, &mut check_names)?;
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
        for m in &pack.made {
            write(&m.name, &m.bytes)?;
        }
        write(&pack.contents_file, &pack.contents)?;
        if let Some((name, z)) = &pack.zip {
            write(name, z)?;
        }
        Ok(())
    })();
    if let Err(e) = outcome {
        for path in &written {
            let _ = std::fs::remove_file(path);
        }
        return Err(e);
    }
    record_and_report(records_store, request, &folder.display().to_string(), pack)
}

/// A pack built in memory: what `Built` says, and the pack's files as `(file name, bytes)` in listing order.
#[derive(Clone, Debug, PartialEq)]
pub struct InMemory {
    pub built: Built,
    /// The pack's files, then contents.txt: the same names and bytes the folder version writes.
    pub files: Vec<(String, Vec<u8>)>,
    /// The one.zip holding all of `files`: its file name and bytes.
    pub zip: (String, Vec<u8>),
}

/// `build_with` without a folder or a local workspace (a shared project in the browser): every file is made in memory and
/// returned with a.zip of them, and the submission is recorded through `records_store` (the team's records on the
/// server). The pack is always zipped (the zip is how the browser delivers it), so the zip is listed and recorded as if
/// "Also as one.zip" were ticked. `request.folder` is only a label for the record and the summary. What truly needs a
/// local workspace (a saved Window Analysis) is refused in plain words.
/// `base_currency` is the company's base currency the caller holds (the browser reads it from the server); the schedule
/// file is written in it. None keeps the local dictionary's (or USD).
pub fn build_in_memory(session: &Session, records_store: &RecordStore, request: &BuildRequest, base_currency: Option<&str>) -> Result<InMemory> {
    let mut request = request.clone();
    request.settings.zip = true;
    let pack = assemble(session, None, records_store, &request, None, base_currency, &mut |_| Ok(()))?;
    let mut files: Vec<(String, Vec<u8>)> = pack.made.iter().map(|m| (m.name.clone(), m.bytes.clone())).collect();
    files.push((pack.contents_file.clone(), pack.contents.clone()));
    let zip = pack.zip.clone().ok_or("The pack could not be zipped.")?;
    let label = request.folder.trim().to_owned();
    let mut built = record_and_report(records_store, &request, &label, pack)?;
    // What the person sees is the download, not the label the record keeps.
    let delivered = format!("{} (one .zip download)", zip.0);
    built.summary = built.summary.replacen(&label, &delivered, 1);
    built.folder = delivered;
    Ok(InMemory { built, files, zip })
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

fn window_analysis_xlsx(workspace: Option<&Path>, project_id: &str, s: &PackSettings) -> Result<Vec<u8>> {
    let Some(workspace) = workspace else {
        return Err("A saved Window Analysis can only go into a pack built from a local workspace. Leave it out of this pack.".into());
    };
    let all = window_analyses_of(Some(workspace), project_id);
    let name = match &s.window_analysis_file {
        Some(n) if !n.trim().is_empty() => n.clone(),
        _ => all.first().cloned().ok_or("No Window Analysis is saved for this project. Save one in Window Analysis, or leave it out of the pack.")?,
    };
    let (_, report, _) = crate::window_analysis::saved::load_in(&RecordStore::local(workspace), &name, Some(workspace))?;
    let report = report.ok_or_else(|| format!("The Window Analysis \"{name}\" has been saved but never run, so there is nothing to put in the pack. Run it first."))?;
    crate::window_analysis::export::to_xlsx(&report)
}
