//! File > Import and File > Export pages for the formats first built for the command line only (X-a reference case, the
//! desktop side of EXCHANGE-007 to EXCHANGE-010): the IPMDAR Schedule and Contract Performance Datasets, SDEF,
//! UN/CEFACT XML and the XLSX workbook, and (X-a reference case, EXCHANGE-005 and EXCHANGE-006) Microsoft Project XML (both
//! directions) and MPX (import only). Every page calls the same Session and exchange functions the command line
//! calls (`export_ipmdar_spd`, `export_ipmdar_cpd`, `sdef_exchange::import_check` and `export_sdef`,
//! `export_uncefact`, `xlsx_exchange`), so both refuse the same things. Imports preview first and stage the project
//! like the expected result XML (Commit Changes saves it); outputs are create-only. An export of a shared project writes from the
//! saved revision, as `lan export-*` does. SAM's own build for each format: no parity is claimed.
use crate::lang::{told, tr, trs, word};
#[cfg(target_arch = "wasm32")]
use sam_commands::SessionLocal as _;
#[cfg(target_arch = "wasm32")]
use sam_commands::obs_import::FileRequestLocal as _;
use crate::{
    app::{Action, App},
    dialogs::{Dialog, FileAction},
    import_export_wizards::{self as wizards, Direction},
};
use eframe::egui;
use sam_domain::workspace::ProjectDocument;
use sam_exchange::{
    ipmdar::{Metadata, Units},
    msp_xml::MspVersion,
    project_import::{ImportContext, ImportReport},
    uncefact::Template,
    xlsx_template,
};
use std::path::{Path, PathBuf};

/// The most a workbook or SDEF file read for a preview may hold, as on the command line.
const MAX_INPUT_BYTES: u64 = 128 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Format {
    IpmdarSpd,
    IpmdarCpd,
    Cpp,
    Sdef,
    Uncefact,
    Xlsx,
    WbsXlsx,
    /// Microsoft Project XML (MSPDI): import and export.
    MspXml,
    /// MPX text format: import and export (C10, X11).
    Mpx,
    /// Microsoft Project's own.mpp file (msp_xml/mpp.rs reads it, msp_xml/mpp_write.rs writes it).
    Mpp,
}

/// Each format's notes, as Help lists them under the import and export topic.
pub(crate) fn help_lines() -> Vec<String> {
    let mut lines = vec![
        "XER import: preview the projects and check calculation support; SAM keeps the original XER with the project.".to_owned(),
        "SAM project (.schd): the whole project in one file: every input, its baselines, layouts, leveled result, scheduled dates and original XER, and with the tick its saved analyses, submission records and the items marked in Schedule Health. Use it to keep a project or hand it to someone who also has SAM.".to_owned(),
        "Opening a .schd (a double click on it, File > Import, or dropping it on the window) shows what it holds first. A project that is already on this computer is never replaced. Files with the older ending .sam.json still open.".to_owned(),
        "CSV: the current calculated dates.".to_owned(),
        "XER of a group: open, schedule and commit every project from the original packet first.".to_owned(),
        format!("XML: {}", crate::xml_exchange_ui::EXPORT_HELP),
        "Every export needs a new file name; an existing file is never replaced.".to_owned(),
    ];
    for format in EXPORT_FORMATS {
        lines.push(format!("{} (export): {}", format.label(), format.help(Direction::Export)));
    }
    for format in IMPORT_FORMATS {
        lines.push(format!("{} (import): {}", format.label(), format.help(Direction::Import)));
    }
    lines
}

pub(crate) const IMPORT_FORMATS: [Format; 6] = [Format::Sdef, Format::Xlsx, Format::WbsXlsx, Format::MspXml, Format::Mpx, Format::Mpp];
pub(crate) const EXPORT_FORMATS: [Format; 10] = [Format::IpmdarSpd, Format::IpmdarCpd, Format::Cpp, Format::Sdef, Format::Uncefact, Format::Xlsx, Format::WbsXlsx, Format::Mpp, Format::MspXml, Format::Mpx];

impl Format {
    fn label(self) -> &'static str {
        match self {
            Self::IpmdarSpd => "IPMDAR Schedule Performance Dataset (.zip)",
            Self::IpmdarCpd => "IPMDAR Contract Performance Dataset (.zip)",
            Self::Cpp => "CPP (.zip)",
            Self::Sdef => "SDEF (.sdef)",
            Self::Uncefact => "UN/CEFACT XML (.xml)",
            Self::Xlsx => "Spreadsheet (.xlsx)",
            Self::WbsXlsx => "WBS Spreadsheet (.xlsx)",
            Self::MspXml => "Microsoft Project XML (.xml)",
            Self::Mpx => "Microsoft Project MPX (.mpx)",
            Self::Mpp => "Microsoft Project (.mpp)",
        }
    }
    /// The format's tab: The standard one "Microsoft Project" choice for both of its types.
    fn tab_label(self) -> &'static str {
        match self {
            Self::MspXml | Self::Mpx | Self::Mpp => "Microsoft Project",
            other => other.label(),
        }
    }
    fn suffix(self) -> &'static str {
        match self {
            Self::IpmdarSpd | Self::IpmdarCpd | Self::Cpp => ".zip",
            Self::Sdef => ".sdef",
            Self::Uncefact => ".xml",
            Self::Xlsx | Self::WbsXlsx => ".xlsx",
            Self::MspXml => ".xml",
            Self::Mpx => ".mpx",
            Self::Mpp => ".mpp",
        }
    }
    fn stem(self) -> &'static str {
        match self {
            Self::WbsXlsx => "wbs",
            Self::IpmdarSpd => "ipmdar-schedule",
            Self::IpmdarCpd => "ipmdar-contract",
            Self::Cpp => "cpp",
            Self::MspXml | Self::Mpx | Self::Mpp => "msproject",
            _ => "project",
        }
    }
    /// The formats that read one project's activities, relationships and calendars into the staged import.
    #[cfg(test)]
    fn is_single_project_import(self) -> bool {
        matches!(self, Self::Sdef | Self::MspXml | Self::Mpx | Self::Mpp)
    }
    fn help(self, direction: Direction) -> &'static str {
        match (self, direction) {
            (Self::WbsXlsx, Direction::Export) => "Writes the open project's WBS as a workbook. An existing file is never replaced.",
            (Self::WbsXlsx, Direction::Import) => "Updates WBS names, parents and order in the open project. Keep the project ID and existing WBS codes as text. Rows left out stay as they are. Rows for another project or in the wrong shape are rejected. A shared project also needs permission to import workbooks and edit the WBS.",
            (Self::Cpp, _) => "Exports the saved, scheduled and summarized project as a ZIP. Pick a template and check the counts first. Nothing is written if there are unsaved changes, if the schedule or summary is missing or out of date, if linked projects are not fully included, if the package is over 16 MiB, or if an activity value does not fit (for example an As Late As Possible constraint, a template field that is empty or over 50 characters, or more than three shifts a day).",
            (Self::IpmdarSpd, _) => "Writes the saved schedule and the project baseline as an IPMDAR Schedule Performance Dataset 1.0 ZIP. Export only. Nothing is written if the project has not been scheduled, the schedule is out of date (schedule it first), a calendar has 24-hour lags, or the data does not fit the format.",
            (Self::IpmdarCpd, _) => "Writes an IPMDAR Contract Performance Dataset 1.0 from the saved earned-value inputs, the baseline's planned value and the budget-rate estimate at completion. Export only. Nothing is written if the project has no saved or up-to-date performance inputs, no completed activity, or figures in more than one currency. An activity with unknown figures is left out and named in the result.",
            (Self::Uncefact, _) => "Writes the saved schedule and the project baseline as a UN/CEFACT CostScheduleReportDocument XML file. Export only. The creation time is the time of the export (UTC). Nothing is written if the project has not been scheduled, the schedule is out of date, or the project has nothing the report can describe (for example no activities).",
            (Self::Sdef, Direction::Export) => "Writes the scheduled project as SDEF (Standard Data Exchange Format), as U.S. federal construction contracts ask for it: activities, calendars, links, progress, costs, early and late dates, float and its standard activity codes (WRKP, RESP, AREA, MODF, BIDI, PHAS, CATW, FOW). Nothing is written if the project is not scheduled, or has links to other projects, Start to Finish links, a duration over 999 days, an activity ID over ten characters, text outside printable ASCII, dates outside 1950 to 2049, or accepted leveling. Baselines stay in SAM.",
            (Self::Sdef, Direction::Import) => "Previews an SDEF file as one new project without resources. Commit Changes (F10) saves it. Anything that cannot be taken is rejected with the reason, and the preview rejects exactly what the import rejects.",
            (Self::Xlsx, Direction::Export) => "Writes the project as an Excel workbook: one worksheet per subject, or only a template's worksheets and columns. Nothing is written in the cases where an XER export would not write (baselines kept only in this workspace, accepted leveling, an out-of-date schedule, a project that came from SDEF or Microsoft Project). A SAM project also needs the export date and the currency code.",
            (Self::MspXml, Direction::Export) => "Writes Microsoft Project XML in the version you choose, with the project's resources, prices, assignments, baselines, notes, codes and fields. If the project has Level of Effort or WBS Summary activities, schedule it first. An existing file is never replaced.",
            (Self::MspXml, Direction::Import) => "Previews a Microsoft Project XML file as one new project with its resources, assignments, calendars, baselines and notes. SAM calculates the dates itself and says what it could not take. Commit Changes (F10) saves it. Nothing is imported if the file is damaged or gives two tasks the same activity ID.",
            // Run 7 C10 and X11: MPX is written as well as read, and the import reads resources,
            // assignments, calendars, the header, numeric field models and notes, so the old "import only, no
            // resources" help no longer described either page.
            (Self::Mpx, Direction::Export) => "Writes the open project as MPX: activities, relationships, calendars with exceptions, resources and assignments. The result line counts the notes written and left out. Nothing is written if the project has accepted leveling or the output file already exists.",
            (Self::Mpx, Direction::Import) => "Previews an MPX file as one new project with its header, calendars and exceptions, resources, assignments and the task and resource notes. Commit Changes (F10) saves it. Nothing is imported if the file has a recurring task, elapsed-time durations, a note that follows no task or resource, or repeated task IDs. A file with no base calendar gets a Standard calendar, and the result says so.",
            (Self::Mpp, Direction::Export) => "Writes the project as a Microsoft Project .mpp file with its resources, prices, assignments, baselines, notes, codes and fields. This computer does not need Microsoft Project. If the project has Level of Effort or WBS Summary activities, schedule it first. An existing file is never replaced.",
            (Self::Mpp, Direction::Import) => "Previews a Microsoft Project .mpp file (Project 98 to today) as one new project with its resources, assignments, calendars and notes. SAM reads the file on this computer and calculates the dates itself. Commit Changes (F10) saves it. Nothing is imported if the file is locked with a password or damaged.",
            (Self::Xlsx, Direction::Import) => "Previews an Excel workbook in SAM's own layout (tables or subjects; with a template, a workbook written from that template). The usual XER import rules apply to the data in the workbook; whatever cannot be taken is rejected, and the cell behind it is named. Review the projects and choose Commit Import to save them.",
        }
    }
}

