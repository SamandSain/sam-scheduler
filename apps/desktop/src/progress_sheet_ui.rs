//! "go" on design\0.4's XP-EXPORT, XP-SHEET and XP-IMPORT). The field gets its unfinished work for the next weeks as an
//! Excel workbook with the cells to fill shaded; the filled workbook comes back as a preview of every value that changes
//! and every value that needs a person, and Apply sends the changes to Review Changes. Nothing changes before that
//! confirmation; the engine (`sam_commands::progress_sheet`) never writes the workbook it reads.
use crate::lang::{told, tr, trs};
use crate::app::App;
use crate::dialogs::Dialog;
use crate::kit::{self, Btn, Col};
use crate::layout::{SP_SM, SP_XS};
use crate::theme;
use eframe::egui;
use sam_commands::progress_sheet::{ActivityChoice, ExportColumns, ExportOptions, ExportSummary, ImportPreview, NoteKind, ResultKind};
use std::path::{Path, PathBuf};

/// File > Export Progress Sheet....
pub(crate) fn open_export(app: &mut App) {
    match ProgressExport::new(app) {
        Ok(window) => app.open_dialog(Dialog::ProgressExport(Box::new(window))),
        Err(e) => app.report(Err(e)),
    }
}

/// File > Import Progress Sheet...: the file first, then the preview.
pub(crate) fn open_import(app: &mut App) {
    // A shared project takes the sheet too (4 Dec 2026): its changes go through the shared project's Review Changes and
    // the server checks each one (activity progress, percent complete, the notes and the data date move).
    #[cfg(not(target_arch = "wasm32"))]
    {
        let folder = app.workspace_path.parent().map(Path::to_path_buf).unwrap_or_default();
        let Some(path) = crate::file_picker::pick(crate::file_picker::Kind::Open, "Import Progress Sheet", &folder.display().to_string()).map(PathBuf::from) else { return };
        let window = ProgressImport::read(app, path);
        app.open_dialog(Dialog::ProgressImport(Box::new(window)));
    }
    // The browser has no file dialog to ask first: the window opens with the upload box (Browse... brings the sheet in), and
    // Read Sheet then shows the same preview.
    #[cfg(target_arch = "wasm32")]
    app.open_dialog(Dialog::ProgressImport(Box::new(ProgressImport::choosing())));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Which {
    StartingBy,
    All,
    Chosen,
}

/// Export Progress Sheet (XP-EXPORT).
pub(crate) struct ProgressExport {
    summary: ExportSummary,
    which: Which,
    per_wbs: bool,
    columns: ExportColumns,
    path: String,
    error: Option<String>,
    pub(crate) next: Option<Dialog>,
}

impl std::fmt::Debug for ProgressExport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProgressExport").field("project", &self.summary.project_id).finish()
    }
}

impl ProgressExport {
    pub(crate) fn new(app: &App) -> Result<Self, String> {
        let summary = engine::summary(app)?;
        let folder = app.workspace_path.parent().map(Path::to_path_buf).unwrap_or_default();
        let path = folder.join(&summary.default_file_name).display().to_string();
        Ok(Self { summary, which: Which::StartingBy, per_wbs: true, columns: ExportColumns::default(), path, error: None, next: None })
    }

    /// Tests name the file to write.
    #[cfg(test)]
    pub(crate) fn set_path(&mut self, path: &str) {
        self.path = path.to_owned();
    }

    fn chosen_ids(app: &App) -> Vec<String> {
        let mut ids: Vec<String> = app.selected_activities.iter().cloned().collect();
        ids.sort();
        ids
    }

