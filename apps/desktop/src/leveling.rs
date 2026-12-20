//! when scheduling, Consider assignments in other projects with priority equal/higher than, Preserve scheduled early and
//! late dates, Recalculate assignment costs after leveling, and Level all resources with Select Resources...; "Level
//! resources only within activity Total Float" with Preserve minimum float when leveling and Max percent to
//! over-allocate resources; the Leveling priorities grid (Field Name, Sort Order) with Add and Remove; the log (Log to
//! file, As Html and the log file with "...", the same log choices as the Schedule window, as shares them); and Close,
//!
//! Level prepares SAM's leveling with the same request and engine as before and shows its dates for review; Accept and
//! Commit keeps them as SAM's separate leveled scenario after a verified backup (ordinary Schedule dates and float stay
//! CPM) and writes the log when Log to file is on. Automatically level resources when scheduling is the project's
//! Level resources during scheduling option (Schedule Options keeps the same flag as expected): it commits in place and
//! Schedule then levels. Consider assignments in other projects reads the workspace's other projects that share a Labor
//! resource (by Resource ID) at or above the priority; Recalculate assignment costs after leveling prices every
//! assignment at its leveled dates in the scenario. The leveling priorities order the activities as the standard list
//! does: SAM's request carries one explicit priority per activity, numbered in the order the listed fields sort them; an
//! empty list keeps each activity's Activity Leveling Priority, as before. The choices are kept for the session per
//! project, as the standard behaviour keeps them with the project.
#[cfg(target_arch = "wasm32")]
use sam_commands::SessionLocal as _;
use crate::grid_role::CellWidth;
use crate::schedule_window::LogOptions;
use crate::{app::App, dialogs::Dialog, grid_role::GridRole, theme::*};
use eframe::egui;
use sam_domain::leveling::{
    ActivityPriority, LevelingCapacityCalendar, LevelingKind, LevelingReport, LevelingRequest, WorkspaceLevelingProposal,
};
use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::path::Path;

pub const CPM_NOTICE: &str = "Accepted leveling is kept apart. The table, Gantt chart and float show the schedule without leveling; Level shows the leveled scenario.";
pub const CPM_MISSING_NOTICE: &str = "Accepted leveling is separate. CPM is not calculated; Schedule with unchanged inputs restores CPM.";

/// The activity fields the Leveling priorities grid offers (the standard Field Name list, the ones SAM keeps per activity).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Field {
    LevelingPriority,
    ActivityId,
    ActivityName,
    Start,
    Finish,
    TotalFloat,
    OriginalDuration,
}

impl Field {
    pub(crate) const ALL: [Field; 7] =
        [Field::LevelingPriority, Field::ActivityId, Field::ActivityName, Field::Start, Field::Finish, Field::TotalFloat, Field::OriginalDuration];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Field::LevelingPriority => "Activity Leveling Priority",
            Field::ActivityId => "Activity ID",
            Field::ActivityName => "Activity Name",
            Field::Start => "Start",
            Field::Finish => "Finish",
            Field::TotalFloat => "Total Float",
            Field::OriginalDuration => "Original Duration",
        }
    }
}

/// One row of the Leveling priorities grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PriorityRow {
    pub field: Field,
    pub descending: bool,
}

/// What the priorities sort an activity by.
#[derive(Clone, Debug, Default)]
pub(crate) struct Facts {
    pub id: String,
    pub name: String,
    /// SAM's native rank of the Activity Leveling Priority (Top -2... Lowest 2).
    pub rank: i32,
    pub start: String,
    pub finish: String,
    /// Total Float in working hours, when calculated.
    pub float: Option<f64>,
    pub duration: sam_domain::schedule::Hours,
}

fn compare(a: &Facts, b: &Facts, field: Field) -> Ordering {
    match field {
        Field::LevelingPriority => a.rank.cmp(&b.rank),
        Field::ActivityId => a.id.cmp(&b.id),
        Field::ActivityName => a.name.cmp(&b.name),
        Field::Start => a.start.cmp(&b.start),
        Field::Finish => a.finish.cmp(&b.finish),
        // An activity with no calculated float sorts after every calculated one.
        Field::TotalFloat => match (a.float, b.float) {
            (Some(x), Some(y)) => x.partial_cmp(&y).unwrap_or(Ordering::Equal),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => Ordering::Equal,
        },
        Field::OriginalDuration => a.duration.cmp(&b.duration),
    }
}

/// One explicit priority per activity in the order the standard list gives: with no rows each activity keeps its Activity
/// Leveling Priority (SAM's native rank, as before); otherwise the activities are numbered 1, 2,... in the order the
/// rows sort them, activities the rows do not tell apart sharing a number (SAM then levels them by Activity ID).
pub(crate) fn priorities_in_order(facts: &[Facts], rows: &[PriorityRow]) -> Vec<ActivityPriority> {
    if rows.is_empty() {
        return facts.iter().map(|f| ActivityPriority { activity_id: f.id.clone(), priority: f.rank }).collect();
    }
    let order = |a: &Facts, b: &Facts| {
        rows.iter()
.map(|r| if r.descending { compare(a, b, r.field).reverse() } else { compare(a, b, r.field) })
.find(|o| o.is_ne())
.unwrap_or(Ordering::Equal)
    };
    let mut sorted: Vec<&Facts> = facts.iter().collect();
    sorted.sort_by(|a, b| order(a, b));
    let mut out = Vec::with_capacity(sorted.len());
    let mut number = 0;
    let mut previous: Option<&Facts> = None;
    for f in sorted {
        if previous.is_none_or(|p| order(p, f).is_ne()) {
            number += 1;
        }
        out.push(ActivityPriority { activity_id: f.id.clone(), priority: number });
        previous = Some(f);
    }
    out
}

