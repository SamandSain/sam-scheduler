#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#[cfg(not(target_arch = "wasm32"))]
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;
// The browser has no local workspace: the same `sam_storage::...` paths resolve to a crate that says so.
#[cfg(target_arch = "wasm32")]
extern crate sam_storage_web as sam_storage;
#[cfg(target_arch = "wasm32")]
extern crate sam_commands_web as sam_commands;
/// The stand-in for the windows that need a local workspace or database: the browser has neither (dialogs.rs).
#[cfg(target_arch = "wasm32")]
mod browser_absent {
    #[derive(Debug)]
    pub struct Absent;
}
/// A blocking server call made on the UI thread (the sites marked `// web: blocking server call on the UI thread`): the
/// desktop runs it exactly as written; the browser cannot block, so it refuses until each site becomes a job.
#[cfg(not(target_arch = "wasm32"))]
macro_rules! ui_blocking {
    ([$ok:ty] $call:expr) => {
        $call
    };
    ($call:expr) => {
        $call
    };
}
#[cfg(target_arch = "wasm32")]
macro_rules! ui_blocking {
    ([$ok:ty] $call:expr) => {
        Err::<$ok, String>("This is not available in the browser yet.".to_owned())
    };
    ($call:expr) => {
        Err::<_, String>("This is not available in the browser yet.".to_owned())
    };
}
/// The settings the desktop keeps in files, kept in the browser's localStorage (browser only).
#[cfg(target_arch = "wasm32")]
mod browser_storage;
/// Background work written once for a thread (desktop) and a task (browser).
mod jobs;
/// The browser try-out: SAM in the browser with no account (its plain parts are also built for the unit tests).
#[cfg(any(target_arch = "wasm32", test))]
mod tryout;
/// The try-out's strip and pop-ups.
#[cfg(any(target_arch = "wasm32", test))]
mod tryout_popups;
mod activity_udf_ui;
mod file_picker;
/// Every read of a chosen file and write of a new file (the desktop's std::fs, the browser's uploads and downloads).
mod files;
mod udf_ui;
mod admin_preferences_ui;
mod currency_ui;
mod about_ui;
mod display_menu;
mod categories_ui;
mod live_ui;
mod share_ui;
mod exercises_ui;
mod phone;
mod progress_links_ui;
mod history_ui;
#[cfg(not(target_arch = "wasm32"))]
mod cloud_places_ui;
mod outside_saves;
mod problem_report;
mod funding_dictionary_ui;
mod calendar_copy_ui;
mod company_calendars_ui;
#[cfg(not(target_arch = "wasm32"))]
mod workspace_admin_ui;
mod admin_ui;
mod sign_in_ui;
mod open_shared_ui;
mod password_ui;
mod paste_rows_ui;
mod privilege_ui;
#[cfg(not(target_arch = "wasm32"))]
mod checkout_ui;
#[cfg(not(target_arch = "wasm32"))]
mod connection_settings_ui;
#[cfg(not(target_arch = "wasm32"))]
mod compat_admin_ui;
#[cfg(not(target_arch = "wasm32"))]
mod compat_database_ui;
/// Database Configuration and the sign-in window.
#[cfg(not(target_arch = "wasm32"))]
mod database_configuration_ui;
#[cfg(not(target_arch = "wasm32"))]
mod eppm_ui;
#[cfg(not(target_arch = "wasm32"))]
mod status_review_ui;
mod timesheets_ui;
#[cfg(not(target_arch = "wasm32"))]
mod project_copy_ui;
#[cfg(not(target_arch = "wasm32"))]
mod undo_import_ui;
#[cfg(not(target_arch = "wasm32"))]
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
#[cfg(not(target_arch = "wasm32"))]
mod send_project_ui;
#[cfg(not(target_arch = "wasm32"))]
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
pub use sam_ui_kit::font_faces;
pub use sam_ui_kit::bar_style;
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
mod circular_ui;
mod driving_path_ui;
mod schedule_comparison_ui;
mod window_analysis_ui;
mod window_analysis_windows;
mod xer_letters;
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
pub use sam_ui_kit::layout;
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
pub use sam_ui_kit::gantt;
pub use sam_ui_kit::gantt_bars;
pub use sam_ui_kit::guests;
mod gantt_drag;
mod gantt_link;
mod print;
mod print_dialogs;
mod report_wizard;
mod report_batch_ui;
mod website_ui;
mod import_export_wizards;
mod file_wizard;
mod schd_ui;
pub use sam_ui_kit::file_grid;
mod portfolio_select_ui;
mod new_activity_wizard;
mod exchange_formats_ui;
mod cpp_export_ui;
mod layouts;
mod column_picker;
mod leveling;
mod leveling_group_ui;
pub use sam_ui_kit::menus;
pub use sam_ui_kit::mirror;
pub use sam_ui_kit::icons;
pub use sam_ui_kit::kit;
pub use sam_ui_kit::lang;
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
#[cfg(not(target_arch = "wasm32"))]
mod reflection_ui;
mod global_change_editor;
mod global_change_ui;
mod find_replace;
mod spell_check;
mod performance;
pub use sam_ui_kit::probe;
mod planned_value;
mod progress_dialog;
mod rate_display;
pub use sam_ui_kit::compat_fields;
mod activity_form;
mod activity_details_tabs;
/// The one date and date-time field (the standard date edit with its calendar button), used by every dialog date.
pub use sam_ui_kit::date_picker;
mod preferences_ui;
mod mail_ui;
mod resource_usage;
mod usage_grid;
mod featviews;
mod usage_profile;
mod curve_dictionary;
mod resources;
mod assignment_window;
pub use sam_ui_kit::grid_role;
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
pub use sam_ui_kit::table;
pub use sam_ui_kit::task_sheet;
mod tracking_ui;
mod wbs_ui;
mod resource_clip;
mod editing_dialogs;
/// In-cell editing of the planner tables as edits them (one layer; table_cells.rs holds the App side).
pub use sam_ui_kit::cell_edit;
mod table_cells;
mod resource_pool;
// The shared rules every edit path follows: one route, one Undo step per action, views follow, read-only.
mod edit_rules;
/// A Start or Finish typed on an unstarted activity: The standard Confirmation offering Start On or Finish On.
mod date_constraint;
mod wbs_controls;
mod theme;
mod accessibility;
mod kept_choices;
mod help;
mod frame_tabs;
#[cfg(not(target_arch = "wasm32"))]
mod renderer;
#[cfg(test)]
mod test_dir;
#[cfg(test)]
mod named_controls_guard;
#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result {
    accessibility::start_language(None);
    sam_commands::report_page::find_script_font_with(font_faces::script_font_file);
    let args: Vec<_> = std::env::args().skip(1).collect();
    // The window that offers to email a crash report, and the installer's silent command line, are not a run of SAM.
    let window = match args.as_slice() {
        [flag, ..] if flag == "--problem-report" => false,
        [flag, _, ..] if flag == "--database-configuration" => false,
        [] | [_] => true,
        [flag, ..] => flag == "--workspace",
    };
    if window { problem_report::begin(); } else { sam_storage::crash_report::install("SAM Scheduler", env!("CARGO_PKG_VERSION")); }
    let result = open(&args);
    if let Err(error) = &result {
        sam_storage::run_log::line(&format!("SAM could not open its window: {error}"));
        if window { problem_report::without_a_window(); }
    }
    sam_storage::run_log::finish("Closed.");
    result
}

