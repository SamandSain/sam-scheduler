//! Activity Details": the Predecessors and Successors grids, Relationship Type and Lag edited in their cells, the
//! Driving box shown from the last schedule, and Assign, Remove and GoTo under each grid). Each change goes through
//! SAM's own commands (`SetRelationshipPrecise`, `Unlink`) by `App::apply`, so a reviewed project stages it in Review
//! Changes as every other edit does. The columns each grid shows are the session's choice (relationship_columns.rs).
use crate::lang::{told, tr, trs};
use crate::app::App;
use crate::menus::Cmd;
use crate::relationship_columns::{self as columns, Column};
use eframe::egui;
use sam_commands::Command;
use sam_domain::{schedule::{Activity, Relationship}, workspace::ProjectDocument};

/// The two grids: which end of a relationship is this activity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Grid {
    Predecessors,
    Successors,
}

impl Grid {
    fn title(self) -> &'static str {
        match self { Grid::Predecessors => "Predecessors", Grid::Successors => "Successors" }
    }
    fn menu(self) -> &'static str {
        match self { Grid::Predecessors => "Predecessor Columns", Grid::Successors => "Successor Columns" }
    }
    fn assign(self) -> Cmd {
        match self { Grid::Predecessors => Cmd::AssignPredecessors, Grid::Successors => Cmd::AssignSuccessors }
    }
}

/// The selected row of each grid, kept for the session: the relationship's (predecessor, successor).
fn selected_id(grid: Grid) -> egui::Id {
    egui::Id::unique(("relationships-tab-selected", grid.title()))
}

/// The IDs of the predecessors that drive `activity` in the shown calculation, or None when no calculation marks
/// driving links (the standard behaviour then shows every Driving box clear).
fn driving_of(app: &App, activity: &str) -> Option<Vec<String>> {
    let calc = app.session.as_ref()?.state().display_calculation()?;
    let row = calc.activities.iter().find(|r| r.key.activity == activity)?;
    let value = row.values.get(sam_engine::compat::driving_flag::DRIVING_PREDS_KEY)?;
    Some(sam_engine::compat::driving_flag::driving_predecessors(value).into_iter().map(str::to_owned).collect())
}

