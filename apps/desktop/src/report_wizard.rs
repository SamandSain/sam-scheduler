//! Tools > Reports... (INTERFACE-020, part 1 of 2): the Report Wizard. It creates, modifies and
//! deletes the saved report definitions of the open project (subject area Activities; fields,
//! grouping and sorting, filter, titles and page), previews the result, saves it to the project's
//! working copy (Commit keeps it), writes it as a paginated PDF and exports it as CSV. The PDF
//! is drawn here from the `ReportSheet` the commands crate builds, so the PDF, the CSV and
//! `workspace run-report` show the same rows. The standard wizard (the database 22.12 help, not captured from
//! the installed application) has more subject areas; those are part 2.
use crate::lang::{told, tr, trs};
use crate::app::App;
use crate::print::{fit_text, Ink, Paper};
use eframe::egui;
use pdf_writer::{Content, Name, Pdf, Rect, Ref, TextStr};
use sam_commands::{ReportSheet, SheetRow};
use sam_domain::layouts::{ActivityColumn, ActivityLayout, ActivitySort, GroupBy, GroupLevel, MAX_GROUP_LEVELS};
use sam_domain::reports::{ReportDefinition, ReportSubject};
use std::io::Write as _;

const ROW_H: f32 = 14.;
const HEAD_ROW_H: f32 = 18.;
const BAND: f32 = 20.;
const MM: f32 = 72. / 25.4;
const MAX_PAGES: usize = 2000;
const F1: &[u8] = b"F1";
const F2: &[u8] = b"F2";

#[derive(Debug)]
pub struct Rendered {
    pub pdf: Vec<u8>,
    pub pages: usize,
}

/// The report as the user reads it: dates in the Dates format,
/// durations and floats in the Duration Format, labor units in the Units Format, the Data Date line too. The reviewed
/// sheet keeps the stored values (its Preview check compares those); only the previewed, printed and exported text is
/// formatted. `columns` are the report layout's columns, in the sheet's order.
pub(crate) fn shown_sheet(sheet: &ReportSheet, columns: &[ActivityColumn]) -> ReportSheet {
    use sam_domain::layouts::ColumnKind;
    let date = |value: &str| {
        let shown = crate::gantt::display_date(value, false);
        if shown == "\u{2014}" { value.to_owned() } else { shown }
    };
    let cell = |column: Option<&ActivityColumn>, value: &str| -> String {
        if value.is_empty() {
            return String::new();
        }
        match column.map(|c| c.kind()) {
            Some(ColumnKind::Date) => date(value),
            Some(ColumnKind::Hours) => crate::rate_display::hours_text(value, None),
            Some(ColumnKind::ExactHours) => crate::rate_display::units(value),
            _ => value.to_owned(),
        }
    };
    let mut out = sheet.clone();
    for row in &mut out.rows {
        let (SheetRow::Group { cells, .. } | SheetRow::Activity { cells, .. }) = row;
        for (i, value) in cells.iter_mut().enumerate() {
            *value = cell(columns.get(i), value);
        }
    }
    if let Some(data_date) = &mut out.data_date {
        *data_date = date(data_date);
    }
    out
}

fn put(c: &mut Content, ink: &mut Ink, font: &'static [u8], size: f32, x: f32, y: f32, s: &str) {
    ink.draw(c, font, size, x, y, false, s);
}