#[cfg(not(target_arch = "wasm32"))]
fn open(args: &[String]) -> eframe::Result {
    let path = match args {
        [flag, files @ ..] if flag == "--problem-report" => return problem_report::run_alone(files),
        [flag, path] if flag == "--workspace" => std::path::PathBuf::from(path),
        // The Start menu's Database Configuration and the installer's Next Steps (the standard.Launcher.DBConfig.exe);
        // with the standard /name=value parameters it runs the standard command line.
        [flag] if flag == "--database-configuration" => return database_configuration_ui::run_configuration(None),
        [flag, parameters @ ..] if flag == "--database-configuration" => {
            return database_configuration_ui::run_command_line(parameters);
        }
        // A double click on a.schd: the window that is open takes it, else SAM starts as it always does and opens it.
        [file] if sam_commands::schd::is_schd(std::path::Path::new(file)) => {
            let file = std::path::absolute(file).unwrap_or_else(|_| std::path::PathBuf::from(file));
            if schd_ui::request::hand_over(&file) { return Ok(()); }
            schd_ui::request::wait_with(file);
            return open(&[]);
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
            eprintln!("Usage: sam-desktop [FILE.schd | --workspace PATH | --database-configuration [/name=value ...]]");
            sam_storage::run_log::finish("Closed: the start parameters were not understood.");
            std::process::exit(2);
        }
    };
    sam_lan_client::cloud_app::note_program();
    renderer::launch(&path)
}

