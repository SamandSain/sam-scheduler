use crate::lang::{told, tr, trs};
use crate::theme::HintResponse;
use crate::{app::App, dialogs::Dialog, theme::*};
use eframe::egui;
use sam_commands::Session;
use sam_domain::{
    dated_costs::ExactMoney,
    planned_value::{PlannedValueRequest, WbsMoney, WbsPlannedValueReport},
};
use std::path::Path;

// Modal input blocking is not the provenance check: verify cache identity on every frame
// and again before exporting. Export still recomputes through the shared command.
pub fn current_report<'a>(
    s: &Session,
    cached: &'a Result<WbsPlannedValueReport, String>,
) -> Result<&'a WbsPlannedValueReport, String> {
    let r = cached.as_ref().map_err(Clone::clone)?;
    if s.dirty()
        || s.revision() != r.activities.current_revision
        || serde_json::to_vec(s.state())
.map(|b| sam_domain::sha256(&b))
.ok()
.as_deref()
            != Some(&r.activities.state_sha256)
    {
        return Err(
            "Project changed. Close and reopen Planned Value; previous figures are hidden.".into(),
);
    }
    Ok(r)
}

pub fn export(
    s: &Session,
    cached: &Result<WbsPlannedValueReport, String>,
    path: &Path,
) -> Result<(), String> {
    let r = current_report(s, cached)?;
    s.export_wbs_planned_value(&r.activities.request, path)
}

/// An amount in the user's Currency format (fmtsweep).
fn money(v: Option<&ExactMoney>) -> String {
    crate::rate_display::exact_money_or(v, "Unknown")
}

#[derive(Debug, Default)]
pub struct View {
    pub wbs: bool,
    pub subtree: bool,
}

pub(crate) fn wbs_money(ui: &mut egui::Ui, label: &str, value: &WbsMoney) {
    ui.label(trs(format!(
        "{label} total: {}",
        value
.total
.as_ref()
.map_or("Unavailable".into(), |v| money(Some(v)))
)));
    let partial = !value.unknown_activity_ids.is_empty();
    for amount in &value.known_by_currency {
        ui.label(format!(
            "{label} {}: {}",
            if partial {
                "partial known subtotal"
            } else {
                "known currency subtotal"
            },
            money(Some(amount))
));
    }
    if partial {
        ui.label(trs(format!(
            "{label} unknown activities: {}",
            value.unknown_activity_ids.join(", ")
)));
        ui.small(tr("Select Activity details for each unknown activity's reason."));
    }
    for notice in &value.notices {
        ui.small(told(notice));
    }
}

fn wbs_rows(ui: &mut egui::Ui, report: &WbsPlannedValueReport, subtree: bool) {
    // Parent-first display, retaining every frozen parent/ID instead of consulting current WBS.
    let mut children = std::collections::BTreeMap::new();
    for row in &report.wbs {
        children
.entry(row.parent_id.as_deref())
.or_insert_with(Vec::new)
.push(row);
    }
    let mut pending = children.get(&None).cloned().unwrap_or_default();
    pending.reverse();
    while let Some(row) = pending.pop() {
        if let Some(descendants) = children.get(&Some(row.wbs_id.as_str())) {
            pending.extend(descendants.iter().rev().copied());
        }
        ui.push_id(&row.wbs_id, |ui| {
            crate::kit::rule(ui);
            crate::theme::strong(ui, format!("{} | {}", row.wbs_id, row.baseline_name));
            ui.small(trs(format!(
                "Frozen parent: {}",
                row.parent_id.as_deref().unwrap_or("None (root)")
)));
            ui.small(trs(format!(
                "Direct activities: {}",
                if row.direct_activity_ids.is_empty() {
                    "None".into()
                } else {
                    row.direct_activity_ids.join(", ")
                }
)));
            let scope = if subtree { &row.subtree } else { &row.direct };
            ui.label(trs(format!(
                "{}: {} activities",
                if subtree {
                    "Inclusive subtree"
                } else {
                    "Direct scope"
                },
                scope.activity_count
)));
            if scope.activity_count == 0 {
                ui.label(tr("Empty scope - no activities or amounts"));
            } else {
                wbs_money(ui, "Resource budget", &scope.budget);
                wbs_money(ui, "Planned value", &scope.planned_value);
            }
        });
    }
    if report.wbs.is_empty() {
        ui.label(tr("No frozen WBS rows"));
    }
}

impl App {
    pub fn planned_value_dialog(&self, baseline_id: &str) -> Option<Dialog> {
        let s = self.session.as_ref()?;
        let request = PlannedValueRequest {
            baseline_id: baseline_id.into(),
            expected_revision: s.revision(),
            data_date: s.document().input.project.data_date.clone(),
        };
        let path = self
.workspace_path
.parent()
.unwrap_or(Path::new("."))
.join(format!(
                "{}-wbs-planned-value-{}-r{}.json",
                s.document().input.project.id,
                baseline_id.chars().take(12).collect::<String>(),
                s.revision()
));
        Some(Dialog::PlannedValue {
            report: Box::new(s.wbs_planned_value(&request)),
            path: path.display().to_string(),
            view: View::default(),
        })
    }

