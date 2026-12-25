//! UI-04 Predecessor Columns and Successor Columns (gap audit item 12): the activity Relationships tab lists its
//! predecessors and its successors in two tables, and each table's Columns menu chooses what it shows (the standard
//! Predecessor Columns and Successor Columns dialogs, from the standard help). Which columns the standard behaviour offers in each table, and
//! Details. The tab edits Relationship Type and Lag in their cells. The 25.12 release's
//! grids lead with Project ID and WBS, then Activity ID, Activity Name, Relationship
//! Type, Lag and Driving.
use crate::lang::told;
use eframe::egui;
use sam_domain::{schedule::Relationship, workspace::ProjectDocument};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Column {
    /// The far activity's project (the standard first column).
    ProjectId,
    Id,
    Name,
    Type,
    Lag,
    ActivityType,
    Calendar,
    Status,
    Wbs,
    /// The standard Driving box: whether this link drove the successor's date in the last schedule.
    Driving,
}

pub(crate) const COLUMNS: [(Column, &str); 10] = [
    (Column::ProjectId, "Project ID"),
    (Column::Wbs, "WBS"),
    (Column::Id, "Activity ID"),
    (Column::Name, "Activity Name"),
    (Column::Type, "Relationship Type"),
    (Column::Lag, "Lag"),
    (Column::Driving, "Driving"),
    (Column::ActivityType, "Activity Type"),
    (Column::Calendar, "Calendar"),
    (Column::Status, "Activity Status"),
];

pub(crate) const DEFAULT: [Column; 7] = [Column::ProjectId, Column::Wbs, Column::Id, Column::Name, Column::Type, Column::Lag, Column::Driving];

fn key(table: &str) -> egui::Id {
    egui::Id::unique(("relationship-columns", table))
}

/// The session's chosen columns of one table ("Predecessors" or "Successors"), in `COLUMNS` order.
pub(crate) fn chosen(ctx: &egui::Context, table: &str) -> Vec<Column> {
    ctx.data(|d| d.get_temp::<Vec<Column>>(key(table))).unwrap_or_else(|| DEFAULT.to_vec())
}

/// Turn one column on or off, keeping `COLUMNS` order. The Activity ID always stays, so each row names its activity.
pub(crate) fn toggled(columns: &[Column], column: Column) -> Vec<Column> {
    if column == Column::Id {
        return columns.to_vec();
    }
    let on = !columns.contains(&column);
    COLUMNS.iter().map(|(c, _)| *c).filter(|c| if *c == column { on } else { columns.contains(c) }).collect()
}

/// The Columns menu of one table (Predecessor Columns or Successor Columns).
pub(crate) fn menu(ui: &mut egui::Ui, table: &str, title: &str) {
    let columns = chosen(ui.ctx(), table);
    ui.menu_button(told(title), |ui| {
        for (column, label) in COLUMNS {
            let mut on = columns.contains(&column);
            if ui.add_enabled(column != Column::Id, egui::Checkbox::new(&mut on, told(label))).changed() {
                let next = toggled(&columns, column);
                ui.ctx().data_mut(|d| d.insert_temp(key(table), next));
            }
        }
        if ui.add(crate::kit::cmd("Default")).clicked() {
            ui.ctx().data_mut(|d| d.insert_temp(key(table), DEFAULT.to_vec()));
        }
    });
}

pub(crate) fn heading(column: Column) -> &'static str {
    COLUMNS.iter().find(|(c, _)| *c == column).map_or("", |(_, label)| label)
}

/// One cell of relationship `r`; `other` is the activity at its far end.
pub(crate) fn cell(doc: &ProjectDocument, r: &Relationship, other: &str, column: Column) -> String {
    let activity = doc.input.activities.iter().find(|a| a.id == other);
    match column {
        // Relationships inside one project; links to other projects are listed under the grids (relationships_tab.rs).
        Column::ProjectId => doc.input.project.id.clone(),
        Column::Id => other.to_owned(),
        Column::Name => doc.activity_names.get(other).cloned().unwrap_or_default(),
        Column::Type => r.relationship_type.clone(),
        Column::Lag => crate::rate_display::lag(r.lag_hours),
        Column::ActivityType => activity.map(|a| a.activity_type.clone()).unwrap_or_default(),
        Column::Calendar => activity.map(|a| sam_domain::calendars::display_label(&doc.input, &a.calendar)).unwrap_or_default(),
        Column::Status => activity.map(|a| a.status.clone()).unwrap_or_default(),
        Column::Wbs => activity.map(|a| a.wbs.clone()).unwrap_or_default(),
        // Drawn as a box by the Relationships tab (relationships_tab.rs).
        Column::Driving => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Not run yet.
    #[test]
    fn columns_toggle_in_their_order_and_the_activity_id_stays() {
        let with_status = toggled(&DEFAULT, Column::Status);
        assert_eq!(with_status, vec![Column::ProjectId, Column::Wbs, Column::Id, Column::Name, Column::Type, Column::Lag, Column::Driving, Column::Status]);
        assert_eq!(toggled(&with_status, Column::Name), vec![Column::ProjectId, Column::Wbs, Column::Id, Column::Type, Column::Lag, Column::Driving, Column::Status]);
        assert_eq!(toggled(&DEFAULT, Column::Wbs), vec![Column::ProjectId, Column::Id, Column::Name, Column::Type, Column::Lag, Column::Driving], "The standard WBS column can be hidden");
        assert_eq!(heading(Column::ProjectId), "Project ID");
        assert_eq!(toggled(&DEFAULT, Column::Id), DEFAULT.to_vec(), "the Activity ID cannot be hidden");
        assert_eq!(heading(Column::Type), "Relationship Type");
    }
}
