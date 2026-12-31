//! Summarize dialog (CONTROLS-011, desktop): the Tools > Summarize Project dialog over the reviewed
//! summarization commands (`sam_commands::summaries`). It shows what a summarization of the saved
//! project would hold (Preview: reads, writes nothing), stores it beside the document, clears it,
//! and shows the stored summary's report (current or stale, the changed rows) with the project,
//! WBS and resource rows, the period spreads and the custom-field roll-ups.
//!
//! A standalone project stores or clears through `Command::Summarize` / `Command::ClearSummary`
//! (an ordinary working-copy change: Undo reverts it, Commit saves it). A shared project sends the
//! same change to the server's `summary-preview` route, shows the server's Preview here, and Commit
//! sends exactly that Preview's approval with the expected revision (`lan/summaries.rs`).
//!
//! The row, spread and report text are pure functions of the stored values, kept apart from egui so
//! the unit tests at the end of this file read them without a window.
use crate::lang::{told, tr, trs, word};
#[cfg(target_arch = "wasm32")]
use sam_commands::SessionLocal as _;
use crate::{app::App, theme::*};
use eframe::egui;
use sam_commands::{Command, summaries};
use serde_json::Value;

/// Rows beyond this many are not drawn (the stored summary keeps every row).
pub const MAX_ROWS_SHOWN: usize = 500;

/// The period choices, as the stored `period` spells them (a financial calendar is added to it).
pub const CHOICES: [(&str, &str); 6] = [
    ("totals", "Totals"),
    ("week", "Week"),
    ("month", "Month"),
    ("quarter", "Quarter"),
    ("year", "Year"),
    ("financial_period", "Financial period"),
];

pub const SCOPE: &str = "Summarizes this project: totals at the data date, with labor and nonlabor hours spread over weeks, months, quarters, years or one financial calendar's periods. The summary is stored with this project only. Baseline and earned-value summaries and summaries across EPS, roles or all projects are not included.";

pub const COLUMNS: [&str; 14] = [
    "Row",
    "Activities (not started/in progress/completed)",
    "Start",
    "Finish",
    "Lowest float (h)",
    "Duration planned / remaining",
    "Labor h planned / actual / remaining",
    "Nonlabor h planned / actual / remaining",
    "Cost at completion",
    "Planned Start",
    "Planned Finish",
    "Planned Duration",
    "Duration % Complete",
    "Estimate Time to Complete (h)",
];

/// One drawn row: its kind (Project, WBS or Resource), identity, name and the cells under COLUMNS
/// (after the Row column); a materials entry, when there is one, is the last cell's neighbour.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub kind: &'static str,
    pub id: String,
    pub name: String,
    pub cells: Vec<String>,
}

