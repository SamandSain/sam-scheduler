//! Dragging a Gantt bar to propose a schedule change (INTERFACE-008, part 1 of 2).
//!
//! A drag never writes anything. Releasing the mouse turns the drag into one ordinary command
//! (`StartOnOrAfter` for a move, `UpsertActivityPrecise` with a new Original Duration for a
//! resize), which `App::apply` stages through Review Changes; nothing changes until the person
//! confirms there. The planning here is pure (`subject_of`, `days_for`, `plan`) so it can be
//! checked without a window.
use crate::gantt_bars::Shape;
use chrono::{Duration, NaiveDateTime};
use eframe::egui::{self, CursorIcon, Id, Pos2, Rect, Sense, Stroke, Vec2};
use sam_commands::Command;
use sam_domain::layouts::BarKind;
use sam_domain::schedule::{Calendar, Hours};

/// Width of the grab zone at a bar's right end that resizes it instead of moving it, in points.
pub const EDGE: f32 = 6.;
const FORMAT: &str = "%Y-%m-%d %H:%M";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Grab {
    #[default]
    /// Drag the whole bar: proposes a Start On or After constraint on the new start day.
    Move,
    /// Drag the right end: proposes a new Original Duration.
    ResizeFinish,
}

/// What a finished drag asks for: the activity, the grab and the whole days dragged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dropped {
    pub id: String,
    pub grab: Grab,
    pub days: i64,
}

/// What kind of activity a drag acts on (GANTT-3 widens the drag beyond unstarted tasks).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    /// An unstarted Task Dependent activity: move or resize.
    #[default]
    Task,
    /// A start milestone: moving proposes Start On or After.
    StartMilestone,
    /// A finish milestone: moving proposes Finish On or After.
    FinishMilestone,
    /// A started Task Dependent activity: only its right end moves, proposing a new Remaining Duration.
    Started { actual_start: String, remaining: Hours },
}

/// An activity's facts a drag needs, read from the working copy.
#[derive(Clone, Debug)]
pub struct Subject {
    pub kind: Kind,
    pub id: String,
    pub name: String,
    pub wbs: String,
    pub duration: Hours,
    /// The activity's calendar: its weekdays, hours and dated exceptions decide which days a drag counts.
    pub calendar: Calendar,
    pub start: String,
    pub finish: String,
}

/// The command a drag proposes, with the words the status line says while it waits for Review.
#[derive(Debug)]
pub struct Planned {
    pub command: Command,
    pub summary: String,
}

/// Which grab a press at `x` makes on a bar spanning `x0..x1` (same coordinate space).
pub fn grab_at(x0: f32, x1: f32, x: f32) -> Grab {
    // A short bar keeps most of its width for moving.
    let edge = EDGE.min((x1 - x0) / 3.);
    if x >= x1 - edge { Grab::ResizeFinish } else { Grab::Move }
}

/// Whole days for a horizontal drag of `dx` points at `px_per_day` points a day (rounded).
pub fn days_for(dx: f32, px_per_day: f32) -> i64 {
    if !(px_per_day > 0.) || !dx.is_finite() { 0 } else { (dx / px_per_day).round() as i64 }
}

/// Read an activity the Gantt may drag: an unstarted Task Dependent activity (move or resize), a start
/// or finish milestone that has not happened (move), or a started Task Dependent activity (resize its
/// remaining work). A completed, level-of-effort, resource-dependent or WBS Summary activity is refused in words.
pub fn subject_of(doc: &sam_domain::workspace::ProjectDocument, id: &str, start: &str, finish: &str) -> Result<Subject, String> {
    let a = doc.input.activities.iter().find(|a| a.id == id).ok_or("That activity is no longer in the project. Nothing was changed.")?;
    if a.status == "completed" || a.actual_finish.is_some() {
        return Err("A completed activity cannot be dragged: its actual dates are fixed. Nothing was changed.".into());
    }
    let started = a.status != "not_started" || a.actual_start.is_some();
    let kind = match a.activity_type.as_str() {
        "start_milestone" | "finish_milestone" if started => {
            return Err("A milestone that has happened cannot be dragged: its actual date is fixed. Nothing was changed.".into());
        }
        "start_milestone" => Kind::StartMilestone,
        "finish_milestone" => Kind::FinishMilestone,
        "task_dependent" if started => Kind::Started {
            actual_start: a.actual_start.clone().ok_or("The started activity has no actual start. Nothing was changed.")?,
            remaining: a.remaining_duration_hours.unwrap_or(a.duration_hours),
        },
        "task_dependent" => Kind::Task,
        _ => return Err("Only a Task Dependent activity or a milestone can be dragged on the Gantt. Nothing was changed.".into()),
    };
    let calendar = doc.input.calendar_by_id(&a.calendar).ok_or("The activity's calendar is unavailable. Nothing was changed.")?;
    Ok(Subject {
        kind,
        id: a.id.clone(),
        name: doc.activity_names.get(&a.id).cloned().unwrap_or_default(),
        wbs: a.wbs.clone(),
        duration: a.duration_hours,
        calendar: calendar.clone(),
        start: start.to_owned(),
        finish: finish.to_owned(),
    })
}

