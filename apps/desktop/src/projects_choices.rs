//! The Projects window's View > Group and Sort by and View > Columns choices that release offers beyond EPS and List
//!: Responsible Manager, Status, Check-out Status, Project Leveling Priority and one per
//! project code type to group by, and the Size, Responsible Manager and Dates column sets. Both are view choices:
//! they change what the table shows, not the saved layout (Customize... edits that).
use crate::app::App;
use sam_domain::planner_profiles::{CodeName, Column, Layout};

impl App {
    /// The column View > Group and Sort by slot `n` groups by (0 Responsible Manager, 1 Status, 2 Check-out Status,
    /// 3 Project Leveling Priority, 4 and up the project code types), or None for an empty code slot.
    pub(crate) fn projects_group_column(&self, n: u8) -> Option<Column> {
        match n {
            0 => Some(Column::Manager),
            1 => Some(Column::Status),
            2 => Some(Column::CheckoutStatus),
            3 => Some(Column::LevelingPriority),
            _ => self.planner_code_types.get(n as usize - 4).map(|name| Column::Code(CodeName::new(name))),
        }
    }

    /// View > Columns > Size (0), Responsible Manager (1) or Dates (2). The standard contents of these sets were not captured:
    /// SAM's choice (unverified).
    pub(crate) fn projects_column_set(&self, n: u8) -> Vec<Column> {
        use Column::*;
        match n {
            0 => {
                let size = self.planner_code_types.iter().find(|name| name.eq_ignore_ascii_case("Estimated Project Size"));
                [Id, Name].into_iter().chain(size.map(|name| Code(CodeName::new(name)))).collect()
            }
            1 => vec![Id, Name, Manager],
            _ => vec![Id, Name, PlannedStart, Start, Finish, DataDate, MustFinishBy],
        }
    }

    /// The layout the Projects table shows: the saved one with this window's column set and grouping applied.
    pub(crate) fn projects_layout_shown(&self, layout: &Layout) -> Layout {
        let mut shown = layout.clone();
        if let Some(columns) = &self.projects_columns {
            shown.columns.clone_from(columns);
        }
        if let Some(column) = self.projects_group_by {
            shown.group = Some(column);
            shown.group_then.clear();
        }
        shown
    }
}
