//! Activity flags and assignment flags on an imported project.
//!
//! The activity's own TASK fields (Resource Dependent / Task Dependent work type and its duration type, percent
//! complete type, leveling priority, Auto Compute Actuals) are typed into the document at import, so reading them needs
//! nothing and an edit is the plain activity edit: the XER export projects the document and writes only the cells that
//! differ from the file's own projection (TASK.task_type, duration_type, complete_pct_type, priority_type,
//! auto_compute_act_flag).
//!
//! The flags that live on an assignment (Drive Activity Dates, Units/Time) and a work type change that reads the
//! activity's assignments need the file's assignments typed first: `adopt_for` does that on the first such edit, with
//! the same typing the assignment edits use (`resource_copy::adopt`). The export then writes TASKRSRC.rollup_dates_flag
//! and the rate cells of the changed rows only. Nothing here refuses what the standard behaviour accepts.
use crate::{Command, resource_copy};
use sam_domain::workspace::ProjectDocument;

/// Whether the command reads or writes the assignments of an activity as a flag (driving, Units/Time) or through a work
/// type change.
pub(crate) fn needs_assignments(command: &Command) -> bool {
    matches!(
        command,
        Command::SetAssignmentDriving { .. } | Command::SetAssignmentFixedRate { .. } | Command::SetActivityWorkType { .. }
)
}

/// Types the file's resources and assignments into the document before such an edit. A project the file cannot type
/// (no assignments, or none this typing reads) keeps its activities as they are: the activity's own fields still edit.
/// Returns whether anything was typed.
pub(crate) fn adopt_for(doc: &mut ProjectDocument, command: &Command) -> bool {
    if !needs_assignments(command) {
        return false;
    }
    resource_copy::adopt(doc, None).unwrap_or(false)
}