    fn options(&self, app: &App) -> ExportOptions {
        let activities = match self.which {
            Which::StartingBy => ActivityChoice::StartingBy { date: self.summary.default_date.clone() },
            Which::All => ActivityChoice::AllUnfinished,
            Which::Chosen => ActivityChoice::Given { ids: Self::chosen_ids(app) },
        };
        ExportOptions { activities, one_sheet_per_wbs: self.per_wbs, columns: self.columns.clone(), file: self.path.trim().to_owned() }
    }

    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui, _ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        let mut close = false;
        let mut outcome = None;
        theme::heading(ui, "Export Progress Sheet");
        let count = |key: &str| self.summary.choices.iter().find(|c| c.choice == key).map(|c| (c.label.clone(), c.text.clone())).unwrap_or_default();
        let (starting_label, starting_count) = count("starting_by");
        let (all_label, all_count) = count("all_unfinished");
        let (given_label, given_count) = count("given");
        let chosen = Self::chosen_ids(app);
        let given_count = if chosen.is_empty() { given_count } else { crate::window_analysis_ui::count(chosen.len(), "activity", "activities") };
        crate::kit::beside(ui, |ui| {
            ui.spacing_mut().item_spacing.x = kit::COLUMN_GAP;
            ui.vertical(|ui| {
                crate::kit::set_width(ui, 540.);
                kit::option_group(ui, "Activities", |ui| {
                    choice(ui, &mut self.which, Which::StartingBy, &starting_label, &starting_count);
                    choice(ui, &mut self.which, Which::All, &all_label, &all_count);
                    ui.add_enabled_ui(!chosen.is_empty(), |ui| choice(ui, &mut self.which, Which::Chosen, &given_label, &given_count));
                });
                ui.add_space(SP_SM);
                kit::option_group(ui, "The sheet", |ui| {
                    ui.radio_value(&mut self.per_wbs, true, tr("One sheet per WBS, for each foreman"));
                    ui.radio_value(&mut self.per_wbs, false, tr("One sheet"));
                    ui.checkbox(&mut self.columns.actuals, tr("Actual Start, Actual Finish, Remaining Duration"));
                    ui.checkbox(&mut self.columns.percent_complete, tr("% Complete"));
                    ui.checkbox(&mut self.columns.notes, tr("A notes column"));
                });
                ui.add_space(SP_SM);
                crate::kit::row(ui, |ui| {
                    let caption = ui.label(tr("File"));
                    let w = crate::layout::Width::Long.points(ui);
                    crate::file_picker::path_box(ui, &mut self.path, crate::file_picker::Kind::Save, "Export Progress Sheet", w).labelled_by(caption.id);
                });
                ui.label(egui::RichText::new(told(&self.summary.note)).color(theme::SECONDARY));
                if let Some(e) = &self.error {
                    ui.colored_label(theme::CRITICAL, told(e));
                }
            });
            let any = self.columns.actuals || self.columns.percent_complete || self.columns.notes;
            kit::command_column(ui, |col| {
                if col.button(Btn::new("&Save").default().enabled(any && !self.path.trim().is_empty()).why("Choose at least one kind of cell to fill, and the file.")) {
                    let options = self.options(app);
                    match engine::export(app, &options) {
                        Ok(text) => {
                            outcome = Some(Ok(text));
                            close = true;
                        }
                        Err(e) => self.error = Some(e),
                    }
                }
                if col.button(Btn::new("Cancel")) {
                    close = true;
                }
                col.gap();
                crate::dialog_help::column_help(col, "dlg-progress-sheet");
            });
        });
        (close, outcome)
    }
}

/// One radio choice with its count after it, quiet.
fn choice(ui: &mut egui::Ui, value: &mut Which, this: Which, label: &str, count: &str) {
    crate::kit::row(ui, |ui| {
        ui.radio_value(value, this, told(label));
        ui.label(egui::RichText::new(told(count)).color(theme::SECONDARY));
    });
}

/// Import Progress Sheet (XP-IMPORT).
pub(crate) struct ProgressImport {
    path: PathBuf,
    preview: Result<ImportPreview, String>,
    only_needs_you: bool,
    /// The data date the sheet's progress runs to, when its actuals go past the project's: moved first, in the same
    /// Review Changes (on by default; off leaves those rows needing you).
    move_to: Option<String>,
    move_data_date: bool,
    /// The browser's first step: the upload box's text, until the sheet is read (always None on the desktop, which asks
    /// for the file before the window opens).
    choosing: Option<String>,
    /// The answers of a phone in place of a sheet, with the number of the question (progress_links_ui.rs).
    phone: Option<(i64, sam_commands::progress_sheet::phone::Sent)>,
    pub(crate) next: Option<Dialog>,
}

impl std::fmt::Debug for ProgressImport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProgressImport").field("path", &self.path).finish()
    }
}

