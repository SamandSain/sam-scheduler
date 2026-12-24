//! The other people in a live project, as the activity table and the Gantt draw them: a cell outlined
//! in the person's colour with their name on it, what they are typing in it, and their pointer on the chart.
//!
//! Like the table's other hand-overs (gantt.rs), these go through egui's memory, so the browser viewer, which has nobody to
//! show, needs nothing.
use crate::cell_edit::Column;
use chrono::{Duration, NaiveDate, NaiveDateTime};
use eframe::egui::{self, Color32, CornerRadius, FontId, Pos2, Rect, Stroke, StrokeKind, Vec2};
use sam_domain::layouts::ActivityColumn;
use std::sync::Arc;

/// One other person and where they are.
#[derive(Clone, Debug, PartialEq)]
pub struct Guest {
    pub name: String,
    pub colour: Color32,
    pub activity: String,
    /// The cell they are in; without one their row's first cell stands for it.
    pub column: Option<ActivityColumn>,
    /// The day their pointer is on in the chart.
    pub day: Option<NaiveDate>,
    pub typing: Option<String>,
}

type Guests = Arc<Vec<Guest>>;

fn guests_id() -> egui::Id { egui::Id::new("sam-live-guests") }
fn pointed_id() -> egui::Id { egui::Id::new("sam-live-pointed") }

/// The app hands these over when they change; the table draws them until it hands over others.
pub fn publish(ctx: &egui::Context, guests: Vec<Guest>) { ctx.data_mut(|d| d.insert_temp(guests_id(), Arc::new(guests))); }

pub(crate) fn here(ctx: &egui::Context) -> Option<Guests> { ctx.data(|d| d.get_temp::<Guests>(guests_id())).filter(|guests| !guests.is_empty()) }

/// The activity and day under this person's own pointer in the chart, as the last frame drew it.
pub fn pointed(ctx: &egui::Context) -> Option<(String, NaiveDate)> { ctx.data(|d| d.get_temp(pointed_id())) }

pub(crate) fn set_pointed(ctx: &egui::Context, at: Option<(String, NaiveDate)>) {
    ctx.data_mut(|d| match at {
        Some(at) => { d.insert_temp(pointed_id(), at); }
        None => d.remove::<(String, NaiveDate)>(pointed_id()),
    });
}

/// The day at `x` points into a chart that shows `days` days from `first` over `width` points; None outside it.
pub(crate) fn day_at(first: NaiveDateTime, days: f32, width: f32, x: f32) -> Option<NaiveDate> {
    if width <= 0. || !(0. ..=width).contains(&x) { return None; }
    Some((first + Duration::minutes((x / width * days * 1440.) as i64)).date())
}

const FLAG_HEIGHT: f32 = 16.;

/// A name on its colour, standing on `foot`, its lower left corner. In the first row there is no room above, and what hangs
/// down is painted over by the next row, so there it stands to the left of `foot`, in the row itself.
fn flag(painter: &egui::Painter, name: &str, colour: Color32, foot: Pos2, row: f32) {
    let text = crate::table::elide(painter, name, &FontId::proportional(crate::theme::SMALL), 120.);
    let galley = painter.layout_no_wrap(text, FontId::proportional(crate::theme::SMALL), Color32::WHITE);
    let size = Vec2::new(galley.size().x + 10., FLAG_HEIGHT);
    let beside = foot.y - FLAG_HEIGHT < painter.clip_rect().top();
    let at = if beside { Pos2::new(foot.x - size.x, foot.y + (row - FLAG_HEIGHT) / 2.) } else { Pos2::new(foot.x, foot.y - FLAG_HEIGHT) };
    let rect = Rect::from_min_size(at, size);
    painter.rect_filled(rect, CornerRadius::same(3), colour);
    painter.galley(Pos2::new(rect.left() + 5., rect.center().y - galley.size().y / 2.), galley, Color32::WHITE);
}

/// Draws the people who are in this row's cells. `cell` gives a column's place in the row.
pub(crate) fn in_row(painter: &egui::Painter, guests: &[Guest], row: &str, columns: &[Column], shown: usize, cell: impl Fn(usize) -> Rect) {
    for guest in guests.iter().filter(|guest| guest.activity == row && guest.day.is_none()) {
        let at = guest.column.and_then(|column| columns.iter().position(|c| *c == Column::Activity(column)));
        // A column this person does not show: the row still says somebody is there.
        let Some(col) = at.or(Some(0)).filter(|col| *col < shown) else { continue };
        let rect = cell(col);
        if let (Some(typing), true) = (&guest.typing, at.is_some()) {
            painter.rect_filled(rect.shrink(1.), 0., crate::theme::CANVAS);
            let text = crate::table::elide(painter, typing, &FontId::proportional(crate::theme::BODY), rect.width() - 10.);
            painter.text(rect.left_center() + Vec2::new(5., 0.), egui::Align2::LEFT_CENTER, text, FontId::proportional(crate::theme::BODY), crate::theme::INK);
        }
        painter.rect_stroke(rect.shrink(0.5), CornerRadius::same(2), Stroke::new(2., guest.colour), StrokeKind::Inside);
        flag(painter, &guest.name, guest.colour, rect.left_top(), rect.height());
    }
}

/// Draws a person's pointer on the chart with its tip at `tip`.
pub(crate) fn pointer(painter: &egui::Painter, guest: &Guest, tip: Pos2) {
    let at = |x: f32, y: f32| tip + Vec2::new(x, y);
    let edge = Stroke::new(1.5, Color32::WHITE);
    // Two convex halves, because egui fills only convex shapes; the white edge is one line around both.
    painter.add(egui::Shape::convex_polygon(vec![at(0., 0.), at(12., 9.5), at(6., 10.5)], guest.colour, Stroke::NONE));
    painter.add(egui::Shape::convex_polygon(vec![at(0., 0.), at(6., 10.5), at(3.2, 16.)], guest.colour, Stroke::NONE));
    painter.add(egui::Shape::closed_line(vec![at(0., 0.), at(12., 9.5), at(6., 10.5), at(3.2, 16.)], edge));
    flag(painter, &guest.name, guest.colour, at(11., 14. + FLAG_HEIGHT), 0.);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_on_the_chart_is_a_day() {
        let first = NaiveDate::from_ymd_opt(2027, 3, 1).unwrap().and_hms_opt(8, 0, 0).unwrap();
        let day = |x| day_at(first, 100., 1000., x).map(|d| d.to_string());
        assert_eq!(day(0.).as_deref(), Some("2027-03-01"));
        assert_eq!(day(15.).as_deref(), Some("2027-03-02"));
        assert_eq!(day(1000.).as_deref(), Some("2027-06-09"));
        assert_eq!((day(-1.), day(1001.)), (None, None));
    }
}
