//! summary strips, bars, labels and relationship lines, drawn from the same `Plan` the screen
//! shows) is cut into pages by the Print dialog's page setup and written with pdf-writer's standard
//! cut by it. Nothing here reads or writes project data.
use crate::lang::{told, tr, trs};
use crate::app::App;
use crate::gantt_bars::{chart_range, parse_color, ticks};
use crate::print::{expand, fit_text, rgb, Ink, Fit, Order, PageSetup, Paper, BAND, F1, F2, MAX_PAGES, MM, PX_DAY};
use crate::visualizer::{curtain_spans, curtain_tint, heights, Plan, HEADER_HEIGHT, LANE_PAD, LANE_WIDTH, SUMMARY_HEIGHT};
use chrono::NaiveDateTime;
use eframe::egui;
use pdf_writer::{Content, Name, Pdf, Rect, Ref, TextStr};
use sam_domain::layouts::{BarKind, GanttSettings, VisualizerSettings};
use std::collections::BTreeMap;
use std::io::Write as _;

const PAD: f32 = 12.;

/// Everything a Visualizer printout draws.
pub struct VizJob<'a> {
    pub project: &'a str,
    /// Printed date text for {date}, given by the caller so the output is reproducible.
    pub printed: &'a str,
    pub data_date: &'a str,
    pub plan: &'a Plan,
    pub settings: &'a VisualizerSettings,
    pub gantt: &'a GanttSettings,
    /// (predecessor, successor) activity IDs.
    pub links: &'a [(String, String)],
    /// The View menu's Relationship Lines switch; the layout's own choices also apply.
    pub show_links: bool,
}
/// How the sheet is cut into pages.
#[derive(Clone, Debug, PartialEq)]
pub struct Cut {
    pub scale: f32,
    pub pages_across: usize,
    pub pages_down: usize,
    pub page_sheet_w: f32,
    /// Lane height available under the repeated header on one page, in sheet points.
    pub content_h: f32,
    pub sheet_w: f32,
    pub sheet_h: f32,
}
impl Cut {
    pub fn pages(&self) -> usize {
        self.pages_across * self.pages_down
    }
    /// (across, down) of the page with this zero-based number.
    pub fn position(&self, order: Order, n: usize) -> (usize, usize) {
        match order {
            Order::DownThenOver => (n / self.pages_down, n % self.pages_down),
            Order::OverThenDown => (n % self.pages_across, n / self.pages_across),
        }
    }
}
struct Sheet {
    first: NaiveDateTime,
    days: f32,
    lane_heights: Vec<f32>,
    width: f32,
    height: f32,
}
impl Sheet {
    fn x(&self, at: NaiveDateTime) -> f32 {
        LANE_WIDTH + PAD + (at - self.first).num_minutes() as f32 / 1440. * PX_DAY
    }
}
fn sheet(job: &VizJob) -> Option<Sheet> {
    let first_moment = job.plan.first?;
    let (first, days) = chart_range(Some(first_moment), job.plan.last, &job.gantt.timescale, job.gantt.zoom_factor(), job.data_date);
    let lane_heights = heights(job.plan, job.settings);
    let height = HEADER_HEIGHT + lane_heights.iter().sum::<f32>() + PAD;
    Some(Sheet { first: first.unwrap_or(first_moment), days, lane_heights, width: LANE_WIDTH + 2. * PAD + days * PX_DAY, height })
}
/// Cut a sheet of `sheet_w` by `sheet_h` points into pages.
pub fn cut(sheet_w: f32, sheet_h: f32, setup: &PageSetup) -> Result<Cut, String> {
    setup.validate()?;
    let (pw, ph) = setup.page_pt();
    let margin = setup.margin_mm * MM;
    let bands = [&setup.header, &setup.footer].iter().filter(|t| !t.is_empty()).count() as f32 * BAND;
    let (avail_w, avail_h) = (pw - 2. * margin, ph - 2. * margin - bands);
    if avail_w < 72. || avail_h < 72. {
        return Err("The margins leave less than one inch of paper to print on.".into());
    }
    let scale = match setup.fit {
        Fit::Percent(p) => f32::from(p) / 100.,
        Fit::Pages { wide, tall } => (avail_w * f32::from(wide) / sheet_w).min(avail_h * f32::from(tall) / sheet_h).min(1.),
        Fit::Timescale { wide } => (avail_w * f32::from(wide) / sheet_w).min(1.),
    };
    let (page_sheet_w, page_sheet_h) = (avail_w / scale, avail_h / scale);
    let content_h = page_sheet_h - HEADER_HEIGHT;
    if content_h < 24. {
        return Err("A page is too short for one lane track at this scale; lower the scale or the margins.".into());
    }
    let pages_down = (((sheet_h - HEADER_HEIGHT) / content_h).ceil() as usize).max(1);
    let pages_across = ((sheet_w / page_sheet_w).ceil() as usize).max(1);
    let pages = pages_down.saturating_mul(pages_across);
    if pages > MAX_PAGES {
        return Err(format!(
            "This would print {pages} pages; the most SAM prints at once is {MAX_PAGES}. Use Fit to pages, a smaller scale or a shorter timescale range."
));
    }
    Ok(Cut { scale, pages_across, pages_down, page_sheet_w, content_h, sheet_w, sheet_h })
}
/// Page count and cut for a job, without writing anything (the dialog's preview).
pub fn plan_job(job: &VizJob, setup: &PageSetup) -> Result<Cut, String> {
    let sheet = sheet(job).ok_or("There are no scheduled activities to print in the Visualizer.")?;
    cut(sheet.width, sheet.height, setup)
}

