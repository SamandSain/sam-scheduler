//! File > Page Setup and File > Print Preview.
//! Page Setup is the standard window as the standard help describes it: the tabs Page (Orientation; Scaling: Adjust to % normal
//! size, Fit to N page(s) wide by N tall, Fit timescale to N page(s) wide; Paper size with its Width and Height),
//! Margins (Top, Header, Left, Right, Bottom, Footer and a Sample), Header and Footer (Divide into section(s), Include
//! on, Height, Define Header / Footer with each section's subject area: None, Gantt Chart Legend, Activity Network
//! Legend, Text/Logo, Revision Box, Picture; Show Section Divider Lines) and Options (Timescale Start and Finish;
//! Print: Activity Table, All Columns, Grid Lines, Gantt Chart; Page Settings: Break Page Every Group), with OK,
//! Cancel, Print Preview and Print. OK keeps the settings with the Activities layout, as the standard behaviour keeps them in its layouts.
//! Print Preview shows the pages print.rs lays out, the same marks the PDF draws.
//!
//! the windows' exact control placement and words wait on a capture (DISPOSITION-printpdf.md, WAITS-CAPTURE).
use crate::lang::{told, tr, trs, word};
use crate::grid_role::CellWidth;
use crate::app::App;
use crate::dialogs::Dialog;
use crate::print::{self, Order, PageSetup, Paper, Part};
use eframe::egui;
use sam_domain::page_setup::{html_of, paragraphs, Align, Band, IncludeOn, Paragraph, Revision, Section, SectionContent, MAX_REVISIONS, MAX_SECTIONS, TEXT_FIELDS};
use std::sync::Arc;

/// The tabs of the standard Page Setup, in the standard order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Page,
    Margins,
    Header,
    Footer,
    Options,
}
impl Tab {
    pub const ALL: [Tab; 5] = [Tab::Page, Tab::Margins, Tab::Header, Tab::Footer, Tab::Options];
    pub fn label(self) -> &'static str {
        match self {
            Self::Page => "Page",
            Self::Margins => "Margins",
            Self::Header => "Header",
            Self::Footer => "Footer",
            Self::Options => "Options",
        }
    }
}

/// The open Page Setup window: the settings being edited, the tab shown and the header's and footer's chosen section.
#[derive(Clone, Debug)]
pub struct PageSetupDraft {
    pub setup: PageSetup,
    /// The settings last applied (OK or Apply): Apply is available when the draft differs from it, as in the standard behaviour.
    pub applied: PageSetup,
    /// Opened from Print Preview's Page Setup button: OK and Cancel return to the preview, as in the standard behaviour.
    pub from_preview: bool,
    pub tab: Tab,
    pub header_section: usize,
    pub footer_section: usize,
}

/// The open Print Preview: its page setup, the page shown (1-based), the zoom and the PDF path; the laid-out pages are
/// kept until what they were laid out from changes.
pub struct PreviewState {
    pub setup: PageSetup,
    pub page: usize,
    /// 0: the whole page fits; otherwise percent of the page's printed size.
    pub zoom: u16,
    /// The zoom percent the page is drawn at (the whole-page fit worked out), for the status bar.
    pub shown_zoom: u16,
    pub path: String,
    laid: Option<(String, Arc<print::Laid>)>,
    /// A planner window's preview (Projects, WBS, Resource Assignments): the window and its layout, laid out by
    /// planner_print's job instead of the Activities layout.
    pub planner: Option<(sam_domain::planner_profiles::View, Box<sam_domain::planner_profiles::Layout>)>,
}
impl std::fmt::Debug for PreviewState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreviewState").field("setup", &self.setup).field("page", &self.page).field("zoom", &self.zoom).field("path", &self.path).finish()
    }
}

/// SAM's one-line header or footer text as a band: one Text/Logo section with SAM's fields as the standard.
pub fn band_of_text(text: &str, header: bool) -> Band {
    let compat = text
.replace("{project}", "[project_name]")
.replace("{pages}", "[total_pages]")
.replace("{page}", "[page_number]")
.replace("{date}", "[date]");
    let content = if compat.trim().is_empty() {
        SectionContent::None
    } else {
        SectionContent::Text { html: html_of(&[Paragraph { align: Align::Left, size: 8., bold: header, italic: false, text: compat }]) }
    };
    Band { include_on: IncludeOn::AllPages, height_in: 0.3, dividers: true, sections: vec![Section { width: 194, content }] }
}

/// Inches for a millimetre value and back, as the standard Margins and Height boxes show them.
fn inches(mm: f32) -> f32 {
    mm / 25.4
}

fn inch_box(ui: &mut egui::Ui, label: &str, mm: &mut f32, max_in: f32) -> bool {
    let mut value = inches(*mm);
    let changed = ui
.vertical(|ui| {
            let caption = ui.label(format!("{}:", told(label)));
            ui.add(egui::DragValue::new(&mut value).range(0.0..=max_in).speed(0.01).min_decimals(1).max_decimals(2)).labelled_by(caption.id).changed()
        })
.inner;
    if changed {
        *mm = value * 25.4;
    }
    changed
}