    pub fn planned_value_body(
        &self,
        ui: &mut egui::Ui,
        cached: &Result<WbsPlannedValueReport, String>,
        path: &mut String,
        view: &mut View,
) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Planned Value — Resource Only");
        ui.small(tr("Fixed resource budget × elapsed / total working hours. Shown in your Currency format; no currency conversion. No total BAC, expenses, curves, manual buckets or SPI."));
        let Some(s) = &self.session else {
            return (true, None);
        };
        let valid = current_report(s, cached);
        match &valid {
            Err(e) => {
                ui.colored_label(CRITICAL, told(e));
                ui.label(tr("Commit your changes, then select a baseline in Project > Maintain Baselines. Original baselines can still be exported there."));
            }
            Ok(report) => {
                let r = &report.activities;
                crate::theme::strong(ui, trs(format!(
                    "Baseline: {} (revision {})",
                    r.baseline_name, r.baseline_revision
)));
                ui.label(trs(format!(
                    "Current revision {} | Data Date {}",
                    r.current_revision, crate::gantt::display_date_time(&r.request.data_date, false)
)));
                ui.small(trs(format!(
                    "Baseline {}",
                    &r.request.baseline_id[..12.min(r.request.baseline_id.len())]
)))
.with_hint(&r.request.baseline_id);
                crate::kit::row(ui, |ui| {
                    ui.selectable_value(&mut view.wbs, false, tr("Activity details"));
                    ui.selectable_value(&mut view.wbs, true, tr("Frozen WBS"));
                });
                if view.wbs {
                    crate::kit::row(ui, |ui| {
                        ui.selectable_value(&mut view.subtree, false, tr("Direct activities"));
                        ui.selectable_value(&mut view.subtree, true, tr("Inclusive subtree"));
                    });
                    ui.small(tr("Frozen membership. Subtrees include descendants; never add parent and child totals."));
                }
                let height = (ui.ctx().content_rect().height() - ui.min_rect().height() - 190.)
.clamp(70., 280.);
                egui::ScrollArea::vertical()
.id_salt((
                        "planned-value-rows",
                        &r.request.baseline_id,
                        view.wbs,
                        view.subtree,
))
.max_height(height)
.show(ui, |ui| {
                        if view.wbs {
                            wbs_rows(ui, report, view.subtree);
                            return;
                        }
                        for row in &r.rows {
                            ui.push_id(&row.activity_id, |ui| {
                                crate::kit::rule(ui);
                                crate::theme::strong(ui, format!(
                                    "{} | {}",
                                    row.activity_id,
                                    row.baseline_name.as_deref().unwrap_or("Unknown name")
));
                                crate::layout::table_grid("planned-value-metrics").num_columns(2)
.show(ui, |ui| {
                                        for (label, value) in [
                                            ("Resource budget", money(row.budget.as_ref())),
                                            ("Planned value", money(row.planned_value.as_ref())),
                                            (
                                                "Frozen start",
                                                row.baseline_start
.as_deref()
.map_or("Unavailable".into(), crate::rate_display::date_time),
),
                                            (
                                                "Frozen finish",
                                                row.baseline_finish
.as_deref()
.map_or("Unavailable".into(), crate::rate_display::date_time),
),
                                            ("Frozen calendar", row.calendar_id.clone()),
                                            (
                                                "Elapsed / total work hours",
                                                row.elapsed_working_hours
.zip(row.working_hours)
.map_or("Unavailable".into(), |(a, b)| {
                                                        format!("{} / {}", crate::rate_display::units_number(a), crate::rate_display::units_number(b))
                                                    }),
),
                                        ] {
                                            ui.label(told(label));
                                            ui.label(value);
                                            ui.end_row();
                                        }
                                    });
                                for note in &row.notices {
                                    ui.small(told(note));
                                }
                            });
                        }
                        if r.rows.is_empty() {
                            ui.label(tr("No baseline activity rows"));
                        }
                    });
            }
        }
        crate::kit::rule(ui);
        let label = ui.label(tr("New planned-value report path"));
        crate::file_picker::path_box(ui, path, crate::file_picker::Kind::Save, "New planned-value report path", f32::INFINITY).labelled_by(label.id);
        ui.small(tr("JSON includes both WBS scopes and every activity row with its reason, whatever the view. An existing file is never replaced."));
        let (mut close, mut outcome) = (false, None);
        crate::kit::row(ui, |ui| {
            if ui
.add_enabled(valid.is_ok(), crate::kit::cmd("Export planned value"))
.clicked()
            {
                outcome = Some(
                    crate::dialogs::FileAction::ExportSam.check_issue_draft(self.issue_draft_changed())
.and_then(|()| export(s, cached, Path::new(path)))
.map(|()| "WBS and activity planned-value report exported".into()),
);
            }
            close = crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked();
        });
        (close, outcome)
    }
}