/// The window's choices, kept for the session per project (egui memory).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Options {
    pub level_all: bool,
    pub selected: BTreeSet<String>,
    pub preserve_scheduled_dates: bool,
    pub within_total_float: bool,
    /// Preserve minimum float when leveling, as typed ("0h").
    pub min_float: String,
    /// Max percent to over-allocate resources, as typed.
    pub over_percent: String,
    pub priorities: Vec<PriorityRow>,
    /// Consider assignments in other projects with priority equal/higher than `other_priority`.
    pub consider_other: bool,
    /// The project priority (1 highest... 100) as typed; the standard behaviour shows -99 until one is set.
    pub other_priority: String,
    /// Recalculate assignment costs after leveling.
    pub recalculate_costs: bool,
}

impl Default for Options {
    /// The standard defaults: Level all resources and Preserve scheduled early and late dates on, the rest off,
    /// 0h minimum float, 0 percent, other projects' priority -99, no leveling priorities.
    fn default() -> Self {
        Self {
            level_all: true,
            selected: BTreeSet::new(),
            preserve_scheduled_dates: true,
            within_total_float: false,
            min_float: "0h".into(),
            over_percent: "0".into(),
            priorities: Vec::new(),
            consider_other: false,
            other_priority: "-99".into(),
            recalculate_costs: false,
        }
    }
}

/// Whether a project of `priority` is at or above the window's other-projects priority (1 is the highest).
fn draft_cutoff_covers(options: &Options, priority: u8) -> bool {
    parse_priority(&options.other_priority).is_ok_and(|cutoff| priority <= cutoff)
}

/// The other projects' priority: a whole number from 1 (highest) to 100, as the standard project Leveling Priority.
pub(crate) fn parse_priority(text: &str) -> Result<u8, String> {
    text.trim().parse::<u8>().ok().filter(|v| (1..=100).contains(v))
.ok_or_else(|| "Consider assignments in other projects needs a priority from 1 to 100.".to_string())
}

/// Preserve minimum float when leveling: a duration as the standard behaviour reads one ("1d", "8h", or a bare number in the user's
/// Duration Format; fmtsweep), kept in whole working hours. Blank is none.
pub(crate) fn parse_min_float(text: &str) -> Result<u32, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(0);
    }
    let minutes = crate::rate_display::parse_duration(text, None)
.map_err(|e| format!("Preserve minimum float when leveling: {e}"))?;
    if minutes % 60 != 0 {
        return Err("Preserve minimum float when leveling must be whole working hours, such as 1d or 8h.".into());
    }
    u32::try_from(minutes / 60).map_err(|_| "Preserve minimum float when leveling is too large.".to_string())
}

/// The minimum float a field shows: whole working hours with "h", as the standard behaviour draws the box.
pub(crate) fn min_float_shown(hours: u32) -> String {
    crate::rate_display::float_hours(i64::from(hours))
}

#[derive(Debug)]
pub struct Draft {
    options: Options,
    /// The session's choices for this project were read (first frame).
    loaded: bool,
    /// Carried from the accepted scenario's request: SAM's capacity calendar choice, which the standard window has no control
    /// for, so a leveled project levels again the same way.
    capacity_calendar: Option<LevelingCapacityCalendar>,
    /// What Level found about other projects (considered, or sharing a resource but not readable), for the review.
    notes: Vec<String>,
    /// The Leveling priorities row Remove acts on.
    chosen_priority: Option<usize>,
    /// Select Resources... is open with these resources ticked.
    selecting: Option<BTreeSet<String>>,
    proposal: Option<WorkspaceLevelingProposal>,
    backup: String,
    export: String,
}

fn options_key(project: &str) -> egui::Id {
    egui::Id::unique("sam-level-resources-options").with(project)
}

/// The leveling part of the log in the standard words: the options Level used and the exceptions it found
/// (`sam_commands::schedule_log::LevelingLog`, the 25.12 release's level.log). The selected resources are named from the
/// project's resource directory.
pub(crate) fn leveling_log(doc: Option<&sam_domain::workspace::ProjectDocument>, options: &Options, report: &LevelingReport) -> sam_commands::schedule_log::LevelingLog {
    let mut log = sam_commands::schedule_log::LevelingLog::from_report(report);
    log.preserve_scheduled_dates = options.preserve_scheduled_dates;
    log.level_all = options.level_all && report.selected_resource_ids.is_none();
    if report.minimum_preserved_float_hours.is_none() {
        // The standard behaviour writes the hours without their unit ("0" for 0h).
        let typed = options.min_float.trim();
        log.minimum_float = typed.strip_suffix(['h', 'H']).unwrap_or(typed).trim().to_owned();
        if log.minimum_float.is_empty() {
            log.minimum_float = "0".into();
        }
    }
    if report.overallocation_percent.is_none() && !options.over_percent.trim().is_empty() {
        log.over_allocate_percent = options.over_percent.trim().trim_end_matches('%').to_owned();
    }
    log.priorities = options.priorities.iter().map(|p| (p.field.label().to_owned(), p.descending)).collect();
    if let Some(doc) = doc {
        for (id, name) in &mut log.resources {
            if let Some(r) = sam_commands::resource_copy::view_directory(doc).iter().find(|r| &r.id == id) {
                name.clone_from(&r.name);
            }
        }
    }
    log
}