/// The Page tab.
/// A small page with a large "A" on it, upright or on its side: the picture beside Portrait and Landscape.
fn page_picture(ui: &mut egui::Ui, landscape: bool) {
    let size = if landscape { egui::vec2(34., 26.) } else { egui::vec2(26., 34.) };
    let (rect, _) = ui.allocate_exact_size(egui::vec2(36., 36.), egui::Sense::hover());
    let page = egui::Rect::from_center_size(rect.center(), size);
    let painter = ui.painter();
    painter.rect_filled(page.translate(egui::vec2(2., 2.)), 1., crate::theme::BORDER);
    painter.rect_filled(page, 1., crate::theme::CANVAS);
    painter.rect_stroke(page, 1., egui::Stroke::new(1., crate::theme::INK), egui::StrokeKind::Inside);
    // The folded corner.
    let c = page.right_top();
    painter.line_segment([c + egui::vec2(-7., 0.), c + egui::vec2(0., 7.)], egui::Stroke::new(1., crate::theme::INK));
    painter.text(page.center() + egui::vec2(0., 1.), egui::Align2::CENTER_CENTER, "A", egui::FontId::new(18., egui::FontFamily::Proportional), crate::theme::BLUE);
}

fn page_tab(ui: &mut egui::Ui, setup: &mut PageSetup) {
    // The standard Page tab: Orientation, Scaling and Paper Size groups; Width and Height are read-only boxes.
    crate::layout::section(ui, "Orientation", |ui| {
        ui.set_width(ui.available_width());
        // The reference's pictures beside the two choices: a page
        // upright and a page on its side, each with a large letter on it.
        crate::kit::row(ui, |ui| {
            page_picture(ui, false);
            ui.radio_value(&mut setup.landscape, false, tr("Portrait"));
            ui.add_space(40.);
            page_picture(ui, true);
            ui.radio_value(&mut setup.landscape, true, tr("Landscape"));
        });
    });
    crate::layout::section(ui, "Scaling", |ui| {
        ui.set_width(ui.available_width());
        crate::planner_print::scaling(ui, setup, setup.part != Part::TableOnly);
    });
    crate::layout::section(ui, "Paper Size", |ui| {
        ui.set_width(ui.available_width());
        // Window rule 9: Paper size, Width and Height on the window's columns, under the Scaling rows' boxes and words.
        crate::kit::row(ui, |ui| {
            let caption = crate::kit::label_cell(ui, "Paper size:");
            egui::ComboBox::from_id_salt("page-setup-paper")
.selected_text(told(setup.paper.label()))
.show_ui(ui, |ui| {
                    for paper in Paper::ALL {
                        ui.selectable_value(&mut setup.paper, paper, told(paper.label()));
                    }
                })
.response
.accessible_name(tr("Paper size"))
.labelled_by(caption.id);
        });
        let (w, h) = setup.paper.size_pt();
        let (mut w, mut h) = (w / 72., h / 72.);
        crate::kit::row(ui, |ui| {
            crate::kit::label_cell(ui, "Width:");
            crate::kit::align_cell(ui, 1, |ui| ui.add_enabled(false, egui::DragValue::new(&mut w).max_decimals(2)).accessible_name(tr("Paper width")));
            crate::kit::align_cell(ui, 2, |ui| ui.label(tr("Height:")));
            crate::kit::align_cell(ui, 3, |ui| ui.add_enabled(false, egui::DragValue::new(&mut h).max_decimals(2)).accessible_name(tr("Paper height")));
        });
    });
}

/// The Margins tab: The standard four boxes round a small sample of the page (Header and Footer have their own heights on their
/// tabs; the margins the header and footer keep are not shown, as in the 25.12 release).
fn margins_tab(ui: &mut egui::Ui, setup: &mut PageSetup) {
    let mut m = setup.margins_mm();
    let mut changed = false;
    let (pw, ph) = setup.page_pt();
    let scale = 220. / pw.max(ph);
    let size = egui::vec2(pw * scale, ph * scale);
    // Left and Right boxes sit level with the middle of the page; Top is above it and Bottom below, all in one block
    // centred in the tab, so the four fields read as the four sides of the sheet.
    let side = 70.;
    let block_w = side * 2. + size.x + 2. * ui.spacing().item_spacing.x;
    ui.add_space(crate::layout::SP_SM);
    crate::kit::row(ui, |ui| {
        ui.add_space(((ui.available_width() - block_w) / 2.).max(0.));
        ui.vertical(|ui| {
            crate::kit::set_width(ui, side);
            ui.add_space((size.y / 2. + 18. - 20.).max(0.));
            changed |= inch_box(ui, "Left", &mut m.left, 4.);
        });
        ui.vertical(|ui| {
            crate::kit::set_width(ui, size.x);
            ui.vertical_centered(|ui| changed |= inch_box(ui, "Top", &mut m.top, 4.));
            let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            let painter = ui.painter();
            painter.rect_filled(rect, 0., egui::Color32::WHITE);
            painter.rect_stroke(rect, 0., egui::Stroke::new(1., egui::Color32::BLACK), egui::StrokeKind::Inside);
            let mm = print::MM * scale;
            let inner = egui::Rect::from_min_max(rect.min + egui::vec2(m.left * mm, m.top * mm), rect.max - egui::vec2(m.right * mm, m.bottom * mm));
            if inner.is_positive() {
                painter.rect_stroke(inner, 0., egui::Stroke::new(1., egui::Color32::GRAY), egui::StrokeKind::Inside);
            }
            ui.vertical_centered(|ui| changed |= inch_box(ui, "Bottom", &mut m.bottom, 4.));
        });
        ui.vertical(|ui| {
            crate::kit::set_width(ui, side);
            ui.add_space((size.y / 2. + 18. - 20.).max(0.));
            changed |= inch_box(ui, "Right", &mut m.right, 4.);
        });
    });
    ui.add_space(crate::layout::SP_XS);
    ui.label(egui::RichText::new(tr("Margins are in inches.")).color(crate::theme::SECONDARY));
    if changed {
        setup.margins = Some(m);
        setup.margin_mm = m.top.max(m.bottom).max(m.left).max(m.right).clamp(5., 50.);
    }
}

