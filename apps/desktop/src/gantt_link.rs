//! them", and a planner's day: "progress update, delay analysis, baseline schedule, schedule submission").
//!
//! - Hovering an activity's row shows a link handle just outside each end of its bar (outside, so moving and stretching
//!   the bar keep their grab zones). Dragging from a handle onto another bar proposes a relationship: from this bar's
//!   finish or start to the other bar's start or finish, whichever half of it the pointer is over (finish to start,
//!   start to start, finish to finish, start to finish), lag 0. Escape cancels.
//! - Double-clicking a relationship line opens Edit Relationship for it (the window the Relationships tab opens).
//! - Ctrl and the mouse wheel over the chart zoom the timescale (View > Zoom In / Zoom Out).
//!
//! Nothing is written here: a new link is one ordinary command through `App::apply`, so it waits in Review Changes like
//! every other edit, and a shared project reads the server's Preview.
use crate::app::App;
use eframe::egui::{self, CursorIcon, Id, Pos2, Rect, Sense, Stroke, Vec2};
use sam_commands::Command;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum End {
    #[default]
    Start,
    Finish,
}

/// The relationship a drag from `from` (the predecessor's end) to `to` (the successor's end) proposes.
pub fn relationship_type(from: End, to: End) -> &'static str {
    match (from, to) {
        (End::Finish, End::Start) => "FS",
        (End::Start, End::Start) => "SS",
        (End::Finish, End::Finish) => "FF",
        (End::Start, End::Finish) => "SF",
    }
}

fn words(kind: &str) -> &'static str {
    match kind {
        "SS" => "start to start",
        "FF" => "finish to finish",
        "SF" => "start to finish",
        _ => "finish to start",
    }
}

/// The handle's radius and how far outside the bar's end its centre sits, in points.
pub const HANDLE: f32 = 4.;
const GAP: f32 = 8.;
/// How near a double-click must be to a relationship line to open it, in points.
pub const LINE_REACH: f32 = 4.;

#[derive(Clone, Debug, Default)]
struct Live {
    from: String,
    end: End,
    at: Pos2,
}

fn live_key() -> Id {
    Id::new("gantt-link-live")
}
fn target_key() -> Id {
    Id::new("gantt-link-target")
}
fn done_key() -> Id {
    Id::new("gantt-link-done")
}
fn line_key() -> Id {
    Id::new("gantt-line-open")
}
/// Tests read where each bar was drawn, to aim the pointer as a planner does.
#[cfg(test)]
pub fn bars_key() -> Id {
    Id::new("gantt-link-bars")
}
fn zoom_key() -> Id {
    Id::new("gantt-wheel-zoom")
}

/// Whether a link drag is running (the rows show their drop targets).
pub fn dragging(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<Live>(live_key()).is_some())
}