/// The four calculation choices an import cannot establish from the file, as the XER and XML imports start them.
pub(crate) fn default_context() -> ImportContext {
    ImportContext {
        automatic_scheduling: false,
        level_during_scheduling: false,
        recalculate_assignment_costs: false,
        admin_use_assigned_calendar_conversions: true,
    }
}

/// A tab of the Import dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ImportTab {
    Sam,
    Xer,
    Xml,
    Other(Format),
}

/// The whole row of Import tabs; the one that was clicked, if it is not the current page, is the dialog to show next.
pub(crate) fn import_tabs(ui: &mut egui::Ui, current: ImportTab, path: &str, shared: bool) -> Option<Dialog> {
    let mut next = None;
    ui.horizontal_wrapped(|ui| {
        if !shared && !crate::app::in_tryout() && ui.selectable_label(current == ImportTab::Sam, tr("SAM project (.schd)")).clicked() && current != ImportTab::Sam {
            next = Some(Dialog::File { action: FileAction::Import, path: path.to_owned(), export_date: String::new(), currency: String::new(), xer_inputs_only: false, xer_preview: None });
        }
        if ui.selectable_label(current == ImportTab::Xer, tr("Source project (.xer)")).clicked() && current != ImportTab::Xer {
            next = Some(Dialog::ImportXer { path: path.to_owned(), encoding: "windows1252".into(), context: default_context(), manager_policy: None, globals: Default::default() });
        }
        if ui.selectable_label(current == ImportTab::Xml, tr("XML (.xml, .zip)")).clicked() && current != ImportTab::Xml {
            next = Some(Dialog::ImportXml { path: path.to_owned(), context: default_context() });
        }
        for format in IMPORT_FORMATS.into_iter().filter(|format| !matches!(format, Format::Mpx | Format::Mpp)) {
            // The standard behaviour offers one Microsoft Project choice and its types in a drop-down on the page;.mpp comes first.
            let on = current == ImportTab::Other(format) || (format == Format::MspXml && matches!(current, ImportTab::Other(Format::Mpx | Format::Mpp)));
            if ui.selectable_label(on, told(format.tab_label())).clicked() && !on {
                let format = if format == Format::MspXml { Format::Mpp } else { format };
                next = Some(Dialog::Formats(Box::new(Page::new(Direction::Import, format, path))));
            }
        }
    });
    next
}

/// The Export tabs of the formats on these pages. In the File dialog they sit beside the other export choices.
pub(crate) fn export_tabs(ui: &mut egui::Ui, current: Option<Format>, path: &str) -> Option<Dialog> {
    let mut next = None;
    for format in EXPORT_FORMATS.into_iter().filter(|f| !matches!(f, Format::MspXml | Format::Mpx)) {
        let on = current == Some(format) || (format == Format::Mpp && matches!(current, Some(Format::MspXml | Format::Mpx)));
        if ui.selectable_label(on, told(format.tab_label())).clicked() && !on {
            next = Some(Dialog::Formats(Box::new(Page::new(Direction::Export, format, path))));
        }
    }
    next
}

/// The Microsoft Project types: its own.mpp first and chosen, then XML (Export by version, each writes its own format,
/// sam_exchange::msp_xml::MspVersion) and MPX.
pub(crate) fn msp_types(direction: Direction) -> Vec<(&'static str, Format, Option<MspVersion>)> {
    match direction {
        Direction::Import => vec![("MPP", Format::Mpp, None), ("XML", Format::MspXml, None), ("MPX", Format::Mpx, None)],
        Direction::Export => std::iter::once(("MPP", Format::Mpp, None)).chain(MspVersion::ALL.iter().map(|v| (v.label(), Format::MspXml, Some(*v))))
.chain(std::iter::once(("MPX", Format::Mpx, None))).collect(),
    }
}

/// The Import page a chosen file name belongs to, when its extension names one of these formats.
pub(crate) fn import_page_for(path: &str) -> Option<Dialog> {
    let lower = path.trim().to_ascii_lowercase();
    let format = if lower.ends_with(".xlsx") {
        Format::Xlsx
    } else if lower.ends_with(".sdef") {
        Format::Sdef
    } else if lower.ends_with(".mpx") {
        Format::Mpx
    } else if lower.ends_with(".mpp") {
        Format::Mpp
    } else {
        return None;
    };
    Some(Dialog::Formats(Box::new(Page::new(Direction::Import, format, path))))
}

/// The file name with its extension replaced: an export keeps the folder and the base name the last page had.
fn retarget(from: &str, suffix: &str, fallback_stem: &str) -> String {
    // A folder (the path ends with a separator) takes the file inside it.
    if from.ends_with(['/', '\\']) {
        return PathBuf::from(from).join(format!("{fallback_stem}{suffix}")).display().to_string();
    }
    let old = PathBuf::from(from);
    let name = old.file_name().and_then(|s| s.to_str()).unwrap_or("");
    let base = [".schd", ".sam.json", ".csv", ".xer", ".xml", ".zip", ".sdef", ".xlsx", ".mpx", ".mpp"].iter().find_map(|s| name.strip_suffix(s)).unwrap_or(name);
    let base = if base.is_empty() { fallback_stem } else { base };
    old.with_file_name(format!("{base}{suffix}")).display().to_string()
}

pub(crate) fn read_bounded(path: &Path, cap: u64) -> Result<Vec<u8>, String> {
    let bytes = crate::files::read_capped(path, cap).map_err(|e| read_error(path, &e))?;
    if bytes.len() as u64 > cap {
        return Err(format!("{} is larger than {} MiB.", path.display(), cap / 1024 / 1024));
    }
    Ok(bytes)
}

