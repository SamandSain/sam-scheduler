//! Trace Logic in the bottom layout (INTERFACE-010): View > Show on Bottom > Trace Logic. The boxes
//! follow the activity selected in the Activities window: predecessors to the left by level, the
//! selected activity in the middle, successors to the right. A red border marks a critical
//! activity; a solid line a driving relationship and a dashed line a non-driving one (every line is
//! solid when the saved result holds no driving flags). Clicking a box selects that activity in the
//! top layout, so the trace steps forward or backward. Read-only; works for a standalone project and
//! a shared project opened with full access.
use crate::lang::{told, tr};
use crate::app::App;
use crate::theme::CRITICAL;
use eframe::egui::{self, Pos2, Rect, RichText, Vec2};
use sam_commands::trace_logic::{MAX_LEVELS, Report};
use std::collections::BTreeMap;

/// The standard activity box.
const BOX: Vec2 = Vec2::new(crate::chart_boxes::COMPAT_BOX_WIDTH, crate::chart_boxes::COMPAT_BOX_LINE * 4. + 2.);
const GAP: Vec2 = Vec2::new(46., 14.);

impl App {
    pub(crate) fn trace_logic_panel(&mut self, ui: &mut egui::Ui) {
        // In a small window, or a language with long words, the last buttons go to a second line instead of off the edge.
        ui.horizontal_wrapped(|ui| {
            crate::theme::strong(ui, tr("Trace Logic"));
            crate::kit::rule(ui);
            let mut p = self.trace_options.predecessor_levels;
            let mut s = self.trace_options.successor_levels;
            let label = ui.label(tr("Number of predecessor levels"));
            ui.add(egui::DragValue::new(&mut p).range(0..=MAX_LEVELS)).labelled_by(label.id);
            let label = ui.label(tr("Number of successor levels"));
            ui.add(egui::DragValue::new(&mut s).range(0..=MAX_LEVELS)).labelled_by(label.id);
            self.trace_options.predecessor_levels = p;
            self.trace_options.successor_levels = s;
            let label = ui.label(tr("Zoom"));
            let mut pct = (self.trace_zoom * 100.).round() as u32;
            ui.add(egui::DragValue::new(&mut pct).range(50..=200).suffix("%")).labelled_by(label.id);
            self.trace_zoom = pct as f32 / 100.;
            if ui.add(crate::kit::cmd("Print…")).on_hover_text(tr("Write the trace as a printable HTML page beside the workspace")).clicked() {
                let result = self.print_trace();
                self.report(result);
            }
            if ui.add(crate::kit::cmd("Activity Details")).on_hover_text(tr("Show Activity Details on the bottom instead")).clicked() {
                self.bottom_trace = false;
            }
        });
        crate::kit::rule(ui);
        let Some(session) = self.session.as_ref() else {
            ui.label(tr("Open a project to trace its logic."));
            return;
        };
        if self.selected.is_empty() {
            ui.label(tr("Select an activity in the Activities window to trace its predecessors and successors."));
            return;
        }
        let report = match sam_commands::trace_logic::trace(session.state(), &self.selected, &self.trace_options) {
            Ok(r) => r,
            Err(e) => {
                ui.colored_label(CRITICAL, told(e.to_string()));
                return;
            }
        };
        match report.results {
            "stale" => {
                ui.colored_label(CRITICAL, tr("The project changed after the last Schedule: dates, float and driving lines are the last saved ones. Press F9 to reschedule."));
            }
            "not_scheduled" => {
                ui.label(tr("Not scheduled yet: the boxes show logic only. Press F9 to schedule."));
            }
            _ => {}
        }
        if let Some(id) = draw(ui, &report, self.trace_zoom) {
            self.selected = id.clone();
            self.selected_activities = std::iter::once(id).collect();
        }
    }
}

impl App {
    /// Write the trace of the selected activity as an HTML page; a new file each time.
    fn print_trace(&self) -> Result<String, String> {
        let session = self.session.as_ref().ok_or("Open a project to trace its logic.")?;
        let report = sam_commands::trace_logic::trace(session.state(), &self.selected, &self.trace_options).map_err(|e| e.to_string())?;
        let folder = self.workspace_path.parent().map(std::path::Path::to_path_buf).unwrap_or_default();
        let safe: String = report.activity_id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
        let mut path = folder.join(format!("trace-logic-{safe}.html"));
        let mut n = 1;
        while path.exists() {
            n += 1;
            path = folder.join(format!("trace-logic-{safe}-{n}.html"));
        }
        crate::files::write_io(&path, sam_commands::trace_logic::html(&report).as_bytes()).map_err(|e| format!("Could not write {}: {e}", path.display()))?;
        Ok(format!("Trace Logic written to {}; open it in a browser to print.", path.display()))
    }
}