pub struct VizPrintout {
    pub pdf: Vec<u8>,
    pub cut: Cut,
}
/// Lay out and write the printout.
pub fn render(job: &VizJob, setup: &PageSetup) -> Result<VizPrintout, String> {
    let sheet = sheet(job).ok_or("There are no scheduled activities to print in the Visualizer.")?;
    let cut = cut(sheet.width, sheet.height, setup)?;
    let (pw, ph) = setup.page_pt();
    let margin = setup.margin_mm * MM;
    let header_band = if setup.header.is_empty() { 0. } else { BAND };
    let footer_band = if setup.footer.is_empty() { 0. } else { BAND };
    let body_h = ph - 2. * margin - header_band - footer_band;
    let body_w = pw - 2. * margin;
    let body_top = ph - margin - header_band;
    let (catalog, tree, f1, f2, info) = (Ref::new(1), Ref::new(2), Ref::new(3), Ref::new(4), Ref::new(5));
    let pages = cut.pages();
    let mut pdf = Pdf::new();
    let mut ink = Ink::default();
    let font_base = 10 + 2 * pages as i32;
    pdf.catalog(catalog).pages(tree);
    pdf.type1_font(f1).base_font(Name(b"Helvetica")).encoding_predefined(Name(b"WinAnsiEncoding"));
    pdf.type1_font(f2).base_font(Name(b"Helvetica-Bold")).encoding_predefined(Name(b"WinAnsiEncoding"));
    pdf.document_info(info).title(TextStr(&format!("{} - Visualizer", job.project))).creator(TextStr("SAM Scheduler"));
    let page_ids: Vec<Ref> = (0..pages).map(|n| Ref::new(10 + 2 * n as i32)).collect();
    pdf.pages(tree).kids(page_ids.iter().copied()).count(pages as i32);
    // Measured in the PDF's own fonts (major 8 pt bold, minor 7 pt), so the printed time scale never collides.
    let tick_list = ticks(sheet.first, sheet.days, sheet.days * PX_DAY, &job.gantt.timescale, &|s: &str, major: bool| {
        if major { crate::print::text_width(s, 8., true) } else { crate::print::text_width(s, 7., false) }
    });
    let color = |kind: BarKind| parse_color(&job.gantt.resolved(kind).color);
    let track = job.settings.row_size.track_height();
    let summary_h = if job.settings.show_lane_summary() { SUMMARY_HEIGHT } else { 0. };
    let curtains = curtain_spans(job.settings, job.data_date, (LANE_WIDTH + PAD, sheet.width - PAD), |date| sheet.x(date));
    let lines_on = job.gantt.relationship_lines.unwrap_or(job.show_links) && !job.settings.hide_links;
    // Bar places in sheet points below the header: (x0, x1, mid y, critical).
    let mut places: BTreeMap<&str, (f32, f32, f32, bool)> = BTreeMap::new();
    let mut lane_tops = Vec::new();
    let mut top = HEADER_HEIGHT;
    for (lane, height) in job.plan.lanes.iter().zip(&sheet.lane_heights) {
        lane_tops.push(top);
        for bar in &lane.bars {
            let mid = top + LANE_PAD + summary_h + track * bar.track as f32 + track / 2.;
            places.insert(bar.id.as_str(), (sheet.x(bar.start), sheet.x(bar.finish), mid, bar.critical));
        }
        top += height;
    }
    for n in 0..pages {
        let (across, down) = cut.position(setup.order, n);
        let x_off = across as f32 * cut.page_sheet_w;
        // Lane content is drawn at its sheet y plus `dy`, so this page's slice sits under the header.
        let dy = -(down as f32) * cut.content_h;
        let mut content = Content::new();
        let c = &mut content;
        c.set_fill_rgb(0.13, 0.2, 0.27);
        let fill = |t: &str| expand(t, job.project, n + 1, pages, job.printed);
        if !setup.header.is_empty() {
            let line = fit_text(&fill(&setup.header), 9., false, body_w);
            ink.draw(c, F2, 9., margin, ph - margin - 11., false, &line);
        }
        if !setup.footer.is_empty() {
            let line = fit_text(&fill(&setup.footer), 8., false, body_w);
            ink.draw(c, F1, 8., margin, margin + 4., false, &line);
        }
        c.save_state();
        c.rect(margin, body_top - body_h, body_w, body_h).clip_nonzero().end_path();
        c.transform([cut.scale, 0., 0., -cut.scale, margin - x_off * cut.scale, body_top]);
        let bottom = sheet.height + dy;
        for (i, ((lane, height), lane_top)) in job.plan.lanes.iter().zip(&sheet.lane_heights).zip(&lane_tops).enumerate() {
            let top = lane_top + dy;
            if top + height < HEADER_HEIGHT || top > cut.content_h + HEADER_HEIGHT {
                continue;
            }
            if i % 2 == 0 {
                c.set_fill_rgb(0.96, 0.97, 0.98).rect(0., top, sheet.width, *height).fill_nonzero();
            }
            for curtain in &curtains {
                let (left, right) = (curtain.left.max(x_off), curtain.right.min(x_off + cut.page_sheet_w));
                if left >= right { continue; }
                rgb(c, curtain_tint(curtain.color, 72), true);
                c.rect(left, top, right - left, *height).fill_nonzero();
                rgb(c, curtain_tint(curtain.color, 35), false);
                c.set_line_width(0.6);
                for x in curtain.stripes(left, right) {
                    c.move_to(x, top).line_to(x, top + height).stroke();
                }
            }
            c.set_stroke_rgb(0.75, 0.78, 0.8).set_line_width(0.6);
            c.move_to(0., top + height).line_to(sheet.width, top + height).stroke();
            c.set_fill_rgb(0.13, 0.2, 0.27);
            ink.draw(c, F2, 9., 6., top + LANE_PAD + 8., true, &fit_text(&lane.title, 9., true, LANE_WIDTH - 12.));
            if !job.settings.gantt_view {
                c.set_fill_rgb(0.4, 0.45, 0.5);
                let count = activity_count(lane.bars.len());
                ink.draw(c, F1, 7.5, 6., top + LANE_PAD + 20., true, &count);
            }
            if job.settings.show_lane_summary() {
                rgb(c, color(BarKind::WbsSummary), true);
                let (x0, x1) = (sheet.x(lane.span.0), sheet.x(lane.span.1));
                c.rect(x0, top + LANE_PAD + 2., (x1 - x0).max(2.), SUMMARY_HEIGHT - 4.).fill_nonzero();
            }
            for bar in &lane.bars {
                let mid = top + LANE_PAD + summary_h + track * bar.track as f32 + track / 2.;
                let (x0, x1) = (sheet.x(bar.start), sheet.x(bar.finish));
                let kind = if bar.milestone {
                    BarKind::Milestone
                } else if bar.critical && job.gantt.resolved(BarKind::Critical).show {
                    BarKind::Critical
                } else {
                    BarKind::Planned
                };
                rgb(c, color(kind), true);
                let half = (track * 0.3).max(4.);
                let right = if bar.milestone {
                    c.move_to(x0, mid - half).line_to(x0 + half, mid).line_to(x0, mid + half).line_to(x0 - half, mid).close_path().fill_nonzero();
                    x0 + half
                } else {
                    c.rect(x0, mid - half, (x1 - x0).max(3.), half * 2.).fill_nonzero();
                    x1.max(x0 + 3.)
                };
                if !bar.label.is_empty() {
                    c.set_fill_rgb(0.13, 0.2, 0.27);
                    ink.draw(c, F1, 7., right + 3., mid + 2.5, true, &fit_text(&bar.label, 7., false, 180.));
                }
            }
        }
        if lines_on {
            c.save_state();
            c.rect(0., HEADER_HEIGHT, sheet.width, (bottom - HEADER_HEIGHT).max(0.)).clip_nonzero().end_path();
            for (pred, succ) in job.links {
                let (Some(&(_, from_x, from_y, a)), Some(&(to_x, _, to_y, b))) = (places.get(pred.as_str()), places.get(succ.as_str())) else { continue };
                if a && b { c.set_stroke_rgb(0.75, 0.1, 0.1) } else { c.set_stroke_rgb(0.3, 0.35, 0.4) };
                c.set_line_width(0.6);
                let (fy, ty) = (from_y + dy, to_y + dy);
                let mid = from_x + 4.;
                c.move_to(from_x, fy).line_to(mid, fy).line_to(mid, ty).line_to(to_x, ty).stroke();
            }
            c.restore_state();
        }
        // The repeated header goes over whatever the slice put under it.
        c.set_fill_rgb(0.93, 0.95, 0.96).rect(0., 0., sheet.width, HEADER_HEIGHT).fill_nonzero();
        c.set_stroke_rgb(0.75, 0.78, 0.8).set_line_width(0.6);
        c.move_to(0., HEADER_HEIGHT).line_to(sheet.width, HEADER_HEIGHT).stroke();
        for t in &tick_list {
            let x = LANE_WIDTH + PAD + t.at_minutes as f32 / 1440. * PX_DAY;
            c.set_fill_rgb(0.13, 0.2, 0.27);
            // A tier's label is empty where it would not fit (gantt_bars::ticks).
            if !t.major.is_empty() {
                ink.draw(c, F2, 8., x + 2., 12., true, &t.major);
            }
            if !t.minor.is_empty() {
                ink.draw(c, F1, 7., x + 2., 27., true, &t.minor);
            }
        }
        c.restore_state();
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
    Ok(VizPrintout { pdf: pdf.finish(), cut })
}

impl App {
    /// The Print dialog while the Visualizer is showing: page setup, the page count, and Save PDF.
    pub fn visualizer_print_body(&mut self, ui: &mut egui::Ui, setup: &mut PageSetup, path: &mut String) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Print Visualizer");
        let Some(Ok(report)) = &self.layout_report else {
            ui.label(tr("There is no Visualizer to print."));
            return (crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked(), None);
        };
        ui.small(tr("Prints the Visualizer as it shows now (swimlanes, bar colors and timescale of this layout) to a PDF file."));
        egui::ComboBox::from_label(tr("Paper")).selected_text(told(setup.paper.label())).show_ui(ui, |ui| {
            for paper in Paper::ALL {
                ui.selectable_value(&mut setup.paper, paper, told(paper.label()));
            }
        });
        crate::kit::row(ui, |ui| {
            ui.selectable_value(&mut setup.landscape, true, tr("Landscape"));
            ui.selectable_value(&mut setup.landscape, false, tr("Portrait"));
        });
        ui.add(egui::DragValue::new(&mut setup.margin_mm).range(5.0..=50.0).suffix(tr(" mm margins")));
        // The standard Page tab Scaling, shared with the Activities print (printlane).
        crate::planner_print::scaling(ui, setup, true);
        crate::kit::row(ui, |ui| {
            ui.selectable_value(&mut setup.order, Order::DownThenOver, tr("Down, then over"));
            ui.selectable_value(&mut setup.order, Order::OverThenDown, tr("Over, then down"));
        });
        crate::dialogs::text_field(ui, "Header", &mut setup.header);
        crate::dialogs::text_field(ui, "Footer", &mut setup.footer);
        ui.small(tr("In headers and footers, {project} shows the project name, {page} the page number, {pages} the number of pages and {date} the date."));
        // The printed date: today on this computer's clock (not the UTC day), in the user's Dates format (fmtsweep,
        // review F12-2).
        let printed = crate::rate_display::day_text(crate::date_picker::local_today());
        let settings = report.layout.visualizer.clone();
        let plan = crate::visualizer::plan(&self.activity_rows.items, &settings);
        let job = VizJob {
            project: &report.project_name,
            printed: &printed,
            data_date: &self.activity_rows.data_date,
            plan: &plan,
            settings: &settings,
            gantt: &report.layout.gantt,
            links: &self.activity_rows.links,
            show_links: self.relationship_lines,
        };
        if let Some(notice) = plan.notice() {
            ui.small(told(notice));
        }
        let preview = plan_job(&job, setup);
        match &preview {
            Ok(p) => {
                ui.label(trs(format!(
                    "Pages: {}, {} down by {} across, at {:.0}%.",
                    p.pages(),
                    p.pages_down,
                    p.pages_across,
                    p.scale * 100.
)));
            }
            Err(e) => {
                ui.colored_label(crate::theme::CRITICAL, told(e));
            }
        }
        crate::dialogs::text_field(ui, "PDF path", path);
        ui.small(tr("Choose a new .pdf path; an existing file is never overwritten."));
        if crate::print::printer_button(ui, preview.is_ok()) {
            let title = format!("{} - Visualizer", job.project);
            return crate::print::printer_outcome(
                render(&job, setup).and_then(|out| crate::print::send_to_printer(&title, &out.pdf, setup, out.cut.pages())),
);
        }
        let (save, cancel) = crate::dialogs::footer_enabled(ui, "Save PDF", preview.is_ok());
        let outcome = save.then(|| {
            if !std::path::Path::new(path.as_str()).extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("pdf")) {
                return Err("Choose a .pdf path for the printout.".to_string());
            }
            let out = render(&job, setup)?;
            crate::files::write_new_io(path.as_str(), &out.pdf).map_err(|e| format!("Cannot create {path}: {e}"))?;
            Ok(if out.cut.pages() == 1 { format!("Printed the Visualizer, 1 page, to {path}.") } else { format!("Printed the Visualizer, {} pages, to {path}.", out.cut.pages()) })
        });
        (cancel, outcome)
    }
}