impl ProgressImport {
    pub(crate) fn read(app: &App, path: PathBuf) -> Self { Self::of(app, path, None) }

    /// What somebody on the site answered, looked over as a sheet is.
    pub(crate) fn from_phone(app: &App, link: i64, sent: sam_commands::progress_sheet::phone::Sent) -> Self { Self::of(app, PathBuf::new(), Some((link, sent))) }

    fn of(app: &App, path: PathBuf, phone: Option<(i64, sam_commands::progress_sheet::phone::Sent)>) -> Self {
        let read = |date: Option<&str>| match &phone { Some((_, sent)) => engine::answers(app, sent, date), None => engine::preview(app, &path, date) };
        let first = read(None);
        let move_to = first.as_ref().ok().and_then(|p| p.suggested_data_date.clone());
        // With a suggested data date the preview is read again at it, so those rows show as the changes they will be.
        let preview = match &move_to {
            Some(date) => read(Some(date)),
            None => first,
        };
        Self { path, preview, only_needs_you: false, move_data_date: move_to.is_some(), move_to, choosing: None, phone, next: None }
    }

    /// The browser's window before a sheet is chosen: the upload box and Read Sheet.
    #[cfg(target_arch = "wasm32")]
    fn choosing() -> Self {
        Self { path: PathBuf::new(), preview: Err(String::new()), only_needs_you: false, move_to: None, move_data_date: false, choosing: Some(String::new()), phone: None, next: None }
    }

    /// The window while the sheet is still to be chosen (the browser): the box to bring it in with, and Read Sheet, which
    /// reads it and turns this window into the preview.
    fn show_choosing(&mut self, app: &mut App, ui: &mut egui::Ui) -> (bool, Option<Result<String, String>>) {
        let mut close = false;
        let mut read = false;
        let mut chosen = self.choosing.take().unwrap_or_default();
        theme::heading(ui, "Import Progress Sheet");
        crate::kit::beside(ui, |ui| {
            ui.spacing_mut().item_spacing.x = kit::COLUMN_GAP;
            ui.vertical(|ui| {
                crate::kit::set_width(ui, kit::beside_commands(ui, 880.));
                ui.spacing_mut().item_spacing.y = SP_XS + 2.;
                crate::kit::row(ui, |ui| {
                    let caption = ui.label(tr("File"));
                    let w = crate::layout::Width::Long.points(ui);
                    crate::file_picker::path_box(ui, &mut chosen, crate::file_picker::Kind::Open, "Import Progress Sheet", w).labelled_by(caption.id);
                });
                ui.label(egui::RichText::new(tr("Bring in the filled-in Excel sheet with Browse..., then Read Sheet. SAM shows what would change; nothing changes until you apply it.")).color(theme::SECONDARY));
            });
            kit::command_column(ui, |col| {
                if col.button(Btn::new("&Read Sheet").default().enabled(!chosen.trim().is_empty()).why("Bring the sheet in with Browse... first.")) {
                    read = true;
                }
                if col.button(Btn::new("Close")) {
                    close = true;
                }
                col.gap();
                crate::dialog_help::column_help(col, "dlg-progress-sheet");
            });
        });
        if read {
            *self = Self::read(app, PathBuf::from(chosen.trim()));
        } else {
            self.choosing = Some(chosen);
        }
        (close, None)
    }

