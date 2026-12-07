#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;
mod activity_udf_ui;
mod file_picker;
mod udf_ui;
mod admin_preferences_ui;
mod currency_ui;
mod about_ui;
mod display_menu;
mod categories_ui;
mod outside_saves;
mod funding_dictionary_ui;
mod calendar_copy_ui;
mod company_calendars_ui;
mod workspace_admin_ui;
mod admin_ui;
mod sign_in_ui;
mod open_shared_ui;
mod password_ui;
mod privilege_ui;
mod checkout_ui;
mod connection_settings_ui;
mod compat_admin_ui;
mod compat_database_ui;
/// Database Configuration and the sign-in window.
mod database_configuration_ui;
mod eppm_ui;
mod status_review_ui;
mod timesheets_ui;
mod project_copy_ui;
mod undo_import_ui;
mod window_memory;
mod new_project_ui;
mod planner_profiles;
mod planner_table;
mod projects_choices;
mod projects_chart_ui;
mod recent_projects;
#[cfg(test)]
mod mac_paths_check;
mod project_tabs;
mod planner_print;
#[cfg(windows)]
mod windows_print;
mod send_project_ui;
mod offline_ui;
mod record_merge_ui;
/// LDAP settings page and directory sign-in.
mod ldap_ui;
mod xml_exchange_ui;
mod welcome_ui;
/// The standard keyboard and window behaviour, colour and font pickers, and Bar Chart Options.
mod compat_behaviour;
mod compat_pickers;
mod bar_chart_options;
mod font_faces;
mod bar_style;
mod compat_windows;
mod print_setup;
mod expenses_window;
mod global_layout_window;
mod global_dictionary_window;
mod layout_windows;
mod group_sort_window;
mod activity_critical_path;
mod resources_by_role;
mod activity_work_type;
mod activity_clipboard;
mod dissolve;
mod activity_codes_ui;
mod assignment_codes_ui;
mod enterprise_codes_ui;
mod code_window;
mod html_notes;
mod docked_views;
mod enterprise_views;
mod table_style;
mod activity_code_assignments_ui;
mod app;
mod assignments;
mod baselines;
mod baseline_field_view;
mod calendar_dialog;
mod calendar_compat;
mod global_calendars_window;
mod replacement_ui;
mod relationship_columns;
mod relationships_tab;
// Collapse All and Collapse To of the EPS and WBS trees.
mod tree_commands;
mod image_thumbs;
mod check_schedule;
mod project_checker;
mod trace_logic;
mod schedule_comparison_ui;
mod window_analysis_ui;
mod window_analysis_windows;
mod ai_agent_ui;
mod schedule_health_ui;
mod schedule_health_view;
mod schedule_reports_ui;
mod submission_pack_ui;
mod progress_sheet_ui;
mod time_impact_ui;
mod portfolios_ui;
mod obs_ui;
mod global_security_ui;
mod exchange_templates_ui;
mod jobs_ui;
mod constraint_dialog;
mod cost_accounts;
mod dictionary_clipboard;
mod compat_dictionary;
mod list_dialog;
mod layout;
mod primary_resource_ui;
mod resource_shifts_ui;
mod material_ui;
mod roles;
mod role_assignment_ui;
mod costs;
mod assignment_pricing;
mod assignment_distribution;
mod dated_costs;
mod dialogs;
mod dialog_help;
mod expense_categories;
mod finance_ui;
mod float_path_columns;
mod summaries_ui;
mod top_down_ui;
mod expenses;
mod gantt;
mod gantt_bars;
mod gantt_drag;
mod gantt_link;
mod print;
mod print_dialogs;
mod report_wizard;
mod report_batch_ui;
mod website_ui;
mod import_export_wizards;
mod file_wizard;
mod file_grid;
mod portfolio_select_ui;
mod new_activity_wizard;
mod exchange_formats_ui;
mod cpp_export_ui;
mod layouts;
mod column_picker;
mod leveling;
mod leveling_group_ui;
mod menus;
mod icons;
mod kit;
mod command_reasons;
mod menu_commands;
mod chart_boxes;
mod hierarchy_chart;
mod network_view;
mod view_dialogs;
mod visualizer;
mod visualizer_print;
mod visualizer_template;
mod project_group;
mod project_fields_ui;
mod project_rename_ui;
mod global_names;
mod apply_actuals_ui;
/// Tools > Update Progress in the 25.12 release's layout.
mod update_progress_ui;
/// View > Columns > Customize... in the 25.12 release's Columns window.
mod columns_window;
/// View > Filters... in the 25.12 release's Filters and Filter windows.
mod filters_window;
mod pcf_ui;
mod reflection_ui;
mod global_change_editor;
mod global_change_ui;
mod find_replace;
mod spell_check;
mod performance;
mod probe;
mod planned_value;
mod progress_dialog;
mod rate_display;
mod compat_fields;
mod activity_form;
mod activity_details_tabs;
/// The one date and date-time field (the standard date edit with its calendar button), used by every dialog date.
mod date_picker;
mod preferences_ui;
mod mail_ui;
mod resource_usage;
mod usage_grid;
mod featviews;
mod usage_profile;
mod curve_dictionary;
mod resources;
mod assignment_window;
pub(crate) mod grid_role;
mod role_prices_ui;
mod role_print;
mod assign_activity_codes;
mod assign_picker;
mod assign_roles;
mod subject_udf_tab;
mod review;
mod feedback_tab;
mod document_details;
mod activity_summary_tab;
mod step_templates;
mod steps_ui;
mod notebook_ui;
mod rich_editor;
mod rich_text;
mod discussions_ui;
mod issue_draft;
mod draft_recovery;
mod issues_ui;
mod issue_navigator_ui;
mod risk_ui;
mod activity_risks_tab;
mod find_dialog;
mod step_templates_dialog;
mod issue_notify_ui;
mod threshold_draft;
mod thresholds_ui;
mod lan;
mod shared_catalog;
mod eps_ui;
mod company_codes_ui;
mod schedule_options_ui;
mod schedule_window;
mod table;
mod tracking_ui;
mod wbs_ui;
mod resource_clip;
mod editing_dialogs;
/// In-cell editing of the planner tables as edits them (one layer; table_cells.rs holds the App side).
mod cell_edit;
mod table_cells;
mod resource_pool;
// The shared rules every edit path follows: one route, one Undo step per action, views follow, read-only.
mod edit_rules;
/// A Start or Finish typed on an unstarted activity: The standard Confirmation offering Start On or Finish On.
mod date_constraint;
mod wbs_controls;
mod theme;
mod accessibility;
mod help;
mod frame_tabs;
mod renderer;
#[cfg(test)]
mod test_dir;
#[cfg(test)]
mod named_controls_guard;
fn main() -> eframe::Result {
    // r23-import (B3): a crash writes a report to SAM's crash-reports folder (nothing is sent); the next start says so.
    sam_storage::crash_report::install("SAM Scheduler", env!("CARGO_PKG_VERSION"));
    let args: Vec<_> = std::env::args().skip(1).collect();
    let path = match args.as_slice() {
        [flag, path] if flag == "--workspace" => std::path::PathBuf::from(path),
        // The Start menu's Database Configuration and the installer's Next Steps (the standard.Launcher.DBConfig.exe);
        // with the standard /name=value parameters it runs the standard command line.
        [flag] if flag == "--database-configuration" => return database_configuration_ui::run_configuration(None),
        [flag, parameters @ ..] if flag == "--database-configuration" => {
            return database_configuration_ui::run_command_line(parameters);
        }
        // The Start menu's SAM Scheduler: sign in to a configured database (set one up first when there is none),
        // as starts. SAM finds its databases itself; the shortcut passes nothing.
        [] => match database_configuration_ui::run_sign_in()? {
            Some(database_configuration_ui::Start::Workspace(path)) => path,
            // A database whose user the integration API accepted.
            Some(database_configuration_ui::Start::Compat { workspace, source, user }) => {
                return renderer::launch_with(&workspace, Some((source, user)));
            }
            None => return Ok(()),
        },
        _ => {
            eprintln!("Usage: sam-desktop [--workspace PATH | --database-configuration [/name=value ...]]");
            std::process::exit(2);
        }
    };
    renderer::launch(&path)
}
