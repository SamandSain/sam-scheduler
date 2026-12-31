use crate::lang::{told, tr, trs};
use crate::{app::App, planner_table::{self, Row}, print::{self, Fit, Order, PageSetup, Paper}};
use eframe::egui;
use sam_domain::planner_profiles::{Column, Layout, View};
use std::{io::Read, path::Path};

pub(crate) fn read_file(path: &str) -> Result<Vec<u8>, String> {
    const LIMIT: usize = 4 << 20;
    let mut bytes = Vec::new();
    std::fs::File::open(path).map_err(|e| e.to_string())?.take((LIMIT + 1) as u64)
.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() > LIMIT { return Err("The file exceeds 4 MiB.".into()); }
    Ok(bytes)
}

pub(crate) fn page_setup(ui: &mut egui::Ui, setup: &mut PageSetup) {
    egui::ComboBox::from_label(tr("Paper")).selected_text(told(setup.paper.label())).show_ui(ui, |ui| {
        for paper in Paper::ALL { ui.selectable_value(&mut setup.paper, paper, told(paper.label())); }
    });
    crate::kit::row(ui, |ui| {
        ui.radio_value(&mut setup.landscape, false, tr("Portrait"));
        ui.radio_value(&mut setup.landscape, true, tr("Landscape"));
        ui.add(egui::DragValue::new(&mut setup.margin_mm).range(5.0..=50.0).suffix(tr(" mm margins")));
    });
    let timescale = setup.part != print::Part::TableOnly;
    scaling(ui, setup, timescale);
    crate::kit::row(ui, |ui| {
        ui.radio_value(&mut setup.order, Order::DownThenOver, tr("Down, then over"));
        ui.radio_value(&mut setup.order, Order::OverThenDown, tr("Over, then down"));
    });
    crate::dialogs::text_field(ui, "Header", &mut setup.header);
    crate::dialogs::text_field(ui, "Footer", &mut setup.footer);
    ui.small(tr("In headers and footers, {project} shows the project name, {page} the page number, {pages} the number of pages and {date} the date."));
}

/// The standard Page tab Scaling (the standard help): Adjust to N% normal size, Fit to N page(s) wide by N tall, and, where a
/// timescale prints, Fit timescale to N page(s) wide. Shared by the Print window and every Page Setup.
pub(crate) fn scaling(ui: &mut egui::Ui, setup: &mut PageSetup, timescale: bool) {
    // The standard Page tab always lists its three choices, each with its own boxes: the choice not made
    // shows the standard starting values and takes them up when picked.
    let (mut percent, mut wide, mut tall, mut across) = (100u16, 1u16, 1u16, 1u16);
    match setup.fit {
        Fit::Percent(p) => percent = p,
        Fit::Pages { wide: w, tall: t } => (wide, tall) = (w, t),
        Fit::Timescale { wide: w } => across = w,
    }
    let before = setup.fit;
    let mut mode = match before {
        Fit::Percent(_) => 0,
        Fit::Pages { .. } => 1,
        Fit::Timescale { .. } => 2,
    };
    // Window rule 9: the radio buttons in the window's caption column, the boxes in its field column, the words after them in
    // the next, so these rows line up with every other box of the window (Paper size, Width, Height).
    use crate::kit::align_cell as cell;
    crate::kit::row(ui, |ui| {
        cell(ui, 0, |ui| ui.radio_value(&mut mode, 0, tr("Adjust to:")));
        cell(ui, 1, |ui| ui.add(egui::DragValue::new(&mut percent).range(10..=400)).accessible_name(tr("Adjust to percent normal size")));
        cell(ui, 2, |ui| ui.label(tr("% normal size")));
    });
    crate::kit::row(ui, |ui| {
        cell(ui, 0, |ui| ui.radio_value(&mut mode, 1, tr("Fit to:")));
        cell(ui, 1, |ui| ui.add(egui::DragValue::new(&mut wide).range(1..=50)).accessible_name(tr("Fit to pages wide")));
        cell(ui, 2, |ui| ui.label(tr("page(s) wide by")));
        cell(ui, 3, |ui| ui.add(egui::DragValue::new(&mut tall).range(1..=50)).accessible_name(tr("Fit to pages tall")));
        cell(ui, 4, |ui| ui.label(tr("tall")));
    });
    crate::kit::row(ui, |ui| {
        cell(ui, 0, |ui| ui.add_enabled_ui(timescale || mode == 2, |ui| ui.radio_value(&mut mode, 2, tr("Fit timescale to:"))));
        cell(ui, 1, |ui| ui.add_enabled(timescale || mode == 2, egui::DragValue::new(&mut across).range(1..=50)).accessible_name(tr("Fit timescale to pages wide")));
        cell(ui, 2, |ui| ui.label(tr("page(s) wide")));
    });
    setup.fit = match mode {
        0 => Fit::Percent(percent),
        1 => Fit::Pages { wide, tall },
        _ => Fit::Timescale { wide: across },
    };
}