/// One activity row's link handles and, while another bar's link is dragged, this bar as a drop target. `row` is the
/// row, `bar` its grab target (the remaining bar or milestone marker) in screen points. Called after the bar's own drag
/// handle, so the link handles are on top.
pub fn interact(ui: &mut egui::Ui, row: Rect, id: &str, bar: Rect) -> Option<egui::Response> {
    let ctx = ui.ctx().clone();
    #[cfg(test)]
    ctx.data_mut(|d| {
        let mut shown: std::collections::HashMap<String, Rect> = d.get_temp(bars_key()).unwrap_or_default();
        shown.insert(id.to_owned(), bar);
        d.insert_temp(bars_key(), shown);
    });
    let live = ctx.data(|d| d.get_temp::<Live>(live_key()));
    let pointer = ctx.input(|i| i.pointer.hover_pos());
    if let (Some(l), Some(p)) = (&live, pointer)
        && l.from != id
        && bar.expand2(Vec2::new(4., 3.)).contains(p)
    {
        let end = if p.x < bar.center().x { End::Start } else { End::Finish };
        // The frame number is read before the data lock is taken (reading it inside would wait on that lock).
        let pass = ctx.cumulative_pass_nr();
        ctx.data_mut(|d| d.insert_temp(target_key(), (id.to_owned(), end, pass)));
        ui.painter().rect_stroke(bar.expand(2.), 2., Stroke::new(1.5, crate::theme::BLUE), egui::StrokeKind::Outside);
        let x = if end == End::Start { bar.left() } else { bar.right() };
        ui.painter().circle_filled(Pos2::new(x, bar.center().y), HANDLE, crate::theme::BLUE);
    }
    let hovered = pointer.is_some_and(|p| row.contains(p));
    let mine = live.as_ref().is_some_and(|l| l.from == id);
    if !(hovered && live.is_none()) && !mine {
        return None;
    }
    let mut clicked: Option<egui::Response> = None;
    for end in [End::Start, End::Finish] {
        let c = Pos2::new(if end == End::Start { bar.left() - GAP } else { bar.right() + GAP }, bar.center().y);
        let hit = Rect::from_center_size(c, Vec2::splat(HANDLE * 2. + 4.));
        let tip = if end == End::Start { "Drag onto another bar to link from this activity's start" } else { "Drag onto another bar to link from this activity's finish" };
        let response = ui.interact(hit, ui.id().with(("gantt-link", id, end == End::Start)), Sense::click_and_drag()).on_hover_text(tip);
        // r29: a click or right-click on a handle is its row's (a drag-only handle kept the row's menu from opening).
        if response.clicked() || response.secondary_clicked() || response.double_clicked() {
            clicked = Some(match clicked.take() { Some(c) => c | response.clone(), None => response.clone() });
            // A left press that ended as a click puts down the link it started.
            clear(&ctx);
        }
        let lit = response.hovered() || response.dragged() || live.as_ref().is_some_and(|l| l.from == id && l.end == end);
        ui.painter().circle(c, HANDLE, if lit { crate::theme::BLUE } else { crate::theme::BLUE_TINT }, Stroke::new(1.2, crate::theme::BLUE));
        if response.hovered() || response.dragged() {
            ctx.set_cursor_icon(CursorIcon::Crosshair);
        }
        // The link starts on the left press itself, as it did when the handle sensed drags only: the handle is drawn only
        // while its row is hovered or its link is live, so waiting for egui to tell a click from a drag lost a drag that
        // left the row first.
        if response.is_pointer_button_down_on() && ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.data_mut(|d| {
                d.insert_temp(live_key(), Live { from: id.to_owned(), end, at: c });
                d.remove_temp::<(String, End, u64)>(target_key());
            });
        }
        if response.dragged_by(egui::PointerButton::Primary) {
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                clear(&ctx);
                return clicked;
            }
            if let Some(p) = pointer {
                let band = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, Id::new("gantt-link-band")));
                band.extend(egui::Shape::dashed_line(&[c, p], Stroke::new(1.5, crate::theme::BLUE), 5., 3.));
                band.circle_filled(p, 2.5, crate::theme::BLUE);
            }
        }
        if response.drag_stopped_by(egui::PointerButton::Primary) {
            // The bar the pointer was over on this frame or just before it (the release frame may run this row first,
            // and a frame can take two passes).
            let now = ctx.cumulative_pass_nr();
            let target = ctx.data(|d| d.get_temp::<(String, End, u64)>(target_key())).filter(|(to, _, at)| to != id && now.saturating_sub(*at) <= 3);
            clear(&ctx);
            if let Some((to, to_end, _)) = target {
                ctx.data_mut(|d| d.insert_temp(done_key(), (id.to_owned(), end, to, to_end)));
                ctx.request_repaint();
            }
        }
    }
    clicked
}

fn clear(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        d.remove_temp::<Live>(live_key());
        d.remove_temp::<(String, End, u64)>(target_key());
    });
}

/// Distance from `p` to the segment `a`-`b`.
pub fn distance_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let len = ab.length_sq();
    let t = if len > 0. { ((p - a).dot(ab) / len).clamp(0., 1.) } else { 0. };
    (a + ab * t).distance(p)
}

/// The relationship line nearest `p` within `LINE_REACH`, from the lines drawn this frame (each its points and ends).
pub fn line_at<'a>(p: Pos2, lines: &'a [(Vec<Pos2>, String, String)]) -> Option<&'a (Vec<Pos2>, String, String)> {
    lines
.iter()
.filter_map(|line| {
            let d = line.0.windows(2).map(|w| distance_to_segment(p, w[0], w[1])).fold(f32::INFINITY, f32::min);
            (d <= LINE_REACH).then_some((d, line))
        })
.min_by(|a, b| a.0.total_cmp(&b.0))
.map(|(_, line)| line)
}