/// The log Level writes: The standard Scheduling/Leveling Report after Level Resources, with Leveling Yes, the leveling
/// options and its exceptions; without a schedule to report, the same report over no calculated activities.
pub(crate) fn log_text(session: Option<&sam_commands::Session>, options: &Options, report: &LevelingReport, stamp: &str) -> String {
    let log = leveling_log(session.map(|s| s.document()), options, report);
    match session {
        Some(s) => sam_commands::schedule_log::session_leveling_report(s, stamp, &log)
.unwrap_or_else(|_| sam_commands::schedule_log::leveling_report(s.document(), &[], stamp, &log)),
        None => String::new(),
    }
}

fn exact_money(m: Option<&sam_domain::dated_costs::ExactMoney>) -> String {
    crate::rate_display::exact_money_or(m, "Unknown")
}

/// Log to file, As Html and the log file with "..." (the standard Level Resources log; Overwrite or Append is the Schedule
/// window's choice, which shares).
fn log_section(ui: &mut egui::Ui, log: &mut LogOptions) {
    ui.horizontal(|ui| {
        ui.checkbox(&mut log.on, "Log to file");
        ui.add_space(120.);
        ui.add_enabled(log.on, egui::Checkbox::new(&mut log.html, "As Html"));
    });
    // The Schedule window's log file row (the standard behaviour keeps the box typeable with Log to file off and greys only its "...":
    crate::schedule_window::log_file_row(ui, log, 360.);
}

impl App {
    pub fn leveling_dialog(&mut self) {
        if self.open_group_ids().len() > 1 {
            self.open_dialog(Dialog::GroupLevel(Box::new(crate::leveling_group_ui::Draft::new(self))));
            return;
        }
        let Some(s) = &self.session else { return };
        let parent = self.workspace_path.parent().unwrap_or(Path::new("."));
        let accepted = s.state().accepted_leveling.as_ref();
        // The accepted scenario's choices, or the settings the project holds (an imported project's own Level
        // settings from its retained file), as the standard behaviour opens the window on the project's.
        let request = accepted.and_then(|a| serde_json::from_str::<LevelingRequest>(&a.proposal.request_json).ok())
.or_else(|| s.held_leveling_request());
        let mut options = Options::default();
        if let Some(request) = &request {
            if let Some(ids) = &request.selected_resource_ids {
                options.level_all = false;
                options.selected = ids.iter().cloned().collect();
            }
            options.within_total_float = request.within_total_float;
            options.over_percent = request.overallocation_percent.clone().unwrap_or_else(|| "0".into());
            options.preserve_scheduled_dates = request.preserve_scheduled_dates != Some(false);
            options.min_float = min_float_shown(request.minimum_preserved_float_hours.unwrap_or(0));
            options.recalculate_costs = request.recalculate_assignment_costs;
            if let Some(scope) = &request.closed_projects {
                options.consider_other = true;
                options.other_priority = scope.priority_cutoff.to_string();
            }
        }
        // An imported project's own Level settings may consider other projects.
        if accepted.is_none() && let Some(priority) = s.held_other_projects_priority() {
            options.consider_other = true;
            options.other_priority = priority.to_string();
        }
        self.open_dialog(Dialog::Leveling {
            draft: Box::new(Draft {
                options,
                loaded: false,
                capacity_calendar: accepted.and_then(|a| a.proposal.report.capacity_calendar),
                notes: Vec::new(),
                chosen_priority: None,
                selecting: None,
                proposal: None,
                backup: parent.join(format!("before-leveling-r{}.db", s.revision())).display().to_string(),
                export: parent.join(format!("leveling-r{}.json", s.revision())).display().to_string(),
            }),
        });
    }

    /// The activities' facts the Leveling priorities sort by (dates and float from the activity table).
    fn leveling_facts(&self) -> Vec<Facts> {
        let Some(s) = &self.session else { return vec![] };
        let doc = s.document();
        doc.input.activities.iter().map(|a| {
            let row = self.rows.items.iter().find(|r| !r.group && r.id == a.id);
            let float = row.and_then(|r| match &r.total_float {
                crate::gantt::FloatValue::Hours(h) => h.trim_end_matches(['h', ' ']).trim().parse::<f64>().ok(),
                _ => None,
            });
            Facts {
                id: a.id.clone(),
                name: doc.activity_names.get(&a.id).cloned().unwrap_or_default(),
                rank: a.leveling_priority.native_rank(),
                start: row.map(|r| r.start.clone()).unwrap_or_default(),
                finish: row.map(|r| r.finish.clone()).unwrap_or_default(),
                float,
                duration: a.duration_hours,
            }
        }).collect()
    }