/// Draw the sheet as a PDF: the title block on the first page, the column headings on every
/// page, group headings shaded with their totals, the header and footer with their fields filled.
pub fn render(sheet: &ReportSheet, paper: Paper, margin_mm: f32, printed: &str) -> Result<Rendered, String> {
    if !(5. ..=50.).contains(&margin_mm) {
        return Err("Margins are 5 to 50 millimetres.".into());
    }
    let (w, h) = paper.size_pt();
    let (pw, ph) = if sheet.landscape { (h, w) } else { (w, h) };
    let margin = margin_mm * MM;
    let header_band = if sheet.header.is_empty() { 0. } else { BAND };
    let footer_band = if sheet.footer.is_empty() { 0. } else { BAND };
    let body_w = pw - 2. * margin;
    let body_top = ph - margin - header_band;
    let body_bottom = margin + footer_band;
    let total: f32 = sheet.widths.iter().map(|w| f32::from(*w)).sum::<f32>().max(1.);
    let scale = (body_w / total).min(1.);
    if scale < 0.45 {
        return Err("The report has too many fields for this page. Remove fields, choose a larger paper or landscape.".into());
    }
    let widths: Vec<f32> = sheet.widths.iter().map(|w| f32::from(*w) * scale).collect();
    let mut xs = Vec::with_capacity(widths.len());
    let mut x = margin;
    for w in &widths {
        xs.push(x);
        x += w;
    }
    // Title block: text, size, bold, space taken.
    let mut block: Vec<(String, f32, bool, f32)> = vec![(fit_text(&sheet.title, 14., true, body_w), 14., true, 20.)];
    for line in sheet.description.lines().take(4) {
        block.push((fit_text(line, 8., false, body_w), 8., false, 11.));
    }
    if let Some(date) = &sheet.data_date {
        block.push((format!("Data Date: {date}"), 8., false, 11.));
    }
    block.push((format!("{} of {} activities", sheet.activity_count, sheet.total_activity_count), 8., false, 11.));
    let block_h = block.iter().map(|b| b.3).sum::<f32>() + 6.;
    let avail = body_top - body_bottom - HEAD_ROW_H;
    let first_cap = ((avail - block_h) / ROW_H).floor();
    let later_cap = (avail / ROW_H).floor();
    if first_cap < 1. || later_cap < 1. {
        return Err("The page is too small for the report's title block and rows.".into());
    }
    let (first_cap, later_cap) = (first_cap as usize, later_cap as usize);
    let mut chunks: Vec<&[SheetRow]> = Vec::new();
    let mut at = 0;
    let mut cap = first_cap;
    loop {
        let end = (at + cap).min(sheet.rows.len());
        chunks.push(&sheet.rows[at..end]);
        at = end;
        cap = later_cap;
        if at >= sheet.rows.len() {
            break;
        }
        if chunks.len() > MAX_PAGES {
            return Err(format!("The report would run past {MAX_PAGES} pages. Add a filter or remove rows."));
        }
    }
    let pages = chunks.len();
    let (catalog, tree, f1, f2, info) = (Ref::new(1), Ref::new(2), Ref::new(3), Ref::new(4), Ref::new(5));
    let mut pdf = Pdf::new();
    let mut ink = Ink::default();
    let font_base = 10 + 2 * pages as i32;
    pdf.catalog(catalog).pages(tree);
    pdf.type1_font(f1).base_font(Name(b"Helvetica")).encoding_predefined(Name(b"WinAnsiEncoding"));
    pdf.type1_font(f2).base_font(Name(b"Helvetica-Bold")).encoding_predefined(Name(b"WinAnsiEncoding"));
    pdf.document_info(info).title(TextStr(&format!("{} - {}", sheet.project_name, sheet.title))).creator(TextStr("SAM Scheduler"));
    let page_ids: Vec<Ref> = (0..pages).map(|n| Ref::new(10 + 2 * n as i32)).collect();
    pdf.pages(tree).kids(page_ids.iter().copied()).count(pages as i32);
    let mut stripe = false;
    for (n, rows) in chunks.iter().enumerate() {
        let mut content = Content::new();
        let c = &mut content;
        c.set_fill_rgb(0.13, 0.2, 0.27);
        if !sheet.header.is_empty() {
            let line = fit_text(&sheet.page_text(&sheet.header, n + 1, pages, printed), 9., false, body_w);
            put(c, &mut ink, F2, 9., margin, ph - margin - 11., &line);
        }
        if !sheet.footer.is_empty() {
            let line = fit_text(&sheet.page_text(&sheet.footer, n + 1, pages, printed), 8., false, body_w);
            put(c, &mut ink, F1, 8., margin, margin + 4., &line);
        }
        let mut y = body_top;
        if n == 0 {
            for (text, size, bold, advance) in &block {
                put(c, &mut ink, if *bold { F2 } else { F1 }, *size, margin, y - size, text);
                y -= advance;
            }
            y -= 6.;
        }
        // Column headings on every page.
        c.set_fill_rgb(0.93, 0.95, 0.96).rect(margin, y - HEAD_ROW_H, body_w.min(widths.iter().sum::<f32>()), HEAD_ROW_H).fill_nonzero();
        c.set_fill_rgb(0.13, 0.2, 0.27);
        for (i, name) in sheet.headings.iter().enumerate() {
            put(c, &mut ink, F2, 8., xs[i] + 3., y - 12., &fit_text(name, 8., true, widths[i] - 6.));
        }
        y -= HEAD_ROW_H;
        for row in rows.iter() {
            let top = y;
            y -= ROW_H;
            match row {
                SheetRow::Activity { cells, .. } => {
                    stripe = !stripe;
                    if stripe {
                        c.set_fill_rgb(0.975, 0.98, 0.985).rect(margin, y, widths.iter().sum::<f32>(), ROW_H).fill_nonzero();
                    }
                    c.set_fill_rgb(0.13, 0.2, 0.27);
                    for (i, cell) in cells.iter().enumerate().take(xs.len()) {
                        put(c, &mut ink, F1, 8., xs[i] + 3., top - 10., &fit_text(cell, 8., false, widths[i] - 6.));
                    }
                }
                SheetRow::Group { level, label, count, cells } => {
                    c.set_fill_rgb(0.88, 0.91, 0.94).rect(margin, y, widths.iter().sum::<f32>(), ROW_H).fill_nonzero();
                    c.set_fill_rgb(0.13, 0.2, 0.27);
                    // The words run across the columns up to the first one that holds a total.
                    let stop = cells.iter().enumerate().skip(1).find(|(_, t)| !t.is_empty()).map_or(xs.len(), |(i, _)| i);
                    let indent = *level as f32 * 8.;
                    let room = xs.get(stop).copied().unwrap_or(margin + widths.iter().sum::<f32>()) - xs[0] - indent - 6.;
                    put(c, &mut ink, F2, 8., xs[0] + 3. + indent, top - 10., &fit_text(&format!("{label} ({count})"), 8., true, room));
                    for (i, cell) in cells.iter().enumerate().skip(stop).take(xs.len()) {
                        if !cell.is_empty() {
                            put(c, &mut ink, F2, 8., xs[i] + 3., top - 10., &fit_text(cell, 8., true, widths[i] - 6.));
                        }
                    }
                }
            }
        }
        let content_id = Ref::new(11 + 2 * n as i32);
        pdf.stream(content_id, &content.finish());
        let mut p = pdf.page(page_ids[n]);
        p.parent(tree).media_box(Rect::new(0., 0., pw, ph)).contents(content_id);
        let mut resources = p.resources();
        let mut fonts = resources.fonts();
        fonts.pair(Name(F1), f1).pair(Name(F2), f2);
        ink.fonts(&mut fonts, font_base);
    }
    ink.write(&mut pdf, font_base);
    Ok(Rendered { pdf: pdf.finish(), pages })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Start,
    Fields,
    GroupSort,
    Filter,
    Titles,
    Finish,
}
impl Step {
    pub const ALL: [Step; 6] = [Step::Start, Step::Fields, Step::GroupSort, Step::Filter, Step::Titles, Step::Finish];
    pub fn label(self) -> &'static str {
        match self {
            Step::Start => "1 Subject",
            Step::Fields => "2 Fields",
            Step::GroupSort => "3 Group and sort",
            Step::Filter => "4 Filter",
            Step::Titles => "5 Titles and page",
            Step::Finish => "6 Preview and save",
        }
    }
}