/// Lay out and paint the boxes and lines; returns the activity whose box was clicked.
fn draw(ui: &mut egui::Ui, report: &Report, zoom: f32) -> Option<String> {
    let (bx, gp) = (BOX * zoom, GAP * zoom);
    let min_level = report.nodes.iter().map(|n| n.level).min().unwrap_or(0);
    let max_level = report.nodes.iter().map(|n| n.level).max().unwrap_or(0);
    let mut rows: BTreeMap<i32, usize> = BTreeMap::new();
    let mut at: BTreeMap<&str, Rect> = BTreeMap::new();
    let columns = (max_level - min_level + 1) as f32;
    let tallest = report.nodes.iter().fold(BTreeMap::<i32, usize>::new(), |mut m, n| {
        *m.entry(n.level).or_default() += 1;
        m
    });
    let height = tallest.values().copied().max().unwrap_or(1) as f32;
    let size = Vec2::new(columns * (bx.x + gp.x) + gp.x, height * (bx.y + gp.y) + gp.y);
    let mut clicked = None;
    if report.nodes.len() == 1 {
        ui.colored_label(crate::theme::SECONDARY, tr("No predecessors or successors within the levels shown."));
    }
    // The diagram scrolls inside what is left of the window instead of running past the status bar.
    let room = (ui.ctx().content_rect().bottom() - ui.cursor().top() - 36.).clamp(80., ui.available_height().max(80.));
    egui::ScrollArea::both().max_height(room).auto_shrink([false, false]).show(ui, |ui| {
        let (area, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        for n in &report.nodes {
            let row = rows.entry(n.level).or_default();
            let x = area.left() + gp.x + (n.level - min_level) as f32 * (bx.x + gp.x);
            let y = area.top() + gp.y + *row as f32 * (bx.y + gp.y);
            *row += 1;
            at.insert(n.id.as_str(), Rect::from_min_size(Pos2::new(x, y), bx));
        }
        let painter = ui.painter_at(area);
        let critical: BTreeMap<&str, bool> = report.nodes.iter().map(|n| (n.id.as_str(), n.critical == Some(true))).collect();
        for l in &report.links {
            let (Some(a), Some(b)) = (at.get(l.predecessor.as_str()), at.get(l.successor.as_str())) else { continue };
            let from = Pos2::new(a.right(), a.center().y);
            let to = Pos2::new(b.left(), b.center().y);
            let red = critical.get(l.predecessor.as_str()).copied().unwrap_or(false) && critical.get(l.successor.as_str()).copied().unwrap_or(false);
            // The standard relationship line, shared with the Activity Network.
            crate::chart_boxes::paint_relationship(&painter, &[from, to], red, l.driving != Some(false), zoom);
        }
        let cells = crate::chart_boxes::place_template(&crate::chart_boxes::COMPAT_BOX_TEMPLATE);
        for n in &report.nodes {
            let rect = at[n.id.as_str()];
            let response = ui.interact(rect, ui.scope_id().with(("trace-box", &n.id)), egui::Sense::click());
            // The standard box look, shared with the Activity Network: the
            // traced activity is the selected one.
            crate::chart_boxes::paint_activity_box(&painter, rect, n.critical == Some(true), n.level == 0, false);
            // The standard box template, as the Activity Network writes it: the user's Dates format and Duration Format
            // (fmtsweep); a missing value stays blank as expected.
            use crate::chart_boxes::CompatBoxField as F;
            let hours = |h: Option<&str>| h.map(|h| crate::rate_display::hours_text(h, None)).unwrap_or_default();
            let date = |d: Option<&str>| d.map(crate::rate_display::date).unwrap_or_default();
            crate::chart_boxes::paint_template_text(&painter, rect, &cells, |field| crate::chart_boxes::default_box_text(field, match field {
                F::Id => n.id.clone(),
                F::TotalFloat => hours(n.total_float_hours.as_deref()),
                F::Name => n.name.clone(),
                F::OriginalDuration => hours(Some(n.original_duration_hours.as_str())),
                F::RemainingDuration => hours(n.remaining_duration_hours.as_deref()),
                F::Start => date(n.start.as_deref()),
                F::Finish => date(n.finish.as_deref()),
            }), zoom);
            let response = response.on_hover_ui(|ui| {
                ui.label(RichText::new(format!("{}  {}", n.id, n.name)).family(crate::theme::semibold_family()));
                ui.label(format!("{} · {}", n.activity_type, n.status.replace('_', " ")));
                if n.critical == Some(true) {
                    ui.colored_label(CRITICAL, tr("Critical"));
                }
                ui.label(tr("Click to trace from this activity"));
            });
            if response.clicked() && n.level != 0 {
                clicked = Some(n.id.clone());
            }
        }
    });
    clicked
}
