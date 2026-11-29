use crate::grid_role::CellWidth;
use crate::{app::App, dialogs::Dialog, theme::*};
use eframe::egui;
use sam_commands::Session;
use sam_domain::{
    dated_costs::ExactMoney,
    earned_value::{
        EarnedValueReport, EarnedValueRequest, PerformanceInput, SavedPerformanceInputs,
    },
    schedule_indicators::ScheduleIndicatorReport,
};
use std::{collections::BTreeMap, path::Path};

#[derive(Debug)]
pub struct Draft {
    pub baseline: String,
    pub rows: BTreeMap<String, String>,
    summaries: Vec<sam_commands::BaselineSummary>,
    original: Option<SavedPerformanceInputs>,
    readiness: Result<(), String>,
}
impl Draft {
    pub fn new(s: &Session) -> Self {
        let original = s.state().performance_inputs.clone();
        let mut rows: BTreeMap<_, _> = s
.document()
.input
.activities
.iter()
.map(|a| (a.id.clone(), String::new()))
.collect();
        if let Some(saved) = &original {
            for p in &saved.request.performance {
                rows.insert(p.activity_id.clone(), p.percent.clone().unwrap_or_default());
            }
        }
        Self {
            baseline: original
.as_ref()
.map(|p| p.request.baseline_id.clone())
.unwrap_or_default(),
            rows,
            summaries: s.list_baselines(),
            readiness: s.saved_earned_value().map(|_| ()),
            original,
        }
    }
    pub fn request(&self, s: &Session) -> Result<EarnedValueRequest, String> {
        if self.baseline.is_empty() {
            return Err("Select a baseline".into());
        }
        let mut performance = Vec::new();
        for (id, value) in &self.rows {
            let value = value.trim();
            if !value.is_empty() {
                sam_domain::earned_value::validate_percentage(value)?;
            }
            performance.push(PerformanceInput {
                activity_id: id.clone(),
                percent: (!value.is_empty()).then(|| value.to_owned()),
            });
        }
        Ok(EarnedValueRequest {
            baseline_id: self.baseline.clone(),
            expected_revision: s.revision(),
            data_date: s.document().input.project.data_date.clone(),
            performance,
        })
    }
}

fn exact_signed(value: &str) -> String {
    value.strip_prefix('-').map_or_else(
        || crate::rate_display::exact(value),
        |v| format!("-{}", crate::rate_display::exact(v)),
)
}

/// An amount in the user's Currency format (fmtsweep).
fn money(value: Option<&ExactMoney>) -> String {
    crate::rate_display::exact_money_or(value, "Unknown")
}

pub fn current_schedule_report<'a>(
    s: &Session,
    cached: &'a Result<ScheduleIndicatorReport, String>,
) -> Result<&'a ScheduleIndicatorReport, String> {
    let r = cached.as_ref().map_err(Clone::clone)?;
    ensure_current_schedule_report(s, r)?;
    Ok(r)
}

fn ensure_current_schedule_report(s: &Session, r: &ScheduleIndicatorReport) -> Result<(), String> {
    if s.dirty()
        || s.revision() != r.earned_cost.current_revision
        || serde_json::to_vec(s.state())
.map(|b| sam_domain::sha256(&b))
.ok()
.as_deref()
            != Some(&r.earned_cost.state_sha256)
    {
        return Err(
            "Project changed. Close and reopen Earned Cost; previous figures are hidden.".into(),
);
    }
    Ok(())
}

pub fn export_schedule_report(
    s: &Session,
    cached: &Result<ScheduleIndicatorReport, String>,
    path: &Path,
) -> Result<(), String> {
    current_schedule_report(s, cached)?;
    s.export_saved_schedule_indicators(path)
}