    #[cfg(test)]
    pub(crate) fn preview(&self) -> Result<&ImportPreview, &String> {
        self.preview.as_ref()
    }

    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        if self.choosing.is_some() {
            return self.show_choosing(app, ui);
        }
        let mut close = false;
        let mut outcome = None;
        let phone = self.phone.is_some();
        // While people work in the project together a change is saved at once: this window is the review then.
        let at_once = app.saves_at_once();
        match &self.phone {
            Some((_, sent)) => theme::heading(ui, &trs(format!("Progress from {}", sent.from))),
            None => theme::heading(ui, "Import Progress Sheet"),
        };
        crate::kit::beside(ui, |ui| {
            ui.spacing_mut().item_spacing.x = kit::COLUMN_GAP;
            ui.vertical(|ui| {
                crate::kit::set_width(ui, kit::beside_commands(ui, 880.));
                ui.spacing_mut().item_spacing.y = SP_XS + 2.;
                if phone { if let Ok(p) = &self.preview { ui.label(egui::RichText::new(told(&p.belongs.text)).color(theme::SECONDARY)); } }
                else { crate::layout::form_grid("xp-import").show(ui, |ui| {
                    kit::label_cell(ui, "File");
                    ui.label(self.path.display().to_string());
                    ui.end_row();
                    if let Ok(p) = &self.preview {
                        kit::label_cell(ui, "Belongs to");
                        crate::kit::row(ui, |ui| {
                            if p.refused.is_none() && p.belongs.this_project {
                                theme::chip(ui, "This project", theme::Chip::Green);
                            } else {
                                theme::chip(ui, "Not this project", theme::Chip::Red);
                            }
                            ui.label(egui::RichText::new(told(&p.belongs.text)).color(theme::SECONDARY));
                        });
                        ui.end_row();
                    }
                }); }
                if let Some(date) = self.move_to.clone() {
                    let day = crate::rate_display::date(&date);
                    let words = format!("Move the data date to {day} first, because the progress runs to it. Then schedule (F9).");
                    if ui.checkbox(&mut self.move_data_date, told(words)).changed() {
                        let to = self.move_data_date.then_some(date.as_str());
                        self.preview = match &self.phone { Some((_, sent)) => engine::answers(app, sent, to), None => engine::preview(app, &self.path, to) };
                    }
                }
                match &self.preview {
                    Err(e) => {
                        ui.colored_label(theme::CRITICAL, told(e));
                    }
                    Ok(p) if p.refused.is_some() => {
                        ui.colored_label(theme::CRITICAL, told(p.refused.clone().unwrap_or_default()));
                    }
                    Ok(p) => {
                        for note in &p.notes {
                            let colour = match note.kind {
                                NoteKind::NeedsYou => theme::LATE_TEXT,
                                NoteKind::Info => theme::SECONDARY,
                            };
                            ui.colored_label(colour, told(&note.text));
                        }
                        crate::kit::row(ui, |ui| {
                            ui.spacing_mut().item_spacing.x = SP_SM;
                            theme::chip(ui, &crate::lang::trs(format!("{} values change", p.counts.values_change)), theme::Chip::Green);
                            theme::chip(ui, &crate::lang::trs(format!("{} unchanged", p.counts.unchanged)), theme::Chip::Slate);
                            if p.counts.need_you > 0 {
                                theme::chip(ui, &crate::lang::trs(format!("{} need you", p.counts.need_you)), theme::Chip::Red);
                            }
                        });
                        rows(ui, p, self.only_needs_you, phone);
                        // r25-resprog: what the resource assignments take from their activity's new progress (actual start, finish,
                        // nothing remaining), one plain line per activity, so nothing is filled in silently.
                        if !p.assignment_dates.is_empty() {
                            kit::option_group(ui, "Resource assignments follow their activities", |ui| {
                                for note in &p.assignment_dates {
                                    ui.add(egui::Label::new(told(&note.text)).wrap());
                                }
                            });
                        }
                        // What the site wrote, in its own words: it is often why the dates are what they are.
                        if !p.activity_notes.is_empty() {
                            kit::option_group(ui, if phone { "Notes from the phone" } else { "Notes from the sheet" }, |ui| {
                                for note in &p.activity_notes {
                                    ui.add(egui::Label::new(egui::RichText::new(format!("{} {}: {}", note.activity, note.name, note.text)).color(theme::INK)).wrap());
                                }
                            });
                        }
                        ui.label(egui::RichText::new(told(&p.footer)).color(theme::SECONDARY));
                    }
                }
            });
            let ready = self.preview.as_ref().is_ok_and(|p| p.refused.is_none() && !p.edits.is_empty());
            let needs = self.preview.as_ref().is_ok_and(|p| p.counts.need_you > 0);
            kit::command_column(ui, |col| {
                if col.button(Btn::new(if at_once { "&Apply" } else { "&Apply..." }).default().enabled(ready).why(if phone { "Nothing in the answers changes this project." } else { "Nothing in the sheet changes this project." })) {
                    if let Ok(p) = &self.preview {
                        match engine::apply(app, p) {
                            Ok(()) => {
                                if let Some((link, _)) = &self.phone { app.progress_answers_taken(ctx, *link); }
                                outcome = Some(Ok(if at_once { "Saving\u{2026}" } else if phone { "The answers are in Review Changes. Nothing changes until you confirm there; then schedule the project (F9)." } else { "The sheet's changes are in Review Changes. Nothing changes until you confirm there; then schedule the project (F9)." }.into()));
                                close = true;
                            }
                            Err(e) => outcome = Some(Err(e)),
                        }
                    }
                }
                let caption = if self.only_needs_you { "Show &Every Row" } else { "Show What &Needs You" };
                if col.button(Btn::new(caption).enabled(needs || self.only_needs_you).why(if phone { "Nothing in the answers needs you." } else { "Nothing in the sheet needs you." })) {
                    self.only_needs_you = !self.only_needs_you;
                }
                col.gap();
                if col.button(Btn::new("Close")) {
                    close = true;
                }
                crate::dialog_help::column_help(col, if phone { "dlg-progress-phone" } else { "dlg-progress-sheet" });
            });
        });
        (close, outcome)
    }
}