pub(crate) fn activity_count(count: usize) -> String {
    crate::lang::trs(if count == 1 { "1 activity".to_owned() } else { format!("{count} activities") })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gantt::{FloatValue, Row};

    fn row(id: &str, day: u32, span: u32) -> Row {
        Row {
            estimates: Default::default(),
            id: id.into(),
            name: format!("Name {id}"),
            duration: "8h".into(),
            start: format!("2026-01-{day:02} 08:00"),
            finish: format!("2026-01-{:02} 16:00", day + span),
            group: false,
            depth: 9,
            critical: false,
            milestone: false,
            actual_start: false,
            actual_finish: false,
            remaining_start: String::new(),
            total_float: FloatValue::Hours("0".into()),
        }
    }
    fn heading(name: &str) -> Row {
        let mut r = row(name, 1, 0);
        r.group = true;
        r.depth = 0;
        r.start.clear();
        r.finish.clear();
        r
    }
    fn job_parts(lanes: usize, per_lane: usize) -> (Plan, VisualizerSettings, GanttSettings, Vec<(String, String)>) {
        let mut rows = Vec::new();
        for l in 0..lanes {
            rows.push(heading(&format!("Lane {l}")));
            for i in 0..per_lane {
                rows.push(row(&format!("L{l}A{i}"), 2 + (i as u32 % 20), 3));
            }
        }
        let settings = VisualizerSettings::default();
        let plan = crate::visualizer::plan(&rows, &settings);
        (plan, settings, GanttSettings::default(), vec![("L0A0".into(), "L0A1".into())])
    }
    fn job<'a>(p: &'a (Plan, VisualizerSettings, GanttSettings, Vec<(String, String)>)) -> VizJob<'a> {
        VizJob { project: "Tower", printed: "19-Nov-26", data_date: "2026-11-19 08:00", plan: &p.0, settings: &p.1, gantt: &p.2, links: &p.3, show_links: true }
    }

    #[test]
    fn visible_curtains_are_printed_in_both_modes_and_hidden_curtains_are_retained() {
        use sam_domain::layouts::{CurtainFill, DateBand, VisualizerCurtain};
        let dates = DateBand { from: "2026-01-01".into(), to: Some("2026-01-06".into()) };
        for gantt_view in [false, true] {
            let mut parts = job_parts(1, 5);
            parts.1.gantt_view = gantt_view;
            parts.0 = crate::visualizer::plan(&[row("A", 2, 3), row("B", 4, 3)], &parts.1);
            let setup = PageSetup::default();
            let before = render(&job(&parts), &setup).unwrap().pdf;
            parts.1.curtains.push(VisualizerCurtain {
                dates: dates.clone(), color: "#023456".into(), fill: CurtainFill::Stripes,
                visible: false,
            });
            assert_eq!(render(&job(&parts), &setup).unwrap().pdf, before);
            parts.1.curtains[0].visible = true;
            assert_ne!(render(&job(&parts), &setup).unwrap().pdf, before);
        }
    }

    #[test]
    fn a_visualizer_printout_is_a_pdf_with_one_page_object_per_page() {
        let parts = job_parts(3, 4);
        let out = render(&job(&parts), &PageSetup::default()).unwrap();
        assert!(out.pdf.starts_with(b"%PDF-"));
        let text = String::from_utf8_lossy(&out.pdf);
        assert_eq!(text.matches("/Type /Page\n").count() + text.matches("/Type /Page ").count(), out.cut.pages());
        assert!(out.cut.pages() >= 1);
    }
    #[test]
    fn fit_to_one_page_prints_one_page_and_a_smaller_scale_prints_more() {
        let parts = job_parts(12, 30);
        let mut one = PageSetup::default();
        one.fit = Fit::Pages { wide: 1, tall: 1 };
        assert_eq!(plan_job(&job(&parts), &one).unwrap().pages(), 1);
        let mut big = PageSetup::default();
        big.fit = Fit::Percent(400);
        assert!(plan_job(&job(&parts), &big).unwrap().pages() > 1);
    }
    #[test]
    fn nothing_to_draw_and_bad_setup_are_refused_in_words() {
        let empty = (Plan::default(), VisualizerSettings::default(), GanttSettings::default(), Vec::new());
        assert!(plan_job(&job(&empty), &PageSetup::default()).unwrap_err().contains("no scheduled activities"));
        let parts = job_parts(1, 1);
        let mut s = PageSetup::default();
        s.margin_mm = 4.;
        assert!(plan_job(&job(&parts), &s).is_err());
        s.margin_mm = 12.;
        s.header = "{nope}".into();
        assert!(plan_job(&job(&parts), &s).is_err());
    }
    #[test]
    fn page_order_decides_which_slice_each_page_holds() {
        let c = Cut { scale: 1., pages_across: 2, pages_down: 3, page_sheet_w: 100., content_h: 100., sheet_w: 200., sheet_h: 300. };
        assert_eq!(c.position(Order::DownThenOver, 4), (1, 1));
        assert_eq!(c.position(Order::OverThenDown, 4), (0, 2));
        assert_eq!(c.pages(), 6);
    }
}
