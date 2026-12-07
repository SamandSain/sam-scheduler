//! dispatch live in the parent modules. Seeded here: workspace.open and projects.list (projects.rs),
//! activities.list and activities.update (activities.rs), relationships.list, resources.list, schedule
//! (scheduling.rs), the generic reviewed project.edit (edit.rs) and export.xer (exchange.rs).
use crate::registry::Builder;

mod activities;
mod baselines;
mod calendars;
mod codes;
mod controls;
pub(crate) mod edit;
mod eppm;
mod exchange;
mod import_undo;
mod layouts;
mod compat_database;
mod planning;
mod progress_sheet;
mod project_create;
mod projects;
mod relationships;
mod reports;
mod resources;
mod schedule_health;
mod submission_pack;
mod schedule_report;
mod scheduling;
mod time_impact;
pub(crate) mod util;
mod wbs;
mod workspace_changes;

pub(crate) fn register(builder: &mut Builder) {
    projects::register(builder);
    project_create::register(builder);
    activities::register(builder);
    relationships::register(builder);
    wbs::register(builder);
    resources::register(builder);
    codes::register(builder);
    calendars::register(builder);
    controls::register(builder);
    scheduling::register(builder);
    schedule_health::register(builder);
    submission_pack::register(builder);
    planning::register(builder);
    progress_sheet::register(builder);
    workspace_changes::register(builder);
    baselines::register(builder);
    layouts::register(builder);
    reports::register(builder);
    time_impact::register(builder);
    schedule_report::register(builder);
    exchange::register(builder);
    import_undo::register(builder);
    edit::register(builder);
    compat_database::register(builder);
    eppm::register(builder);
}