    /// The leveling request the window's choices make, and what it found about other projects. With Consider
    /// assignments in other projects, the scope is the workspace's other projects sharing a Labor resource with this
    /// one, read again at every Level (the standard behaviour reads its other projects when it levels).
    fn leveling_request(&self, draft: &Draft) -> Result<(LevelingRequest, Vec<String>), String> {
        let s = self.session.as_ref().ok_or("No project")?;
        let o = &draft.options;
        if !o.level_all && o.selected.is_empty() {
            return Err("Select the resources to level, or choose Level all resources.".into());
        }
        let min_float = parse_min_float(&o.min_float)?;
        let mut notes = Vec::new();
        let closed_projects = if o.consider_other {
            if let Some(line) = crate::app::tryout_locked("Leveling against other projects' assignments") {
                return Err(line);
            }
            let cutoff = parse_priority(&o.other_priority)?;
            let scope = s.other_projects_scope(self.store.as_ref().ok_or("No workspace")?, cutoff)?;
            if scope.is_none() {
                notes.push("No other project shares a Labor resource with this project.".into());
            }
            scope
        } else {
            None
        };
        let request = LevelingRequest {
            kind: LevelingKind::Serial,
            document_sha256: sam_domain::sha256(&serde_json::to_vec(s.document()).map_err(|e| e.to_string())?),
            priorities: priorities_in_order(&self.leveling_facts(), &o.priorities),
            selected_resource_ids: (!o.level_all).then(|| o.selected.iter().cloned().collect()),
            capacity_calendar: draft.capacity_calendar,
            within_total_float: o.within_total_float,
            overallocation_percent: (o.within_total_float && o.over_percent.trim() != "0").then(|| o.over_percent.trim().to_owned()),
            closed_projects,
            minimum_preserved_float_hours: (o.within_total_float && min_float > 0).then_some(min_float),
            preserve_scheduled_dates: (!o.preserve_scheduled_dates).then_some(false),
            recalculate_assignment_costs: o.recalculate_costs,
        };
        Ok((request, notes))
    }