fn txt(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn dash(s: String) -> String {
    if s.is_empty() { "-".into() } else { s }
}

fn items(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}

/// A whole number of working minutes in the user's Duration Format (fmtsweep; was "5h30m").
pub fn duration_text(minutes: &Value) -> String {
    match minutes.as_i64() {
        Some(m) => crate::rate_display::duration_minutes(m),
        None => "-".into(),
    }
}

/// Planned / actual / remaining of an hours value, or "-" when the summary holds none.
pub fn hours_text(hours: &Value) -> String {
    if hours.is_null() {
        return "-".into();
    }
    format!("{} / {} / {}", dash(txt(&hours["planned"])), dash(txt(&hours["actual"])), dash(txt(&hours["remaining"])))
}

/// One cost amount group: the total when every item is known in one currency, otherwise the known
/// amounts by currency and the count of unknown items (never a guessed total).
pub fn money_text(amounts: &Value) -> String {
    if amounts.is_null() {
        return "-".into();
    }
    let total = &amounts["total"];
    if !total.is_null() {
        return crate::rate_display::money(&txt(&total["currency"]), &txt(&total["amount"]));
    }
    let mut parts: Vec<String> = items(&amounts["known_by_currency"]).map(|k| crate::rate_display::money(&txt(&k["currency"]), &txt(&k["amount"]))).collect();
    let unknown = amounts["unknown_items"].as_u64().unwrap_or(0);
    if unknown > 0 {
        parts.push(trs(format!("{unknown} unknown")));
    }
    if parts.is_empty() { tr("none").into() } else { parts.join("; ") }
}

/// Material quantities as planned/actual/remaining per base unit (and resource when given).
pub fn materials_text(materials: &Value) -> String {
    let parts: Vec<String> = items(materials)
.map(|m| {
            let who = txt(&m["resource_id"]);
            let who = if who.is_empty() { String::new() } else { format!("{who} ") };
            format!("{who}{}: {}/{}/{}", txt(&m["base_unit"]), txt(&m["planned"]), txt(&m["actual"]), txt(&m["remaining"]))
        })
.collect();
    if parts.is_empty() { "-".into() } else { parts.join("; ") }
}

fn activity_cells(row: &Value) -> Vec<String> {
    let a = &row["activities"];
    vec![
        format!("{} ({}/{}/{})", txt(&a["total"]), txt(&a["not_started"]), txt(&a["in_progress"]), txt(&a["completed"])),
        dash(txt(&row["start"])),
        dash(txt(&row["finish"])),
        dash(txt(&row["lowest_total_float_hours"])),
        format!("{} / {}", duration_text(&row["planned_duration_sum_minutes"]), duration_text(&row["remaining_duration_sum_minutes"])),
        hours_text(&row["labor_hours"]),
        hours_text(&row["nonlabor_hours"]),
        money_text(&row["costs"]["at_completion"]),
        dash(txt(&row["performance"]["planned_start"])),
        dash(txt(&row["performance"]["planned_finish"])),
        duration_text(&row["performance"]["planned_duration_minutes"]),
        dash(txt(&row["performance"]["duration_percent_complete"])),
        dash(txt(&row["performance"]["estimate_time_to_complete_hours"])),
    ]
}

fn resource_cells(row: &Value) -> Vec<String> {
    let kind = txt(&row["resource_type"]);
    let hours = hours_text(&row["hours"]);
    let (labor, nonlabor) = match kind.to_ascii_lowercase().as_str() {
        "labor" => (hours, "-".to_owned()),
        "nonlabor" => ("-".to_owned(), hours),
        _ => ("-".to_owned(), "-".to_owned()),
    };
    let assignments = row["assignments"].as_u64().map_or_else(|| "-".to_owned(), |n| trs(if kind.eq_ignore_ascii_case("material") { format!("{n} material records") } else { format!("{n} assignments") }));
    let mut cells = vec![assignments, "-".into(), "-".into(), "-".into(), "-".into(), labor, nonlabor, money_text(&row["costs"]["at_completion"])];
    if kind.eq_ignore_ascii_case("material") {
        cells[4] = materials_text(&row["materials"]);
    }
    cells.resize(COLUMNS.len() - 1, "-".into());
    cells
}

/// The project row, every WBS row and every resource row of the summarized values.
pub fn rows(values: &Value) -> Vec<Row> {
    let mut out = vec![Row { kind: "Project", id: txt(&values["project_id"]), name: txt(&values["project_name"]), cells: activity_cells(&values["project"]) }];
    for w in items(&values["wbs"]) {
        out.push(Row { kind: "WBS", id: txt(&w["wbs_id"]), name: txt(&w["name"]), cells: activity_cells(&w["values"]) });
    }
    for r in items(&values["resources"]) {
        out.push(Row { kind: "Resource", id: txt(&r["resource_id"]), name: txt(&r["name"]), cells: resource_cells(r) });
    }
    out
}

/// "kind id" labels of the rows that carry period spreads, in row order, with the spread value.
pub fn spread_choices(values: &Value) -> Vec<(String, Value)> {
    let mut out = vec![];
    if !values["project"]["spreads"].is_null() {
        out.push(("Project".to_owned(), values["project"]["spreads"].clone()));
    }
    for w in items(&values["wbs"]).filter(|w| !w["values"]["spreads"].is_null()) {
        out.push((format!("WBS {}", txt(&w["wbs_id"])), w["values"]["spreads"].clone()));
    }
    for r in items(&values["resources"]).filter(|r| !r["spreads"].is_null()) {
        out.push((format!("Resource {}", txt(&r["resource_id"])), r["spreads"].clone()));
    }
    out
}

pub const SPREAD_COLUMNS: [&str; 7] = ["Bucket", "Start", "Finish", "Labor planned", "Labor remaining", "Nonlabor planned", "Nonlabor remaining"];

/// One line per bucket: its label and dates, then each hours series' value ("-" where the row has
/// no such series, as a resource shows only its own kind).
pub fn spread_rows(buckets: &Value, spreads: &Value) -> Vec<Vec<String>> {
    let at = |series: &Value, i: usize| series.get(i).map_or_else(|| "-".to_owned(), txt);
    items(buckets)
.enumerate()
.map(|(i, b)| {
            vec![
                txt(&b["label"]),
                dash(txt(&b["start"])),
                dash(txt(&b["finish"])),
                at(&spreads["labor"]["planned"], i),
                at(&spreads["labor"]["remaining"], i),
                at(&spreads["nonlabor"]["planned"], i),
                at(&spreads["nonlabor"]["remaining"], i),
            ]
        })
.collect()
}

/// The late and project-baseline dates of the project row and each WBS row (with its WBS level), one line
/// per row that has any of them (CONTROLS-011). Summaries stored before these values existed show none.
pub fn date_lines(values: &Value) -> Vec<String> {
    let line = |label: String, row: &Value| -> Option<String> {
        let parts: Vec<String> = [("late_start", "Late Start"), ("late_finish", "Late Finish"), ("baseline_start", "BL Project Start"), ("baseline_finish", "BL Project Finish")]
.iter()
.filter(|(key, _)| !row[*key].is_null())
.map(|(key, words)| format!("{} {}", tr(words), txt(&row[*key])))
.collect();
        (!parts.is_empty()).then(|| format!("{label}: {}", parts.join(", ")))
    };
    let mut out: Vec<String> = line(tr("Project").into(), &values["project"]).into_iter().collect();
    for w in items(&values["wbs"]) {
        let level = w["level"].as_u64().map_or_else(String::new, |n| format!(" ({})", trs(format!("Level {n}"))));
        out.extend(line(format!("{}{level}", trs(format!("WBS {}", txt(&w["wbs_id"])))), &w["values"]));
    }
    out
}

/// The custom-field roll-ups of one project or WBS row, one line per field, or the reason they
/// are unavailable. Empty when the project defines no fields.
pub fn custom_lines(row: &Value) -> Vec<String> {
    if let Some(reason) = row["custom_fields_unavailable"].as_str() {
        return vec![trs(format!("Custom fields unavailable: {reason}"))];
    }
    items(&row["custom_fields"])
.map(|f| {
            let mut line = trs(format!("{} ({}): set on {} activities", txt(&f["name"]), word(txt(&f["data_type"])), txt(&f["set_count"])));
            let more = [("sum", trs(format!("sum {}", txt(&f["sum"])))), ("earliest", trs(format!("earliest {}", txt(&f["earliest"])))), ("latest", trs(format!("latest {}", txt(&f["latest"]))))];
            for (_, said) in more.into_iter().filter(|(key, _)| !f[*key].is_null()) {
                line.push_str(&format!(", {said}"));
            }
            line
        })
.collect()
}

/// A stored period in words ("financial_period:FY" is the calendar FY's periods).
pub fn period_text(period: &str) -> String {
    if let Some((_, calendar)) = period.split_once(':') {
        return format!("Financial period, calendar {calendar}");
    }
    CHOICES.iter().find(|(key, _)| *key == period).map_or_else(|| period.to_owned(), |(_, words)| (*words).to_owned())
}

/// The reviewed Change for a chosen period. A financial period needs a calendar.
pub fn change_for(choice: usize, calendar: &str) -> Result<summaries::Change, String> {
    let (key, _) = CHOICES.get(choice).ok_or("Choose a summarization period.")?;
    if *key == "financial_period" {
        if calendar.is_empty() {
            return Err("This project has no financial calendar. Add a financial period first (Administer > Financial Periods), or choose another period.".into());
        }
        return Ok(summaries::Change::Summarize { period: Some((*key).into()), financial_calendar: Some(calendar.into()) });
    }
    Ok(summaries::Change::Summarize { period: Some((*key).into()), financial_calendar: None })
}

/// The command a standalone project runs for a chosen period.
pub fn command_for(choice: usize, calendar: &str) -> Result<Command, String> {
    match change_for(choice, calendar)? {
        summaries::Change::Summarize { period, financial_calendar } => Ok(Command::Summarize {
            period: match (period, financial_calendar) {
                (Some(p), Some(c)) => Some(format!("{p}:{c}")),
                (p, _) => p,
            },
        }),
        summaries::Change::ClearSummary => Ok(Command::ClearSummary),
    }
}

/// The words of a report: whether a summary is stored, current or stale, and why.
pub fn report_lines(report: &Value) -> Vec<String> {
    if let Some(reason) = report["unavailable"].as_str() {
        return vec![format!("The stored summary is unavailable: {reason}"), format!("Records kept unchanged: {}", txt(&report["records_retained"]))];
    }
    let mut lines = vec![];
    // r18: the byte count is said only when it matters, near the largest size a project may grow to (it read "Project size
    // 7104 of 16777216 bytes allowed" on every project).
    let (bytes, limit) = (report["state_bytes"].as_u64().unwrap_or(0), report["state_limit_bytes"].as_u64().unwrap_or(0));
    let size = (limit > 0 && bytes.saturating_mul(5) >= limit.saturating_mul(4))
.then(|| format!("This project is near the largest size SAM keeps ({:.1} MB of {:.1} MB): a stored summary adds to it.", bytes as f64 / 1_048_576., limit as f64 / 1_048_576.));
    if report["stored"].is_null() {
        lines.push("No summary is stored for this project.".into());
        lines.extend(size);
        return lines;
    }
    let stored = &report["stored"];
    lines.push(format!("Stored summary: {}, from saved revision {}", period_text(&txt(&stored["period"])), txt(&stored["source_revision"])));
    if report["current"].as_bool() == Some(true) {
        lines.push("Current: the stored values equal a fresh summarization of the saved project.".into());
    } else {
        lines.push("Stale: the project no longer gives the stored values.".into());
        lines.extend(items(&report["stale_reasons"]).map(|r| format!("  - {}", txt(r))));
        let changed: Vec<String> = items(&report["changed_rows"]).map(txt).collect();
        if !changed.is_empty() {
            lines.push(format!("  Changed rows: {}", changed.join(", ")));
        }
    }
    lines.extend(size);
    lines
}

/// The values a report or preview holds: the stored record's `values` for a report, the values
/// themselves for a Preview.
pub fn stored_values(report: &Value) -> Option<&Value> {
    let values = &report["stored"]["values"];
    if values.is_null() { None } else { Some(values) }
}

/// What the Summarize dialog remembers between frames.
#[derive(Debug)]
pub struct Draft {
    pub choice: usize,
    pub calendar: String,
    /// The read-only Preview (what Summarize would store), or why it cannot be computed.
    pub preview: Option<Result<Value, String>>,
    /// The stored summary's report and the revision it was read at.
    pub report: Option<(i64, Result<Value, String>)>,
    pub spread: usize,
    pub confirm_clear: bool,
    /// Opened from Delete Project Summaries: only the stored summary and its removal are shown.
    pub delete_only: bool,
}

impl Draft {
    pub fn new(calendars: Vec<String>) -> Self {
        Self { choice: 0, calendar: calendars.into_iter().next().unwrap_or_default(), preview: None, report: None, spread: 0, confirm_clear: false, delete_only: false }
    }
}

/// Tools > Summarize > All Projects (the 25.12 release keeps it live with no project open, C07 c07-tools-menu-reports-noproj;
/// screens2): every project of this workspace file summarized at one period and committed, each as its own revision.
#[derive(Debug, Default)]
pub struct AllDraft {
    pub choice: usize,
    /// One line per project after a run: its new revision, or why it was left as it was.
    pub results: Vec<String>,
}

/// The period a project is summarized at by All Projects: the chosen one; a financial period uses the project's first
/// financial calendar, and a project with none is refused with change_for's words.
pub fn all_projects_command(choice: usize, calendars: &[String]) -> Result<Command, String> {
    command_for(choice, calendars.first().map_or("", String::as_str))
}

/// One project of All Projects: its saved revision summarized and committed as the next revision.
fn summarize_and_commit(store: &mut sam_storage::Workspace, id: &str, choice: usize) -> Result<i64, String> {
    let mut session = sam_commands::Session::open(store, id)?;
    let command = all_projects_command(choice, &calendars_of(&session))?;
    session.execute(command)?;
    session.save(store)
}

/// The financial calendars of the open project, by ID.
pub fn calendars_of(session: &sam_commands::Session) -> Vec<String> {
    sam_domain::finance::read(session.document())
.map(|records| records.iter().filter_map(|r| if let sam_domain::finance::Record::Calendar { id, .. } = r { Some(id.clone()) } else { None }).collect())
.unwrap_or_default()
}

fn table(ui: &mut egui::Ui, id: &str, heads: &[&str], body: Vec<Vec<String>>) {
    egui::ScrollArea::both().id_salt(id).max_height(220.).show(ui, |ui| {
        crate::layout::table_grid(id).striped(true).num_columns(heads.len()).show(ui, |ui| {
            for h in heads {
                crate::theme::strong(ui, *h);
            }
            ui.end_row();
            for row in body {
                for cell in row {
                    ui.label(cell);
                }
                ui.end_row();
            }
        });
    });
}

fn show_values(ui: &mut egui::Ui, id: &str, values: &Value, spread: &mut usize) {
    let all = rows(values);
    if all.len() > MAX_ROWS_SHOWN {
        ui.colored_label(COPPER_TEXT, trs(format!("Showing the first {MAX_ROWS_SHOWN} of {} rows. The summary keeps every row.", all.len())));
    }
    let body: Vec<Vec<String>> = all
.iter()
.take(MAX_ROWS_SHOWN)
.map(|r| {
            let mut cells = vec![format!("{} {} {}", tr(r.kind), r.id, r.name).trim_end().to_owned()];
            cells.extend(r.cells.iter().cloned());
            cells
        })
.collect();
    table(ui, &format!("{id}-rows"), &COLUMNS, body);
    let choices = spread_choices(values);
    if !choices.is_empty() {
        *spread = (*spread).min(choices.len() - 1);
        crate::kit::row(ui, |ui| {
            ui.label(tr("Spread of"));
            egui::ComboBox::from_id_salt(format!("{id}-spread")).selected_text(word(choices[*spread].0.clone())).show_ui(ui, |ui| {
                for (i, (label, _)) in choices.iter().enumerate() {
                    ui.selectable_value(spread, i, told(label.clone()));
                }
            }).response.accessible_name(tr("Spread of"));
            ui.label(trs(format!("by {}", period_text(&txt(&values["period"])))));
        });
        table(ui, &format!("{id}-spread-table"), &SPREAD_COLUMNS, spread_rows(&values["buckets"], &choices[*spread].1));
    }
    let dates = date_lines(values);
    if !dates.is_empty() {
        crate::theme::strong(ui, tr("Late and baseline dates"));
        for line in dates.iter().take(MAX_ROWS_SHOWN) {
            ui.label(line);
        }
    }
    let mut fields = custom_lines(&values["project"]);
    for w in items(&values["wbs"]) {
        fields.extend(custom_lines(&w["values"]).into_iter().map(|l| format!("{}: {l}", trs(format!("WBS {}", txt(&w["wbs_id"]))))));
    }
    if !fields.is_empty() {
        crate::theme::strong(ui, tr("Custom fields"));
        for line in fields.iter().take(MAX_ROWS_SHOWN) {
            ui.label(line);
        }
    }
}

enum Do {
    Preview,
    Store,
    Clear,
    Refresh,
    SharedCommit,
    SharedDiscard,
}

impl App {
    /// Tools > Summarize > All Projects: the period, then Summarize commits each project's summary (SAM's per-project
    /// summary, as Summarize Project stores it) and lists what happened to each project.
    pub fn summarize_all_body(&mut self, ui: &mut egui::Ui, d: &mut AllDraft) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Summarize All Projects");
        ui.label(tr("Summarizes every project in this workspace for the period chosen and saves each summary with its project. Undo does not reach a saved summary; Clear in Summarize Project removes one afterwards."));
        crate::kit::row(ui, |ui| {
            ui.label(tr("Period"));
            egui::ComboBox::from_id_salt("summarize-all-period").selected_text(word(CHOICES[d.choice].1)).show_ui(ui, |ui| {
                for (i, (_, words)) in CHOICES.iter().enumerate() {
                    ui.selectable_value(&mut d.choice, i, told(*words));
                }
            }).response.accessible_name(tr("Period"));
        });
        if CHOICES[d.choice].0 == "financial_period" {
            ui.label(tr("Each project is summarized by its own first financial calendar; a project with none is reported as not summarized."));
        }
        let mut outcome = None;
        let mut close = false;
        crate::kit::row(ui, |ui| {
            if crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "Summarize"), |ui: &mut eframe::egui::Ui| ui.add_enabled(!self.lan.active() && self.store.is_some(), crate::kit::cmd("Summarize"))).clicked() {
                outcome = Some(self.summarize_all_projects(d.choice).map(|lines| {
                    let done = lines.iter().filter(|l| l.contains(": summarized, revision ")).count();
                    d.results = lines;
                    format!("{done} project(s) summarized and committed.")
                }));
            }
            close = crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked();
        });
        for line in &d.results {
            ui.label(told(line));
        }
        (close, outcome)
    }

    /// Summarizes and commits every project of the workspace file. Refused while a project open here has changes not
    /// committed (its summary would be stored under unsaved work). Projects open here are read again afterwards.
    pub(crate) fn summarize_all_projects(&mut self, choice: usize) -> Result<Vec<String>, String> {
        if self.lan.active() {
            return Err("Summarize All Projects works on this workspace file; a shared project is summarized with Summarize Project.".into());
        }
        if self.dirty() {
            return Err("Commit or undo the open projects' changes first: All Projects commits each project's summary. Nothing was summarized.".into());
        }
        let store = self.store.as_mut().ok_or("No workspace is open")?;
        let mut lines = Vec::new();
        for project in store.list()? {
            let id = project.id.clone();
            lines.push(match summarize_and_commit(store, &id, choice) {
                Ok(revision) => format!("{id}: summarized, revision {revision}"),
                Err(why) => format!("{id}: not summarized: {why}"),
            });
        }
        // The open projects show their new revisions.
        let store = self.store.as_ref().ok_or("No workspace is open")?;
        if let Some(open) = self.session.as_ref().map(|s| s.document().input.project.id.clone()) {
            self.session = Some(sam_commands::Session::open(store, &open)?);
        }
        for (id, session) in self.open_projects.other.iter_mut() {
            *session = sam_commands::Session::open(store, id)?;
        }
        if self.session.is_some() {
            self.update_open_project_row();
            self.refresh_layout();
        }
        Ok(lines)
    }

    /// Project > Delete Project Summaries: names the stored summary and removes it on one confirm.
    fn delete_summaries_body(&mut self, ui: &mut egui::Ui, d: &mut Draft) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Delete Project Summaries");
        let Some(session) = &self.session else {
            return (true, None);
        };
        let busy = self.lan.busy();
        let editable = !self.lan.active() || self.lan.can_edit();
        let revision = session.revision();
        if d.report.as_ref().is_none_or(|(at, _)| *at != revision) {
            d.report = Some((revision, summaries::report(session)));
        }
        ui.label(tr("Removes the summary stored with this project. Activities, costs and every other record stay as they are."));
        crate::kit::rule(ui);
        let stored = matches!(&d.report, Some((_, Ok(r))) if !r["stored"].is_null());
        match &d.report {
            Some((_, Ok(report))) => {
                for line in report_lines(report) {
                    ui.label(told(line));
                }
            }
            Some((_, Err(e))) => {
                ui.colored_label(CRITICAL, told(e));
            }
            None => {}
        }
        crate::kit::rule(ui);
        let mut act = None;
        let mut close = false;
        if d.confirm_clear && stored {
            ui.colored_label(COPPER_TEXT, tr("Delete the stored summary?"));
        }
        crate::kit::row(ui, |ui| {
            if d.confirm_clear && stored {
                if ui.add(crate::kit::cmd("Delete it")).clicked() {
                    d.confirm_clear = false;
                    act = Some(Do::Clear);
                }
                if ui.add(crate::kit::cmd("Keep it")).clicked() {
                    d.confirm_clear = false;
                }
            } else if ui.add_enabled(stored && editable && !busy, crate::kit::cmd("Delete Summary...")).on_disabled_hover_text(tr("No summary is stored for this project.")).clicked() {
                d.confirm_clear = true;
            }
            close = crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked();
        });
        let mut outcome = None;
        if matches!(act, Some(Do::Clear)) {
            outcome = Some(self.clear_stored_summary());
            d.report = None;
        }
        (close, outcome)
    }

    pub fn summarize_body(&mut self, ui: &mut egui::Ui, d: &mut Draft) -> (bool, Option<Result<String, String>>) {
        let Some(session) = &self.session else {
            return (true, None);
        };
        if d.delete_only {
            return self.delete_summaries_body(ui, d);
        }
        crate::theme::heading(ui, "Summarize Project");
        ui.label(told(SCOPE));
        let shared = self.lan.active();
        let editable = !shared || self.lan.can_edit();
        let busy = self.lan.busy();
        if !editable {
            ui.colored_label(COPPER_TEXT, tr("View only: this account cannot edit the shared project."));
        }
        // The stored summary's report, read again whenever the saved revision changes or on Refresh.
        let revision = session.revision();
        if d.report.as_ref().is_none_or(|(at, _)| *at != revision) {
            d.report = Some((revision, summaries::report(session)));
        }
        let calendars = calendars_of(session);
        let mut act: Option<Do> = None;
        crate::kit::rule(ui);
        crate::kit::row(ui, |ui| {
            ui.label(tr("Period"));
            egui::ComboBox::from_id_salt("summarize-period").selected_text(word(CHOICES[d.choice].1)).show_ui(ui, |ui| {
                for (i, (_, words)) in CHOICES.iter().enumerate() {
                    if ui.selectable_value(&mut d.choice, i, told(*words)).changed() {
                        d.preview = None;
                    }
                }
            }).response.accessible_name(tr("Period"));
            if CHOICES[d.choice].0 == "financial_period" {
                ui.label(tr("Calendar"));
                if d.calendar.is_empty() {
                    if let Some(first) = calendars.first() {
                        d.calendar = first.clone();
                    }
                }
                let shown = if d.calendar.is_empty() { "No financial calendar".to_owned() } else { d.calendar.clone() };
                egui::ComboBox::from_id_salt("summarize-calendar").selected_text(word(shown)).show_ui(ui, |ui| {
                    for c in &calendars {
                        if ui.selectable_value(&mut d.calendar, c.clone(), c.clone()).changed() {
                            d.preview = None;
                        }
                    }
                }).response.accessible_name(tr("Calendar"));
            }
        });
        let shared_ready = self.lan.summary_preview().is_some();
        let needs_calendar = CHOICES[d.choice].0 == "financial_period" && d.calendar.is_empty();
        if needs_calendar {
            ui.colored_label(COPPER_TEXT, tr("This project has no financial calendar. Add one under Admin > Financial Periods, or choose another period."));
        }
        let stored_now = matches!(&d.report, Some((_, Ok(r))) if !r["stored"].is_null());
        crate::kit::row(ui, |ui| {
            if ui.add_enabled(!busy && !needs_calendar, crate::kit::cmd("Preview")).on_hover_text(tr("Shows what Summarize would store. Writes nothing.")).clicked() {
                act = Some(Do::Preview);
            }
            let label = if shared { "Preview on the server" } else { "Summarize" };
            if ui.add_enabled(editable && !busy && !shared_ready && !needs_calendar, egui::Button::new(told(label))).clicked() {
                act = Some(Do::Store);
            }
            if ui.add_enabled(editable && !busy && !shared_ready && stored_now, crate::kit::cmd("Clear stored summary")).on_disabled_hover_text(tr("No summary is stored for this project.")).clicked() {
                d.confirm_clear = true;
            }
            if ui.add_enabled(!busy, crate::kit::cmd("Refresh")).clicked() {
                act = Some(Do::Refresh);
            }
        });
        if d.confirm_clear && stored_now {
            ui.colored_label(COPPER_TEXT, tr("Remove the stored summary? Nothing else in the project changes."));
            crate::kit::row(ui, |ui| {
                if ui.add(crate::kit::cmd("Clear it")).clicked() {
                    d.confirm_clear = false;
                    act = Some(Do::Clear);
                }
                if ui.add(crate::kit::cmd("Keep it")).clicked() {
                    d.confirm_clear = false;
                }
            });
        }
        if shared {
            if let Some(report) = self.lan.summary_preview() {
                crate::kit::rule(ui);
                crate::theme::strong(ui, tr("The server's Preview (nothing is saved until you Commit it)"));
                for line in report_lines(report) {
                    ui.label(told(line));
                }
                if let Some(values) = stored_values(report) {
                    show_values(ui, "summarize-shared", values, &mut d.spread);
                } else {
                    ui.label(tr("Committing it removes the stored summary."));
                }
                crate::kit::row(ui, |ui| {
                    if ui.add_enabled(!busy, crate::kit::cmd("Commit to the shared project")).clicked() {
                        act = Some(Do::SharedCommit);
                    }
                    if ui.add_enabled(!busy, crate::kit::cmd("Discard Preview")).clicked() {
                        act = Some(Do::SharedDiscard);
                    }
                });
            }
        }
        if let Some(preview) = &d.preview {
            crate::kit::rule(ui);
            crate::theme::strong(ui, tr("Preview: what Summarize would store"));
            match preview {
                Ok(values) => show_values(ui, "summarize-preview", values, &mut d.spread),
                Err(e) => {
                    ui.colored_label(CRITICAL, told(e));
                }
            }
        }
        crate::kit::rule(ui);
        crate::theme::strong(ui, tr("Stored summary"));
        match &d.report {
            Some((_, Ok(report))) => {
                for line in report_lines(report) {
                    ui.label(told(line));
                }
                if let Some(values) = stored_values(report) {
                    show_values(ui, "summarize-stored", values, &mut d.spread);
                }
            }
            Some((_, Err(e))) => {
                ui.colored_label(CRITICAL, told(e));
            }
            None => {}
        }
        let mut outcome = None;
        match act {
            Some(Do::Preview) => {
                let period = change_for(d.choice, &d.calendar).and_then(|c| match c {
                    summaries::Change::Summarize { period, financial_calendar } => Ok(match (period, financial_calendar) {
                        (Some(p), Some(c)) => format!("{p}:{c}"),
                        (p, _) => p.unwrap_or_else(|| "totals".into()),
                    }),
                    summaries::Change::ClearSummary => Err("Choose a period.".into()),
                });
                d.preview = Some(period.and_then(|p| summaries::compute_period(session, &p)));
            }
            Some(Do::Refresh) => {
                d.report = Some((revision, summaries::report(session)));
                d.preview = None;
            }
            Some(Do::Store) => {
                outcome = Some(self.store_summary(d));
                d.report = None;
            }
            Some(Do::Clear) => {
                outcome = Some(self.clear_stored_summary());
                d.report = None;
            }
            Some(Do::SharedCommit) => outcome = Some(self.lan.queue_summary_commit()),
            Some(Do::SharedDiscard) => {
                self.lan.discard_summary_preview();
                outcome = Some(Ok("Preview discarded. Nothing was saved.".into()));
            }
            None => {}
        }
        crate::kit::rule(ui);
        let close = crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked();
        (close, outcome)
    }

    fn store_summary(&mut self, d: &Draft) -> Result<String, String> {
        if self.lan.active() {
            self.queue_shared_summary(change_for(d.choice, &d.calendar)?)?;
            return Ok("Reading the server's Preview...".into());
        }
        self.apply(command_for(d.choice, &d.calendar)?)?;
        Ok("Summary stored. Commit (F10) saves it; Undo removes it.".into())
    }

    fn clear_stored_summary(&mut self) -> Result<String, String> {
        if self.lan.active() {
            self.queue_shared_summary(summaries::Change::ClearSummary)?;
            return Ok("Reading the server's Preview...".into());
        }
        self.apply(Command::ClearSummary)?;
        Ok("Stored summary cleared. Commit (F10) saves it; Undo restores it.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn values() -> Value {
        json!({
            "project_id": "P1", "project_name": "Plant",
            "project": {
                "activities": {"total": 3, "not_started": 1, "in_progress": 1, "completed": 1},
                "start": "2026-01-05 08:00", "finish": "2026-03-02 16:00",
                "lowest_total_float_hours": "-8",
                "planned_duration_sum_minutes": 4800, "remaining_duration_sum_minutes": 2430,
                "labor_hours": {"planned": "40", "actual": "8", "remaining": "32", "assignments_without_actual": 1},
                "nonlabor_hours": null,
                "costs": {"at_completion": {"item_count": 2, "unknown_items": 1, "total": null, "known_by_currency": [{"currency": "USD", "amount": "120.50"}]}},
                "spreads": {"timescale": "week", "labor": {"planned": ["16", "24"], "remaining": ["8", "24"]}, "nonlabor": {"planned": ["0", "0"], "remaining": ["0", "0"]}},
                "custom_fields": [{"field_id": "F1", "name": "Rank", "data_type": "integer", "set_count": 2, "sum": "7"}]
            },
            "wbs": [{"wbs_id": "W1", "name": "Build", "parent": null, "values": {
                "activities": {"total": 1, "not_started": 1, "in_progress": 0, "completed": 0},
                "costs": {"at_completion": {"item_count": 1, "unknown_items": 0, "total": {"currency": "EUR", "amount": "5"}, "known_by_currency": []}},
                "custom_fields_unavailable": "field A cannot be read"}}],
            "resources": [
                {"resource_id": "R1", "name": "Fitter", "resource_type": "labor", "assignments": 2, "hours": {"planned": "10", "actual": "0", "remaining": "10"}, "materials": null, "costs": {"at_completion": {"item_count": 0, "unknown_items": 0, "total": null, "known_by_currency": []}},
                 "spreads": {"timescale": "week", "labor": {"planned": ["4", "6"], "remaining": ["4", "6"]}}},
                {"resource_id": "M1", "name": "Sand", "resource_type": "material", "assignments": 1, "hours": null, "materials": [{"base_unit": "kg", "planned": "9", "actual": "1", "remaining": "8"}], "costs": null}
            ],
            "period": "week",
            "buckets": [{"start": "2026-01-05", "finish": "2026-01-12", "label": "Week 1"}, {"start": null, "finish": null, "label": "Outside"}]
        })
    }

    #[test]
    fn rows_read_project_wbs_and_resources() {
        let rows = rows(&values());
        assert_eq!(rows.iter().map(|r| r.kind).collect::<Vec<_>>(), ["Project", "WBS", "Resource", "Resource"]);
        assert!(rows.iter().all(|r| r.cells.len() == COLUMNS.len() - 1));
        let project = &rows[0].cells;
        assert_eq!(project[0], "3 (1/1/1)");
        assert_eq!(project[3], "-8");
        // Duration Format (fmtsweep; was "80h00m / 40h30m"): hours, with no preferences loaded in this test.
        assert_eq!(project[4], "80h / 40.5h");
        assert_eq!(project[5], "40 / 8 / 32");
        assert_eq!(project[6], "-");
        // No preferences are loaded in this test, so money shows rate_display::money's documented fallback ("<currency>
        // <amount>", the old "USD 1234.5" text); with preferences loaded it follows the user's Currency Format (the
        // rate_display tests). The old "120.50 USD" order predates that fallback.
        assert_eq!(project[7], "USD 120.50; 1 unknown");
        assert_eq!(rows[1].cells[7], "EUR 5");
assert_eq!(rows[2].cells[5], "10 / 0 / 10");
        assert_eq!(rows[2].cells[7], "none");
        assert_eq!(rows[3].cells[4], "kg: 9/1/8");
    }

    #[test]
    fn spreads_follow_the_buckets_and_missing_series_show_a_dash() {
        let choices = spread_choices(&values());
        assert_eq!(choices.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(), ["Project", "Resource R1"]);
        let v = values();
        let project = spread_rows(&v["buckets"], &choices[0].1);
        assert_eq!(project[0], ["Week 1", "2026-01-05", "2026-01-12", "16", "8", "0", "0"]);
        assert_eq!(project[1][1], "-");
        let resource = spread_rows(&v["buckets"], &choices[1].1);
        assert_eq!(resource[1][3], "6");
        assert_eq!(resource[1][5], "-");
    }

    #[test]
    fn late_and_baseline_dates_are_worded_with_the_wbs_level() {
        assert!(date_lines(&values()).is_empty(), "a summary stored before the dates existed shows none");
        let mut v = values();
        v["project"]["late_start"] = json!("2026-01-07 08:00");
        v["project"]["late_finish"] = json!("2026-03-04 16:00");
        v["project"]["baseline_finish"] = json!("2026-02-27 16:00");
        v["wbs"][0]["level"] = json!(1);
        v["wbs"][0]["values"]["late_start"] = json!("2026-01-09 08:00");
        assert_eq!(date_lines(&v), [
            "Project: Late Start 2026-01-07 08:00, Late Finish 2026-03-04 16:00, BL Project Finish 2026-02-27 16:00",
            "WBS W1 (Level 1): Late Start 2026-01-09 08:00",
        ]);
    }

    #[test]
    fn custom_fields_and_their_unavailable_reason_are_worded() {
        let v = values();
        assert_eq!(custom_lines(&v["project"]), ["Rank (integer): set on 2 activities, sum 7"]);
        assert_eq!(custom_lines(&v["wbs"][0]["values"]), ["Custom fields unavailable: field A cannot be read"]);
        assert!(custom_lines(&v["resources"][0]).is_empty());
    }

    #[test]
    fn periods_become_the_reviewed_change_and_command() {
        assert!(matches!(change_for(0, ""), Ok(summaries::Change::Summarize { period: Some(p), financial_calendar: None }) if p == "totals"));
        assert!(matches!(command_for(2, ""), Ok(Command::Summarize { period: Some(p) }) if p == "month"));
        assert!(matches!(command_for(5, "FY"), Ok(Command::Summarize { period: Some(p) }) if p == "financial_period:FY"));
        assert!(matches!(change_for(5, "FY"), Ok(summaries::Change::Summarize { period: Some(p), financial_calendar: Some(c) }) if p == "financial_period" && c == "FY"));
        assert!(change_for(5, "").err().is_some_and(|e| e.contains("no financial calendar")));
        assert!(change_for(9, "").is_err());
        assert_eq!(period_text("financial_period:FY"), "Financial period, calendar FY");
        assert_eq!(period_text("quarter"), "Quarter");
    }

    #[test]
    fn report_words_current_stale_missing_and_unavailable() {
        assert_eq!(report_lines(&json!({"stored": null, "state_bytes": 10, "state_limit_bytes": 20}))[0], "No summary is stored for this project.");
        let current = report_lines(&json!({"stored": {"period": "totals", "source_revision": 4}, "current": true, "state_bytes": 10, "state_limit_bytes": 20}));
        assert_eq!(current[0], "Stored summary: Totals, from saved revision 4");
        assert!(current[1].starts_with("Current:"));
        let stale = report_lines(&json!({"stored": {"period": "week", "source_revision": 4}, "current": false, "stale_reasons": ["the data date changed"], "changed_rows": ["project", "wbs:W1"], "state_bytes": 10, "state_limit_bytes": 20}));
        assert!(stale[1].starts_with("Stale:"));
        assert_eq!(stale[2], "  - the data date changed");
        assert_eq!(stale[3], "  Changed rows: project, wbs:W1");
        assert!(report_lines(&json!({"unavailable": "unknown record", "records_retained": 1}))[0].contains("unavailable"));
    }
}