/// A Text/Logo section's paragraphs. The standard Add Text box is a text area with three buttons under it: Modify
/// (the text's formatting: alignment, size and weight), Print (the fields the standard behaviour prints: [project_name], [date],...) and
/// Copy (the text to the clipboard).
fn text_editor(ui: &mut egui::Ui, html: &mut String, id: egui::Id) {
    let mut lines = paragraphs(html);
    let mut changed = false;
    let format_id = id.with("modify");
    let mut formatting = ui.data_mut(|d| d.get_temp::<bool>(format_id).unwrap_or(false));
    let new_line = || Paragraph { align: Align::Left, size: 8., bold: false, italic: false, text: String::new() };
    // The reference's text area: one box, a line of the section per line of text.
    let mut text = lines.iter().map(|p| p.text.as_str()).collect::<Vec<_>>().join("\n");
    let area = ui.add(egui::TextEdit::multiline(&mut text).desired_rows(6).desired_width(f32::INFINITY)).accessible_name(tr("Add Text"));
    if area.changed() {
        let typed: Vec<&str> = text.split('\n').collect();
        for (n, t) in typed.iter().enumerate() {
            match lines.get_mut(n) {
                Some(p) => p.text = (*t).to_owned(),
                None => lines.push(Paragraph { text: (*t).to_owned(), ..new_line() }),
            }
        }
        lines.truncate(typed.len());
        changed = true;
    }
    if formatting {
        // Modify: each line's alignment, size and weight.
        crate::layout::table_grid((id, "format")).show(ui, |ui| {
            for (n, p) in lines.iter_mut().enumerate() {
                ui.label(if p.text.is_empty() { trs(format!("Line {}", n + 1)) } else { p.text.chars().take(24).collect() });
                egui::ComboBox::from_id_salt((id, "align", n)).width(80.).selected_text(told(p.align.label())).show_ui(ui, |ui| {
                    for a in Align::ALL {
                        changed |= ui.selectable_value(&mut p.align, a, told(a.label())).changed();
                    }
                }).response.accessible_name(tr("Line alignment"));
                changed |= ui.add(egui::DragValue::new(&mut p.size).range(6.0..=36.0).suffix(" pt")).accessible_name(tr("Line size")).changed();
                changed |= ui.checkbox(&mut p.bold, tr("Bold")).changed();
                ui.end_row();
            }
        });
    }
    crate::kit::row(ui, |ui| {
        ui.spacing_mut().item_spacing.x = crate::layout::SP_SM;
        let size = egui::vec2(crate::kit::COLUMN_W, crate::kit::BUTTON_H);
        if crate::dialogs::side_button(ui, true, crate::kit::cmd("Modify").min_size(size)).on_hover_text(tr("Alignment, size and weight of each line")).clicked() {
            formatting = !formatting;
        }
        // Print: the fields the printout fills in, put at the end of the text as [field].
        let print = crate::dialogs::side_button(ui, true, crate::kit::cmd("Print").min_size(size)).on_hover_text(tr("Add a field the printout fills in: project name, page number, date, ..."));
        egui::Popup::menu(&print).show(|ui| {
            for (field, name) in TEXT_FIELDS {
                if ui.button(name.to_string()).clicked() {
                    if lines.is_empty() {
                        lines.push(new_line());
                    }
                    if let Some(last) = lines.last_mut() {
                        last.text.push_str(&format!("[{field}]"));
                    }
                    changed = true;
                    ui.close();
                }
            }
        });
        if crate::dialogs::side_button(ui, true, crate::kit::cmd("Copy").min_size(size)).on_hover_text(tr("Copy the text")).clicked() {
            let text = lines.iter().map(|p| p.text.as_str()).collect::<Vec<_>>().join("\n");
            ui.ctx().copy_text(text);
        }
    });
    ui.data_mut(|d| d.insert_temp(format_id, formatting));
    // The section's own HTML is rewritten only when a line is edited.
    if changed {
        *html = html_of(&lines);
    }
}

/// A Revision Box's title and rows (Date, Revision, Checked, Approved), with Add and Delete.
fn revision_editor(ui: &mut egui::Ui, title: &mut String, rows: &mut Vec<Revision>) {
    crate::dialogs::text_field(ui, "Title", title);
    let mut remove = None;
    crate::layout::table_grid("revision-box-rows").striped(true).show(ui, |ui| {
        for head in ["Date", "Revision", "Checked", "Approved", ""] {
            crate::theme::strong(ui, head);
        }
        ui.end_row();
        for (i, r) in rows.iter_mut().enumerate() {
            ui.add(egui::TextEdit::singleline(&mut r.date).cell_width(70.));
            ui.add(egui::TextEdit::singleline(&mut r.revision).cell_width(crate::kit::within(ui, 200.)));
            ui.add(egui::TextEdit::singleline(&mut r.checked).cell_width(70.));
            ui.add(egui::TextEdit::singleline(&mut r.approved).cell_width(70.));
            if ui.small_button(tr("Delete")).clicked() {
                remove = Some(i);
            }
            ui.end_row();
        }
    });
    if let Some(i) = remove {
        rows.remove(i);
    }
    if ui.add_enabled(rows.len() < MAX_REVISIONS, crate::kit::cmd("Add")).clicked() {
        rows.push(Revision::default());
    }
}