    pub fn leveling_body(&mut self, ui: &mut egui::Ui, draft: &mut Draft) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Level Resources");
        let Some(s) = &self.session else { return (true, None) };
        let project = s.document().input.project.id.clone();
        if !draft.loaded {
            if let Some(saved) = ui.ctx().data(|d| d.get_temp::<Options>(options_key(&project))) {
                draft.options = saved;
            }
            draft.loaded = true;
        }
        let stale = draft.proposal.as_ref().is_some_and(|p| {
            (s.dirty() && !crate::app::in_tryout()) || p.revision != s.revision() || serde_json::to_vec(s.state()).map_or(true, |b| sam_domain::sha256(&b) != p.state_sha256)
        });
        if stale {
            draft.proposal = None;
        }
        let result = if draft.proposal.is_some() { self.leveling_review(ui, draft) } else { self.leveling_options(ui, draft) };
        ui.ctx().data_mut(|d| d.insert_temp(options_key(&project), draft.options.clone()));
        result
    }

    /// The standard window: the choices and the button column.
    fn leveling_options(&mut self, ui: &mut egui::Ui, draft: &mut Draft) -> (bool, Option<Result<String, String>>) {
        let ctx = ui.ctx().clone();
        let Some(s) = &self.session else { return (true, None) };
        let doc = s.document();
        let project = format!("{} - {}", doc.input.project.id, doc.name);
        let auto_level = doc.settings.level_during_scheduling;
        // A project moved to the rules keeps the option where its admission table admits only the value it holds,
        // as Schedule Options does.
        let auto_admitted = !sam_commands::compat_conversion::is_converted(doc)
            || sam_commands::compat_conversion::admits_value("level_during_scheduling", &serde_json::Value::Bool(!auto_level));
        let settings = doc.settings.clone();
        let mut auto_changed = None;
        let resources: Vec<(String, String)> = sam_commands::resource_copy::view_directory(doc).iter().map(|r| (r.id.clone(), r.name.clone())).collect();
        // The browser try-out's project is held in memory: nothing to Commit first.
        let can_level = crate::app::in_tryout() || (!s.dirty() && s.revision() > 0);
        let accepted = s.state().accepted_leveling.as_ref()
.map(|a| (a.proposal.report.unable_to_level.join(", "), a.proposal.report.overallocated_within_float.join(", ")));
        let cleanup = s.pending_leveling_cleanup();
        let mut log = crate::schedule_window::log_options(&ctx);
        let (mut close, mut level, mut default, mut view) = (false, false, false, false);
        let (mut clear, mut export, mut commit_cleanup) = (false, false, false);
        let o = &mut draft.options;
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(450.);
                let caption = ui.label("Use scheduling options from");
                egui::ComboBox::from_id_salt("level-options-from").selected_text(&project).width(420.).show_ui(ui, |ui| {
                    let _ = ui.selectable_label(true, &project);
                }).response.labelled_by(caption.id);
                crate::layout::group_frame(ui).show(ui, |ui| {
                    ui.set_width(438.);
                    // The project's Level resources during scheduling (Schedule Options' flag): Schedule levels with it.
                    let mut auto = auto_level;
                    if ui.add_enabled(auto_admitted, egui::Checkbox::new(&mut auto, "Automatically level resources when scheduling"))
.on_disabled_hover_text("Not available yet for this project").changed()
                    {
                        auto_changed = Some(auto);
                    }
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut o.consider_other, "Consider assignments in other projects with priority equal/higher than");
                        // The standard spin box (TCDBSpinEdit), -99 until a priority from 1 to 100 is set.
                        let mut priority: i32 = o.other_priority.trim().parse().unwrap_or(-99);
                        if ui.add_enabled(o.consider_other, egui::DragValue::new(&mut priority).range(-99..=100))
.accessible_name("Priority equal/higher than").changed()
                        {
                            o.other_priority = priority.to_string();
                        }
                    });
                    ui.checkbox(&mut o.preserve_scheduled_dates, "Preserve scheduled early and late dates");
                    ui.checkbox(&mut o.recalculate_costs, "Recalculate assignment costs after leveling");
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut o.level_all, "Level all resources");
                        ui.add_space(crate::layout::SP_MD);
                        if ui.add_enabled(!o.level_all, crate::kit::cmd("Select Resources...")).clicked() {
                            draft.selecting = Some(o.selected.clone());
                        }
                    });
                });
                crate::layout::group_frame(ui).show(ui, |ui| {
                    ui.set_width(438.);
                    ui.checkbox(&mut o.within_total_float, "Level resources only within activity Total Float");
                    crate::layout::form_grid("level-within-float").num_columns(2).show(ui, |ui| {
                        let caption = ui.label("Preserve minimum float when leveling");
                        ui.add(egui::TextEdit::singleline(&mut o.min_float).cell_width(57.)).labelled_by(caption.id);
                        ui.end_row();
                        let caption = ui.label("Max percent to over-allocate resources");
                        // The standard spin box (TCDBSpinEdit); a saved decimal percentage shows as typed until changed here.
                        let mut percent: u32 = o.over_percent.trim().parse().unwrap_or(0);
                        if ui.add_enabled(o.within_total_float, egui::DragValue::new(&mut percent).range(0..=1000)).labelled_by(caption.id).changed() {
                            o.over_percent = percent.to_string();
                        }
                        ui.end_row();
                    });
                });
                crate::layout::group_frame(ui).show(ui, |ui| {
                    ui.set_width(438.);
                    ui.label("Leveling priorities");
                    egui::ScrollArea::vertical().id_salt("level-priorities").max_height(96.).show(ui, |ui| {
                        let _rows = crate::kit::ListRows::begin(ui);
                        crate::kit::with_heading_band(ui, |ui| crate::layout::table_grid("level-priorities-grid").striped(true).num_columns(2).min_col_width(200.).show(ui, |ui| {
                            crate::theme::strong(ui, "Field Name");
                            crate::theme::strong(ui, "Sort Order");
                            ui.end_row();
                            for (index, row) in o.priorities.iter_mut().enumerate() {
                                let field = egui::ComboBox::from_id_salt(("level-priority-field", index)).selected_text(row.field.label()).width(200.)
.show_ui(ui, |ui| {
                                        for f in Field::ALL {
                                            ui.selectable_value(&mut row.field, f, f.label());
                                        }
                                    }).response.accessible_name(format!("Field Name {}", index + 1));
                                let order = egui::ComboBox::from_id_salt(("level-priority-order", index))
.selected_text(if row.descending { "Descending" } else { "Ascending" }).width(140.)
.show_ui(ui, |ui| {
                                        ui.selectable_value(&mut row.descending, false, "Ascending");
                                        ui.selectable_value(&mut row.descending, true, "Descending");
                                    }).response.accessible_name(format!("Sort Order {}", index + 1));
                                if field.clicked() || order.clicked() {
                                    draft.chosen_priority = Some(index);
                                }
                                ui.end_row();
                            }
                        })).as_grid(ui, "Leveling priorities");
                        if o.priorities.is_empty() {
                            ui.label("No priorities yet: activities are leveled in their schedule order. Choose Add to rank them by a field.");
                        }
                    });
                    ui.horizontal(|ui| {
                        if ui.add(crate::kit::cmd("Add")).clicked() {
                            let field = Field::ALL.into_iter().find(|f| !o.priorities.iter().any(|p| p.field == *f)).unwrap_or(Field::LevelingPriority);
                            o.priorities.push(PriorityRow { field, descending: false });
                            draft.chosen_priority = Some(o.priorities.len() - 1);
                        }
                        // row, else the last, and does nothing on an empty list.
                        let chosen = draft.chosen_priority.filter(|i| *i < o.priorities.len()).or_else(|| o.priorities.len().checked_sub(1));
                        if ui.add(crate::kit::cmd("Remove")).clicked() && let Some(i) = chosen {
                            o.priorities.remove(i);
                            draft.chosen_priority = None;
                        }
                    });
                });
                crate::layout::group_frame(ui).show(ui, |ui| {
                    ui.set_width(438.);
                    log_section(ui, &mut log);
                });
                // SAM's own: the leveled dates are kept as a separate scenario (ordinary Schedule dates and float stay
                // CPM), which these remove or export.
                if cleanup {
                    crate::layout::group_frame(ui).show(ui, |ui| {
                        ui.set_width(438.);
                        ui.label("Commit (F10) saves this cleanup. The original scenario remains in its preserved revision.");
                        commit_cleanup = ui.add(crate::kit::cmd("Commit Cleanup")).clicked();
                    });
                } else if let Some((unable, overallocated)) = &accepted {
                    crate::layout::group_frame(ui).show(ui, |ui| {
                        ui.set_width(438.);
                        ui.label("Leveled scenario");
                        for (words, ids, colour) in [("Unable to level", unable, CRITICAL), ("Overallocated within float", overallocated, COPPER_TEXT)] {
                            if !ids.is_empty() {
                                ui.add(egui::Label::new(egui::RichText::new(format!("{words}: {ids}")).color(colour)).truncate()).on_hover_text(ids.as_str());
                            }
                        }
                        clear = ui.add(crate::kit::cmd("Clear Scenario")).clicked();
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 2.;
                            crate::file_picker::path_box(ui, &mut draft.export, crate::file_picker::Kind::Save, "New scenario export path", 330.);
                            ui.add_space(crate::layout::SP_SM);
                            export = ui.add(crate::kit::cmd("Export Scenario")).clicked();
                        });
                    });
                }
            });
            // The reference's column: Close | Level, Default | View Log | Help.
            crate::kit::command_column(ui, |col| {
                use crate::kit::Btn;
                close = col.button(Btn::new("Close"));
                col.gap();
                level = col.button(Btn::new("&Level").default().enabled(can_level).why("Commit (F10) the project's changes before leveling."));
                default = col.button(Btn::new("De&fault"));
                col.gap();
                view = col.button(Btn::new("&View Log").icon(crate::icons::IconId::Documents));
                col.gap();
                crate::dialog_help::column_help(col, "dlg-schedule");
            });
        });
        crate::dialog_help::topic_text(ui, "dlg-schedule");
        crate::schedule_window::set_log_options(&ctx, log.clone());
        self.select_resources_window(&ctx, draft, &resources);
        if let Some(on) = auto_changed {
            let mut settings = settings;
            settings.level_during_scheduling = on;
            let result = self.apply(sam_commands::Command::SaveScheduleOptions { settings })
.map(|()| format!("Automatically level resources when scheduling {}. Commit (F10) saves it.", if on { "on" } else { "off" }));
            return (false, Some(result));
        }
        if default {
            draft.options = Options::default();
            draft.chosen_priority = None;
        }
        if view {
            return (false, Some(crate::schedule_window::view_log(&ctx, &log)));
        }
        if level {
            let prepared = self.leveling_request(draft).and_then(|(request, notes)| {
                let bytes = serde_json::to_vec(&request).map_err(|e| e.to_string())?;
                let s = self.session.as_ref().ok_or("No project")?;
                let proposal = if request.closed_projects.is_some() {
                    s.prepare_workspace_leveling(self.store.as_ref().ok_or("No workspace")?, &bytes)
                } else if crate::app::in_tryout() {
                    s.prepare_leveling_in_memory(&bytes)
                } else {
                    s.prepare_leveling(&bytes)
                }?;
                Ok((proposal, notes))
            });
            return match prepared {
                Ok((p, mut notes)) => {
                    // What each other project sharing a resource held: considered at or above the priority, else not.
                    for peer in &p.closed_project_demand {
                        notes.push(if !draft_cutoff_covers(&draft.options, peer.priority) {
                            format!("Not considered: {} (project priority {})", peer.project_id, peer.priority)
                        } else {
                            format!("Considered: {} (project priority {}, {} assignment(s))", peer.project_id, peer.priority, peer.reservations.len())
                        });
                    }
                    draft.proposal = Some(p);
                    draft.notes = notes;
                    (false, None)
                }
                Err(e) => (false, Some(Err(e))),
            };
        }
        if commit_cleanup {
            return (false, Some(self.save()));
        }
        if clear {
            if let Err(error) = self.require_project_editable() {
                return (false, Some(Err(error)));
            }
            self.session.as_mut().expect("open").clear_leveling();
            self.refresh_rows();
            return (false, Some(Ok("Scenario removed. Commit saves it; Undo restores it. Earlier saved versions remain in History.".into())));
        }
        if export {
            let result = crate::dialogs::FileAction::ExportSam.check_issue_draft(self.issue_draft_changed())
.and_then(|()| self.session.as_ref().expect("open").export_leveling(Path::new(&draft.export)))
.map(|()| format!("Exported separate leveling scenario: {}", draft.export));
            return (false, Some(result));
        }
        (close, None)
    }

    /// Select Resources...: the project's resources with a tick for each one to level; OK keeps the ticks.
    fn select_resources_window(&mut self, ctx: &egui::Context, draft: &mut Draft, resources: &[(String, String)]) {
        let Some(ticked) = draft.selecting.as_mut() else { return };
        let (mut ok, mut cancel) = (false, false);
        crate::theme::Modal::new(egui::Id::unique("sam-level-select-resources")).show(ctx, |ui| {
            crate::theme::heading(ui, "Select Resources");
            egui::ScrollArea::vertical().max_height(280.).show(ui, |ui| {
                crate::layout::table_grid("level-select-resources").striped(true).num_columns(3).show(ui, |ui| {
                    crate::theme::strong(ui, "Level");
                    crate::theme::strong(ui, "Resource ID");
                    crate::theme::strong(ui, "Resource Name");
                    ui.end_row();
                    for (id, name) in resources {
                        let mut on = ticked.contains(id);
                        if ui.checkbox(&mut on, "").on_hover_text(format!("Level {id}")).accessible_name(format!("Level {id}")).changed() {
                            if on { ticked.insert(id.clone()); } else { ticked.remove(id); }
                        }
                        ui.label(id.as_str());
                        ui.label(name.as_str());
                        ui.end_row();
                    }
                }).as_grid(ui, "Select Resources");
            });
            ui.horizontal(|ui| {
                ok = crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "OK"), crate::kit::cmd("OK")).clicked();
                cancel = crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked();
            });
        });
        if ok {
            draft.options.selected = draft.selecting.take().unwrap_or_default();
        } else if cancel {
            draft.selecting = None;
        }
    }

    /// SAM's review of the leveled dates before they are kept (Level's result; the standard behaviour applies them at once).
    fn leveling_review(&mut self, ui: &mut egui::Ui, draft: &mut Draft) -> (bool, Option<Result<String, String>>) {
        let ctx = ui.ctx().clone();
        let Some(s) = &self.session else { return (true, None) };
        let Some(p) = draft.proposal.as_ref() else { return (false, None) };
        let names = &s.document().activity_names;
        // Size the result for the four date columns, not the options page's text.
        // A smaller window keeps the table's own horizontal scroll bar.
        ui.set_width(review_width(crate::dialogs::dialog_room(ui).x));
        ui.label("The leveled dates, kept as a separate scenario once accepted:");
        for note in &draft.notes {
            ui.add(egui::Label::new(note.as_str()).truncate()).on_hover_text(note.as_str());
        }
        for (ids, words, colour) in [(&p.report.unable_to_level, "Unable to level", CRITICAL), (&p.report.overallocated_within_float, "Overallocated within float", COPPER_TEXT)] {
            if !ids.is_empty() {
                let ids = ids.join(", ");
                ui.add(egui::Label::new(egui::RichText::new(format!("{words}: {ids}")).color(colour)).truncate()).on_hover_text(ids);
            }
        }
        let height = (ui.ctx().content_rect().height() - ui.min_rect().height() - 230.).max(100.);
        egui::ScrollArea::both().id_salt("level-review").max_height(height).show(ui, |ui| {
            crate::layout::table_grid("level-review-grid").striped(true).num_columns(7).show(ui, |ui| {
                for head in ["Activity ID", "Activity Name", "Start", "Finish", "Leveled Start", "Leveled Finish", "Delay"] {
                    crate::theme::strong(ui, head);
                }
                ui.end_row();
                for row in &p.report.activities {
                    ui.label(row.activity_id.as_str());
                    ui.add(egui::Label::new(names.get(&row.activity_id).map_or("", String::as_str)).truncate());
                    // Dates in the user's Dates format (fmtsweep).
                    ui.label(crate::rate_display::date_time(&row.baseline_start));
                    ui.label(crate::rate_display::date_time(&row.baseline_finish));
                    ui.label(crate::rate_display::date_time(&row.proposed_start));
                    ui.label(crate::rate_display::date_time(&row.proposed_finish));
                    let delay = ui.label(format!("{}h", row.delay_elapsed_hours));
                    if let Some(detail) = &row.delay {
                        delay.on_hover_text(format!("Predecessor delay: {} elapsed h\nResource delay: {} elapsed h", detail.predecessor_elapsed_hours, detail.resource_elapsed_hours));
                    }
                    ui.end_row();
                }
            }).as_grid(ui, "Leveled dates");
            if !p.report.leveled_costs.is_empty() {
                ui.add_space(crate::layout::SP_SM);
                ui.label("Assignment costs at the leveled dates (Recalculate assignment costs after leveling):");
                crate::layout::table_grid("level-review-costs").striped(true).num_columns(5).show(ui, |ui| {
                    for head in ["Activity ID", "Resource ID", "Price / Unit", "Remaining Cost", "At Completion Cost"] {
                        crate::theme::strong(ui, head);
                    }
                    ui.end_row();
                    for c in &p.report.leveled_costs {
                        ui.label(c.activity_id.as_str());
                        ui.label(c.resource_id.as_str());
                        ui.label(c.price_at_start.as_ref().map_or_else(|| "Unknown".into(), |m| format!("{}{}", crate::rate_display::money(&m.currency, &m.amount), if c.price_changes { "*" } else { "" })));
                        ui.label(exact_money(c.remaining.as_ref()));
                        ui.label(exact_money(c.at_completion.as_ref()));
                        ui.end_row();
                    }
                }).as_grid(ui, "Assignment costs at the leveled dates");
            }
        });
        // The browser try-out keeps the scenario in the project in memory: there is no backup file to name.
        if !crate::app::in_tryout() {
            let caption = ui.label("New backup path");
            crate::file_picker::path_box(ui, &mut draft.backup, crate::file_picker::Kind::Save, "New backup path", 600.).labelled_by(caption.id);
        }
        let (mut accept, mut cancel) = (false, false);
        ui.horizontal(|ui| {
            accept = crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "Accept and Commit"), crate::kit::cmd("Accept and Commit")).clicked();
            cancel = crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked();
            crate::dialog_help::column_button(ui, "dlg-schedule", egui::Vec2::ZERO);
        });
        crate::dialog_help::topic_text(ui, "dlg-schedule");
        if cancel {
            draft.proposal = None;
            return (false, None);
        }
        if !accept {
            return (false, None);
        }
        let report = p.report.clone();
        let result = (|| {
            let bytes = serde_json::to_vec(draft.proposal.as_ref().ok_or("Level first")?).map_err(|e| e.to_string())?;
            if crate::app::in_tryout() {
                self.session.as_mut().ok_or("No project")?.accept_leveling_in_memory(&bytes)?;
            } else {
                self.session.as_mut().ok_or("No project")?.accept_leveling(self.store.as_mut().ok_or("No workspace")?, &bytes, Path::new(&draft.backup))?;
            }
            Ok::<_, String>(format!("Leveling scenario accepted. {CPM_NOTICE}"))
        })();
        self.refresh_rows();
        let Ok(done) = result else { return (false, Some(result)) };
        draft.proposal = None;
        let log = crate::schedule_window::log_options(&ctx);
        if !log.on {
            return (true, Some(Ok(done)));
        }
        let stamp = sam_commands::schedule_log::stamp_of(crate::date_picker::local_now());
        let written = crate::schedule_window::write_log(&log, &log_text(self.session.as_ref(), &draft.options, &report, &stamp));
        (true, Some(written.map(|w| format!("{done} {w}"))))
    }
}