/// The list of values: Activity, Name, Field, In SAM, From the sheet, Result (the result wraps, in its colour).
fn rows(ui: &mut egui::Ui, p: &ImportPreview, only_needs_you: bool, phone: bool) {
    // r28 walk B2: the Name column takes what the names need (up to 280 points) from the Result column, which wraps; the
    // list keeps its width.
    let name_w = Col::fit(ui, "Name", p.rows.iter().map(|r| r.name.as_str())).width.clamp(170., 280.);
    // The heading of the answers is longer in other languages; what it takes comes off the results too.
    let from = if phone { "From the site" } else { "From the sheet" };
    let from_w = Col::fit(ui, from, p.rows.iter().map(|r| r.from_sheet.as_str())).width.clamp(104., 150.);
    let cols = [Col::new("Activity", 80.), Col::new("Name", name_w), Col::new("Field", 110.), Col::new("In SAM", 80.), Col::new(from, from_w), Col::new("Result", 334. - (name_w - 170.) - (from_w - 104.))];
    egui::Frame::new().stroke(egui::Stroke::new(1., theme::BORDER)).fill(theme::CANVAS).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.;
        kit::heading_band(ui, &cols);
        egui::ScrollArea::vertical().id_salt("xp-import-rows").max_height(8. * kit::ROW_H * 1.5).min_scrolled_height(6. * kit::ROW_H).show(ui, |ui| {
            crate::kit::set_width(ui, kit::cols_width(&cols));
            let shown: Vec<_> = if only_needs_you { p.needs_you().collect() } else { p.rows.iter().collect() };
            for r in shown {
                let (field, result) = (crate::lang::word(r.field.as_str()), result_words(&r.result));
                let colour = match (&r.kind, r.out_of_sequence) {
                    (_, true) | (ResultKind::NeedsYou | ResultKind::NotRead, _) => theme::LATE_TEXT,
                    (ResultKind::Changes, _) => theme::GAIN_TEXT,
                    (ResultKind::Unchanged, _) => theme::SECONDARY,
                };
                // A result that does not fit wraps onto more lines in its own column (the frame's long out-of-sequence
                // sentence); the row grows to hold it.
                let response = wrapped_row(
                    ui,
                    &cols,
                    &[(&r.activity, theme::INK), (&r.name, theme::INK), (&field, theme::INK), (&r.in_sam, theme::INK), (&r.from_sheet, theme::INK)],
                    &result,
                    colour,
);
                response.on_hover_text(if phone { format!("{} {}: {result}", r.activity, r.name) } else { trs(format!("{} {} ({}, row {}): {}", r.activity, r.name, r.sheet, r.sheet_row, result)) });
            }
        });
    });
}

/// The result in the language SAM speaks: a sentence, or short parts one after the other ("Changes; Status becomes Completed").
fn result_words(result: &str) -> String {
    let whole = told(result);
    if whole != result && result != "Changes" { return whole.into_owned(); }
    // "Changes" here is what the value does; elsewhere in SAM it is a heading, and other languages have two words for them.
    let own = |part: &str| if part == "Changes" && crate::lang::spoken() != "en" { tr("It changes").to_owned() } else { told(part).into_owned() };
    result.split("; ").map(own).collect::<Vec<_>>().join("; ")
}