#[derive(Debug)]
pub struct Draft {
    pub step: Step,
    pub name: String,
    /// The saved report being modified; none creates a new one.
    pub editing: Option<String>,
    pub def: ReportDefinition,
    pub paper: Paper,
    pub pdf_path: String,
    pub csv_path: String,
    pub confirm_delete: bool,
    /// The last preview of the definition; cleared when the step changes.
    pub preview: Option<Result<ReportSheet, String>>,
    /// The report group the saved-report list shows (UI-04 Select Report Group); none: all.
    pub group_filter: Option<String>,
}
impl Draft {
    pub fn new(pdf_path: String, csv_path: String) -> Self {
        let mut layout = ActivityLayout::default();
        layout.sort = None;
        Self {
            step: Step::Start,
            name: String::new(),
            editing: None,
            def: ReportDefinition::new("Activity report", layout),
            paper: Paper::A4,
            pdf_path,
            csv_path,
            confirm_delete: false,
            preview: None,
            group_filter: None,
        }
    }
    fn go(&mut self, step: Step) {
        if self.step != step {
            self.step = step;
            self.preview = None;
        }
    }
    /// The layout's columns, kept consistent: Activity ID stays, widths and summary rules follow.
    fn set_column(&mut self, column: ActivityColumn, on: bool) {
        let l = &mut self.def.layout;
        if on && !l.columns.contains(&column) {
            l.columns.push(column);
        } else if !on && column != ActivityColumn::Id {
            l.columns.retain(|c| *c != column);
            l.forget_column(column);
            if usize::from(l.frozen_columns) >= l.columns.len() {
                l.frozen_columns = 0;
            }
        }
    }
    fn move_column(&mut self, index: usize, up: bool) {
        let l = &mut self.def.layout;
        let other = if up { index.checked_sub(1) } else { Some(index + 1).filter(|i| *i < l.columns.len()) };
        if let Some(other) = other {
            l.columns.swap(index, other);
        }
    }
}
fn fresh_path(base: &std::path::Path, suffix: &str, ext: &str) -> String {
    let name = base.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "report".into());
    let mut index = 0;
    loop {
        let tail = if index == 0 { String::new() } else { format!("-{index}") };
        let path = base.with_file_name(format!("{name}-{suffix}{tail}.{ext}"));
        if !path.exists() {
            return path.display().to_string();
        }
        index += 1;
    }
}
fn path_has(path: &str, ext: &str) -> bool {
    std::path::Path::new(path).extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(ext))
}
fn write_new_file(path: &str, bytes: &[u8]) -> Result<(), String> {
    crate::files::write_new_io(path, bytes).map_err(|e| format!("Cannot create {path}: {e}"))
}

enum Action {
    Load(String),
    ApplyLayout(Option<String>),
    Delete,
    Save { replace: bool },
    Pdf,
    Csv,
}

impl App {
    pub fn open_report_wizard(&mut self) {
        let base = std::path::PathBuf::from(self.default_activity_report_path());
        let draft = Draft::new(fresh_path(&base, "report", "pdf"), fresh_path(&base, "report", "csv"));
        self.open_dialog(crate::dialogs::Dialog::ReportWizard { draft: Box::new(draft) });
    }