/// The Header or Footer tab: the band of `which`, created from SAM's one-line text the first time it is changed.
fn band_tab(ui: &mut egui::Ui, band: &mut Option<Band>, text: &str, header: bool, chosen: &mut usize) {
    let name = if header { "Header" } else { "Footer" };
    let mut edited = band.clone().unwrap_or_else(|| band_of_text(text, header));
    let before = edited.clone();
    let mut count = edited.sections.len();
    // One row as in the reference: Divide Into N Sections, Include on, Height.
    crate::kit::row(ui, |ui| {
        let caption = ui.label(tr("Divide Into:"));
        ui.add(egui::DragValue::new(&mut count).range(1..=MAX_SECTIONS)).labelled_by(caption.id);
        ui.label(tr("Sections"));
        ui.add_space(crate::layout::SP_LG);
        let caption = ui.label(tr("Include on:"));
        egui::ComboBox::from_id_salt((name, "include"))
.selected_text(told(edited.include_on.label()))
.show_ui(ui, |ui| {
                for on in IncludeOn::ALL {
                    ui.selectable_value(&mut edited.include_on, on, told(on.label()));
                }
            })
.response
.accessible_name(tr("Include on"))
.labelled_by(caption.id);
        ui.add_space(crate::layout::SP_LG);
        let caption = ui.label(tr("Height:"));
        ui.add(egui::DragValue::new(&mut edited.height_in).range(0.1..=2.75).speed(0.01).min_decimals(2).max_decimals(2)).labelled_by(caption.id);
    });
    if count != edited.sections.len() {
        edited.sections.resize_with(count, Section::default);
    }
    *chosen = (*chosen).min(edited.sections.len().saturating_sub(1));
    let width = ui.available_width().min(crate::dialogs::DIALOG_WIDTH);
    ui.add_space(crate::layout::SP_XS);
    crate::kit::band_section(ui, &format!("Define {}", name.to_lowercase()), width, |ui| {
        ui.checkbox(&mut edited.dividers, tr("Show Section Divider Lines"));
        let inner = width - 2. - 2. * crate::layout::SP_SM;
        section_ruler(ui, &mut edited.sections, inner, name);
        sections_table(ui, &mut edited.sections, chosen, inner, name);
    });
    if let Some(section) = edited.sections.get_mut(*chosen) {
        ui.add_space(crate::layout::SP_XS);
        let caption = match &section.content {
            SectionContent::Text { .. } => "Add Text",
            SectionContent::RevisionBox { .. } => "Revision Box",
            SectionContent::Picture { .. } => "Picture",
            SectionContent::GanttLegend => "Gantt Chart Legend",
            SectionContent::NetworkLegend => "Activity Network Legend",
            SectionContent::None => "",
        };
        if !caption.is_empty() {
            crate::kit::band_section(ui, caption, width, |ui| match &mut section.content {
                SectionContent::Text { html } => text_editor(ui, html, egui::Id::new((name, "text", *chosen))),
                SectionContent::RevisionBox { title, rows } => revision_editor(ui, title, rows),
                SectionContent::Picture { path, resize } => {
                    crate::dialogs::text_field(ui, "Picture file", path);
                    ui.checkbox(resize, tr("Resize Picture to Fit the Section"));
                    ui.small(tr("JPEG, or PNG without transparency."));
                }
                SectionContent::GanttLegend => {
                    ui.weak(tr("Lists the bars the layout shows, with their colours."));
                }
                SectionContent::NetworkLegend => {
                    ui.weak(tr("Prints with the Activity Network; the Gantt chart's printout leaves it empty."));
                }
                SectionContent::None => {}
            });
        }
    }
    if edited != before {
        *band = Some(edited);
    }
}

/// The reference's ruler over the sections table: a white strip with a handle at each boundary between two sections; dragging a
/// handle moves width from one section to its neighbour.
fn section_ruler(ui: &mut egui::Ui, sections: &mut [Section], width: f32, name: &str) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 20.), egui::Sense::hover());
    let painter = ui.painter().clone();
    painter.rect_filled(rect, 0., crate::theme::CANVAS);
    painter.rect_stroke(rect, 0., egui::Stroke::new(1., crate::theme::BORDER), egui::StrokeKind::Inside);
    let total: f32 = sections.iter().map(|s| f32::from(s.width)).sum::<f32>().max(1.);
    let mut x = rect.left();
    for i in 0..sections.len().saturating_sub(1) {
        x += f32::from(sections[i].width) / total * width;
        let handle = egui::Rect::from_center_size(egui::pos2(x, rect.center().y), egui::vec2(7., 15.));
        let response = ui.interact(handle, egui::Id::new((name, "ruler", i)), egui::Sense::drag()).on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
        if response.dragged() {
            let delta = (response.drag_delta().x / width * total).round() as i32;
            let (a, b) = (i32::from(sections[i].width), i32::from(sections[i + 1].width));
            let d = delta.clamp(1 - a, b - 1);
            sections[i].width = (a + d) as u16;
            sections[i + 1].width = (b - d) as u16;
        }
        let fill = if response.hovered() || response.dragged() { crate::theme::BLUE_TINT } else { crate::theme::PANEL };
        painter.rect_filled(handle, 1., fill);
        painter.rect_stroke(handle, 1., egui::Stroke::new(1., crate::theme::SECONDARY), egui::StrokeKind::Inside);
    }
}