/// Why a file could not be read, in words that name it (r19: an empty path said only ": The system cannot find the path
/// specified." in the five Import windows).
pub(crate) fn read_error(path: &Path, error: &std::io::Error) -> String {
    if path.as_os_str().is_empty() {
        "Choose the file to import first: type its path or use Browse.".into()
    } else {
        format!("Could not read {}: {error}", path.display())
    }
}

/// A template argument: a template file, or `builtin:NAME`.
fn load_template(spec: &str) -> Result<xlsx_template::Template, String> {
    match spec.strip_prefix("builtin:") {
        Some(name) => xlsx_template::builtin(name),
        None => xlsx_template::Template::parse(&read_bounded(Path::new(spec), sam_commands::MAX_FILE_BYTES)?),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Layout {
    Tables,
    Subjects,
    Compat,
    Template,
}

/// What an import preview found, kept until the planner imports or changes a setting.
#[derive(Debug)]
enum Preview {
    /// One project from SDEF, Microsoft Project XML or MPX: `lines` about this file, `more` about every such file.
    /// `sum` is the SHA-256 of the file.
    /// `apart`: every task SAM dates differently from the file.
    Single { document: Box<ProjectDocument>, sum: String, lines: Vec<String>, more: Vec<String>, apart: Vec<sam_exchange::msp_xml::Apart> },
    Xlsx {
        projects: Vec<(ProjectDocument, ImportReport)>,
        request: sam_commands::obs_import::FileRequest,
        approval: String,
        lines: Vec<String>,
    },
    Wbs { request: sam_commands::wbs_xlsx::Request, review: sam_commands::wbs_xlsx::Preview, origin: Option<String> },
}

#[derive(Debug)]
pub(crate) struct Page {
    direction: Direction,
    format: Format,
    path: String,
    /// "days" or "hours" (IPMDAR Schedule Performance Dataset).
    units: String,
    /// An optional metadata JSON file (IPMDAR) or template JSON file (UN/CEFACT).
    extra_file: String,
    export_date: String,
    currency: String,
    layout: Layout,
    /// A SAM XLSX template: a template file or `builtin:NAME`.
    template: String,
    context: ImportContext,
    preview: Option<Preview>,
    /// Whether the previewed project is already where it goes; `None` until that is known.
    held: Option<Option<Held>>,
    replace_shared: bool,
    cpp: crate::cpp_export_ui::Page,
    /// The Microsoft Project XML version an export writes (the standard Type list; XML 2002/3 by default as expected).
    msp_version: MspVersion,
}

/// What the page asks the dialog loop to do.
#[derive(Default)]
pub(crate) struct Outcome {
    pub(crate) close: bool,
    pub(crate) result: Option<Result<String, String>>,
    pub(crate) action: Option<Action>,
    pub(crate) replacement: Option<Dialog>,
}

/// One export written to `target`: the desktop calls the session's own writer (create-only, the crate's own sentences);
/// the browser builds the same bytes and downloads them under the name of `target`, with the same report.
fn write_out<R>(
    target: &Path,
    desktop: impl FnOnce(&Path) -> Result<R, String>,
    bytes: impl FnOnce() -> Result<(Vec<u8>, R), String>,
) -> Result<R, String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = bytes;
        desktop(target)
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = desktop;
        let (bytes, report) = bytes()?;
        crate::files::write_new(target, &bytes)?;
        Ok(report)
    }
}

/// The OBS an IPMDAR export names managers from: none when it cannot be read (as before); in the browser the export
/// waits while the server has not answered.
fn obs_for_export(app: &App) -> Result<Option<sam_domain::obs::Directory>, String> {
    match crate::obs_ui::load(app) {
        Err(e) if crate::dialogs::browser_call::is_busy(&e) => Err(e),
        answer => Ok(answer.ok()),
    }
}

/// True while a server call this window made is in flight: the window runs its button's code again until it ends.
fn replaying(ctx: &egui::Context) -> bool {
    ["wbs-preview", "excel-template", "obs-load", "shared-import-preview"].iter().any(|key| crate::dialogs::browser_call::working(ctx, key))
}

fn commit_wbs(
    app: &mut App,
    request: &sam_commands::wbs_xlsx::Request,
    review: &sam_commands::wbs_xlsx::Preview,
    origin: Option<&str>,
    ctx: &egui::Context,
) -> Result<String, String> {
    if app.session.as_ref().is_none_or(|session| session.dirty() || session.revision() != review.revision
        || session.document().input.project.id != review.project_id) || app.lan.dirty() || app.lan.busy()
    {
        return Err("The open project changed. Preview the workbook again.".into());
    }
    if let Some(origin) = origin {
        let (current_origin, id) = app.lan.target();
        if current_origin != origin || id != review.project_id || app.lan.group_active() {
            return Err("The shared destination changed. Preview the workbook again.".into());
        }
        let client = sam_lan_client::Client::from_env(origin)?;
        #[cfg(not(target_arch = "wasm32"))]
        ui_blocking!(client.commit_wbs_xlsx(&id, &sam_commands::wbs_xlsx::approval(request.clone(), &review.preview_sha256))
.map_err(|e| e.to_string()))?;
        // The browser sends it as a job; the window runs this again each frame until the server has answered.
        #[cfg(target_arch = "wasm32")]
        {
            let approval = sam_commands::wbs_xlsx::approval(request.clone(), &review.preview_sha256);
            crate::dialogs::browser_call::call("wbs-commit", || async move {
                client.commit_wbs_xlsx(&id, &approval).await.map(|_| ()).map_err(|e| e.to_string())
            })?;
        }
        if let Err(error) = app.start_shared_refresh(ctx) {
            return Ok(format!("Committed WBS changes. Refresh the project to see them ({error})."));
        }
    } else {
        let store = app.store.as_mut().ok_or("No workspace")?;
        sam_commands::wbs_xlsx::local(store, &review.project_id, request, Some(&review.preview_sha256))?;
        app.request(Action::Refresh, ctx);
    }
    Ok(format!("Committed {} WBS row changes.", review.changes.len()))
}

/// A project just read from a file as it is imported: with the baselines and the dates of the file. The preview said what comes with
/// it; a baseline that cannot be kept was named there.
pub(crate) fn imported_session(document: ProjectDocument) -> Result<sam_commands::Session, String> {
    let mut session = sam_commands::Session::new(document)?;
    sam_commands::msp_exchange::take_baselines(&mut session).ok();
    sam_commands::msp_exchange::first_dates(&mut session);
    Ok(session)
}

/// Where the project of the file goes there is one with its ID already, at `revision`: the file takes its place or is added as `copy`.
/// Nothing stored is replaced unless it is chosen.
#[derive(Clone, Debug)]
struct Held { revision: i64, copy: String, as_copy: bool }

impl Held {
    fn find(id: &str, stored: &[(String, i64)]) -> Result<Option<Self>, String> {
        let Some((_, revision)) = stored.iter().find(|(held, _)| held == id) else { return Ok(None) };
        let taken = stored.iter().map(|(id, _)| id.to_lowercase()).collect();
        Ok(Some(Self { revision: *revision, copy: sam_commands::xer_import_actions::free_copy_id(&taken, id)?, as_copy: true }))
    }

    fn choose(&mut self, ui: &mut egui::Ui, id: &str, server: bool) {
        crate::kit::row(ui, |ui| {
            let label = ui.label(trs(if server { format!("{id} is already on the server") } else { format!("{id} is already in this workspace") }));
            egui::ComboBox::from_id_salt("import-held").selected_text(if self.as_copy { tr("Add as copy") } else { tr("Replace Project") }).show_ui(ui, |ui| {
                ui.selectable_value(&mut self.as_copy, false, tr("Replace Project"));
                ui.selectable_value(&mut self.as_copy, true, tr("Add as copy"));
            }).response.labelled_by(label.id);
        });
        let copy = &self.copy;
        ui.label(trs(match (self.as_copy, server) {
            (false, _) => format!("Replace {id} (version {}). Revision History keeps the current project.", self.revision),
            (true, true) => format!("{id} is already on the server, so this copy is added as a new project {copy}."),
            (true, false) => format!("{id} is already in this workspace, so this copy is added as a new project {copy}. The stored project is not changed."),
        }));
        ui.add_space(crate::layout::SP_SM);
    }
}