/// One row of the list whose last column wraps: the other cells on the first line, the last as many lines as it needs,
/// the grid lines of `kit::list_row` around them.
fn wrapped_row(ui: &mut egui::Ui, cols: &[Col], cells: &[(&str, egui::Color32)], last: &str, last_colour: egui::Color32) -> egui::Response {
    let last_w = cols.last().map_or(200., |c| c.width) - 2. * SP_SM;
    let galley = ui.painter().layout(last.to_owned(), theme::font(theme::BODY), last_colour, last_w.max(40.));
    let height = (galley.size().y + 8.).max(kit::ROW_H);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(kit::cols_width(cols), height), egui::Sense::hover());
    let painter = ui.painter();
    painter.line_segment([egui::pos2(rect.left(), rect.bottom() - 0.5), egui::pos2(rect.right(), rect.bottom() - 0.5)], egui::Stroke::new(1., theme::GRID_LINE));
    let mut x = rect.left();
    let first_line = rect.top() + kit::ROW_H / 2.;
    for (i, col) in cols.iter().enumerate() {
        if i > 0 {
            painter.line_segment([egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())], egui::Stroke::new(1., theme::GRID_LINE));
        }
        let cell = egui::Rect::from_x_y_ranges(x..=x + col.width, rect.y_range());
        if let Some((text, colour)) = cells.get(i) {
            kit::paint_cell_text(painter, cell, cell.left() + SP_SM, first_line, text, theme::font(theme::BODY), *colour);
        } else if i + 1 == cols.len() {
            painter.galley(egui::pos2(cell.left() + SP_SM, rect.top() + 4.), galley.clone(), last_colour);
        }
        x += col.width;
    }
    let name = cells.iter().map(|(t, _)| *t).chain(std::iter::once(last)).collect::<Vec<_>>().join(", ");
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, name.clone()));
    response
}

/// The engine's calls (sam_commands::progress_sheet), in one place.
mod engine {
    use super::*;

    fn session(app: &App) -> Result<&sam_commands::Session, String> {
        app.session.as_ref().ok_or_else(|| "Open a project first.".to_owned())
    }

    pub(super) fn summary(app: &App) -> Result<ExportSummary, String> {
        sam_commands::progress_sheet::summary(session(app)?, None)
    }

    pub(super) fn export(app: &App, options: &ExportOptions) -> Result<String, String> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            sam_commands::progress_sheet::export(session(app)?, options).map(|r| r.text)
        }
        // The browser has no folder to write to: the workbook is made in memory and downloads under the file name.
        #[cfg(target_arch = "wasm32")]
        {
            let (bytes, report) = sam_commands::progress_sheet::export_bytes(session(app)?, options)?;
            crate::files::write_new(Path::new(&options.file), &bytes)?;
            Ok(report.text)
        }
    }

    pub(super) fn preview(app: &App, path: &Path, new_data_date: Option<&str>) -> Result<ImportPreview, String> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            sam_commands::progress_sheet::preview_at(session(app)?, path, new_data_date)
        }
        // The sheet was brought into the page (an upload): its bytes go to the same preview.
        #[cfg(target_arch = "wasm32")]
        {
            let session = session(app)?;
            let bytes = crate::files::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
            sam_commands::progress_sheet::preview_bytes_at(session, &bytes, &path.display().to_string(), new_data_date)
        }
    }

    pub(super) fn answers(app: &App, sent: &sam_commands::progress_sheet::phone::Sent, new_data_date: Option<&str>) -> Result<ImportPreview, String> {
        let session = session(app)?;
        sam_commands::progress_sheet::phone::preview(session.state(), session.revision(), sent, new_data_date)
    }

    /// Apply...: every change as the ordinary activity edits, gathered into one Review Changes.
    pub(super) fn apply(app: &mut App, preview: &ImportPreview) -> Result<(), String> {
        let commands = sam_commands::progress_sheet::apply(session(app)?, preview)?;
        // apply_all: this computer's project stages it for Review Changes; a shared project sends it as one Preview.
        app.apply_all(commands)
    }
}