fn column_width(column: Column) -> f32 {
    match column {
        Column::Name | Column::Eps | Column::ActivityName | Column::Manager => 180.,
        Column::PlannedUnits | Column::RemainingUnits | Column::ActualUnits => 108.,
        Column::PlannedStart | Column::DataDate | Column::MustFinishBy | Column::Start | Column::Finish => 116.,
        _ => 95.,
    }
}

/// A planner window's table as printed: the shared print model's marks (print::lay_out_table), so the Projects
/// window and the other planner windows print with the standard header box, the Gantt beside the table and the same PDF writer
/// as the Activities print.
pub(crate) struct Job {
    title: String,
    pub setup: PageSetup,
    pub laid: print::Laid,
}

fn date_of(text: Option<&String>) -> Option<chrono::NaiveDate> {
    chrono::NaiveDate::parse_from_str(text?.trim().get(..10)?, "%Y-%m-%d").ok()
}

impl Job {
    pub(crate) fn new(app: &App, view: View, setup: &PageSetup, layout: &Layout) -> Result<Self, String> {
        layout.validate(view)?;
        let rows = planner_table::arrange(planner_table::rows(app, view).0, layout);
        let title = if view == View::Projects { tr(view.label()).into() } else {
            app.session.as_ref().map_or_else(|| tr(view.label()).into(), |s| format!("{} \u{b7} {}", s.document().name, tr(view.label())))
        };
        let (printed, time) = print::printed_now();
        let title_column = planner_table::title_column(&layout.columns);
        let lines = rows.iter().map(|row| {
            let heading = row.heading.is_some();
            let cells = layout.columns.iter().enumerate().map(|(col, &column)| planner_table::display_cell(row, column, col == title_column)).collect();
            let depth = row.group_path.len().saturating_sub(usize::from(heading));
            let start = date_of(row.fields.get(&Column::Start).or_else(|| row.fields.get(&Column::PlannedStart)));
            let span = match (start, date_of(row.fields.get(&Column::Finish))) {
                (Some(a), Some(b)) if !heading => Some((a, b.max(a))),
                _ => None,
            };
            print::TableLine { cells, heading, depth, span }
        }).collect();
        let sheet = print::TableSheet {
            title: title.clone(),
            layout: tr(view.label()).to_owned(),
            printed,
            time,
            columns: layout.columns.iter().map(|c| (tr(planner_table::caption(view, *c)).to_owned(), column_width(*c) * 0.75)).collect(),
            lines,
            chart: view == View::Projects,
        };
        let laid = print::lay_out_table(&sheet, setup)?;
        Ok(Self { title, setup: setup.clone(), laid })
    }

    pub fn title(&self) -> &str { &self.title }

    fn pdf(&self) -> Vec<u8> {
        print::pdf_of(&self.laid, &self.title)
    }
}

pub(crate) fn print_controls(app: &mut App, ui: &mut egui::Ui, view: View, setup: &PageSetup, layout: &Layout) -> bool {
    let job = match Job::new(app, view, setup, layout) {
        Ok(job) => job,
        Err(e) => { ui.colored_label(crate::theme::CRITICAL, told(e)); return false; }
    };
    let pages = job.laid.pages.len();
    ui.label(trs(format!("{pages} page(s) \u{b7} {} down \u{d7} {} across", job.laid.plan.pages_down, job.laid.plan.pages_across)));
    ui.collapsing(tr("Page Preview"), |ui| {
        let id = egui::Id::unique(("planner-print-preview", view.label()));
        let mut page = ui.data_mut(|data| data.get_temp::<usize>(id).unwrap_or(1)).clamp(1, pages);
        crate::kit::row(ui, |ui| {
            ui.add(egui::DragValue::new(&mut page).range(1..=pages).prefix(tr("Page ")));
            ui.label(trs(format!("of {pages}")));
        });
        ui.data_mut(|data| data.insert_temp(id, page));
        let (width, height) = (job.laid.frame.page_w, job.laid.frame.page_h);
        let scale = (360. / width.max(height)).min(1.);
        let (rect, _) = ui.allocate_exact_size(egui::vec2(width * scale, height * scale), egui::Sense::hover());
        if let Some(marks) = job.laid.pages.get(page - 1) {
            print::paint_page(ui.painter(), rect, marks, width);
        }
    });
    let mut close = false;
    crate::kit::row(ui, |ui| {
        if print::printer_ready() && ui.add(crate::kit::cmd("Print\u{2026}")).clicked() {
            let (sent, outcome) = print::printer_outcome(print::send_to_printer(job.title(), &job.pdf(), &job.setup, pages));
            close = sent;
            if let Some(outcome) = outcome { app.report(outcome); }
        }
        let id = egui::Id::unique(("planner-pdf", view.label()));
        let mut path = ui.data_mut(|data| data.get_temp::<String>(id).unwrap_or_default());
        // The PDF's file box, named by its caption.
        let caption = ui.label(tr("PDF File"));
        ui.add(egui::TextEdit::singleline(&mut path)).labelled_by(caption.id).accessible_name(tr("PDF File"));
        ui.data_mut(|data| data.insert_temp(id, path.clone()));
        if ui.add(crate::kit::cmd("Save PDF")).clicked() {
            let path = Path::new(&path);
            let result = if path.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| ext.eq_ignore_ascii_case("pdf")) {
                crate::files::write_new(path, &job.pdf()).map(|_| format!("Saved {} page(s) to {}.", pages, path.display()))
            } else { Err("Choose a new .pdf path.".into()) };
            app.report(result);
        }
    });
    close
}

