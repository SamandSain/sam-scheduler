//! The standard Table Font and Row for a dictionary window's grid (screenblk3). The standard Display menu of the Cost Accounts window
//! enables Table Font and Row; it opens the standard Table Font and Row dialog over that window's own font
//! and row height. SAM uses the same dialog body as View > Table Font and Row (`layouts::table_font_and_row`) and the
//! same settings (`TableLook`), kept per window beside the workspace in `<workspace>.window-tables.json` (the standard behaviour keeps
//! them with the window's layout for the user; they are display settings, not project data).
use crate::lang::told;
use eframe::egui;
use sam_domain::layouts::{ActivityLayout, TableLook};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn file(workspace: &Path) -> PathBuf {
    let name = workspace.file_name().map_or_else(|| "workspace".into(), |n| n.to_string_lossy().into_owned());
    workspace.with_file_name(format!("{name}.window-tables.json"))
}

fn cache_id(workspace: &Path) -> egui::Id {
    egui::Id::new(("window-tables", workspace.to_string_lossy().into_owned()))
}

/// Every window's saved settings (none when nothing was saved or the file cannot be read).
pub(crate) fn load(ctx: &egui::Context, workspace: &Path) -> BTreeMap<String, TableLook> {
    let id = cache_id(workspace);
    if let Some(cached) = ctx.data(|d| d.get_temp::<BTreeMap<String, TableLook>>(id)) {
        return cached;
    }
    let read: BTreeMap<String, TableLook> = std::fs::read_to_string(file(workspace)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    ctx.data_mut(|d| d.insert_temp(id, read.clone()));
    read
}

/// One window's settings (the defaults when none were saved).
pub(crate) fn look(ctx: &egui::Context, workspace: &Path, window: &str) -> TableLook {
    load(ctx, workspace).get(window).cloned().unwrap_or_default()
}

pub(crate) const PROJECTS: &str = "projects";

/// and Row: Show Icons checked; the Activities window's unchecked), as SAM draws them.
pub(crate) fn projects_default() -> TableLook {
    TableLook { show_icons: true, ..TableLook::default() }
}

/// One window's settings only when they were saved (None: the window keeps its own drawing).
pub(crate) fn saved(ctx: &egui::Context, workspace: &Path, window: &str) -> Option<TableLook> {
    load(ctx, workspace).get(window).cloned()
}

/// One window's saved settings read from the file itself (for a caller with no frame at hand).
pub(crate) fn read_saved(workspace: &Path, window: &str) -> Option<TableLook> {
    let all: BTreeMap<String, TableLook> = std::fs::read_to_string(file(workspace)).ok().and_then(|t| serde_json::from_str(&t).ok())?;
    all.get(window).cloned()
}

/// Saves one window's settings (the defaults remove its entry).
pub(crate) fn save_look(ctx: &egui::Context, workspace: &Path, window: &str, look: TableLook) -> Result<(), String> {
    save(ctx, workspace, window, look)
}

/// Where the Projects window's look (saved, else projects_default) is handed to planner_table for one frame.
pub(crate) fn planner_projects_look_id() -> egui::Id {
    egui::Id::new("planner-projects-table-look")
}

/// Where the Projects window's saved look is handed to the table drawing (gantt::show_layout) for one frame.
pub(crate) fn projects_look_id() -> egui::Id {
    sam_ui_kit::gantt::projects_look_id()
}

fn save(ctx: &egui::Context, workspace: &Path, window: &str, look: TableLook) -> Result<(), String> {
    let mut all = load(ctx, workspace);
    // The window's own defaults remove its entry: the Projects window's are projects_default (icons on), so a Projects
    // look with Show Icons off is kept, not dropped back to icons on.
    let default = if window == PROJECTS { look == projects_default() } else { look.is_default() };
    if default {
        all.remove(window);
    } else {
        all.insert(window.to_owned(), look);
    }
    let text = serde_json::to_string_pretty(&all).map_err(|e| e.to_string())?;
    std::fs::write(file(workspace), text).map_err(|e| format!("Could not save the table settings: {e}"))?;
    ctx.data_mut(|d| d.insert_temp(cache_id(workspace), all));
    Ok(())
}

/// A row's text in the window's font: size, bold and italic, and colour (`#RRGGBB`).
pub(crate) fn text(look: &TableLook, words: &str) -> egui::RichText {
    let mut t = egui::RichText::new(told(words));
    if let Some(size) = look.font_size {
        t = t.size(crate::theme::snap(f32::from(size)));
    }
    if look.font_bold {
        t = t.family(crate::theme::semibold_family());
    }
    if look.font_italic {
        t = t.italics();
    }
    if let Some(color) = look.font_color.as_deref().and_then(|c| egui::Color32::from_hex(c).ok()) {
        t = t.color(color);
    }
    t
}

/// The Table Font and Row dialog over one window's settings, while open.
#[derive(Debug)]
pub(crate) struct Editor {
    window: String,
    layout: ActivityLayout,
}

impl Editor {
    pub(crate) fn new(window: &str, look: TableLook) -> Self {
        Self { window: window.to_owned(), layout: ActivityLayout { version: 5, table: look, ..Default::default() } }
    }
}

/// Draws the dialog; `Some` once OK (saved) or Cancel ends it, with the message to show for OK.
pub(crate) fn show(ctx: &egui::Context, workspace: &Path, editor: &mut Editor) -> Option<Result<String, String>> {
    let mut done = None;
    let window = crate::theme::Modal::new(egui::Id::new(("window-table-font", editor.window.as_str()))).show(ctx, |ui| {
        crate::theme::heading(ui, "Table, Font and Row");
        let valid = editor.layout.validate();
        // The reference's window (r17): the sections at the left, OK, Cancel | Default | Help in the column at the right.
        crate::kit::beside(ui, |ui| {
            ui.spacing_mut().item_spacing.x = crate::kit::COLUMN_GAP;
            ui.vertical(|ui| crate::layouts::table_font_and_row_with(ui, &mut editor.layout, false));
            crate::kit::command_column(ui, |col| {
                if col.button(crate::kit::Btn::new("OK").default().enabled(valid.is_ok()).why("Fix the setting named below first.")) {
                    done = Some(save(ctx, workspace, &editor.window, editor.layout.table.clone()).map(|()| "Table font and row saved for this window.".to_owned()));
                }
                if col.button(crate::kit::Btn::new("Cancel")) {
                    done = Some(Ok(String::new()));
                }
                col.gap();
                if col.button(crate::kit::Btn::new("De&fault")) {
                    editor.layout.table = Default::default();
                }
            });
        });
        if let Err(e) = &valid {
            ui.colored_label(crate::theme::CRITICAL, told(e));
        }
    });
    if done.is_none() && crate::kit::dismissed(&window) {
        done = Some(Ok(String::new()));
    }
    done
}