fn when(text: &str) -> Result<NaiveDateTime, String> {
    NaiveDateTime::parse_from_str(text, FORMAT).map_err(|_| "The activity has no calculated dates yet; run Schedule first. Nothing was changed.".to_string())
}

/// The working minutes on the activity's calendar from `from` to `to`, negative when `to` is earlier: holidays and other dated
/// exceptions count for nothing and a short day counts its own hours (a day used to count by its weekday alone, so a bar stretched
/// over a holiday came out a day too long).
fn working_minutes(subject: &Subject, from: NaiveDateTime, to: NaiveDateTime) -> Result<i64, String> {
    sam_engine::compat::working_minutes_between(&subject.calendar, &from.format(FORMAT).to_string(), &to.format(FORMAT).to_string())
.map_err(|e| format!("{e}. Nothing was changed."))
}

/// The first day with working time on or after `day`, in the drag's direction when the day itself has none (GANTT-3: a moved bar
/// lands on a working day, never on a weekend or a holiday). A calendar with none within two months keeps the day.
fn snap(subject: &Subject, day: NaiveDateTime, forward: bool) -> NaiveDateTime {
    let mut d = day;
    for _ in 0..62 {
        let midnight = d.date().and_time(chrono::NaiveTime::MIN);
        if working_minutes(subject, midnight, midnight + Duration::days(1)).is_ok_and(|minutes| minutes > 0) {
            return d;
        }
        d += Duration::days(if forward { 1 } else { -1 });
    }
    day
}

/// Turn a drag of `days` whole days into the command it proposes. Zero days proposes nothing.
pub fn plan(subject: &Subject, grab: Grab, days: i64) -> Result<Option<Planned>, String> {
    if days == 0 {
        return Ok(None);
    }
    let start = when(&subject.start)?;
    let finish = when(&subject.finish)?;
    match grab {
        Grab::Move if matches!(subject.kind, Kind::Started { .. }) => {
            Err("A started activity's start is its actual start; drag its right end to change the remaining work. Nothing was changed.".into())
        }
        Grab::Move => {
            let moved = start.checked_add_signed(Duration::days(days)).ok_or("That date is out of range. Nothing was changed.")?;
            let to = snap(subject, moved, days > 0);
            let date = to.format(FORMAT).to_string();
            sam_engine::validate_constraint_date(&date)?;
            if subject.kind == Kind::FinishMilestone {
                return Ok(Some(Planned {
                    summary: format!("{} moved to finish on or after {}", subject.id, crate::rate_display::date(&to.format("%Y-%m-%d").to_string())),
                    command: Command::FinishOnOrAfter { id: subject.id.clone(), date: Some(date) },
                }));
            }
            Ok(Some(Planned {
                summary: format!("{} moved to start on or after {}", subject.id, crate::rate_display::date(&to.format("%Y-%m-%d").to_string())),
                command: Command::StartOnOrAfter { id: subject.id.clone(), date: Some(date) },
            }))
        }
        Grab::ResizeFinish if matches!(subject.kind, Kind::StartMilestone | Kind::FinishMilestone) => {
            Err("A milestone has no duration to stretch; drag it to move it. Nothing was changed.".into())
        }
        Grab::ResizeFinish if matches!(subject.kind, Kind::Started { .. }) => {
            let Kind::Started { actual_start, remaining } = &subject.kind else { unreachable!() };
            let to = finish.checked_add_signed(Duration::days(days)).ok_or("That date is out of range. Nothing was changed.")?;
            let change = working_minutes(subject, finish, to)?;
            if change == 0 {
                return Err("The bar did not reach another working day, so the remaining work is unchanged. Nothing was changed.".into());
            }
            let minutes = i64::from(remaining.minutes()) + change;
            if minutes < 60 {
                return Err("Remaining work cannot be made shorter than one hour on the Gantt; record the finish with Update Progress instead. Nothing was changed.".into());
            }
            if minutes % 60 != 0 {
                return Err("The new remaining work is not a whole number of hours on this calendar; enter it in the activity's Status tab. Nothing was changed.".into());
            }
            let hours = u32::try_from(minutes / 60).map_err(|_| "That duration is out of range. Nothing was changed.".to_string())?;
            Ok(Some(Planned {
                summary: format!("{} Remaining Duration set to {}", subject.id, crate::rate_display::whole_hours(hours)),
                command: Command::ActivityProgress {
                    id: subject.id.clone(),
                    status: "in_progress".into(),
                    actual_start: Some(actual_start.clone()),
                    actual_finish: None,
                    remaining_duration_hours: sam_domain::schedule::Hours::from_whole(hours),
                },
            }))
        }
        Grab::ResizeFinish => {
            let to = finish.checked_add_signed(Duration::days(days)).ok_or("That date is out of range. Nothing was changed.")?;
            let change = working_minutes(subject, finish, to)?;
            let minutes = i64::from(subject.duration.minutes()) + change;
            if change == 0 {
                return Err("The bar did not reach another working day, so its duration is unchanged. Nothing was changed.".into());
            }
            if minutes < 60 {
                return Err("A task cannot be made shorter than one hour on the Gantt. Nothing was changed.".into());
            }
            let minutes = u32::try_from(minutes).map_err(|_| "That duration is out of range. Nothing was changed.".to_string())?;
            let duration_hours = Hours::from_minutes(minutes);
            Ok(Some(Planned {
                summary: format!("{} Original Duration set to {}", subject.id, crate::rate_display::duration(duration_hours)),
                command: Command::UpsertActivityPrecise {
                    previous_id: Some(subject.id.clone()),
                    id: subject.id.clone(),
                    name: subject.name.clone(),
                    wbs: subject.wbs.clone(),
                    duration_hours,
                    activity_type: None,
                },
            }))
        }
    }
}