#[cfg(test)]
mod tests {
    use super::*;
    use print::{Mark, TableLine, TableSheet};

    fn sheet(lines: Vec<TableLine>, chart: bool) -> TableSheet {
        TableSheet {
            title: "Projects".into(), layout: "Classic".into(), printed: "24-Nov-26".into(), time: "09:35".into(),
            columns: vec![(tr("Project ID").into(), 95.), (tr("Project Name").into(), 135.)], lines, chart,
        }
    }
    fn texts(marks: &[Mark]) -> Vec<&str> {
        marks.iter().filter_map(|m| if let Mark::Text { text, .. } = m { Some(text.as_str()) } else { None }).collect()
    }

    /// EPS heading in a blue band and the Gantt beside the table.
    #[test]
    fn projects_print_has_reference_header_box_headings_and_gantt() {
        let d = |m, day| chrono::NaiveDate::from_ymd_opt(2027, m, day).unwrap();
        let lines = vec![
            TableLine { cells: vec!["EPS".into(), "Enterprise".into()], heading: true, ..Default::default() },
            TableLine { cells: vec!["CAPDB-RICH-01".into(), "Capture database, rich".into()], depth: 1, span: Some((d(3, 29), d(9, 6))), ..Default::default() },
        ];
        let laid = print::lay_out_table(&sheet(lines, true), &PageSetup::default()).unwrap();
        let page = &laid.pages[0];
        let words = texts(page);
        assert!(words.contains(&"24-Nov-26 09:35"), "{words:?}");
        assert!(words.contains(&"Project ID") && words.contains(&"Capture database, rich"));
        assert!(page.iter().any(|m| matches!(m, Mark::Rect { fill, .. } if *fill == [0, 0, 255])), "EPS band");
        assert!(page.iter().any(|m| matches!(m, Mark::Rect { fill, .. } if *fill == [0x66, 0xCC, 0x00])), "project bar");
        assert!(page.iter().any(|m| matches!(m, Mark::Text { bold: false, text, .. } if text == "Project Name")), "plain heading");
        assert!(print::pdf_of(&laid, "Projects").starts_with(b"%PDF"));
    }

    #[test]
    fn a_table_without_dates_prints_no_chart_and_pages_are_counted() {
        let setup = PageSetup { landscape: false, fit: Fit::Percent(100), ..PageSetup::default() };
        let lines = vec![TableLine { cells: vec!["A".into(), "B".into()], ..Default::default() }; 100];
        let laid = print::lay_out_table(&sheet(lines, true), &setup).unwrap();
        assert!(laid.plan.pages_down > 1);
        assert!(texts(&laid.pages[1]).contains(&"Page 2 of 2") || texts(&laid.pages[1]).iter().any(|t| t.starts_with("Page 2 of")));
        assert!(!laid.pages[0].iter().any(|m| matches!(m, Mark::Rect { fill, .. } if *fill == [0x66, 0xCC, 0x00])));
    }

    /// The standard cut: a table that fits one page keeps its chart beside it on that page, and the chart
    /// continues on the pages after; the first page's clip covers the chart (no table-only page).
    #[test]
    fn the_chart_follows_the_table_on_its_page_and_continues_after() {
        let d = |m, day| chrono::NaiveDate::from_ymd_opt(2027, m, day).unwrap();
        let lines = vec![TableLine { cells: vec!["P1".into(), "Project".into()], span: Some((d(3, 29), d(9, 6))), ..Default::default() }];
        let setup = PageSetup { fit: Fit::Percent(100), ..PageSetup::default() };
        let laid = print::lay_out_table(&sheet(lines, true), &setup).unwrap();
        assert!(laid.pages.len() >= 2);
        let bar = |page: &Vec<Mark>| page.iter().any(|m| matches!(m, Mark::Rect { fill, .. } if *fill == [0x66, 0xCC, 0x00]));
        assert!(texts(&laid.pages[0]).contains(&"Project"));
        // The header box and footer clip their own bands first: the body's clip is the one at the body's corner.
        let [bx, by, _, _] = laid.frame.body;
        let clip = laid.pages[0].iter().find_map(|m| if let Mark::Clip { x, y, w, .. } = m && (x - bx).abs() < 0.5 && (y - by).abs() < 0.5 { Some(*w) } else { None });
        assert!(clip.is_some_and(|w| (w - laid.frame.body[2]).abs() < 0.5), "the first page shows the chart beside the table");
        assert!(bar(&laid.pages[0]) && laid.pages.iter().skip(1).any(bar));
    }
}