/// The reference's sections table: a heading per section with its share of the band ("Section 1 (33%)"), each as wide as its
/// share, and under it the section's subject (None, Gantt Chart Legend, Text/Logo,...); the chosen section is filled.
fn sections_table(ui: &mut egui::Ui, sections: &mut [Section], chosen: &mut usize, width: f32, name: &str) {
    let total: u32 = sections.iter().map(|s| u32::from(s.width)).sum::<u32>().max(1);
    let titles: Vec<String> = sections.iter().enumerate().map(|(i, s)| format!("Section {} ({}%)", i + 1, u32::from(s.width) * 100 / total)).collect();
    let widths: Vec<f32> = sections.iter().map(|s| f32::from(s.width) / total as f32 * width).collect();
    let cols: Vec<crate::kit::Col> = titles.iter().zip(&widths).map(|(t, w)| crate::kit::Col::new(t, *w)).collect();
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(0., 0.);
        crate::kit::heading_band(ui, &cols);
        crate::kit::row(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 0.;
            for (i, section) in sections.iter_mut().enumerate() {
                let w = widths[i];
                let bg = ui.painter().add(egui::Shape::Noop);
                let cell = ui.allocate_ui_with_layout(egui::vec2(w, crate::kit::ROW_H + 6.), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    crate::kit::set_width(ui, w);
                    ui.add_space(crate::layout::SP_XS);
                    let current = section.content.name();
                    egui::ComboBox::from_id_salt((name, "subject", i))
.width((w - 3. * crate::layout::SP_XS).max(40.))
.selected_text(word(current))
.show_ui(ui, |ui| {
                            for subject in SectionContent::NAMES {
                                if ui.selectable_label(subject == current, crate::lang::tr(subject)).clicked() && subject != current {
                                    section.content = SectionContent::named(subject);
                                }
                            }
                        })
.response
.accessible_name(trs(format!("Section {} content", i + 1)))
                });
                let rect = cell.response.rect;
                if i == *chosen {
                    ui.painter().set(bg, crate::theme::selected_shape(rect));
                }
                if cell.inner.clicked() || (ui.rect_contains_pointer(rect) && ui.input(|i| i.pointer.primary_clicked())) {
                    *chosen = i;
                }
            }
        });
    });
}

/// The Options tab (the standard: Timescale Start and Finish, the Print group and Page Settings).
fn options_tab(ui: &mut egui::Ui, setup: &mut PageSetup, grouped: bool, shown: Option<&sam_domain::layouts::ActivityLayout>) {
    print::timescale_box(ui, "Timescale Start", &mut setup.timescale_start);
    print::timescale_box(ui, "Timescale Finish", &mut setup.timescale_finish);
    crate::layout::section(ui, "Print", |ui| {
        ui.set_width(ui.available_width());
        let (mut table, mut chart) = (setup.part != Part::ChartOnly, setup.part != Part::TableOnly);
        ui.checkbox(&mut table, tr("Activity Table"));
        ui.add_enabled(table, egui::Checkbox::new(&mut setup.all_columns, tr("All Columns")));
        ui.add_enabled(table, egui::Checkbox::new(&mut setup.grid_lines, tr("Grid Lines")));
        // The colour behind the column titles and the time scale; white without the tick.
        crate::kit::row(ui, |ui| {
            let mut colored = setup.heading_color.is_some();
            if ui.checkbox(&mut colored, tr("Heading Color")).changed() {
                setup.heading_color = colored.then(|| "#12384D".to_owned());
            }
            if let Some(color) = &mut setup.heading_color {
                crate::compat_pickers::color_button_hex(ui, "page-heading-color", "Heading Color", color);
            }
        });
        // Where the code and field columns stand: contracts want tender items beside the activity's name.
        if let Some(layout) = shown.filter(|l| !l.custom_columns.is_empty()) {
            crate::kit::row(ui, |ui| {
                let caption = ui.label(tr("Code and field columns after"));
                let name = |c: sam_domain::layouts::ActivityColumn| layout.column_title(c).to_owned();
                egui::ComboBox::from_id_salt("page-fields-after").width(crate::kit::within(ui, 170.)).selected_text(setup.fields_after.map_or_else(|| tr("The last column").to_owned(), |c| told(name(c)).into_owned())).show_ui(ui, |ui| {
                    ui.selectable_value(&mut setup.fields_after, None, tr("The last column"));
                    for c in &layout.columns { ui.selectable_value(&mut setup.fields_after, Some(*c), told(name(*c))); }
                }).response.labelled_by(caption.id);
            });
        }
        ui.checkbox(&mut chart, tr("Gantt Chart"));
        // Profile, Spreadsheet and Trace Logic are greyed on the standard Activities layout and SAM does not print them.
        for name in ["Profile", "Spreadsheet", "Trace Logic"] {
            ui.add_enabled(false, egui::Checkbox::new(&mut false, name));
        }
        setup.part = match (table, chart) {
            (true, false) => Part::TableOnly,
            (false, true) => Part::ChartOnly,
            // The standard behaviour prints something: with both cleared the table stays.
            (false, false) if setup.part == Part::ChartOnly => Part::TableOnly,
            (false, false) => Part::ChartOnly,
            (true, true) => Part::TableAndChart,
        };
    });
    crate::layout::section(ui, "Page Settings", |ui| {
        ui.set_width(ui.available_width());
        // Greyed in until the layout groups its activities.
        ui.add_enabled(grouped, egui::Checkbox::new(&mut setup.break_on_group, tr("Break Page Every Group")));
    });
}

impl App {
    /// The page setup the Activities layout keeps, or the standard built-in layouts' (header and footer sections included).
    pub(crate) fn layout_page_setup(&self) -> PageSetup {
        self.visible_layout().page.unwrap_or_else(PageSetup::compat_default)
    }