impl App {
    pub fn open_performance(&mut self) {
        if let Some(s) = &self.session {
            self.open_dialog(Dialog::Performance {
                draft: Box::new(Draft::new(s)),
            });
        }
    }
    pub fn open_earned_cost(&mut self) {
        if let Some(s) = &self.session {
            let path = self
.workspace_path
.parent()
.unwrap_or(Path::new("."))
.join(format!(
                    "{}-earned-cost-r{}.json",
                    s.document().input.project.id,
                    s.revision()
));
            self.open_dialog(Dialog::EarnedCost {
                report: Box::new(s.saved_earned_value()),
                schedule: Box::new(s.saved_schedule_indicators()),
                wbs_schedule: Box::new(s.saved_wbs_schedule_indicators()),
                wbs_view: false,
                wbs_subtree: false,
                wbs_path: path
.with_file_name(format!(
                        "{}-wbs-schedule-indicators-r{}.json",
                        s.document().input.project.id,
                        s.revision()
))
.display()
.to_string(),
                schedule_view: false,
                schedule_path: path
.with_file_name(format!(
                        "{}-schedule-indicators-r{}.json",
                        s.document().input.project.id,
                        s.revision()
))
.display()
.to_string(),
                path: path.display().to_string(),
            });
        }
    }
    pub fn performance_body(
        &mut self,
        ui: &mut egui::Ui,
        draft: &mut Draft,
) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Performance Inputs");
        ui.small("Manual percentages for resource earned cost. Blank means unknown; 0 means zero. There is no automatic progress.");
        let Some(s) = &self.session else {
            return (true, None);
        };
        let ready = !s.dirty() && s.revision() > 0;
        ui.label(format!(
            "Applies to the project as saved | Data Date {}",
            s.document().input.project.data_date
));
        if !ready {
            ui.colored_label(
                CRITICAL,
                "Close and Commit project changes before saving or replacing inputs.",
);
        }
        if let Some(saved) = &draft.original {
            ui.label(format!(
                "Saved inputs: revision {} | Data Date {}",
                saved.request.expected_revision, saved.request.data_date
));
            match &draft.readiness {
                Ok(()) => {
                    ui.small("Saved inputs are current. Cancel leaves them unchanged.");
                }
                Err(e) => {
                    ui.colored_label(CRITICAL, e);
                }
            }
            ui.collapsing("Saved input sources", |ui| {
                for (label, value) in [
                    ("Baseline", &saved.request.baseline_id),
                    ("Document", &saved.document_sha256),
                    ("Calculation source", &saved.engine_source_sha256),
                ] {
                    ui.small(format!("{label}: {value}"));
                }
            });
        }
        let selected = draft
.summaries
.iter()
.find(|b| b.id == draft.baseline)
.map_or("Select a baseline", |b| b.name.as_str())
.to_owned();
        egui::ComboBox::from_label("Frozen budget baseline")
.selected_text(selected)
.show_ui(ui, |ui| {
                for b in &draft.summaries {
                    ui.add_enabled_ui(b.read_error.is_none(), |ui| {
                        ui.selectable_value(&mut draft.baseline, b.id.clone(), &b.name);
                    });
                }
            });
        if draft.summaries.is_empty() {
            ui.colored_label(
                COPPER_TEXT,
                "Create a baseline in Project > Maintain Baselines first.",
);
        }
        let mut remove = None;
        let height =
            (ui.ctx().content_rect().height() - ui.min_rect().height() - 190.).clamp(70., 230.);
        // Window rules 10 and 11 (r18 walk): one table of flat cells in a framed list, Activity ID, Activity Name and
        // Performance %, the headings on the band (each row was two lines of text beside a captioned box, the caption
        // "Performance % A1000" drawn over every field, the scroll bar in the middle of the window).
        let names: Vec<(String, String, bool)> = draft
.rows
.keys()
.map(|id| {
                let current = s.document().input.activities.iter().find(|a| a.id == *id);
                let name = current.map_or("Not in the current project; saved input kept".to_owned(), |a| {
                    s.document().activity_names.get(&a.id).cloned().unwrap_or_else(|| a.id.clone())
                });
                (id.clone(), name, current.is_some())
            })
.collect();
        let cols = [
            crate::kit::Col::fit(ui, "Activity ID", names.iter().map(|n| n.0.as_str())),
            crate::kit::Col::fit(ui, "Activity Name", names.iter().map(|n| n.1.as_str())),
            crate::kit::Col { title: "Performance %", width: 130. },
            crate::kit::Col { title: "", width: if names.iter().any(|n| !n.2) { 150. } else { 0. } },
        ];
        let width = crate::kit::cols_width(&cols);
        crate::kit::list_frame(ui, "performance-rows", egui::vec2(width + 14., height), |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            crate::kit::heading_band(ui, &cols);
            for (id, name, current) in &names {
                let Some(value) = draft.rows.get_mut(id) else { continue };
                crate::kit::table_row(ui, &cols, false, |ui, c| match c {
                    0 => {
                        ui.label(id.as_str());
                    }
                    1 => {
                        ui.label(name.as_str());
                    }
                    2 => {
                        ui.add(egui::TextEdit::singleline(value).desired_width(f32::INFINITY).hint_text("Unknown"))
.accessible_name(format!("Performance % {id}"));
                    }
                    _ => {
                        if !current && ui.add(crate::kit::cmd("Remove input")).accessible_name(format!("Remove input {id}")).clicked() {
                            remove = Some(id.clone());
                        }
                    }
                });
            }
        });
        if let Some(id) = remove {
            draft.rows.remove(&id);
        }
        crate::kit::rule(ui);
        ui.small("Save/Replace changes the whole set at the date shown. Commit saves it; Undo restores it. Clear removes only these percentages and their pins.");
        let mut outcome = None;
        let mut close = false;
        // Window rule 2: the commands in the window's column.
        {
            let replace = draft.original.is_some();
            let save = if replace { "Replace inputs" } else { "Save inputs" };
            let need = crate::dialogs::column_text_width(ui, "Clear saved inputs");
            if crate::dialogs::column_button_for(ui, need, |ui: &mut egui::Ui| ui.add_enabled(ready && !draft.baseline.is_empty(), crate::kit::cmd(save))).clicked() {
                let request = draft.request(self.session.as_ref().unwrap());
                outcome = Some(request.and_then(|r| self.require_project_editable().map(|()| r))
.and_then(|r| self.session.as_mut().unwrap().stage_performance_inputs(&r, replace))
.map(|()| "Performance inputs changed. Commit, then open Earned Cost. Undo restores the prior set.".into()));
            }
            if crate::dialogs::column_button_for(ui, need, |ui: &mut egui::Ui| ui.add_enabled(draft.original.is_some(), crate::kit::cmd("Clear saved inputs"))).clicked() {
                outcome = Some(self.require_project_editable().and_then(|()| self.session.as_mut().unwrap().clear_performance_inputs())
.map(|()| "Performance inputs cleared in memory. Commit saves; Undo restores.".into()));
            }
            close = crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked();
        }
        if outcome.as_ref().is_some_and(Result::is_ok) {
            self.refresh_rows();
        }
        (close, outcome)
    }

    pub fn earned_cost_body(
        &self,
        ui: &mut egui::Ui,
        cached: &Result<EarnedValueReport, String>,
        path: &mut String,
        schedule: &Result<ScheduleIndicatorReport, String>,
        schedule_view: &mut bool,
        schedule_path: &mut String,
        wbs: &Result<sam_commands::WbsIndicatorReport, String>,
        wbs_view: &mut bool,
        wbs_subtree: &mut bool,
        wbs_path: &mut String,
) -> (bool, Option<Result<String, String>>) {
        ui.horizontal(|ui| {
            if crate::theme::tab(ui, !*schedule_view, "Earned Cost").clicked() { *schedule_view = false; }
            if crate::theme::tab(ui, *schedule_view, "Schedule Indicators").clicked() { *schedule_view = true; }
        });
        // r19: the chosen tab's page framed under the tabs (window rule 12), not hanging from the row of tabs.
        crate::kit::tab_body(ui, |ui| self.earned_cost_page(ui, cached, path, schedule, schedule_view, schedule_path, wbs, wbs_view, wbs_subtree, wbs_path))
    }

    #[allow(clippy::too_many_arguments)]
    fn earned_cost_page(
        &self,
        ui: &mut egui::Ui,
        cached: &Result<EarnedValueReport, String>,
        path: &mut String,
        schedule: &Result<ScheduleIndicatorReport, String>,
        schedule_view: &mut bool,
        schedule_path: &mut String,
        wbs: &Result<sam_commands::WbsIndicatorReport, String>,
        wbs_view: &mut bool,
        wbs_subtree: &mut bool,
        wbs_path: &mut String,
) -> (bool, Option<Result<String, String>>) {
        if *schedule_view {
            ui.horizontal(|ui| {
                ui.selectable_value(wbs_view, false, "Activity details");
                ui.selectable_value(wbs_view, true, "Frozen WBS");
            });
            if *wbs_view {
                return self.wbs_schedule_body(ui, wbs, wbs_subtree, wbs_path);
            }
            return self.schedule_indicators_body(ui, schedule, schedule_path);
        }
        crate::theme::heading(ui, "Earned Cost — Resource Only");
        ui.small("Manual performance against a fixed resource budget. No project total, planned value, SPI, ETC/EAC or WBS techniques. Amounts are exact, with no rounding or currency conversion.");
        let Some(s) = &self.session else {
            return (true, None);
        };
        // The modal blocks edits. Also refuse any state/revision drift before rendering a cached report.
        let valid = cached.as_ref().map_err(Clone::clone).and_then(|r| {
            if s.dirty()
                || s.revision() != r.current_revision
                || serde_json::to_vec(s.state())
.map(|b| sam_domain::sha256(&b))
.ok()
.as_deref()
                    != Some(&r.state_sha256)
            {
                Err(
                    "Project changed. Close and reopen Earned Cost; previous figures are hidden."
.into(),
)
            } else {
                Ok(r)
            }
        });
        match &valid {
            Err(e) => {
                ui.colored_label(CRITICAL, e);
                ui.label("Check the saved percentages in Performance Inputs. Commit your changes or replace the out-of-date inputs before reporting.");
            }
            Ok(report) => {
                crate::theme::strong(ui, format!(
                    "Baseline: {} (revision {})",
                    report.baseline_name, report.baseline_revision
));
                ui.label(format!(
                    "Current revision {} | Data Date {}",
                    report.current_revision, report.request.data_date
));
                ui.small("Budget = fixed planned hours × flat price. Earned = budget × manual %. Actual = entered assignment costs. Variance = earned − actual; CPI = earned / actual.");
                let height = (ui.ctx().content_rect().height() - ui.min_rect().height() - 180.)
.clamp(80., 320.);
                egui::ScrollArea::vertical()
.id_salt("earned-cost-rows")
.max_height(height)
.show(ui, |ui| {
                        for row in &report.rows {
                            ui.push_id(&row.activity_id, |ui| {
                                crate::kit::rule(ui);
                                crate::theme::strong(ui, format!(
                                    "{} | {} | {}",
                                    row.activity_id,
                                    row.current_name
.as_deref()
.or(row.baseline_name.as_deref())
.unwrap_or("Unknown"),
                                    row.presence
));
                                if row.baseline_name != row.current_name {
                                    ui.small(format!(
                                        "Baseline name: {}",
                                        row.baseline_name.as_deref().unwrap_or("Absent")
));
                                }
                                crate::layout::table_grid("earned-metrics").num_columns(4)
.show(ui, |ui| {
                                        for (i, (label, value)) in [
                                            ("Resource budget", money(row.budget.as_ref())),
                                            (
                                                "Manual %",
                                                row.performance_percent
.clone()
.unwrap_or("Unknown".into()),
),
                                            ("Earned cost", money(row.earned.as_ref())),
                                            ("Actual cost", money(row.actual.as_ref())),
                                            ("Cost variance", money(row.cost_variance.as_ref())),
                                            (
                                                "CPI",
                                                row.cost_performance_index
.as_deref()
.map(exact_signed)
.unwrap_or("Unknown / undefined".into()),
),
                                        ]
.into_iter()
.enumerate()
                                        {
                                            ui.label(label);
                                            ui.label(value);
                                            if i % 2 == 1 {
                                                ui.end_row();
                                            }
                                        }
                                    });
                                for note in &row.notices {
                                    ui.small(note);
                                }
                            });
                        }
                    });
            }
        }
        crate::kit::rule(ui);
        let l = ui.label("New earned-cost report path");
        crate::file_picker::path_box(ui, path, crate::file_picker::Kind::Save, "New earned-cost report path", f32::INFINITY).labelled_by(l.id);
        ui.small("JSON includes exact amounts and every activity row. An existing file is never overwritten.");
        let (mut close, mut outcome) = (false, None);
        ui.horizontal(|ui| {
            if ui
.add_enabled(valid.is_ok(), crate::kit::cmd("Export earned cost"))
.clicked()
            {
                outcome = Some(
                    crate::dialogs::FileAction::ExportSam.check_issue_draft(self.issue_draft_changed())
.and_then(|()| s.export_saved_earned_value(Path::new(path)))
.map(|()| "Earned-cost report exported".into()),
);
            }
            close = crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked();
        });
        (close, outcome)
    }

    fn wbs_schedule_body(
        &self,
        ui: &mut egui::Ui,
        cached: &Result<sam_commands::WbsIndicatorReport, String>,
        subtree: &mut bool,
        path: &mut String,
) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Frozen WBS Schedule Indicators — Resource Only");
        ui.small("Saved manual performance and fixed planned value. SV = earned − planned; SPI = earned / planned. No currency conversion. Do not add parent and child totals.");
        let Some(s) = &self.session else {
            return (true, None);
        };
        let valid = cached.as_ref().map_err(Clone::clone).and_then(|r| {
            ensure_current_schedule_report(s, &r.activities)?;
            Ok(r)
        });
        match &valid {
            Err(e) => {
                ui.colored_label(CRITICAL, e);
            }
            Ok(report) => {
                ui.label(format!(
                    "Baseline: {} (revision {}) | Current revision {} | Data Date {}",
                    report.activities.earned_cost.baseline_name,
                    report.activities.earned_cost.baseline_revision,
                    report.activities.earned_cost.current_revision,
                    report.activities.earned_cost.request.data_date
));
                ui.horizontal(|ui| {
                    ui.selectable_value(subtree, false, "Direct activities");
                    ui.selectable_value(subtree, true, "Inclusive subtree");
                });
                egui::ScrollArea::vertical()
.id_salt("wbs-schedule-rows")
.max_height(260.)
.show(ui, |ui| {
                        for row in &report.wbs {
                            ui.push_id(&row.wbs_id, |ui| {
                                crate::kit::rule(ui);
                                crate::theme::strong(ui, format!("{} | {}", row.wbs_id, row.baseline_name));
                                ui.small(format!(
                                    "Frozen parent: {} | Direct activities: {}",
                                    row.parent_id.as_deref().unwrap_or("None (root)"),
                                    if row.direct_activity_ids.is_empty() {
                                        "None".into()
                                    } else {
                                        row.direct_activity_ids.join(", ")
                                    }
));
                                let scope = if *subtree { &row.subtree } else { &row.direct };
                                ui.label(format!(
                                    "{}: {} activities",
                                    if *subtree {
                                        "Inclusive subtree"
                                    } else {
                                        "Direct scope"
                                    },
                                    scope.activity_count
));
                                crate::planned_value::wbs_money(ui, "Earned cost", &scope.earned);
                                crate::planned_value::wbs_money(
                                    ui,
                                    "Planned value",
                                    &scope.planned_value,
);
                                ui.label(format!(
                                    "Schedule variance: {}",
                                    scope
.schedule_variance
.as_ref()
.map_or("Unavailable".into(), |v| money(Some(v)))
));
                                ui.label(format!(
                                    "SPI: {}",
                                    scope
.schedule_performance_index
.as_deref()
.map(exact_signed)
.unwrap_or("Unavailable".into())
));
                                for note in &scope.notices {
                                    ui.small(note);
                                }
                            });
                        }
                        if report.wbs.is_empty() {
                            ui.label("No frozen WBS rows");
                        }
                    });
            }
        }
        crate::kit::rule(ui);
        let label = ui.label("New WBS schedule-indicator report path");
        crate::file_picker::path_box(ui, path, crate::file_picker::Kind::Save, "New WBS schedule-indicator report path", f32::INFINITY).labelled_by(label.id);
        ui.small("JSON includes both scopes and the activities behind them. An existing file is never overwritten.");
        let (mut close, mut outcome) = (false, None);
        ui.horizontal(|ui| {
            if ui
.add_enabled(
                    valid.is_ok(),
                    crate::kit::cmd("Export WBS schedule indicators"),
)
.clicked()
            {
                outcome = Some(
                    crate::dialogs::FileAction::ExportSam.check_issue_draft(self.issue_draft_changed())
.and_then(|()| s.export_saved_wbs_schedule_indicators(Path::new(path)))
.map(|()| "WBS schedule-indicator report exported".into()),
);
            }
            close = crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked();
        });
        (close, outcome)
    }

    fn schedule_indicators_body(
        &self,
        ui: &mut egui::Ui,
        cached: &Result<ScheduleIndicatorReport, String>,
        path: &mut String,
) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Schedule Indicators — Resource Only");
        ui.small("Saved manual performance inputs and fixed planned value. SV = earned − planned; SPI = earned / planned. Amounts are exact; no currency conversion.");
        let Some(s) = &self.session else {
            return (true, None);
        };
        let valid = current_schedule_report(s, cached);
        match &valid {
            Err(e) => {
                ui.colored_label(CRITICAL, e);
                ui.label("Commit changes and review saved Performance Inputs and the frozen baseline before reopening.");
            }
            Ok(r) => {
                crate::theme::strong(ui, format!(
                    "Baseline: {} (revision {})",
                    r.earned_cost.baseline_name, r.earned_cost.baseline_revision
));
                ui.label(format!(
                    "Current revision {} | Data Date {}",
                    r.earned_cost.current_revision, r.earned_cost.request.data_date
));
                ui.collapsing("Saved report sources", |ui| {
                    ui.small(format!("Baseline: {}", r.earned_cost.baseline_id));
                    ui.small(format!("Document: {}", r.earned_cost.document_sha256));
                    ui.small(format!("State: {}", r.earned_cost.state_sha256));
                    ui.small(format!(
                        "Calculation source: {}",
                        r.earned_cost.engine_source_sha256
));
                });
                let height = (ui.ctx().content_rect().height() - ui.min_rect().height() - 180.)
.clamp(80., 320.);
                egui::ScrollArea::vertical()
.id_salt("schedule-indicator-rows")
.max_height(height)
.show(ui, |ui| {
                        for row in &r.rows {
                            ui.push_id(&row.activity_id, |ui| {
                                crate::kit::rule(ui);
                                crate::theme::strong(ui, format!("{} | {}", row.activity_id, row.presence));
                                crate::layout::form_grid("schedule-metrics").num_columns(2)
.show(ui, |ui| {
                                        for (label, value) in [
                                            ("Earned cost", money(row.earned.as_ref())),
                                            ("Planned value", money(row.planned_value.as_ref())),
                                            (
                                                "Schedule variance",
                                                money(row.schedule_variance.as_ref()),
),
                                            (
                                                "SPI",
                                                row.schedule_performance_index
.as_deref()
.map(exact_signed)
.unwrap_or("Unavailable".into()),
),
                                        ] {
                                            ui.label(label);
                                            ui.label(value);
                                            ui.end_row();
                                        }
                                    });
                                for note in &row.notices {
                                    ui.small(note);
                                }
                                if let Some(e) = r
.earned_cost
.rows
.iter()
.find(|e| e.activity_id == row.activity_id)
                                {
                                    for note in &e.notices {
                                        ui.small(note);
                                    }
                                }
                                if let Some(p) = r
.planned_value
.rows
.iter()
.find(|p| p.activity_id == row.activity_id)
                                {
                                    for note in &p.notices {
                                        ui.small(note);
                                    }
                                }
                            });
                        }
                        if r.rows.is_empty() {
                            ui.label("No activity rows");
                        }
                    });
            }
        }
        crate::kit::rule(ui);
        let label = ui.label("New schedule-indicator report path");
        crate::file_picker::path_box(ui, path, crate::file_picker::Kind::Save, "New schedule-indicator report path", f32::INFINITY).labelled_by(label.id);
        ui.small(
            "JSON includes both reports. An existing file is never overwritten.",
);
        let (mut close, mut outcome) = (false, None);
        ui.horizontal(|ui| {
            if ui
.add_enabled(
                    valid.is_ok(),
                    crate::kit::cmd("Export schedule indicators"),
)
.clicked()
            {
                outcome = Some(
                    crate::dialogs::FileAction::ExportSam.check_issue_draft(self.issue_draft_changed())
.and_then(|()| export_schedule_report(s, cached, Path::new(path)))
.map(|()| "Schedule-indicator report exported".into()),
);
            }
            close = crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked();
        });
        (close, outcome)
    }
}