/// The projects of the server with their versions. In the browser a job, as `put_on_server`.
fn on_server(origin: &str) -> Result<Vec<(String, i64)>, String> {
    let client = sam_lan_client::Client::from_env(origin)?;
    let start = || {
        let client = client.clone();
        crate::jobs::job!(move {
            crate::jobs::wait!(client.project_catalog()).map(|catalog| catalog.projects.into_iter().map(|p| (p.id, p.revision)).collect::<Vec<_>>()).map_err(|e| e.plain().to_owned())
        })
    };
    #[cfg(not(target_arch = "wasm32"))]
    { start()() }
    #[cfg(target_arch = "wasm32")]
    { crate::dialogs::browser_call::call("project-file-held", start) }
}

/// Puts a project read from a file on the server, as Copy to Cloud does, or in place of the one there when that was chosen. An ID the
/// server has already is no reason to stop: the copy gets the next free one, as in a workspace. The browser sends it as a job and
/// answers `BUSY` until the server has.
fn put_on_server(origin: &str, document: &ProjectDocument, sum: &str, held: Option<&Held>) -> Result<sam_commands::lan::BroughtIn, String> {
    let client = sam_lan_client::Client::from_env(origin)?;
    let start = || {
        let (client, document, sum, held) = (client.clone(), document.clone(), sum.to_owned(), held.cloned());
        crate::jobs::job!(move {
            let id = document.input.project.id.clone();
            let session = imported_session(document)?;
            // With its dates, where it has them already (a project from Microsoft Project).
            let file = if session.state().calculation.is_some() { session.whole_project_bytes()? } else { session.export_project_bytes()? };
            if let Some(there) = held.as_ref().filter(|there| !there.as_copy) {
                return crate::jobs::wait!(client.replace_with_file(file, there.revision, Some(&sum))).map_err(|error| if error.id_taken() { OLDER_SERVER.to_owned() } else { error.plain().to_owned() });
            }
            let (mut taken, mut name) = (std::collections::BTreeSet::from([id.to_lowercase()]), held.map(|there| there.copy));
            loop {
                match crate::jobs::wait!(client.bring_in(file.clone(), name.as_deref(), Some(&sum))) {
                    Ok(there) => return Ok::<_, String>(there),
                    Err(error) if error.status == Some(409) && taken.len() < 50 => {
                        taken.insert(name.as_deref().unwrap_or(&id).to_lowercase());
                        name = Some(sam_commands::xer_import_actions::free_copy_id(&taken, &id)?);
                    }
                    Err(error) => return Err(error.plain().to_owned()),
                }
            }
        })
    };
    #[cfg(not(target_arch = "wasm32"))]
    { start()() }
    #[cfg(target_arch = "wasm32")]
    { crate::dialogs::browser_call::call(TO_SERVER, start) }
}

const NOT_IMPORTED: &str = "Not imported:";
const OLDER_SERVER: &str = "This server has an older version of SAM, which cannot replace a project with this kind of file. Choose Add as copy, or ask for the server to be updated.";
/// The browser's job that puts a project on the server.
const TO_SERVER: &str = "project-file-import";

impl Page {
    pub(crate) fn path(&self) -> &str { &self.path }

    pub(crate) fn new(direction: Direction, format: Format, from_path: &str) -> Self {
        let path = match direction {
            Direction::Import => from_path.to_owned(),
            Direction::Export => retarget(from_path, format.suffix(), format.stem()),
        };
        Self {
            direction,
            format,
            path,
            units: "days".into(),
            extra_file: String::new(),
            // r28 walk G1: an export starts with today's date (this computer's clock) and the base currency.
            export_date: crate::date_picker::local_today().format("%Y-%m-%d").to_string(),
            currency: crate::rate_display::base_currency(),
            layout: Layout::Subjects,
            template: String::new(),
            // Microsoft Project moves the dates by itself after every change; a project from there goes on doing so (its Options and
            // Tools > Schedule have the choice). Nothing moves before the first change.
            context: ImportContext { automatic_scheduling: direction == Direction::Import && matches!(format, Format::MspXml | Format::Mpx | Format::Mpp), ..default_context() },
            preview: None,
            held: None,
            replace_shared: false,
            msp_version: MspVersion::Xml2002_3,
            cpp: Default::default(),
        }
    }

    /// The same page writing the Microsoft Project XML `version` (the wizard's Type list).
    pub(crate) fn with_msp_version(mut self, version: MspVersion) -> Self {
        self.msp_version = version;
        self
    }

    /// The Export page that File > Export opens in a shared project, where the File dialog's own pages are not offered.
    pub(crate) fn shared_export(workspace: &Path) -> Self {
        let folder = workspace.parent().unwrap_or(Path::new("."));
        Self::new(Direction::Export, Format::Xlsx, &folder.join("project.xlsx").display().to_string())
    }

    fn metadata(&self) -> Result<Metadata, String> {
        match self.extra_file.trim() {
            "" => Ok(Metadata::default()),
            file => Metadata::from_json(&read_bounded(Path::new(file), sam_commands::MAX_FILE_BYTES)?),
        }
    }

    fn uncefact_template(&self) -> Result<Template, String> {
        match self.extra_file.trim() {
            "" => Ok(Template::default()),
            file => Template::from_json(&read_bounded(Path::new(file), sam_commands::MAX_FILE_BYTES)?),
        }
    }

