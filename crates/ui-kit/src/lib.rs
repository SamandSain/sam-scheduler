//! SAM's drawing code: the look (theme, kit, layout), the activity table and the Gantt chart, shared by the desktop
//! application and the browser build. Nothing here touches a local database, a file dialog or a thread: the callers hand
//! it the data and read back what the person did.
pub mod bar_chart_options;
pub mod bar_style;
pub mod cell_edit;
pub mod date_picker;
pub mod file_grid;
pub mod font_faces;
pub mod gantt;
pub mod gantt_bars;
pub mod shown_calendar;
pub mod gantt_drag;
pub mod gantt_link;
mod glide;
pub mod grid_role;
pub mod guests;
pub mod icons;
pub mod kit;
pub mod lang;
pub mod layout;
pub mod menus;
pub mod mirror;
pub mod compat_fields;
pub mod compat_pickers;
pub mod probe;
pub mod rate_display;
pub mod report_rows;
pub mod table;
pub mod task_sheet;
pub mod theme;