// ---- pointer handling, called from gantt.rs for each activity row ----

#[derive(Clone, Copy, Default)]
struct Live {
    grab: Grab,
}
fn live_key() -> Id {
    Id::new("gantt-drag-live")
}
fn done_key() -> Id {
    Id::new("gantt-drag-done")
}

/// The bar a row's drags act on, in screen points, and whether it is a milestone marker: the remaining bar (the first
/// Planned or Critical one), or a small square round a milestone marker (GANTT-3). `rect` is the row.
pub fn target(rect: Rect, shapes: &[Shape]) -> Option<(Rect, bool)> {
    let bar = shapes
.iter()
.find(|s| matches!(s.kind, BarKind::Planned | BarKind::Critical) && !s.diamond)
.or_else(|| shapes.iter().find(|s| s.kind == BarKind::Milestone))?;
    let marker = bar.diamond;
    let cy = rect.center().y;
    let (x0, x1) = if marker { (bar.x0 - 5., bar.x0 + 5.) } else { (bar.x0, bar.x1) };
    Some((Rect::from_min_max(Pos2::new(rect.left() + x0, cy + bar.y0), Pos2::new(rect.left() + x1, cy + bar.y1)), marker))
}

/// Lets the person drag this row's remaining bar. `rect` is the row, `shapes` its bars (the first
/// Planned or Critical one is the grab target) and `px_per_day` the chart's scale. A press on the
/// bar starts a drag; while it runs a ghost shows where the bar would land; releasing records a
/// `Dropped` for `App::finish_gantt_drag`; Escape cancels. Draws nothing else and changes nothing. r29: the bar takes clicks
/// too and returns its response, so a click or right-click on a bar selects its row or opens the row's menu (the bar
/// sensed drags only, and a drag-only widget on top keeps clicks from the row under it); only the left button drags.
pub fn interact(ui: &mut egui::Ui, rect: Rect, id: &str, shapes: &[Shape], px_per_day: f32) -> Option<egui::Response> {
    // The remaining bar, or a milestone marker (GANTT-3), is the grab target; a marker has no width, so it gets a small
    // square to press on, moved only.
    let Some((grab_rect, marker)) = target(rect, shapes) else { return None };
    let response = ui.interact(grab_rect, ui.id().with(("gantt-bar", id)), Sense::click_and_drag());
    let ctx = ui.ctx().clone();
    if let Some(p) = response.hover_pos().or_else(|| response.interact_pointer_pos()) {
        let icon = if response.dragged() { CursorIcon::Grabbing } else if !marker && grab_at(grab_rect.left(), grab_rect.right(), p.x) == Grab::ResizeFinish { CursorIcon::ResizeHorizontal } else { CursorIcon::Grab };
        ctx.set_cursor_icon(icon);
    }
    if response.drag_started_by(egui::PointerButton::Primary) {
        // Where the press began: egui decides a drag only after the pointer has moved a few points.
        if let Some(p) = ctx.input(|i| i.pointer.press_origin()).or_else(|| response.interact_pointer_pos()) {
            let grab = if marker { Grab::Move } else { grab_at(grab_rect.left(), grab_rect.right(), p.x) };
            ctx.data_mut(|d| d.insert_temp(live_key(), Live { grab }));
        }
    }
    if response.dragged_by(egui::PointerButton::Primary) {
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            ctx.data_mut(|d| d.remove_temp::<Live>(live_key()));
            return Some(response);
        }
        let Some(live) = ctx.data(|d| d.get_temp::<Live>(live_key())) else { return Some(response) };
        // Measured from the press, so the few points before egui called it a drag count too.
        let dx = match (ctx.input(|i| i.pointer.press_origin()), response.interact_pointer_pos()) {
            (Some(origin), Some(at)) => at.x - origin.x,
            _ => response.drag_delta().x + ctx.data(|d| d.get_temp::<f32>(live_key().with("dx")).unwrap_or(0.)),
        };
        ctx.data_mut(|d| d.insert_temp(live_key().with("dx"), dx));
        let snapped = days_for(dx, px_per_day) as f32 * px_per_day;
        let ghost = match live.grab {
            Grab::Move => grab_rect.translate(Vec2::new(snapped, 0.)),
            Grab::ResizeFinish => Rect::from_min_max(grab_rect.min, Pos2::new((grab_rect.right() + snapped).max(grab_rect.left() + 3.), grab_rect.bottom())),
        };
        ui.painter().rect_stroke(ghost, 2., Stroke::new(1.5, crate::theme::INK), egui::StrokeKind::Outside);
    }
    if response.drag_stopped_by(egui::PointerButton::Primary) {
        let dx = ctx.data(|d| d.get_temp::<f32>(live_key().with("dx")).unwrap_or(0.));
        let live = ctx.data(|d| d.get_temp::<Live>(live_key()));
        ctx.data_mut(|d| {
            d.remove_temp::<f32>(live_key().with("dx"));
            d.remove_temp::<Live>(live_key());
        });
        if let Some(live) = live {
            let days = days_for(dx, px_per_day);
            if days != 0 {
                ctx.data_mut(|d| d.insert_temp(done_key(), (id.to_owned(), live.grab == Grab::ResizeFinish, days)));
                ctx.request_repaint();
            }
        }
    }
    Some(response)
}