    fn export(&self, app: &App) -> Result<String, String> {
        FileAction::ExportSam.check_issue_draft(app.issue_draft_changed())?;
        let path = self.path.trim();
        if path.is_empty() {
            return Err("Choose a file name for the export.".into());
        }
        wizards::check_path(Direction::Export, path)?;
        let shared;
        let session = if app.lan.active() {
            shared = app.lan.saved_session()?;
            &shared
        } else {
            app.session.as_ref().ok_or("No open project")?
        };
        let target = Path::new(path);
        let notes = |notices: &[String]| if notices.is_empty() { String::new() } else { format!(" {}", notices.iter().map(|n| crate::lang::told(n)).collect::<Vec<_>>().join(" ")) };
        Ok(match self.format {
            Format::WbsXlsx => {
                write_out(target, |t| session.export_wbs_xlsx(t), || session.export_wbs_xlsx_bytes().map(|bytes| (bytes, ())))?;
                format!("Exported WBS workbook to {path}.")
            }
            Format::Cpp => return Err("Preview the CPP package before creating it.".into()),
            Format::IpmdarSpd => {
                let (units, metadata) = (Units::parse(&self.units)?, self.metadata()?);
                let obs = obs_for_export(app)?;
                let report = write_out(
                    target,
                    |t| session.export_ipmdar_spd_with_obs(t, units, &metadata, obs.as_ref()),
                    || session.export_ipmdar_spd_bytes(units, &metadata, obs.as_ref()),
)?;
                format!("Exported the IPMDAR Schedule Performance Dataset ({} bytes): {path}.{}", report.bytes, notes(&report.notices))
            }
            Format::IpmdarCpd => {
                let metadata = self.metadata()?;
                let obs = obs_for_export(app)?;
                let report = write_out(
                    target,
                    |t| session.export_ipmdar_cpd_with_obs(t, &metadata, obs.as_ref()),
                    || session.export_ipmdar_cpd_bytes(&metadata, obs.as_ref()),
)?;
                let left_out = if report.excluded.is_empty() { String::new() } else { format!(" {} activities were left out: {}.", report.excluded.len(), report.excluded.join("; ")) };
                format!("Exported the IPMDAR Contract Performance Dataset ({} work packages, {}, {} bytes): {path}.{left_out}{}", report.work_packages, report.currency, report.bytes, notes(&report.notices))
            }
            Format::Uncefact => {
                let (template, stamp) = (self.uncefact_template()?, sam_commands::uncefact_exchange::now_stamp()?);
                let report = write_out(target, |t| session.export_uncefact(t, &template, &stamp), || session.export_uncefact_bytes(&template, &stamp))?;
                format!("Exported UN/CEFACT XML ({} bytes): {path}.{}", report.bytes, notes(&report.notices))
            }
            Format::Sdef => {
                let report = write_out(target, |t| session.export_sdef(t), || session.export_sdef_bytes())?;
                let snapshots = if report.baselines_left_out == 0 { "" } else { " Baselines stayed in SAM." };
                let money = format!("Activity cost {}, cost to date {}.", report.activity_cost, report.cost_to_date);
                let mut said = vec![trs(format!(
                    "Exported SDEF ({} activities, {} relationships, {} calendars, {} bytes): {path}.{snapshots} {} values rounded to whole days, {} names shortened. {}",
                    report.activities, report.relationships, report.calendars, report.bytes, report.rounded_values, report.names_shortened, money
))];
                if !report.codes_missing.is_empty() {
                    said.push(trs(format!("The project has no activity codes {}, so those columns are blank.", report.codes_missing.join(", "))));
                }
                if report.constraints_simplified > 0 {
                    said.push(trs(format!("Start On and Finish On constraints written as start no earlier than and finish no later than, the nearest SDEF has: {}.", report.constraints_simplified)));
                }
                let left_out: Vec<String> = [
                    (report.expenses_left_out, format!("expenses ({})", report.expenses_left_out)),
                    (report.summaries_left_out, format!("WBS Summary activities ({})", report.summaries_left_out)),
                    (report.constraints_left_out, format!("constraints ({})", report.constraints_left_out)),
                    (report.dates_left_out, format!("expected finish, suspend, resume and external dates ({})", report.dates_left_out)),
                    (report.calendar_days_left_out, format!("calendar days with hours of their own ({})", report.calendar_days_left_out)),
                ].into_iter().filter(|(n, _)| *n > 0).map(|(_, text)| trs(text)).collect();
                if !left_out.is_empty() {
                    said.push(trs(format!("SDEF has no place for these, so they are not in the file: {}.", left_out.join(", "))));
                }
                said.push(tr("SAM's SDEF files have not been tried in a government system yet, so check the first one there.").to_owned());
                said.join(" ")
            }
            Format::Mpp | Format::MspXml => {
                // A name with the other kind's ending gets that kind: Microsoft Project goes by the ending.
                let named = |ending: &str| target.extension().is_some_and(|e| e.eq_ignore_ascii_case(ending));
                let version = if self.format == Format::Mpp { MspVersion::Xml2010 } else { self.msp_version };
                let (report, kind) = if named("mpp") || self.format == Format::Mpp && !named("xml") {
                    (write_out(target, |t| session.export_mpp(t), || session.export_mpp_bytes())?, ".mpp")
                } else {
                    (write_out(target, |t| session.export_msp_version(t, version), || session.export_msp_version_bytes(version))?, version.label())
                };
                let mut said = vec![trs(format!("Exported Microsoft Project {kind} ({} activities, {} summary tasks, {} relationships, {} calendars, {} bytes): {path}.",
                    report.activities, report.summary_tasks, report.relationships, report.calendars, report.bytes))];
                said.extend(report.remarks.into_iter().map(trs));
                said.join(" ")
            }
            Format::Mpx => {
                let report = write_out(target, |t| session.export_mpx(t, false), || session.export_mpx_bytes(false))?;
                format!(
                    "Exported MPX ({} activities, {} relationships, {} calendars, {} notes written, {} notes left out, {} bytes): {path}. {}",
                    report.activities, report.relationships, report.calendars, report.notes_written, report.notes_left_out, report.bytes, report.note
)
            }
            Format::Xlsx => {
                let (date, currency) = (self.export_date.trim(), self.currency.trim());
                let report = match self.layout {
                    Layout::Tables => write_out(target, |t| session.export_xlsx(t, date, currency), || session.export_xlsx_bytes(date, currency))?,
                    Layout::Subjects => write_out(target, |t| session.export_xlsx_subjects(t, date, currency), || session.export_xlsx_subjects_bytes(date, currency))?,
                    Layout::Compat => write_out(target, |t| session.export_xlsx_compat(t, date, currency), || session.export_xlsx_compat_bytes(date, currency))?,
                    Layout::Template => {
                        let template = self.workbook_template(app)?.ok_or("Choose an Excel template.")?;
                        write_out(target, |t| session.export_xlsx_template(t, date, currency, &template), || session.export_xlsx_template_bytes(date, currency, &template))?
                    }
                };
                format!("Exported the workbook ({} worksheets, {} bytes): {path}.", report.sheets.len(), report.bytes)
            }
        })
    }

    /// The preview of the chosen file: nothing is written; refuses exactly what the import refuses.
    /// Whether the project with this ID is already where the file's project goes. The browser try-out holds no stored projects.
    fn look(&self, app: &App, id: &str) -> Result<Option<Held>, String> {
        let stored = if crate::app::in_tryout() { Vec::new() }
            else if let Some(origin) = app.import_server() { on_server(&origin)? }
            else { app.store.as_ref().ok_or("No workspace")?.list()?.into_iter().map(|p| (p.id, p.revision)).collect() };
        Held::find(id, &stored)
    }