/// Asks the app to open Edit Relationship for this line after the frame.
pub fn open_line(ctx: &egui::Context, predecessor: &str, successor: &str) {
    ctx.data_mut(|d| d.insert_temp(line_key(), (predecessor.to_owned(), successor.to_owned())));
    ctx.request_repaint();
}

/// Ctrl and the wheel over the chart: whole zoom steps, one per about a quarter of zoom gathered (a wheel notch is
/// smaller), so one turn of the wheel does not race through the timescale.
pub fn wheel_zoom(ctx: &egui::Context, over_chart: bool) {
    if !over_chart {
        return;
    }
    let factor = ctx.input(|i| i.zoom_delta());
    if (factor - 1.).abs() < f32::EPSILON || !factor.is_finite() || factor <= 0. {
        return;
    }
    let step = 1.25_f32.ln();
    let gathered = ctx.data(|d| d.get_temp::<f32>(zoom_key()).unwrap_or(0.)) + factor.ln();
    let steps = (gathered / step).trunc() as i32;
    ctx.data_mut(|d| {
        d.insert_temp(zoom_key(), gathered - steps as f32 * step);
        if steps != 0 {
            let before = d.get_temp::<i32>(zoom_key().with("steps")).unwrap_or(0);
            d.insert_temp(zoom_key().with("steps"), before + steps);
        }
    });
}

impl App {
    /// After the frame: a finished link drag becomes a staged change, a double-clicked line opens Edit Relationship, and
    /// gathered wheel zoom runs View > Zoom In / Zoom Out.
    pub(crate) fn finish_gantt_link(&mut self, ctx: &egui::Context) {
        if let Some((predecessor, successor)) = ctx.data_mut(|d| {
            let v = d.get_temp::<(String, String)>(line_key());
            d.remove_temp::<(String, String)>(line_key());
            v
        }) {
            self.open_relationship_dialog(&predecessor, &successor, true);
        }
        let steps = ctx.data_mut(|d| {
            let v = d.get_temp::<i32>(zoom_key().with("steps")).unwrap_or(0);
            d.remove_temp::<i32>(zoom_key().with("steps"));
            v
        });
        for _ in 0..steps.unsigned_abs().min(4) {
            self.run(if steps > 0 { crate::menus::Cmd::ZoomIn } else { crate::menus::Cmd::ZoomOut }, ctx);
        }
        let Some((from, from_end, to, to_end)) = ctx.data_mut(|d| {
            let v = d.get_temp::<(String, End, String, End)>(done_key());
            d.remove_temp::<(String, End, String, End)>(done_key());
            v
        }) else {
            return;
        };
        let kind = relationship_type(from_end, to_end);
        let command = Command::AddRelationship { predecessor: from.clone(), successor: to.clone(), relationship_type: kind.into(), lag_hours: 0 };
        match self.apply(command) {
            Ok(_) => self.report(Ok(format!("{from} linked to {to}, {}. Review the change before it is saved.", words(kind)))),
            Err(e) => self.report(Err(e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ends_dragged_name_the_relationship() {
        assert_eq!(relationship_type(End::Finish, End::Start), "FS");
        assert_eq!(relationship_type(End::Start, End::Start), "SS");
        assert_eq!(relationship_type(End::Finish, End::Finish), "FF");
        assert_eq!(relationship_type(End::Start, End::Finish), "SF");
    }

    #[test]
    fn a_double_click_finds_the_nearest_line_within_reach() {
        let lines = vec![
            (vec![Pos2::new(0., 0.), Pos2::new(10., 0.), Pos2::new(10., 20.)], "A".to_owned(), "B".to_owned()),
            (vec![Pos2::new(0., 30.), Pos2::new(40., 30.)], "C".to_owned(), "D".to_owned()),
        ];
        assert_eq!(line_at(Pos2::new(12., 10.), &lines).map(|l| l.1.as_str()), Some("A"));
        assert_eq!(line_at(Pos2::new(20., 28.), &lines).map(|l| l.1.as_str()), Some("C"));
        assert!(line_at(Pos2::new(25., 15.), &lines).is_none(), "too far from either line");
        assert!((distance_to_segment(Pos2::new(5., 3.), Pos2::new(0., 0.), Pos2::new(10., 0.)) - 3.).abs() < 1e-5);
    }
}