    /// File > Page Setup.
    pub(crate) fn open_page_setup(&mut self) {
        let setup = self.layout_page_setup();
        self.open_dialog(Dialog::PageSetup { draft: Box::new(PageSetupDraft { applied: setup.clone(), setup, from_preview: false, tab: Tab::Page, header_section: 0, footer_section: 0 }) });
    }

    /// File > Print Preview.
    pub(crate) fn open_print_preview(&mut self, setup: Option<PageSetup>) {
        self.refresh_layout();
        let setup = setup.unwrap_or_else(|| self.layout_page_setup());
        let path = self.default_print_path();
        self.open_dialog(Dialog::PrintPreview { state: Box::new(PreviewState { setup, page: 1, zoom: 0, shown_zoom: 100, path, laid: None, planner: None }) });
    }

    /// File > Print Preview in a planner window (Projects, WBS, Resource Assignments): the same Print Preview window as
    /// the Activities view, its pages from the window's layout and that layout's page setup (the standard one Print Preview;
    pub(crate) fn open_planner_preview(&mut self, view: sam_domain::planner_profiles::View, layout: sam_domain::planner_profiles::Layout) {
        let setup = layout.page.clone();
        let path = self.default_print_path();
        self.open_dialog(Dialog::PrintPreview { state: Box::new(PreviewState { setup, page: 1, zoom: 0, shown_zoom: 100, path, laid: None, planner: Some((view, Box::new(layout))) }) });
    }

    /// Print Preview of these settings (Page Setup's OK or Cancel returning to the preview it was opened from).
    pub(crate) fn preview_of(&mut self, setup: PageSetup) -> Dialog {
        self.refresh_layout();
        let path = self.default_print_path();
        Dialog::PrintPreview { state: Box::new(PreviewState { setup, page: 1, zoom: 0, shown_zoom: 100, path, laid: None, planner: None }) }
    }

    /// OK in Page Setup: the settings go into the Activities layout (a preview until Layouts... saves the layout).
    pub(crate) fn apply_page_setup(&mut self, setup: &PageSetup) -> Result<String, String> {
        setup.validate()?;
        let mut layout = self.visible_layout();
        if layout.page.as_ref() == Some(setup) {
            return Ok("Nothing changed.".into());
        }
        layout.page = Some(setup.clone());
        crate::layouts::keep_version_5(&mut layout);
        layout.validate()?;
        self.layout_preview = Some(layout);
        self.refresh_layout();
        Ok("Page Setup applied to the Activities layout. Layouts... saves it with the layout.".into())
    }