/// The drop recorded by `interact`, taken once.
pub fn take_dropped(ctx: &egui::Context) -> Option<Dropped> {
    let (id, resize, days) = ctx.data_mut(|d| {
        let v = d.get_temp::<(String, bool, i64)>(done_key());
        d.remove_temp::<(String, bool, i64)>(done_key());
        v
    })?;
    Some(Dropped { id, grab: if resize { Grab::ResizeFinish } else { Grab::Move }, days })
}


#[cfg(test)]
mod tests {
    use super::*;

    /// Monday to Friday, 08:00 to 12:00 and 13:00 to 17:00, with one dated exception when given (its date and working hours).
    fn calendar(exception: Option<(&str, &str)>) -> Calendar {
        let doc = sam_commands::new_document("DRAG", "Drag", "2026-11-02 08:00").unwrap();
        let mut calendar = doc.input.calendar_by_id("STANDARD-5D").unwrap().clone();
        if let Some((date, intervals)) = exception {
            calendar.exceptions.push(format!(r#"{{"kind":"sam_dated_override_v1","date":"{date}","work_intervals":{intervals}}}"#).parse().unwrap());
        }
        calendar
    }

    fn subject() -> Subject {
        Subject {
            kind: Kind::Task,
            id: "A1000".into(),
            name: "Pour".into(),
            wbs: "ROOT".into(),
            duration: Hours::from_whole(16),
            calendar: calendar(None),
            start: "2026-11-02 08:00".into(), // Monday
            finish: "2026-11-03 17:00".into(), // Tuesday
        }
    }

    #[test]
    fn drag_distance_snaps_to_whole_days() {
        assert_eq!(days_for(30., 20.), 2); // 1.5 rounds away from zero
        assert_eq!(days_for(-29., 20.), -1);
        assert_eq!(days_for(9., 20.), 0);
        assert_eq!(days_for(10., 0.), 0);
        assert_eq!(days_for(f32::NAN, 20.), 0);
    }

    #[test]
    fn the_right_end_resizes_and_the_rest_moves() {
        assert_eq!(grab_at(100., 160., 130.), Grab::Move);
        assert_eq!(grab_at(100., 160., 158.), Grab::ResizeFinish);
        // A three point bar still has a body to move by.
        assert_eq!(grab_at(100., 103., 100.5), Grab::Move);
    }

    #[test]
    fn a_move_proposes_start_on_or_after_the_new_start_day() {
        let p = plan(&subject(), Grab::Move, 3).unwrap().unwrap();
        match p.command {
            Command::StartOnOrAfter { id, date } => {
                assert_eq!(id, "A1000");
                assert_eq!(date.as_deref(), Some("2026-11-05 08:00"));
            }
            other => panic!("unexpected {other:?}"),
        }
        assert!(plan(&subject(), Grab::Move, 0).unwrap().is_none());
    }

    #[test]
    fn a_resize_adds_working_days_only() {
        // Tuesday finish dragged 4 days lands on Saturday: Wednesday, Thursday, Friday are working.
        let p = plan(&subject(), Grab::ResizeFinish, 4).unwrap().unwrap();
        match p.command {
            Command::UpsertActivityPrecise { duration_hours, id, previous_id, .. } => {
                assert_eq!(duration_hours, Hours::from_whole(16 + 3 * 8));
                assert_eq!((id.as_str(), previous_id.as_deref()), ("A1000", Some("A1000")));
            }
            other => panic!("unexpected {other:?}"),
        }
        // Dragging back one day shortens by one working day.
        let p = plan(&subject(), Grab::ResizeFinish, -1).unwrap().unwrap();
        assert!(matches!(p.command, Command::UpsertActivityPrecise { duration_hours, .. } if duration_hours == Hours::from_whole(8)));
    }

    #[test]
    fn a_holiday_adds_nothing_and_a_short_day_adds_its_own_hours() {
        let hours = |s: &Subject, days: i64| match plan(s, Grab::ResizeFinish, days).unwrap().unwrap().command {
            Command::UpsertActivityPrecise { duration_hours, .. } => duration_hours,
            other => panic!("unexpected {other:?}"),
        };
        let mut s = subject();
        // Tuesday finish dragged to Friday: three more days, two over a holiday on Wednesday, two and a half with a morning only.
        assert_eq!(hours(&s, 3), Hours::from_whole(16 + 24));
        s.calendar = calendar(Some(("2026-11-04", "[]")));
        assert_eq!(hours(&s, 3), Hours::from_whole(16 + 16));
        assert!(plan(&s, Grab::ResizeFinish, 1).unwrap_err().contains("unchanged"), "the holiday itself is no working day");
        s.calendar = calendar(Some(("2026-11-04", r#"[["08:00","12:00"]]"#)));
        assert_eq!(hours(&s, 3), Hours::from_whole(16 + 20));
    }

    #[test]
    fn a_bar_moved_onto_a_holiday_lands_on_the_next_working_day_its_way() {
        let day = |s: &Subject, days: i64| match plan(s, Grab::Move, days).unwrap().unwrap().command {
            Command::StartOnOrAfter { date, .. } => date.unwrap(),
            other => panic!("unexpected {other:?}"),
        };
        let mut s = subject();
        s.calendar = calendar(Some(("2026-11-05", "[]")));
        assert_eq!(day(&s, 3), "2026-11-06 08:00"); // Thursday is the holiday
        s.start = "2026-11-06 08:00".into();
        assert_eq!(day(&s, -1), "2026-11-04 08:00");
    }

    #[test]
    fn a_resize_that_reaches_no_working_day_or_no_duration_is_refused() {
        let mut s = subject();
        s.finish = "2026-11-06 17:00".into(); // Friday: Saturday and Sunday are not working days
        assert!(plan(&s, Grab::ResizeFinish, 2).unwrap_err().contains("unchanged"));
        let err = plan(&subject(), Grab::ResizeFinish, -2).unwrap_err();
        assert!(err.contains("shorter than one hour"), "{err}");
    }

    #[test]
    fn missing_dates_ask_for_a_schedule() {
        let mut s = subject();
        s.start = String::new();
        assert!(plan(&s, Grab::Move, 1).unwrap_err().contains("Schedule"));
    }
}