impl App {
    /// The Relationships tab of the selected activity.
    pub(crate) fn relationships_tab(&mut self, ui: &mut egui::Ui, d: &ProjectDocument, a: &Activity) {
        let editable = self.can_edit_project();
        let mut command: Option<(Command, &'static str)> = None;
        let mut run = None;
        let mut go_to = None;
        // r18: Predecessors and Successors side by side, each with its buttons under it, as the reference's tab (r16-atlas
        // captures\activity-details	ab-relationships); stacked, the successors fell below the pane.
        ui.columns(2, |cols| {
        for (ui, grid) in cols.iter_mut().zip([Grid::Predecessors, Grid::Successors]) {
            let rows: Vec<&Relationship> = d.input.relationships.iter()
.filter(|r| match grid { Grid::Predecessors => r.successor == a.id, Grid::Successors => r.predecessor == a.id })
.collect();
            crate::kit::row(ui, |ui| {
                ui.label(egui::RichText::new(format!("{} ({})", grid.title(), rows.len())).family(crate::theme::semibold_family()));
                columns::menu(ui, grid.title(), grid.menu());
            });
            let shown = columns::chosen(ui.ctx(), grid.title());
            let key = selected_id(grid);
            let mut selected: Option<(String, String)> = ui.data(|m| m.get_temp(key));
            if selected.as_ref().is_some_and(|(p, s)| !rows.iter().any(|r| &r.predecessor == p && &r.successor == s)) {
                selected = None;
            }
            // r18: the reference's framed grid with its headings on the band (headings were small text over a bare pane).
            let heads: Vec<&str> = shown.iter().map(|c| columns::heading(*c)).collect();
            crate::kit::tab_table(ui, ("relationship-table", grid.title()), grid.title(), &heads, 90., |ui| {
                for r in &rows {
                    let other = match grid { Grid::Predecessors => &r.predecessor, Grid::Successors => &r.successor };
                    let pair = (r.predecessor.clone(), r.successor.clone());
                    let salt = (grid.title(), r.predecessor.as_str(), r.successor.as_str());
                    for column in &shown {
                        match column {
                            Column::Id => {
                                // Named by its grid, so a screen reader (and a test) tells it from the table's row.
                                let name = format!("{} {other}", if grid == Grid::Predecessors { "Predecessor" } else { "Successor" });
                                if ui.add(egui::Button::new(other.as_str()).selected(selected.as_ref() == Some(&pair)).frame_when_inactive(false)).accessible_name(told(name)).clicked() {
                                    selected = Some(pair.clone());
                                }
                            }
                            Column::Type => {
                                // Edited in the cell (the standard drop-down); a retained type SAM cannot edit is shown as is.
                                let known = sam_engine::validate_relationship_type(&r.relationship_type).is_ok();
                                let name = format!("{} Relationship Type", other);
                                if let Some(next) = crate::compat_fields::commit_choice(ui, ("rel-type", salt), &r.relationship_type, &crate::compat_fields::RELATIONSHIP_TYPES, &name, 150., editable && known) {
                                    command = Some((Command::SetRelationshipPrecise {
                                        predecessor: r.predecessor.clone(), successor: r.successor.clone(),
                                        relationship_type: next, lag_hours: r.lag_hours,
                                    }, "Relationship Type changed"));
                                    selected = Some(pair.clone());
                                }
                            }
                            Column::Lag => {
                                // Typed in the standard time units ("2d", "-4h"; a bare number in the Duration Format's unit).
                                let stored = crate::compat_fields::DurationEdit::lag(r.lag_hours, None).text;
                                let name = format!("{} Lag", other);
                                let known = sam_engine::validate_relationship_type(&r.relationship_type).is_ok();
                                if let Some(text) = crate::compat_fields::commit_field(ui, ("rel-lag", salt), &stored, &name, 80., editable && known) {
                                    let mut edit = crate::compat_fields::DurationEdit::lag(r.lag_hours, None);
                                    edit.text = text;
                                    match edit.to_lag(None).and_then(|lag| sam_commands::validate_editor_lag(d, lag).map(|()| lag)) {
                                        Ok(lag_hours) => command = Some((Command::SetRelationshipPrecise {
                                            predecessor: r.predecessor.clone(), successor: r.successor.clone(),
                                            relationship_type: r.relationship_type.clone(), lag_hours,
                                        }, "Lag changed")),
                                        Err(error) => self.report(Err(error)),
                                    }
                                    selected = Some(pair.clone());
                                }
                            }
                            Column::Driving => {
                                let driving = driving_of(self, &r.successor).is_some_and(|ids| ids.iter().any(|p| p == &r.predecessor));
                                let mut on = driving;
                                ui.add_enabled(false, egui::Checkbox::new(&mut on, "")).accessible_name(trs(format!("{} Driving", other)));
                            }
                            other_column => {
                                ui.label(columns::cell(d, r, other, *other_column));
                            }
                        }
                    }
                    ui.end_row();
                }
            });
            // The standard buttons under each grid.
            crate::kit::row(ui, |ui| {
                if ui.add_enabled(editable, crate::kit::cmd("Assign")).accessible_name(trs(format!("Assign {}", grid.title()))).clicked() {
                    run = Some(grid.assign());
                }
                let picked = selected.clone();
                if ui.add_enabled(editable && picked.is_some(), crate::kit::cmd("Remove")).accessible_name(trs(format!("Remove {}", grid.title()))).clicked()
                    && let Some((p, s)) = picked.clone()
                {
                    command = Some((Command::Unlink { predecessor: p, successor: s }, "Relationship removed"));
                    selected = None;
                }
                if ui.add_enabled(picked.is_some(), crate::kit::cmd("GoTo")).accessible_name(trs(format!("GoTo {}", grid.title()))).clicked()
                    && let Some((p, s)) = picked
                {
                    go_to = Some(match grid { Grid::Predecessors => p, Grid::Successors => s });
                }
            });
            ui.data_mut(|m| match &selected {
                Some(pair) => { m.insert_temp(key, pair.clone()); }
                None => m.remove::<(String, String)>(key),
            });
            ui.add_space(crate::layout::SP_SM);
        }
        });
        for link in &d.interproject_relationships {
            let [from, to] = [&link.predecessor, &link.successor];
            if [from, to].into_iter().any(|end| end.project == d.input.project.id && end.activity == a.id) {
                ui.label(format!("{} / {} \u{2192} {} / {}     {}     {}",
                    from.project, from.activity, to.project, to.activity, link.relationship_type,
                    crate::rate_display::duration_text(&link.lag_hours.to_string())))
.on_hover_text(tr("Link from the original XER packet"));
            }
        }
        if let Some((command, done)) = command {
            let result = self.apply(command).map(|()| format!("{done}. F9 recalculates; F10 commits."));
            self.report(result);
        }
        if let Some(cmd) = run {
            self.run(cmd, ui.ctx());
        }
        if let Some(id) = go_to {
            // The standard GoTo: the other activity becomes the selected one, its details shown.
            if self.select_activity(id.clone()) {
                self.message = format!("Activity {id} selected.");
                self.failure = false;
            }
        }
    }
}