    fn check_import(&self, app: &App) -> Result<Preview, String> {
        let path = self.path.trim();
        if path.is_empty() {
            return Err("Choose the file to import.".into());
        }
        wizards::check_path(Direction::Import, path)?;
        let stored = || -> Result<std::collections::BTreeSet<String>, String> {
            // The browser try-out holds no stored projects: what comes in replaces the open project. A server says itself which IDs it has.
            if crate::app::in_tryout() || app.import_server().is_some() {
                return Ok(Default::default());
            }
            Ok(app.store.as_ref().ok_or("No workspace")?.list()?.into_iter().map(|p| p.id).collect())
        };
        let exists = "A project with that ID already exists. Import does not overwrite existing projects.";
        let bytes = read_bounded(Path::new(path), MAX_INPUT_BYTES)?;
        let sum = sam_domain::sha256(&bytes);
        match self.format {
            Format::Sdef | Format::MspXml | Format::Mpx | Format::Mpp => {
                use sam_exchange::msp_xml::Format as Msp;
                let chosen = match self.format { Format::Mpx => Msp::Mpx, Format::Mpp => Msp::Mpp, _ => Msp::Xml };
                // The file itself says which of the program's kinds it is.
                let kind = Msp::of_file(&bytes, chosen);
                let (imported, _) = if self.format == Format::Sdef { sam_commands::sdef_exchange::import_check(bytes, self.context.clone())? }
                    else { sam_commands::msp_exchange::import_check(kind, bytes, self.context.clone())? };
                let r = &imported.report;
                let mut lines = vec![format!("{} ({}): {} activities, {} relationships, {} calendars, {} summary tasks as WBS", r.project_id, r.format, r.activities, r.relationships, r.calendars, r.summary_tasks_as_wbs)];
                // How SAM reads every such file, and figures that say nothing about this one, fold away under the rest.
                let (mut more, own): (Vec<String>, Vec<String>) = r.notes.iter().cloned().partition(|note| sam_exchange::msp_xml::general_note(note));
                if self.format != Format::Sdef && kind != Msp::Mpx {
                    let held = format!("{} resources, {} assignments, {} rate rows and {} recurring exceptions", r.resources, r.assignments, r.rate_rows, r.recurring_exceptions);
                    if r.resources + r.assignments + r.rate_rows + r.recurring_exceptions > 0 { lines.push(held); } else { more.push(held); }
                }
                more.push(format!("{} bytes", r.source_bytes));
                // X11: MPX resources and the notes kept from records 71 and 51.
                if self.format != Format::Sdef && (kind == Msp::Mpx || kind == Msp::Mpp && r.activity_notes + r.resource_notes > 0) {
                    lines.push(format!("{} resources and {} assignments; notes kept: {} activity notebook notes, {} resource notes",
                        r.resources, r.assignments, r.activity_notes, r.resource_notes));
                }
                lines.extend(r.not_imported.iter().map(|(what, n)| format!("{NOT_IMPORTED} {what} ({n})")));
                if r.calculation_blockers.is_empty() {
                    lines.push("The schedule can be calculated.".into());
                } else {
                    lines.extend(r.calculation_blockers.iter().map(|b| format!("Schedule blocked: {b}")));
                }
                lines.extend(own);
                Ok(Preview::Single { document: Box::new(imported.document), sum, lines, more, apart: imported.apart })
            }
            Format::Xlsx => {
                let template = self.workbook_template(app)?;
                let (previews, report) = match &template {
                    None => sam_commands::xlsx_exchange::preview_workspace_xlsx(&bytes, self.context.clone())?,
                    Some(template) => sam_commands::xlsx_exchange::preview_workspace_xlsx_template(&bytes, template, self.context.clone())?,
                };
                if previews.is_empty() {
                    return Err("The workbook holds no project. Nothing was imported.".into());
                }
                if crate::app::in_tryout() {
                    // One project opens in memory (a workbook of several needs the company's workspace).
                    if previews.len() > 1 {
                        return Err(crate::app::tryout_locked("Importing a file of several projects at once").unwrap_or_default());
                    }
                    let Some(p) = previews.into_iter().next() else { return Err("The workbook holds no project. Nothing was imported.".into()) };
                    sam_commands::Session::new(p.document.clone()).map_err(|e| format!("Workbook: {e}. The workbook was not imported."))?;
                    let mut lines = vec![format!("{} bytes, {} worksheets, 1 project", report.workbook_bytes, report.sheets.len())];
                    lines.extend(report.notes.iter().cloned());
                    return Ok(Preview::Single { document: Box::new(p.document), sum, lines, more: Vec::new(), apart: Vec::new() });
                }
                let stored = stored()?;
                for p in &previews {
                    if stored.contains(&p.document.input.project.id) {
                        return Err(exists.into());
                    }
                    sam_commands::Session::new(p.document.clone()).map_err(|e| format!("Workbook: {e}. The workbook was not imported."))?;
                }
                let mut lines = vec![format!("{} bytes, {} worksheets, {} project(s)", report.workbook_bytes, report.sheets.len(), previews.len())];
                lines.extend(report.notes.iter().cloned());
                let request = sam_commands::obs_import::FileRequest {
                    source: sam_commands::obs_import::FileSource::Xlsx { bytes, template },
                    context: self.context.clone(),
                    expected_revisions: Default::default(), new_copies: Default::default(),
                };
                let review = request.preview_local_workbook(app.store.as_ref().ok_or("No workspace")?)?;
                lines.extend(review.notes);
                Ok(Preview::Xlsx {
                    projects: previews.into_iter().map(|p| (p.document, p.report)).collect(),
                    request, approval: review.preview_sha256, lines,
                })
            }
            Format::WbsXlsx => {
                let session = app.session.as_ref().ok_or("Open the destination project first.")?;
                if session.dirty() || app.lan.dirty() {
                    return Err("Commit or discard pending project changes before previewing a WBS workbook.".into());
                }
                let request = sam_commands::wbs_xlsx::Request { expected_revision: session.revision(), workbook: bytes };
                let id = &session.document().input.project.id;
                let (review, origin) = if app.lan.active() {
                    let (origin, active_id) = app.lan.target();
                    if id != &active_id || app.lan.group_active() { return Err("Open a single shared destination project.".into()); }
                    let client = sam_lan_client::Client::from_env(&origin)?;
                    #[cfg(not(target_arch = "wasm32"))]
                    let review = ui_blocking!(client.preview_wbs_xlsx(id, &request).map_err(|e| e.to_string()))?;
                    // The browser sends it as a job; the window runs this again each frame until the server answers.
                    #[cfg(target_arch = "wasm32")]
                    let review = {
                        let (id, request) = (id.clone(), request.clone());
                        crate::dialogs::browser_call::call("wbs-preview", || async move {
                            client.preview_wbs_xlsx(&id, &request).await.map_err(|e| e.to_string())
                        })?
                    };
                    (review, Some(origin))
                } else {
                    let current = sam_commands::lan::ProjectRevision { revision: session.revision(), state: session.state().clone() };
                    (sam_commands::wbs_xlsx::stage(current, &request)?.1, None)
                };
                Ok(Preview::Wbs { request, review, origin })
            }
            _ => Err("This format has no import.".into()),
        }
    }

    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui) -> Outcome {
        let mut out = Outcome::default();
        let exporting = self.direction == Direction::Export;
        crate::theme::heading(ui, if exporting { "Export" } else { "Import" });
        crate::kit::rule(ui);
        wizards::show(ui, self.direction);
        if exporting {
            ui.horizontal_wrapped(|ui| {
                // The browser offers the same formats as the desktop: its files are downloads (files.rs).
                let caption = if crate::menus::browser() { "SAM project, CSV, XER and XML..." } else { "SAM project, schedule table and source files..." };
                if ui.add(crate::kit::cmd(caption)).clicked() {
                    out.replacement = Some(Dialog::File { action: FileAction::ExportSam, path: retarget(&self.path, ".schd", "project"), export_date: String::new(), currency: String::new(), xer_inputs_only: false, xer_preview: None });
                }
                if let Some(next) = export_tabs(ui, Some(self.format), &self.path) {
                    out.replacement = Some(next);
                }
            });
        } else if let Some(next) = import_tabs(ui, ImportTab::Other(self.format), &self.path, app.import_server().is_some()) {
            out.replacement = Some(next);
        }
        // The standard Microsoft Project type drop-down.
        if matches!(self.format, Format::MspXml | Format::Mpx | Format::Mpp) {
            let types = msp_types(self.direction);
            let version = (self.direction == Direction::Export && self.format == Format::MspXml).then_some(self.msp_version);
            let mut chosen = (self.format, version);
            crate::kit::row(ui, |ui| {
                let caption = ui.label(tr("Type"));
                let shown = types.iter().find(|(_, f, v)| (*f, *v) == chosen).map_or("", |(name, _, _)| *name);
                egui::ComboBox::from_id_salt("msp-type").selected_text(word(shown)).show_ui(ui, |ui| {
                    for (name, format, v) in &types {
                        ui.selectable_value(&mut chosen, (*format, *v), word(*name));
                    }
                }).response.labelled_by(caption.id);
            });
            if chosen.0 != self.format {
                let mut next = Page::new(self.direction, chosen.0, &self.path);
                if let Some(v) = chosen.1 { next.msp_version = v; }
                out.replacement = Some(Dialog::Formats(Box::new(next)));
            } else if let Some(v) = chosen.1 {
                self.msp_version = v;
            }
        }
        if self.format == Format::Cpp {
            return self.cpp.show(app, ui, &mut self.path, out);
        }
        if exporting && app.lan.active() {
            ui.small(tr("This project is shared: the file is written from its saved version, not from edits you have not committed."));
        }
        // Once the file is read: is there a project with its ID where it goes? (A server is asked; the browser asks again each frame.)
        if let (Some(Preview::Single { document, .. }), None) = (&self.preview, &self.held) {
            match self.look(app, &document.input.project.id) {
                Err(error) if crate::dialogs::browser_call::is_busy(&error) => {}
                // What is wrong with the server is said when the project is put there.
                found => self.held = Some(found.unwrap_or_default()),
            }
        }
        if let Some(preview) = &self.preview {
            let mut change = false;
            if let (Preview::Single { document, .. }, Some(Some(held))) = (preview, &mut self.held) {
                held.choose(ui, &document.input.project.id, app.import_server().is_some());
            }
            match preview {
                Preview::Single { lines, more, apart, .. } => {
                    // What SAM has no place for is a long list of the file's own names: one line, which opens.
                    let (left_out, said): (Vec<&String>, Vec<&String>) = lines.iter().partition(|line| line.starts_with(NOT_IMPORTED));
                    for line in said { ui.label(told(line)); }
                    // The sentence above names a few; here is every one, with both dates.
                    if !apart.is_empty() {
                        ui.collapsing(trs(format!("All tasks with other dates: {}", apart.len())), |ui| {
                            // The task, its dates in the file and SAM's; with their hours where only those differ, and all of it under the pointer.
                            const WIDTHS: [f32; 3] = [150., 150., 150.];
                            let range = |[start, finish]: &[String; 2], hours: bool| {
                                let one = |text: &String| if hours { crate::gantt::display_date_time(text, false) } else { crate::gantt::display_date(text, false) };
                                format!("{} – {}", one(start), one(finish))
                            };
                            let row = |ui: &mut egui::Ui, cells: [String; 3], strong: bool| crate::kit::row(ui, |ui| for (cell, width) in cells.into_iter().zip(WIDTHS) {
                                let text = egui::RichText::new(cell);
                                ui.allocate_ui_with_layout(egui::vec2(width, ui.text_style_height(&egui::TextStyle::Body)), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                    crate::kit::set_min_width(ui, width);
                                    ui.add(egui::Label::new(if strong { text.strong() } else { text }).truncate());
                                });
                            }).response;
                            row(ui, [tr("Task").into(), tr("In the file").into(), tr("In SAM").into()], true);
                            let height = ui.text_style_height(&egui::TextStyle::Body);
                            egui::ScrollArea::vertical().max_height(220.).auto_shrink([false, true]).show_rows(ui, height, apart.len(), |ui, rows| for one in &apart[rows] {
                                let day = |text: &String| text.get(..10).map(str::to_owned);
                                let hours = one.file.iter().zip(&one.sam).all(|(a, b)| day(a) == day(b));
                                let time = |text: &String| crate::gantt::display_date_time(text, false);
                                row(ui, [one.task.clone(), range(&one.file, hours), range(&one.sam, hours)], false).on_hover_text(
                                    trs(format!("{}: {} to {} in the file, {} to {} in SAM", one.task, time(&one.file[0]), time(&one.file[1]), time(&one.sam[0]), time(&one.sam[1]))));
                            });
                        });
                    }
                    if !left_out.is_empty() {
                        ui.collapsing(trs(format!("Fields of the file that SAM does not use: {}", left_out.len())), |ui| for line in left_out { ui.label(line[NOT_IMPORTED.len()..].trim()); });
                    }
                    if !more.is_empty() {
                        ui.collapsing(tr("More about this import"), |ui| for line in more { ui.label(told(line)); });
                    }
                }
                Preview::Xlsx { projects, lines, .. } => {
                    lines.iter().for_each(|l| {
                        ui.label(l);
                    });
                    for (document, report) in projects {
                        ui.collapsing(trs(format!("{} - Data Date {}", report.project_id, crate::gantt::display_date_time(&document.input.project.data_date, false))), |ui| crate::dialogs::source_summary(ui, report));
                    }
                }
                Preview::Wbs { review, .. } => {
                    ui.label(trs(format!("Project {} · revision {} · {} changed rows", review.project_id, review.revision, review.changes.len())));
                    egui::ScrollArea::vertical().max_height(220.).show(ui, |ui| {
                        for change in &review.changes {
                            let label = |node: &sam_exchange::xlsx_wbs::Node| format!("{} · parent {} · position {}", node.name, node.parent.as_deref().unwrap_or("root"), node.position);
                            ui.label(trs(format!("{} · {}: {} to {}", change.workbook_row.map_or_else(|| "Row from the source file".into(), |row| format!("Row {row}")), change.after.code,
                                change.before.as_ref().map_or_else(|| "New".into(), label), label(&change.after))));
                        }
                    });
                }
            }
            if ui.add(crate::kit::cmd("Change the file or settings")).clicked() {
                change = true;
            }
            let (ok, cancel) = crate::dialogs::footer(ui, "Import Project");
            out.close = cancel;
            crate::dialogs::browser_call::show_working(ui);
            if ok || ["wbs-commit", TO_SERVER].iter().any(|job| crate::dialogs::browser_call::working(ui.ctx(), job)) {
                let held = self.held.as_ref().and_then(Option::as_ref);
                match preview {
                    // The server has not said yet whether it has the project.
                    Preview::Single { .. } if self.held.is_none() => {}
                    Preview::Single { document, sum, .. } => match app.import_server() {
                        Some(origin) => match put_on_server(&origin, document, sum, held) {
                            Ok(there) => {
                                let id = &document.input.project.id;
                                out.result = Some(Ok(if held.is_some_and(|held| !held.as_copy) { format!("Replaced {id}. Revision History keeps the version before.") }
                                    else if *id == there.project_id { format!("Created {id}.") } else { format!("{id} is already on the server, so this copy is added as a new project {}.", there.project_id) }));
                                out.action = Some(Action::OpenShared { origin, id: there.project_id });
                            }
                            Err(error) if crate::dialogs::browser_call::is_busy(&error) => {}
                            Err(error) => out.result = Some(Err(error)),
                        },
                        None if held.is_some_and(|held| !held.as_copy) => out.action = Some(Action::ReplaceWithDocument(document.clone())),
                        None => out.action = Some(Action::ImportDocument(document.clone())),
                    },
                    Preview::Xlsx { request, approval, .. } => out.action = Some(Action::CommitLocalWorkbook(Box::new(request.clone()), approval.clone())),
                    Preview::Wbs { request, review, origin } => {
                        out.result = Some(commit_wbs(app, request, review, origin.as_deref(), ui.ctx()))
.filter(|r| !matches!(r, Err(e) if crate::dialogs::browser_call::is_busy(e)));
                        out.close = out.result.as_ref().is_some_and(Result::is_ok);
                    }
                }
                out.close |= out.action.is_some();
            }
            if change {
                self.preview = None;
                self.held = None;
            }
            return out;
        }
        self.fields(app, ui);
        if exporting && self.format == Format::Sdef && app.session.as_ref().is_some_and(|s| !s.state().baselines.is_empty()) {
            ui.label(tr("SDEF includes the current schedule only. Your baselines stay in SAM."));
        }
        let (ok, cancel) = crate::dialogs::footer(ui, if exporting { "Save" } else { "Preview Import" });
        out.close = cancel;
        crate::dialogs::browser_call::show_working(ui);
        if ok || app.wizard_finishes || replaying(ui.ctx()) {
            if exporting {
                out.result = Some(self.export(app)).filter(|r| !matches!(r, Err(e) if crate::dialogs::browser_call::is_busy(e)));
            } else if self.format == Format::Xlsx && app.import_server().is_some() {
                let result = (|| {
                    let path = self.path.trim();
                    wizards::check_path(Direction::Import, path)?;
                    let bytes = read_bounded(Path::new(path), MAX_INPUT_BYTES)?;
                    let template = self.workbook_template(app)?;
                    let context = self.context.clone();
                    app.preview_shared_compat_import_from(move || Ok(sam_commands::obs_import::FileRequest {
                        source: sam_commands::obs_import::FileSource::Xlsx { bytes, template },
                        context,
                        expected_revisions: Default::default(), new_copies: Default::default(),
                    }), self.replace_shared)
                })();
                match result {
                    Ok(dialog) => out.replacement = Some(dialog),
                    Err(e) if crate::dialogs::browser_call::is_busy(&e) => {}
                    Err(e) => out.result = Some(Err(e)),
                }
            } else {
                match self.check_import(app) {
                    Ok(preview) => self.preview = Some(preview),
                    Err(e) if crate::dialogs::browser_call::is_busy(&e) => {}
                    Err(e) => out.result = Some(Err(e)),
                }
            }
        }
        out
    }

    fn workbook_template(&self, app: &App) -> Result<Option<xlsx_template::Template>, String> {
        let spec = self.template.trim();
        if spec.is_empty() { return Ok(None); }
        if spec.starts_with("shared:") || spec.starts_with("personal:") {
            let origin = app.import_server().unwrap_or_else(|| app.lan.target().0);
            if origin.is_empty() { return Err("Choose a template file; catalog templates are not available.".into()); }
            #[cfg(not(target_arch = "wasm32"))]
            return ui_blocking!([sam_commands::exchange_templates::ExcelTemplate] sam_lan_client::Client::from_env(&origin)?.excel_template(spec)).map(Some);
            // The browser asks as a job; the window runs this again each frame until the server answers.
            #[cfg(target_arch = "wasm32")]
            {
                let (client, spec) = (sam_lan_client::Client::from_env(&origin)?, spec.to_owned());
                return crate::dialogs::browser_call::call("excel-template", || async move { client.excel_template(&spec).await }).map(Some);
            }
        }
        load_template(spec).map(Some)
    }

    fn fields(&mut self, app: &App, ui: &mut egui::Ui) {
        let exporting = self.direction == Direction::Export;
        let native = app.session.as_ref().is_none_or(|s| s.document().source_xer.is_none());
        crate::layout::form_grid("exchange-format-fields").num_columns(2).show(ui, |ui| {
            let label = ui.label(match (crate::menus::browser(), exporting) {
                (true, false) => tr("File to bring in"),
                (true, true) => tr("File name"),
                _ => tr("Full file path"),
            });
            let kind = if exporting { crate::file_picker::Kind::Save } else { crate::file_picker::Kind::Open };
            crate::file_picker::path_box(ui, &mut self.path, kind, self.format.label(), 420.).labelled_by(label.id);
            ui.end_row();
            match (self.format, exporting) {
                (Format::IpmdarSpd, true) => {
                    let label = ui.label(tr("Duration units"));
                    egui::ComboBox::from_id_salt("ipmdar-units").selected_text(self.units.clone()).show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.units, "days".into(), tr("days"));
                        ui.selectable_value(&mut self.units, "hours".into(), tr("hours"));
                    }).response.labelled_by(label.id);
                    ui.end_row();
                    optional_file(ui, "Metadata file (optional)", &mut self.extra_file);
                }
                (Format::IpmdarCpd, true) => optional_file(ui, "Metadata file (optional)", &mut self.extra_file),
                (Format::Uncefact, true) => optional_file(ui, "Template file (optional)", &mut self.extra_file),
                (Format::Xlsx, true) => {
                    if native {
                        let label = ui.label(tr("Export date"));
                        ui.add(crate::date_picker::DateEdit::new(&mut self.export_date, crate::date_picker::Kind::Date).name("Export date")).labelled_by(label.id);
                        ui.end_row();
                        let label = ui.label(tr("Currency code"));
                        ui.add(egui::TextEdit::singleline(&mut self.currency).hint_text(tr("CAD"))).labelled_by(label.id);
                        ui.end_row();
                    }
                    let label = ui.label(tr("Layout"));
                    egui::ComboBox::from_id_salt("xlsx-layout")
.selected_text(match self.layout {
                            Layout::Tables => tr("XER tables, one worksheet each"),
                            Layout::Subjects => tr("One worksheet per subject"),
                            Layout::Compat => tr("Source template (export only)"),
                            Layout::Template => tr("A SAM template"),
                        })
.show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.layout, Layout::Compat, tr("Source template (export only)"));
                            ui.selectable_value(&mut self.layout, Layout::Tables, tr("XER tables, one worksheet each"));
                            ui.selectable_value(&mut self.layout, Layout::Subjects, tr("One worksheet per subject"));
                            ui.selectable_value(&mut self.layout, Layout::Template, tr("A SAM template"));
                        })