fn review_width(room: f32) -> f32 {
    room.min(820.)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(id: &str, rank: i32, hours: u32) -> Facts {
        Facts { id: id.into(), name: format!("Name {id}"), rank, duration: sam_domain::schedule::Hours::from_whole(hours), ..Facts::default() }
    }

    #[test]
    fn result_table_uses_the_room_available_for_all_seven_columns() {
        assert_eq!(review_width(1200.), 820.);
        assert_eq!(review_width(420.), 420.);
    }

    #[test]
    fn no_leveling_priorities_keep_each_activitys_own_priority() {
        let list = [facts("A", 1, 3), facts("B", -1, 2), facts("C", 0, 1)];
        let got: Vec<(String, i32)> = priorities_in_order(&list, &[]).into_iter().map(|p| (p.activity_id, p.priority)).collect();
        assert_eq!(got, [("A".into(), 1), ("B".into(), -1), ("C".into(), 0)]);
    }

    #[test]
    fn listed_fields_number_the_activities_in_their_sort_order_and_ties_share_a_number() {
        let list = [facts("A", 0, 3), facts("B", 0, 2), facts("C", -2, 2)];
        let rows = [PriorityRow { field: Field::LevelingPriority, descending: false }, PriorityRow { field: Field::OriginalDuration, descending: true }];
        let mut got: Vec<(String, i32)> = priorities_in_order(&list, &rows).into_iter().map(|p| (p.activity_id, p.priority)).collect();
        got.sort();
        assert_eq!(got, [("A".into(), 2), ("B".into(), 3), ("C".into(), 1)]);
        let tie = [PriorityRow { field: Field::LevelingPriority, descending: false }];
        let mut got: Vec<(String, i32)> = priorities_in_order(&list, &tie).into_iter().map(|p| (p.activity_id, p.priority)).collect();
        got.sort();
        assert_eq!(got, [("A".into(), 2), ("B".into(), 2), ("C".into(), 1)]);
    }

    #[test]
    fn reference_defaults_and_the_minimum_float_field() {
        let o = Options::default();
        assert!(o.level_all && o.preserve_scheduled_dates && !o.within_total_float && o.priorities.is_empty());
        assert_eq!((o.min_float.as_str(), o.over_percent.as_str()), ("0h", "0")); // the typed text; min_float_shown draws it the same way ("0h")
        assert_eq!(parse_min_float("16h"), Ok(16));
        // A bare number is in the user's Duration Format (Day by default, fmtsweep): 8 days of 8 h.
        assert_eq!(parse_min_float(" 8 "), Ok(64));
        assert_eq!(parse_min_float(""), Ok(0));
        assert!(parse_min_float("1.5h").is_err() && parse_min_float("-1").is_err());
        assert!(!o.consider_other && !o.recalculate_costs && o.other_priority == "-99");
    }

    #[test]
    fn the_other_projects_priority_is_reference_1_to_100() {
        assert_eq!(parse_priority("1"), Ok(1));
        assert_eq!(parse_priority(" 100 "), Ok(100));
        assert!(parse_priority("-99").is_err() && parse_priority("0").is_err() && parse_priority("101").is_err() && parse_priority("").is_err());
    }
}