/// The id of the page's canvas (see index.html).
#[cfg(target_arch = "wasm32")]
const CANVAS_ID: &str = "sam_canvas";

/// What the page shows outside the canvas (index.html): hides the "Opening SAM Scheduler…" line, and puts `status`, when
/// given, in the page's alert box.
#[cfg(target_arch = "wasm32")]
fn page_status(status: Option<&str>) {
    let Some(document) = web_sys::window().and_then(|window| window.document()) else { return };
    if let Some(loading) = document.get_element_by_id("sam_loading") {
        let _ = loading.set_attribute("hidden", "");
    }
    if let (Some(text), Some(alert)) = (status, document.get_element_by_id("sam_status")) {
        alert.set_text_content(Some(text));
        let _ = alert.remove_attribute("hidden");
    }
}

/// The browser entry: the same `App` on the page's canvas.
#[cfg(target_arch = "wasm32")]
fn main() {
    use wasm_bindgen::JsCast as _;
    // log::... messages go to the browser's console.
    let _ = eframe::WebLogger::init(log::LevelFilter::Info);
    wasm_bindgen_futures::spawn_local(async {
        let canvas = web_sys::window()
.and_then(|window| window.document())
.and_then(|document| document.get_element_by_id(CANVAS_ID))
.and_then(|element| element.dyn_into::<web_sys::HtmlCanvasElement>().ok());
        let Some(canvas) = canvas else {
            log::error!("SAM could not find its drawing area on this page.");
            page_status(Some("SAM Scheduler could not find its drawing area on this page. Reload the page."));
            return;
        };
        // WebRunner::new installs eframe's panic handler (it logs the panic to the console); the hook set after it also
        // tells the person, then hands on to eframe's.
        let runner = eframe::WebRunner::new();
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            problem_report::page::keep(info);
            page_status(Some("SAM Scheduler stopped because of an error. Reload the page to open it again; you can then email us the report. What you saved to the server is safe; changes not yet saved are lost."));
            previous(info);
        }));
        let started = runner
.start(
                canvas,
                eframe::WebOptions::default(),
                Box::new(|cc| {
                    theme::install(&cc.egui_ctx);
                    sam_commands::report_page::find_script_font_with(font_faces::script_font_file);
                    font_faces::browser::bring_with(|file| wasm_bindgen_futures::spawn_local(async move {
                        if let Ok(bytes) = browser_storage::fetch_bytes(&format!("fonts/{file}")).await { font_faces::browser::arrived(file, bytes); }
                    }));
                    accessibility::start_language(Some(&cc.egui_ctx));
                    let mut app = app::App::new(std::path::PathBuf::new());
                    // The browser has no local workspace: SAM starts at the sign-in to the page's own SAM server,
                    // or, on the try-out page (the body says so), straight into the sample with no sign-in.
                    tryout::init();
                    if tryout::active() {
                        tryout::start(&mut app, &cc.egui_ctx);
                    } else {
                        app.open_browser_start(&cc.egui_ctx);
                        problem_report::page::begin(&mut app);
                    }
                    Ok(Box::new(app))
                }),
)
.await;
        match started {
            Ok(()) => page_status(None),
            Err(error) => {
                log::error!("SAM could not start: {error:?}");
                page_status(Some("SAM Scheduler could not start in this browser. It needs WebGL; try an up-to-date Chrome, Edge, Firefox or Safari."));
            }
        }
    });
}