.response
.labelled_by(label.id);
                    ui.end_row();
                    if self.layout == Layout::Template {
                        template_field(ui, "Template (file or builtin:NAME)", &mut self.template);
                    }
                }
                (Format::Xlsx, false) => template_field(ui, "Template (optional)", &mut self.template),
                _ => {}
            }
        });
        // Under the fields, not among them: its words would push every field to the right.
        if !exporting && self.format == Format::Xlsx && app.import_server().is_some() {
            ui.checkbox(&mut self.replace_shared, tr("Review replacements for matching shared projects"));
        }
        if !exporting && self.format != Format::WbsXlsx {
            ui.add_space(crate::layout::SP_SM);
            crate::theme::strong(ui, tr("Local calculation choices"));
            ui.small(tr("These choices are not established by the imported file."));
            ui.checkbox(&mut self.context.automatic_scheduling, tr("Schedule automatically when a change affects dates"));
            ui.checkbox(&mut self.context.level_during_scheduling, tr("Level resources during scheduling"));
            ui.checkbox(&mut self.context.recalculate_assignment_costs, tr("Recalculate assignment costs after scheduling"));
            ui.checkbox(&mut self.context.admin_use_assigned_calendar_conversions, tr("Use assigned calendar conversion factors"));
        }
    }
}