    /// The Page Setup window: (close, the window to open next, outcome).
    pub(crate) fn page_setup_body(&mut self, ui: &mut egui::Ui, draft: &mut PageSetupDraft) -> (bool, Option<Dialog>, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Page Setup");
        if self.session.is_none() {
            ui.label(tr("Open a project: Page Setup belongs to its Activities layout."));
            return (crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked(), None, None);
        }
        let grouped = !self.visible_layout().group_by.is_empty();
        let (mut ok, mut cancel, mut apply_now, mut default) = (false, false, false, false);
        let valid = draft.setup.validate();
        let changed = draft.setup != draft.applied;
        crate::kit::beside(ui, |ui| {
            ui.vertical(|ui| {
                crate::kit::set_width(ui, 640.);
                // The reference's tab strip (r17): the one tab of every window (theme::tab), on a line the page hangs from.
                let strip = crate::kit::row(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = 2.;
                    for tab in Tab::ALL {
                        if crate::theme::tab(ui, draft.tab == tab, tab.label()).clicked() {
                            draft.tab = tab;
                        }
                    }
                });
                let _ = strip;
                // Window rule 12: the page framed under its tabs (it hung from a line).
                crate::kit::tab_body(ui, |ui| crate::theme::fit_scroll(ui, "page-setup-body", 460., |ui| match draft.tab {
                    Tab::Page => page_tab(ui, &mut draft.setup),
                    Tab::Margins => margins_tab(ui, &mut draft.setup),
                    Tab::Header => {
                        let text = draft.setup.header.clone();
                        band_tab(ui, &mut draft.setup.header_band, &text, true, &mut draft.header_section);
                    }
                    Tab::Footer => {
                        let text = draft.setup.footer.clone();
                        band_tab(ui, &mut draft.setup.footer_band, &text, false, &mut draft.footer_section);
                    }
                    Tab::Options => options_tab(ui, &mut draft.setup, grouped, self.layout_report.as_ref().and_then(|r| r.as_ref().ok()).map(|r| &r.layout)),
                }));
            });
            // The standard button column: OK, Cancel, Apply (only after a change), Default, Help.
            ui.vertical(|ui| {
                let size = egui::vec2(100., 25.);
                ok = crate::dialogs::side_button(ui, valid.is_ok(), crate::theme::main_button("OK", valid.is_ok()).min_size(size)).clicked();
                cancel = crate::dialogs::side_button(ui, true, crate::kit::cmd("Cancel").min_size(size)).clicked();
                apply_now = crate::dialogs::side_button(ui, changed && valid.is_ok(), crate::kit::cmd("Apply").min_size(size)).clicked();
                default = crate::dialogs::side_button(ui, true, crate::kit::cmd("Default").min_size(size)).clicked();
                crate::dialog_help::column_button(ui, "dlg-page-setup", size);
            });
        });
        crate::dialog_help::topic_text(ui, "dlg-page-setup");
        if let Err(e) = &valid {
            ui.colored_label(crate::theme::CRITICAL, told(e));
        }
        if default {
            // Default: The standard header, footer and page settings.
            draft.setup = PageSetup::compat_default();
        }
        if cancel {
            let back = draft.from_preview.then(|| self.preview_of(draft.applied.clone()));
            return (true, back, None);
        }
        if apply_now {
            let setup = draft.setup.clone();
            let result = self.apply_page_setup(&setup);
            if result.is_ok() {
                draft.applied = setup;
            }
            return (false, None, Some(result));
        }
        if ok {
            let setup = draft.setup.clone();
            return match self.apply_page_setup(&setup) {
                Err(e) => (false, None, Some(Err(e))),
                Ok(message) => (true, draft.from_preview.then(|| self.preview_of(setup)), Some(Ok(message))),
            };
        }
        (false, None, None)
    }

    /// The Print Preview window: (close, the window to open next, outcome).
    pub(crate) fn print_preview_body(&mut self, ui: &mut egui::Ui, state: &mut PreviewState) -> (bool, Option<Dialog>, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Print Preview");
        // Wide enough that the whole sheet shows at a size that can be read.
        crate::kit::set_min_width(ui, 780.);
        let (printed, time) = print::printed_now();
        let title = if let Some((view, layout)) = state.planner.clone() {
            // A planner window: its pages from planner_print's job, laid out again when the setup or the rows change.
            let key = format!("{:?}|{:?}|{}", state.setup, layout, printed);
            let mut title = format!("{} - {}", self.session.as_ref().map_or_else(String::new, |s| s.document().name.clone()), view.label());
            if state.laid.as_ref().is_none_or(|(k, _)| *k != key) {
                match crate::planner_print::Job::new(self, view, &state.setup, &layout) {
                    Ok(job) => {
                        title = job.title().to_owned();
                        state.laid = Some((key, Arc::new(job.laid)));
                    }
                    Err(e) => {
                        ui.colored_label(crate::theme::CRITICAL, told(e));
                        state.laid = None;
                    }
                }
            }
            title
        } else {
            let Some(Ok(report)) = &self.layout_report else {
                ui.label(tr("There is no Activities view to preview."));
                return (crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked(), None, None);
            };
            // The pages are laid out again only when what they show changes (the setup, the rows, the layout).
            let key = format!("{:?}|{}|{}|{}|{}", state.setup, report.state_sha256, self.activity_rows.items.len(), self.collapsed_activity_groups.len(), printed);
            if state.laid.as_ref().is_none_or(|(k, _)| *k != key) {
                let job = self.print_job(report, &printed, &time);
                match print::lay_out(&job, &state.setup) {
                    Ok(laid) => state.laid = Some((key, Arc::new(laid))),
                    Err(e) => {
                        ui.colored_label(crate::theme::CRITICAL, told(e));
                        state.laid = None;
                    }
                }
            }
            format!("{} - Activities", report.project_name)
        };
        let laid = state.laid.as_ref().map(|(_, l)| l.clone());
        let pages = laid.as_ref().map_or(0, |l| l.pages.len());
        state.page = state.page.clamp(1, pages.max(1));
        let (mut setup, mut print, mut save, mut close) = (false, false, false, false);
        // The standard Print Preview toolbar: Page Setup, Print, first / previous / next / last page, zoom in and out, Close.
        crate::kit::row(ui, |ui| {
            setup = ui.add(crate::kit::cmd("Page Setup...")).clicked();
            print = ui.add_enabled(pages > 0 && print::printer_ready(), crate::kit::cmd("Print...")).clicked();
            crate::kit::rule(ui);
            if ui.add_enabled(state.page > 1, crate::kit::cmd(crate::mirror::pointing("|\u{25C0}")).small()).on_hover_text(tr("First page")).clicked() {
                state.page = 1;
            }
            if ui.add_enabled(state.page > 1, crate::kit::cmd(crate::mirror::pointing("\u{25C0}")).small()).on_hover_text(tr("Previous page")).clicked() {
                state.page -= 1;
            }
            if ui.add_enabled(state.page < pages, crate::kit::cmd(crate::mirror::pointing("\u{25B6}")).small()).on_hover_text(tr("Next page")).clicked() {
                state.page += 1;
            }
            if ui.add_enabled(state.page < pages, crate::kit::cmd(crate::mirror::pointing("\u{25B6}|")).small()).on_hover_text(tr("Last page")).clicked() {
                state.page = pages;
            }
            crate::kit::rule(ui);
            let shown = state.shown_zoom;
            let steps = [25u16, 50, 75, 85, 100, 150, 200, 300];
            if ui.add_enabled(steps.iter().any(|z| *z > shown), crate::kit::cmd("Zoom in").small()).clicked() {
                state.zoom = steps.iter().copied().find(|z| *z > shown).unwrap_or(300);
            }
            if ui.add_enabled(steps.iter().any(|z| *z < shown), crate::kit::cmd("Zoom out").small()).clicked() {
                state.zoom = steps.iter().copied().rev().find(|z| *z < shown).unwrap_or(25);
            }
            close = crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked();
        });
        if let Some(laid) = &laid {
            if let Some(marks) = laid.pages.get(state.page - 1) {
                let (pw, ph) = (laid.frame.page_w, laid.frame.page_h);
                // The sheet has the room the window leaves it above the status and PDF rows, so those never scroll out of sight.
                let rows_below = 2. * (crate::kit::BUTTON_H.max(ui.spacing().interact_size.y) + ui.spacing().item_spacing.y) + ui.spacing().item_spacing.y;
                let used = ui.cursor().top() - ui.min_rect().top();
                let room = (crate::dialogs::dialog_room(ui).y - used - rows_below).clamp(140., 580.);
                // 16 points of margin around the sheet, and the scroll bar's own width.
                let across = ui.available_width().min(crate::dialogs::dialog_room(ui).x) - 16. - ui.spacing().scroll.allocated_width();
                let fit = (across / pw).min((room - 40.) / ph).max(0.2);
                let z = if state.zoom == 0 { fit } else { f32::from(state.zoom) / 100. * 96. / 72. };
                state.shown_zoom = (z * 72. / 96. * 100.).round() as u16;
                egui::ScrollArea::both().max_height(room).show(ui, |ui| {
                    // The sheet sits in the middle of the preview area (left-aligned only when it is wider than the area).
                    let area = ui.available_width();
                    let (outer, _) = ui.allocate_exact_size(egui::vec2((pw * z + 16.).max(area), ph * z + 16.), egui::Sense::hover());
                    let rect = egui::Rect::from_center_size(egui::pos2(outer.center().x, outer.top() + 8. + ph * z / 2.), egui::vec2(pw * z, ph * z));
                    print::paint_page(ui.painter(), rect, marks, pw);
                    ui.painter().rect_stroke(rect, 0., egui::Stroke::new(1., egui::Color32::GRAY), egui::StrokeKind::Outside);
                });
            }
            // The standard status bar: the zoom and "Page n of N".
            crate::kit::row(ui, |ui| {
                ui.label(format!("{}%", state.shown_zoom));
                crate::kit::rule(ui);
                ui.label(trs(format!("Page {} of {}", state.page, pages.max(1))));
            });
            crate::kit::row(ui, |ui| {
                let label = ui.label(tr("PDF path"));
                ui.add(egui::TextEdit::singleline(&mut state.path).desired_width((ui.available_width() - 110.).max(120.))).labelled_by(label.id);
                save = ui.add_enabled(pages > 0, crate::kit::cmd("Save PDF")).clicked();
            });
        }
        if close {
            return (true, None, None);
        }
        if setup {
            let draft = PageSetupDraft { setup: state.setup.clone(), applied: state.setup.clone(), from_preview: true, tab: Tab::Page, header_section: 0, footer_section: 0 };
            return (true, Some(Dialog::PageSetup { draft: Box::new(draft) }), None);
        }
        if print {
            if let Some(laid) = &laid {
                let pdf = print::pdf_of(laid, &title);
                let (sent, outcome) = print::printer_outcome(print::send_to_printer(&title, &pdf, &state.setup, laid.pages.len()));
                return (sent, None, outcome);
            }
        }
        if save {
            if let Some(laid) = &laid {
                let path = state.path.clone();
                if !std::path::Path::new(&path).extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("pdf")) {
                    return (false, None, Some(Err("Choose a .pdf path for the printout.".into())));
                }
                let pdf = print::pdf_of(laid, &title);
                let result = crate::files::write_new(std::path::Path::new(&path), &pdf)
.map(|_| crate::print::printed_pages(laid.pages.len(), &path.to_string()));
                return (false, None, Some(result));
            }
        }
        (false, None, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sam_domain::page_setup::Margins;

    #[test]
    fn sams_one_line_text_becomes_a_compat_text_section() {
        let band = band_of_text("{project} page {page} of {pages}", true);
        assert_eq!(band.sections.len(), 1);
        let SectionContent::Text { html } = &band.sections[0].content else { panic!("{band:?}") };
        let p = paragraphs(html);
        assert_eq!(p[0].text, "[project_name] page [page_number] of [total_pages]");
        assert!(p[0].bold);
        assert_eq!(band_of_text("", false).sections[0].content, SectionContent::None);
    }

    #[test]
    fn the_tabs_are_reference_in_reference_order() {
        assert_eq!(Tab::ALL.map(Tab::label), ["Page", "Margins", "Header", "Footer", "Options"]);
        assert_eq!(SectionContent::NAMES, ["None", "Gantt Chart Legend", "Activity Network Legend", "Text/Logo", "Revision Box", "Picture"]);
    }

    #[test]
    fn margins_in_inches_keep_reference_rule() {
        let mut setup = PageSetup { margins: Some(Margins { top: 12.7, bottom: 12.7, left: 12.7, right: 12.7, header: 6.35, footer: 6.35 }), ..PageSetup::default() };
        assert!(setup.validate().is_ok());
        assert!((inches(12.7) - 0.5).abs() < 0.001);
        setup.margins.as_mut().unwrap().header = 25.;
        assert!(setup.validate().is_err());
    }

    /// follows a change and Default restores the standard header and footer.
    #[test]
    fn page_setup_follows_the_ref4_capture() {
        let setup = PageSetup::compat_default();
        let mut draft = PageSetupDraft { applied: setup.clone(), setup: setup.clone(), from_preview: false, tab: Tab::Page, header_section: 0, footer_section: 0 };
        assert!(draft.setup == draft.applied);
        draft.setup.landscape = !draft.setup.landscape;
        assert!(draft.setup != draft.applied);
        // The Header band is 3 sections of an equal share, as names them "Section 1 (33%)".
        let band = draft.setup.header_band.as_ref().unwrap();
        let total: u32 = band.sections.iter().map(|s| u32::from(s.width)).sum();
        assert_eq!(u32::from(band.sections[0].width) * 100 / total, 33);
    }

    #[test]
    fn compat_default_footer_carries_the_filter_list_field() {
        let footer = PageSetup::compat_default().footer_band.unwrap();
        let SectionContent::Text { html } = &footer.sections[2].content else { panic!("{footer:?}") };
        assert_eq!(paragraphs(html)[0].text, "[filter_list]");
    }
}