    pub fn report_wizard_body(&mut self, ui: &mut egui::Ui, draft: &mut Draft) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Report Wizard");
        if self.session.is_none() {
            ui.label(tr("Open a project to create reports."));
            return (crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked(), None);
        }
        ui.horizontal_wrapped(|ui| {
            for step in Step::ALL {
                if ui.selectable_label(draft.step == step, told(step.label())).clicked() {
                    draft.go(step);
                }
            }
        });
        crate::kit::rule(ui);
        let mut action: Option<Action> = None;
        let (saved, layouts): (Vec<(String, Vec<String>)>, Vec<String>) = self.session.as_ref().map_or_else(Default::default, |s| {
            (sam_domain::reports::grouped(s.report_definitions()), s.state().activity_layouts.saved.keys().cloned().collect())
        });
        let index = Step::ALL.iter().position(|s| *s == draft.step).unwrap_or(0);
        crate::dialogs::wizard_pages(ui, "report", Step::ALL.len(), index, |ui, page| {
            let step = Step::ALL[page];
            match step {
                Step::Start => {
                    ui.label(tr("Subject area"));
                    egui::ComboBox::from_label(tr("Subject")).selected_text(told(draft.def.subject.label())).show_ui(ui, |ui| {
                        for subject in ReportSubject::ALL {
                            ui.selectable_value(&mut draft.def.subject, subject, told(subject.label()));
                        }
                    });
                    ui.add_space(crate::layout::SP_SM);
                    let count: usize = saved.iter().map(|(_, names)| names.len()).sum();
                    if count == 0 {
                        crate::theme::strong(ui, tr("New report"));
                    } else if ui.radio(draft.editing.is_none(), tr("Create a new report")).clicked() {
                        draft.editing = None;
                    }
                    ui.label(told(if count == 0 { "Reports you save from this wizard are listed here.".to_owned() } else { trs(format!("Reports saved from this wizard ({count}), by group: choose one to change it.")) }));
                    // Select Report Group (UI-04): narrow the list to one group.
                    if draft.group_filter.as_ref().is_some_and(|g| !saved.iter().any(|(group, _)| group == g)) {
                        draft.group_filter = None;
                    }
                    egui::ComboBox::from_label(tr("Report group"))
.selected_text(draft.group_filter.as_deref().unwrap_or("All groups"))
.show_ui(ui, |ui| {
                            ui.selectable_value(&mut draft.group_filter, None, tr("All groups"));
                            for (group, _) in &saved {
                                ui.selectable_value(&mut draft.group_filter, Some(group.clone()), group);
                            }
                        });
                    egui::ScrollArea::vertical().max_height(110.).show(ui, |ui| {
                        if saved.is_empty() {
                            crate::file_grid::empty_note(ui, "None yet. Build a report on the steps above and save it on the last step.");
                        }
                        for (group, names) in saved.iter().filter(|(g, _)| draft.group_filter.as_ref().is_none_or(|f| f == g)) {
                            ui.label(egui::RichText::new(group).family(crate::theme::semibold_family()));
                            for name in names {
                                if crate::file_grid::row(ui, draft.editing.as_deref() == Some(name.as_str()), format!("    {name}")).clicked() {
                                    action = Some(Action::Load(name.clone()));
                                }
                            }
                        }
                    });
                    ui.add_space(crate::layout::SP_SM);
                    ui.label(tr("Start from a layout: its fields, filter, grouping and sorting become this report's."));
                    crate::layout::button_strip(ui, |ui| {
                        if crate::layout::strip_button(ui, "Classic layout").on_hover_text(tr("The standard Activities layout")).clicked() {
                            action = Some(Action::ApplyLayout(None));
                        }
                        for name in &layouts {
                            if crate::layout::strip_button(ui, name).clicked() {
                                action = Some(Action::ApplyLayout(Some(name.clone())));
                            }
                        }
                    });
                }
                Step::Fields => {
                    ui.label(tr("Fields, left to right (Activity ID always stays):"));
                    let shown = draft.def.layout.columns.clone();
                    let mut moves: Option<(usize, bool)> = None;
                    for (i, column) in shown.iter().enumerate() {
                        crate::kit::row(ui, |ui| {
                            ui.label(told(column.label()));
                            if ui.small_button(tr("Up")).clicked() {
                                moves = Some((i, true));
                            }
                            if ui.small_button(tr("Down")).clicked() {
                                moves = Some((i, false));
                            }
                        });
                    }
                    if let Some((i, up)) = moves {
                        draft.move_column(i, up);
                    }
                    crate::kit::rule(ui);
                    ui.label(tr("Show or hide:"));
                    ui.horizontal_wrapped(|ui| {
                        for column in ActivityColumn::ALL {
                            let mut on = draft.def.layout.columns.contains(&column);
                            let before = on;
                            if ui.add_enabled(column != ActivityColumn::Id, egui::Checkbox::new(&mut on, told(column.label()))).changed() && on != before {
                                draft.set_column(column, on);
                            }
                        }
                    });
                }
                Step::GroupSort => {
                    ui.label(trs(format!("Group by (up to {MAX_GROUP_LEVELS} levels):")));
                    let mut remove: Option<usize> = None;
                    for (i, level) in draft.def.layout.group_by.iter_mut().enumerate() {
                        crate::kit::row(ui, |ui| {
                            egui::ComboBox::from_id_salt(("report-group", i)).selected_text(told(level.by.label())).show_ui(ui, |ui| {
                                for by in GroupBy::ALL {
                                    ui.selectable_value(&mut level.by, by, told(by.label()));
                                }
                            }).response.accessible_name(trs(format!("Group level {}", i + 1)));
                            if level.by == GroupBy::Code {
                                let mut code = level.code.clone().unwrap_or_default();
                                ui.label(tr("Code ID"));
                                if ui.add(egui::TextEdit::singleline(&mut code).desired_width(crate::layout::W_SHORT)).changed() {
                                    level.code = (!code.is_empty()).then_some(code);
                                }
                            } else {
                                level.code = None;
                            }
                            ui.checkbox(&mut level.descending, tr("Descending"));
                            let mut totals = !level.no_totals;
                            if ui.checkbox(&mut totals, tr("Totals")).changed() {
                                level.no_totals = !totals;
                            }
                            if ui.small_button(tr("Remove")).clicked() {
                                remove = Some(i);
                            }
                        });
                    }
                    if let Some(i) = remove {
                        draft.def.layout.group_by.remove(i);
                    }
                    let can_add = draft.def.layout.group_by.len() < MAX_GROUP_LEVELS;
                    if ui.add_enabled(can_add, crate::kit::cmd("Add group level")).clicked() {
                        draft.def.layout.group_by.push(GroupLevel::new(GroupBy::Wbs, None));
                        draft.def.layout.grouping = sam_domain::layouts::ActivityGrouping::None;
                    }
                    crate::kit::rule(ui);
                    ui.label(tr("Sort within groups by:"));
                    let current = draft.def.layout.sort.clone();
                    let text = current.as_ref().map_or("Activity ID (default)".to_string(), |s| {
                        s.custom.as_ref().map_or_else(|| s.field.label().to_string(), |f| f.describe())
                    });
                    crate::kit::row(ui, |ui| {
                        egui::ComboBox::from_id_salt("report-sort").selected_text(told(text)).show_ui(ui, |ui| {
                            if ui.selectable_label(current.is_none(), tr("Activity ID (default)")).clicked() {
                                draft.def.layout.sort = None;
                            }
                            for column in ActivityColumn::ALL {
                                if ui.selectable_label(current.as_ref().is_some_and(|s| s.custom.is_none() && s.field == column), told(column.label())).clicked() {
                                    let descending = current.as_ref().is_some_and(|s| s.descending);
                                    draft.def.layout.sort = Some(ActivitySort { field: column, descending, custom: None });
                                }
                            }
                       }).response.accessible_name(tr("Sort within groups by"));
                        if let Some(sort) = &mut draft.def.layout.sort {
                            ui.checkbox(&mut sort.descending, tr("Descending"));
                        }
                    });
                }
                Step::Filter => {
                    let layout = &mut draft.def.layout;
                    ui.label(tr("Named filter (from the layout this report started from):"));
                    if crate::file_grid::row(ui, layout.active_filter.is_none(), crate::lang::tr("No named filter")).clicked() {
                        layout.active_filter = None;
                    }
                    // The standard Default filters.
                    for (key, name, _) in sam_domain::layouts::DEFAULT_FILTERS {
                        if crate::file_grid::row(ui, layout.active_filter.as_deref() == Some(key), crate::lang::trs(format!("{} (Default)", crate::lang::word(name.to_string())))).clicked() {
                            layout.active_filter = Some(key.into());
                        }
                    }
                    let names: Vec<String> = layout.filters.keys().cloned().collect();
                    for name in &names {
                        let rules = layout.filters.get(name).map_or(0, |f| f.all_rules().len());
                        let label = crate::lang::trs(if rules == 1 { format!("{name} (1 rule)") } else { format!("{name} ({rules} rules)") });
                        if crate::file_grid::row(ui, layout.active_filter.as_deref() == Some(name.as_str()), label).clicked() {
                            layout.active_filter = Some(name.clone());
                        }
                    }
                    ui.add_space(crate::layout::SP_SM);
                    crate::dialogs::text_field(ui, "Activity ID or name contains", &mut layout.filter);
                }
                Step::Titles => {
                    crate::dialogs::text_field(ui, "Report title", &mut draft.def.title);
                    // Report Groups (UI-04): file the report under a group; " / " nests groups.
                    crate::dialogs::text_field(ui, "Report group (blank: ungrouped; nest with \" / \")", &mut draft.def.group);
                    let groups: Vec<String> = saved.iter().map(|(g, _)| g.clone()).filter(|g| g != sam_domain::reports::UNGROUPED).collect();
                    if !groups.is_empty() {
                        ui.horizontal_wrapped(|ui| {
                            ui.small(tr("Existing groups:"));
                            for group in groups {
                                if ui.small_button(&group).clicked() {
                                    draft.def.group = group;
                                }
                            }
                        });
                    }
                    if let Err(e) = sam_domain::reports::validate_group(&draft.def.group) {
                        ui.colored_label(crate::theme::COPPER_TEXT, told(e));
                    }
                    ui.label(tr("Description"));
                    ui.add(egui::TextEdit::multiline(&mut draft.def.description).desired_rows(3).desired_width(f32::INFINITY)).accessible_name(tr("Description"));
                    crate::dialogs::text_field(ui, "Page header", &mut draft.def.header);
                    insert_page_variable(ui, "header_variables", &mut draft.def.header);
                    crate::dialogs::text_field(ui, "Page footer", &mut draft.def.footer);
                    insert_page_variable(ui, "footer_variables", &mut draft.def.footer);
                    ui.checkbox(&mut draft.def.show_data_date, tr("Show the Data Date under the title"));
                    crate::kit::row(ui, |ui| {
                        ui.selectable_value(&mut draft.def.landscape, true, tr("Landscape"));
                        ui.selectable_value(&mut draft.def.landscape, false, tr("Portrait"));
                    });
                    egui::ComboBox::from_label(tr("Paper")).selected_text(told(draft.paper.label())).show_ui(ui, |ui| {
                        for paper in Paper::ALL {
                            ui.selectable_value(&mut draft.paper, paper, told(paper.label()));
                        }
                    });
                }
                Step::Finish => {
                    crate::dialogs::text_field(ui, "Report name", &mut draft.name);
                    // The report runs when its page is opened, not while the window measures its pages.
                    if draft.preview.is_none() && page == index {
                        let shown = if draft.name.is_empty() { "Preview" } else { draft.name.as_str() };
                        draft.preview = self.session.as_ref().map(|s| s.run_report_definition(shown, &draft.def));
                    }
                    match &draft.preview {
                        Some(Ok(sheet)) => {
                            // The rows in the user's formats, as the PDF and CSV write them (fmtsweep).
                            let sheet = &shown_sheet(sheet, &draft.def.layout.columns);
                            if !sheet.header.is_empty() { ui.label(sheet.baseline_page_text(&sheet.header)); }
                            ui.label(trs(format!(
                                "{} of {} activities, {} columns, {} rows with group headings.",
                                sheet.activity_count,
                                sheet.total_activity_count,
                                sheet.headings.len(),
                                sheet.rows.len()
)));
                            egui::ScrollArea::both().max_height(190.).auto_shrink([false, true]).show(ui, |ui| {
                                crate::layout::table_grid("report-preview-grid").striped(true).show(ui, |ui| {
                                    for heading in &sheet.headings {
                                        ui.label(egui::RichText::new(told(heading)).family(crate::theme::semibold_family()).color(crate::theme::INK));
                                    }
                                    ui.end_row();
                                    for row in sheet.rows.iter().take(12) {
                                        match row {
                                            SheetRow::Activity { cells, .. } => {
                                                for cell in cells { ui.label(cell); }
                                            }
                                            SheetRow::Group { level, label, count, .. } => {
                                                ui.label(egui::RichText::new(format!("{}{label} ({count})", "    ".repeat(*level))).family(crate::theme::semibold_family()));
                                            }
                                        }
                                        ui.end_row();
                                    }
                                });
                                if sheet.rows.len() > 12 {
                                    ui.small(trs(format!("... and {} more rows", sheet.rows.len() - 12)));
                                }
                            });
                            if !sheet.footer.is_empty() { ui.label(sheet.baseline_page_text(&sheet.footer)); }
                        }
                        Some(Err(e)) => {
                            ui.colored_label(crate::theme::CRITICAL, told(e));
                        }
                        None => { ui.allocate_space(egui::vec2(0., 230.)); }
                    }
                    let exists = saved.iter().any(|(_, names)| names.contains(&draft.name));
                    let valid_name = sam_domain::reports::validate_name(&draft.name).is_ok();
                    let ready = matches!(&draft.preview, Some(Ok(_)));
                    // A saved report is kept inside the project; the company's server does not take that change yet, so in a
                    // company project a report is run, printed and exported but not saved.
                    let company = self.lan.active();
                    let why = "A saved report is kept inside the project, and the company's server does not take that change yet. Run it, then save the PDF or CSV.";
                    crate::kit::row(ui, |ui| {
                        if ui.add_enabled(valid_name && !exists && ready && !company, crate::kit::cmd("Save new")).on_disabled_hover_text(if company { why } else { tr("Name the report and run it first.") }).clicked() {
                            action = Some(Action::Save { replace: false });
                        }
                        if ui.add_enabled(valid_name && exists && ready && !company, crate::kit::cmd("Replace saved")).on_disabled_hover_text(if company { why } else { tr("Choose a saved name and run the report first.") }).clicked() {
                            action = Some(Action::Save { replace: true });
                        }
                        if ui.add_enabled((draft.editing.is_some() || exists) && !company, crate::kit::cmd("Delete saved")).on_disabled_hover_text(if company { why } else { tr("There is no saved report of this name.") }).clicked() {
                            draft.confirm_delete = true;
                        }
                    });
                    if draft.confirm_delete {
                        ui.colored_label(crate::theme::COPPER_TEXT, trs(format!("Delete the saved report \"{}\"?", draft.editing.as_deref().unwrap_or(draft.name.as_str()))));
                        crate::kit::row(ui, |ui| {
                            if ui.add(crate::kit::cmd("Yes, delete it")).clicked() {
                                action = Some(Action::Delete);
                            }
                            if ui.add(crate::kit::cmd("Keep it")).clicked() {
                                draft.confirm_delete = false;
                            }
                        });
                    }
                    crate::kit::rule(ui);
                    crate::dialogs::text_field(ui, "PDF path", &mut draft.pdf_path);
                    crate::dialogs::text_field(ui, "CSV path", &mut draft.csv_path);
                    ui.small(tr("Pick new file names. An existing file is never overwritten. CSV holds values only."));
                    crate::kit::row(ui, |ui| {
                        if ui.add_enabled(ready, crate::kit::cmd("Save PDF")).clicked() {
                            action = Some(Action::Pdf);
                        }
                        if ui.add_enabled(ready, crate::kit::cmd("Export CSV")).clicked() {
                            action = Some(Action::Csv);
                        }
                    });
                }
            }
        });
        ui.add_space(crate::layout::SP_SM);
        crate::kit::rule(ui);
        let clicks = crate::dialogs::wizard_footer(ui, ("Back", index > 0), index + 1 < Step::ALL.len(), Some(("Close", true)), None);
        if clicks.back {
            draft.go(Step::ALL[index - 1]);
        }
        if clicks.next {
            draft.go(Step::ALL[index + 1]);
        }
        let close = clicks.finish;
        let outcome = action.map(|a| self.report_wizard_action(draft, a));
        (close, outcome)
    }

    fn report_wizard_action(&mut self, draft: &mut Draft, action: Action) -> Result<String, String> {
        if self.lan.active() && matches!(&action, Action::Save { .. } | Action::Delete) {
            return Err("A saved report is kept inside the project, and the company's server does not take that change yet. Nothing was saved.".into());
        }
        let session = self.session.as_mut().ok_or_else(|| "No open project".to_string())?;
        match action {
            Action::Load(name) => {
                let def = session.report_definitions().get(&name).cloned().ok_or("Unknown saved report")?;
                draft.def = def;
                draft.name = name.clone();
                draft.editing = Some(name.clone());
                draft.preview = None;
                Ok(format!("Loaded report {name}. Change any step, then Replace saved on the last step."))
            }
            Action::ApplyLayout(name) => {
                let mut layout = match &name {
                    Some(n) => session.state().activity_layouts.saved.get(n).cloned().ok_or("Unknown saved layout")?.migrated(),
                    None => ActivityLayout::default(),
                };
                layout.gantt = Default::default();
                layout.network = Default::default();
                draft.def.layout = layout;
                draft.preview = None;
                Ok(format!("Fields, filter, grouping and sorting taken from {}.", name.as_deref().unwrap_or("the classic layout")))
            }
            Action::Delete => {
                let name = draft.editing.clone().unwrap_or_else(|| draft.name.clone());
                session.delete_report_definition(&name)?;
                draft.confirm_delete = false;
                draft.editing = None;
                Ok(format!("Report {name} deleted. Commit to keep that."))
            }
            Action::Save { replace } => {
                if draft.def.uses_baseline_variables()
                    || session.report_definitions().get(&draft.name).is_some_and(|old| old.uses_baseline_variables())
                {
                    let Some(Ok(shown)) = &draft.preview else { return Err("Review the report before saving.".into()); };
                    let current = session.run_report_definition(&shown.name, &draft.def)?;
                    if &current != shown {
                        draft.preview = None;
                        return Err("The report preview changed. Review the refreshed report before saving.".into());
                    }
                }
                session.save_report_definition(&draft.name, draft.def.clone(), replace)?;
                draft.editing = Some(draft.name.clone());
                Ok(format!("Report {} saved. Commit to keep it.", draft.name))
            }
            Action::Pdf => {
                if !path_has(&draft.pdf_path, "pdf") {
                    return Err("Choose a .pdf path for the report.".into());
                }
                let Some(Ok(sheet)) = &draft.preview else { return Err("The report has no preview to print.".into()) };
                // The printed date (today on this computer's clock, not the UTC day; review F12-2) and the rows in the
                // user's formats (fmtsweep).
                let printed = crate::rate_display::day_text(crate::date_picker::local_today());
                let out = render(&shown_sheet(sheet, &draft.def.layout.columns), draft.paper, 12.7, &printed)?;
                write_new_file(&draft.pdf_path, &out.pdf)?;
                Ok(if out.pages == 1 { format!("Report written to {} (1 page).", draft.pdf_path) } else { format!("Report written to {} ({} pages).", draft.pdf_path, out.pages) })
            }
            Action::Csv => {
                if !path_has(&draft.csv_path, "csv") {
                    return Err("Choose a .csv path for the report.".into());
                }
                let Some(Ok(sheet)) = &draft.preview else { return Err("The report has no preview to export.".into()) };
                write_new_file(&draft.csv_path, shown_sheet(sheet, &draft.def.layout.columns).csv()?.as_bytes())?;
                Ok(format!("Report CSV exported: {}.", draft.csv_path))
            }
        }
    }
}