fn optional_file(ui: &mut egui::Ui, text: &str, value: &mut String) {
    let label = ui.label(told(text));
    crate::file_picker::path_box(ui, value, crate::file_picker::Kind::Open, text, 420.).labelled_by(label.id);
    ui.end_row();
}

/// The template field: a typed path, a file picker beside it, and a choice of the built-in templates that fills the
/// field with `builtin:NAME`.
fn template_field(ui: &mut egui::Ui, text: &str, value: &mut String) {
    optional_file(ui, text, value);
    let label = ui.label(tr("Built-in template"));
    let chosen = value.strip_prefix("builtin:").unwrap_or("").to_owned();
    egui::ComboBox::from_id_salt("xlsx-builtin-template")
.selected_text(told(if chosen.is_empty() { "(none chosen)".to_owned() } else { chosen.clone() }))
.show_ui(ui, |ui| {
            for (name, _) in xlsx_template::BUILTIN.iter() {
                if ui.selectable_label(chosen == *name, word(*name)).clicked() {
                    *value = format!("builtin:{name}");
                }
            }
        })
.response
.labelled_by(label.id);
    ui.end_row();
    ui.small(tr("Use a SAM template file."));
    ui.end_row();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_export_keeps_the_folder_and_base_name_and_takes_the_formats_extension() {
        assert_eq!(retarget("C:\\plans\\job.sam.json", ".xlsx", "project"), "C:\\plans\\job.xlsx");
        // Compared as paths: on Windows the new name is joined with a backslash.
        assert_eq!(Path::new(&retarget("/x/job.xer", ".zip", "project")), Path::new("/x/job.zip"));
        assert!(retarget("/x/", ".sdef", "project").ends_with("project.sdef"));
    }

    #[test]
    fn workbook_export_starts_with_a_layout_sam_can_read() {
        let page = Page::new(Direction::Export, Format::Xlsx, "project.xer");
        assert_eq!(page.layout, Layout::Subjects);
        assert_eq!(page.path, "project.xlsx");
    }

    #[test]
    fn a_chosen_workbook_or_sdef_file_opens_its_own_import_page() {
        assert!(matches!(import_page_for("a.XLSX"), Some(Dialog::Formats(p)) if p.format == Format::Xlsx));
        assert!(matches!(import_page_for("a.sdef"), Some(Dialog::Formats(p)) if p.format == Format::Sdef));
        assert!(import_page_for("a.xer").is_none());
    }

    #[test]
    fn a_chosen_mpx_file_opens_the_mpx_page_and_xml_stays_with_compat_xml() {
        assert!(matches!(import_page_for("plan.MPX"), Some(Dialog::Formats(p)) if p.format == Format::Mpx));
        assert!(import_page_for("plan.xml").is_none());
        assert_eq!(Path::new(&retarget("/plans/job.mpx", ".xml", "project")), Path::new("/plans/job.xml"));
    }

    #[test]
    fn microsoft_project_is_an_import_and_export_page_and_mpx_is_import_only() {
        // MPX is exported too since C10 MPX.
        assert!(IMPORT_FORMATS.contains(&Format::MspXml) && IMPORT_FORMATS.contains(&Format::Mpx));
        assert!(EXPORT_FORMATS.contains(&Format::MspXml) && EXPORT_FORMATS.contains(&Format::Mpx));
        assert!(Format::MspXml.is_single_project_import() && Format::Mpx.is_single_project_import());
        assert!(!Format::Xlsx.is_single_project_import());
    }

    #[test]
    fn a_project_from_microsoft_project_goes_on_moving_its_dates_by_itself() {
        let automatic = |direction, format| Page::new(direction, format, "plan").context.automatic_scheduling;
        assert!([Format::Mpp, Format::MspXml, Format::Mpx].into_iter().all(|format| automatic(Direction::Import, format)));
        assert!(!automatic(Direction::Import, Format::Xlsx) && !automatic(Direction::Import, Format::Sdef));
    }

    #[test]
    fn the_cli_refusals_reach_the_dialog_in_the_shared_checks_own_words() {
        // The preview is the command line's own check (`sam_commands::msp_exchange::import_check`).
        for (format, bytes) in [(sam_exchange::msp_xml::Format::Xml, "not xml at all"), (sam_exchange::msp_xml::Format::Mpx, "nothing like an mpx file")] {
            let refused = sam_commands::msp_exchange::import_check(format, bytes.as_bytes().to_vec(), default_context());
            assert!(matches!(refused, Err(e) if !e.is_empty()));
        }
        // X11: MPX resources are read now; the import page says so.
        assert!(Format::Mpx.help(Direction::Import).contains("resources, assignments"));
        // The one thing both Microsoft Project files ask for (Session::export_msp): spans that Schedule gave.
        for format in [Format::Mpp, Format::MspXml] { assert!(format.help(Direction::Export).contains("Level of Effort or WBS Summary activities, schedule it first")); }
    }

    #[test]
    fn every_page_states_what_it_refuses() {
        for format in EXPORT_FORMATS {
            assert!(["nothing", "rejected", "never"].iter().any(|w| format.help(Direction::Export).to_lowercase().contains(w)), "{format:?}");
        }
        for format in IMPORT_FORMATS {
            assert!(["nothing", "rejected", "never"].iter().any(|w| format.help(Direction::Import).to_lowercase().contains(w)), "{format:?}");
        }
    }

    #[test]
    fn a_missing_template_file_is_a_plain_refusal_and_a_built_in_name_loads() {
        assert!(load_template("D:\\no\\such\\template.json").is_err());
        let name = xlsx_template::BUILTIN[0].0;
        assert!(load_template(&format!("builtin:{name}")).is_ok());
        assert!(load_template("builtin:nothing-like-this").is_err());
    }

    #[test]
    fn units_other_than_days_or_hours_are_refused_by_the_shared_parser() {
        assert!(Units::parse("weeks").is_err());
        assert!(Units::parse("hours").is_ok());
    }
}