fn insert_page_variable(ui: &mut egui::Ui, id: &str, text: &mut String) {
    use sam_domain::reports::{BASELINE_PAGE_FIELDS, BASELINE_PAGE_SLOTS, PAGE_FIELDS};
    egui::ComboBox::from_id_salt(id).selected_text(tr("Insert variable")).show_ui(ui, |ui| {
        for key in PAGE_FIELDS {
            if ui.selectable_label(false, key).clicked() { text.push_str(&format!("{{{key}}}")); }
        }
        for (prefix, label, _) in BASELINE_PAGE_SLOTS {
            ui.collapsing(told(label), |ui| {
                for (field, label) in BASELINE_PAGE_FIELDS {
                    if ui.selectable_label(false, told(label)).clicked() {
                        text.push_str(&format!("{{{prefix}.{field}}}"));
                    }
                }
            });
        }
    }).response.accessible_name(trs(format!("Insert variable into {}", id.replace('_', " "))));
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sheet(rows: usize, columns: usize, landscape: bool) -> ReportSheet {
        let mut list = vec![SheetRow::Group { level: 0, label: "Status: Not Started".into(), count: rows, cells: vec![String::new(); columns] }];
        for i in 0..rows {
            list.push(SheetRow::Activity { id: format!("A{i}"), cells: (0..columns).map(|c| format!("v{i}-{c}")).collect() });
        }
        ReportSheet {
            schema: "sam_report_sheet_v1".into(),
            name: "T".into(),
            subject: "Activities".into(),
            title: "Open work".into(),
            description: "Line one\nLine two".into(),
            project_name: "Plant".into(),
            data_date: Some("2116-01-06 08:00".into()),
            header: "{project}".into(),
            footer: "Page {page} of {pages}".into(),
            landscape,
            headings: (0..columns).map(|c| format!("Col {c}")).collect(),
            widths: vec![100; columns],
            rows: list,
            activity_count: rows,
            total_activity_count: rows,
            notices: vec![],
            baseline_context: None,
        }
    }
    #[test]
    fn a_short_report_is_one_pdf_page_and_a_long_one_paginates() {
        let one = render(&sheet(5, 4, true), Paper::A4, 12.7, "19-Nov-26").unwrap();
        assert_eq!(one.pages, 1);
        assert!(one.pdf.starts_with(b"%PDF"));
        let many = render(&sheet(200, 4, true), Paper::A4, 12.7, "19-Nov-26").unwrap();
        assert!(many.pages > 3, "200 rows cannot fit three landscape pages: {}", many.pages);
    }
    #[test]
    fn baseline_header_and_blank_footer_render_on_every_page() {
        let mut report = sheet(100, 3, true);
        report.header = "{bl_project.name}".into();
        report.footer = "Page {page}/{pages} {bl3.name}".into();
        report.baseline_context = Some(sam_commands::BaselineContext {
            project_id: "REPORT".into(), project_revision: 2, working_copy: false,
            assignments: Default::default(),
            values: std::collections::BTreeMap::from([
                ("bl_project.name".into(), Some("Frozen Contract".into())),
                ("bl3.name".into(), None),
            ]),
        });
        let out = render(&report, Paper::A4, 12.7, "19-Nov-26").unwrap();
        assert!(out.pages > 1);
        let pdf = String::from_utf8_lossy(&out.pdf);
        assert_eq!(pdf.matches("Frozen Contract").count(), out.pages);
        assert!(pdf.contains(&format!("Page {0}/{0}", out.pages)));
        assert!(!pdf.contains("bl3.name"));
    }
    #[test]
    fn too_many_columns_and_bad_margins_are_refused() {
        assert!(render(&sheet(2, 30, false), Paper::A4, 12.7, "x").unwrap_err().contains("too many fields"));
        assert!(render(&sheet(2, 3, true), Paper::A4, 2., "x").unwrap_err().contains("Margins"));
    }
    #[test]
    fn the_wizard_keeps_activity_id_and_drops_a_removed_columns_width() {
        let mut d = Draft::new("a.pdf".into(), "a.csv".into());
        d.def.layout.widths.insert(ActivityColumn::Name, 200);
        d.set_column(ActivityColumn::Id, false);
        assert!(d.def.layout.columns.contains(&ActivityColumn::Id));
        d.set_column(ActivityColumn::Name, false);
        assert!(!d.def.layout.columns.contains(&ActivityColumn::Name));
        assert!(d.def.layout.widths.is_empty());
        d.set_column(ActivityColumn::Name, true);
        assert!(d.def.layout.columns.contains(&ActivityColumn::Name));
        d.move_column(0, true);
        assert_eq!(d.def.layout.columns[0], ActivityColumn::Id);
    }
}
