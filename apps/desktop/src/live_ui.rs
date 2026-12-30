//! Live projects in the app: who else has the open shared project open, where they are, and
//! their saved changes as they are made.
//!
//! A background job listens to the server (`Client::listen_live`) while a shared project is open. `poll` runs each frame: it
//! takes in what the job heard, reads the new version when somebody saved, puts it in place as soon as this person has
//! nothing of their own under way, and tells the others when this person's place changes. An older server has no live
//! connection; the app then works as it did before.
use crate::lang::{told, trs};
use crate::{app::{App, View}, guests::{self, Guest}, jobs::{job, spawn, wait}};
use eframe::egui::{self, Color32};
use sam_commands::lan::ProjectRead;
use sam_domain::{layouts::ActivityColumn, live::{Change, Event, Move, Person, Place, Talk}};
use sam_lan_client::{OpenedVisibleProject, RequestError};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// One for each of `sam_domain::live::COLOURS`, all dark enough for white letters.
const COLOURS: [Color32; sam_domain::live::COLOURS as usize] = [
    Color32::from_rgb(122, 69, 184), Color32::from_rgb(29, 122, 76), Color32::from_rgb(184, 98, 27), Color32::from_rgb(176, 48, 110),
    Color32::from_rgb(14, 116, 144), Color32::from_rgb(163, 59, 46), Color32::from_rgb(66, 82, 178), Color32::from_rgb(101, 113, 23),
];
/// A person's place goes out at most this often, and never before the last one arrived.
const SEND_EVERY: f64 = 0.15;
/// A connection without a word for this long is dead, whatever the network says.
const SILENCE: f64 = 50.;
/// Waits after a lost connection, in seconds; the last one repeats.
const TRY_AGAIN: [f64; 4] = [1., 5., 15., 30.];
/// Circles drawn in the menu bar before "+3" stands for the rest.
const CIRCLES: usize = 5;

enum Heard {
    Event(Event),
    /// The server's quiet line, about every fifteen seconds.
    Beat,
    Ended(Option<RequestError>),
}

#[derive(Default)]
pub(crate) struct Live {
    /// The server and project this is about; None while no shared project is open.
    project: Option<(String, String)>,
    lines: Option<Receiver<Heard>>,
    heard_at: f64,
    me: u64,
    people: Vec<Person>,
    /// The newest saved version the server told of, and who made it.
    newest: i64,
    /// What the server says this person may do and see here.
    access: String,
    news: Option<Change>,
    /// New comments and owners the server told of, for discussions_ui.rs.
    talk: Vec<Talk>,
    /// The connection was away for a while, and what people wrote meanwhile was not told.
    missed_talk: bool,
    reading: Option<Receiver<Result<OpenedVisibleProject, RequestError>>>,
    ready: Option<OpenedVisibleProject>,
    read_again_at: f64,
    /// The last calculated project finish this person saw. A change clears the dates until somebody schedules, and the finish
    /// is then compared with this one.
    finish: Option<String>,
    /// This person's own saves, for Undo and Redo (lan/live_edits.rs).
    pub(crate) edits: crate::lan::live_edits::Edits,
    /// This person's place as the others know it.
    told: Place,
    telling: Option<Receiver<()>>,
    told_at: f64,
    connect_at: f64,
    tries: usize,
    /// The server has no live connection, or not for this person.
    off: bool,
    following: Option<u64>,
    drawn: Vec<Guest>,
}

/// The colour of somebody who is only listed: always the same one for the same account.
pub(crate) fn colour_for(account: &str) -> Color32 { COLOURS[account.bytes().fold(0usize, |sum, b| sum.wrapping_mul(31).wrapping_add(usize::from(b))) % COLOURS.len()] }

fn colour(person: &Person) -> Color32 { COLOURS[usize::from(person.colour) % COLOURS.len()] }

/// The first letters of the first two words: "Dana Reid" is DR, "dana" D.
pub(crate) fn initials(name: &str) -> String {
    name.split(|c: char| !c.is_alphanumeric()).filter_map(|word| word.chars().next()).take(2).flat_map(char::to_uppercase).collect()
}

/// "Dana", "Dana and Luis", "Dana, Luis and 3 others".
fn names(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [one, two] => format!("{one} and {two}"),
        [one, two, three] => format!("{one}, {two} and {three}"),
        [one, two, rest @ ..] => format!("{one}, {two} and {} others", rest.len()),
    }
}

/// Who made a change, in words: a person, or the AI agent that saved it for them.
fn who(change: &Change) -> String {
    match (&change.name, &change.app) {
        (Some(name), Some(app)) => format!("{app}, for {name},"),
        (Some(name), None) => name.clone(),
        (None, _) => "The server".into(),
    }
}

fn page_of(view: View) -> &'static str {
    match view {
        View::Activities => "activities",
        View::Wbs => "wbs",
        View::Projects => "projects",
        View::Resources => "resources",
        View::Assignments => "assignments",
        View::Risks => "risks",
        View::Issues => "issues",
        View::Thresholds => "thresholds",
        View::Tracking => "tracking",
        View::Reports => "reports",
        View::WindowAnalysis => "window_analysis",
    }
}

/// The pages another person can be followed to: those that show the shared project itself.
fn view_of(page: &str) -> Option<(View, &'static str)> {
    Some(match page {
        "activities" => (View::Activities, "Activities"),
        "wbs" => (View::Wbs, "WBS"),
        "resources" => (View::Resources, "Resources"),
        "assignments" => (View::Assignments, "Resource Assignments"),
        "risks" => (View::Risks, "Risks"),
        "issues" => (View::Issues, "Project Issues"),
        _ => return None,
    })
}

fn column_id(column: ActivityColumn) -> Option<String> { serde_json::to_value(column).ok()?.as_str().map(str::to_owned) }
fn column_of(id: &str) -> Option<ActivityColumn> { serde_json::from_value(serde_json::Value::String(id.to_owned())).ok() }

impl Live {
    fn others(&self) -> impl Iterator<Item = &Person> { self.people.iter().filter(|person| person.id != self.me) }

    fn person(&self, id: u64) -> Option<&Person> { self.others().find(|person| person.id == id) }

    /// "Live with Dana and Luis", for the status bar; None while nobody else is here.
    pub(crate) fn status(&self) -> Option<String> {
        let mut others: Vec<&str> = self.others().map(|person| person.name.as_str()).collect();
        others.dedup();
        if others.is_empty() { return None; }
        let waiting = if self.ready.is_some() { " · Newer changes show when you finish yours" } else { "" };
        Some(format!("Live with {}{waiting}", names(&others)))
    }

    #[cfg(test)]
    pub(crate) fn guests(&self) -> &[Guest] { &self.drawn }

    /// The server has told of this project since it was opened, so it is one that knows live projects and sharing.
    pub(crate) fn known(&self) -> bool { self.me != 0 }
    /// The server is telling of this project now.
    pub(crate) fn connected(&self) -> bool { self.lines.is_some() && self.me != 0 }
    /// The server has told of a version after `mine`.
    pub(crate) fn newer_than(&self, mine: Option<i64>) -> bool { mine.is_some_and(|mine| self.newest > mine) }
    pub(crate) fn told_of(&mut self, revision: i64) { self.newest = self.newest.max(revision); }

    fn hear(&mut self, event: Event) -> Option<String> {
        match event {
            Event::Here { you, revision, people, access } => {
                self.access = access;
                if self.me != you { self.told = Place::default(); self.missed_talk = self.me != 0; }
                (self.me, self.people, self.tries) = (you, people, 0);
                self.newest = self.newest.max(revision);
            }
            Event::Moved { id, place } => {
                if let Some(person) = self.people.iter_mut().find(|person| person.id == id) { person.place = place; }
            }
            Event::Changed(change) => {
                self.newest = self.newest.max(change.revision);
                self.news = Some(change);
            }
            Event::Talked(talk) => self.talk.push(talk),
            Event::Ended { reason } => {
                self.off = true;
                self.people.clear();
                return Some(reason);
            }
        }
        None
    }
}

impl App {
    /// Runs every frame while the app is open.
    pub(crate) fn poll_live(&mut self, ctx: &egui::Context) {
        let Some((client, id, _)) = self.lan.discussion_target() else {
            if self.live.project.is_some() {
                self.live = Live::default();
                guests::publish(ctx, vec![]);
            }
            return;
        };
        let project = self.lan.target();
        if self.live.project.as_ref() != Some(&project) {
            self.live = Live { project: Some(project), ..Live::default() };
            guests::publish(ctx, vec![]);
        }
        let now = ctx.input(|i| i.time);
        self.hear_live(now);
        self.hear_talk(ctx);
        if self.live.lines.is_none() && !self.live.off {
            if now >= self.live.connect_at {
                let (tx, rx) = channel();
                let (client, id, context) = (client.clone(), id.clone(), ctx.clone());
                let work = job!(move {
                    let heard = |event: Option<Event>| match event {
                        Some(event) => { let taken = tx.send(Heard::Event(event)).is_ok(); context.request_repaint(); taken }
                        // Kept until the next frame; it also finds out here that nobody listens any more.
                        None => tx.send(Heard::Beat).is_ok(),
                    };
                    let ended = wait!(client.listen_live(&id, heard)).err();
                    let _ = tx.send(Heard::Ended(ended));
                });
                if spawn("sam-live", ctx, work).is_ok() { (self.live.lines, self.live.heard_at) = (Some(rx), now); } else { self.live.off = true; }
            } else {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(self.live.connect_at - now));
            }
        }
        self.read_live_version(ctx, now, &client, &id);
        self.tell_live_place(ctx, now, client, id);
        self.follow_live(ctx);
        let drawn = self.live_guests();
        if drawn != self.live.drawn {
            guests::publish(ctx, drawn.clone());
            self.live.drawn = drawn;
        }
    }

    fn hear_live(&mut self, now: f64) {
        while let Some(lines) = &self.live.lines {
            match lines.try_recv() {
                Ok(Heard::Beat) => self.live.heard_at = now,
                Ok(Heard::Event(event)) => {
                    self.live.heard_at = now;
                    if let Some(reason) = self.live.hear(event) { self.report(Err(reason)); }
                }
                Ok(Heard::Ended(error)) => {
                    self.live.lines = None;
                    match error.map(|error| error.status) {
                        // It ended by itself after a while: ask again at once, and leave everybody where they are meanwhile.
                        None => self.live.connect_at = now,
                        // An older server without live projects, or a person who may not listen. Everything else works as before.
                        Some(Some(401 | 403 | 404 | 405 | 422)) => self.live.off = true,
                        Some(_) => {
                            self.live.people.clear();
                            self.live.connect_at = now + TRY_AGAIN[self.live.tries.min(TRY_AGAIN.len() - 1)];
                            self.live.tries += 1;
                        }
                    }
                }
                Err(TryRecvError::Disconnected) => { self.live.lines = None; self.live.connect_at = now + TRY_AGAIN[0]; }
                Err(TryRecvError::Empty) => break,
            }
        }
        if self.live.lines.is_some() && now - self.live.heard_at > SILENCE {
            self.live.lines = None;
            self.live.connect_at = now;
        }
    }

    /// New comments show at once: in the Discussion tab, in the Unread Comments cells and as a line in the status bar.
    fn hear_talk(&mut self, ctx: &egui::Context) {
        let (talk, missed) = (std::mem::take(&mut self.live.talk), std::mem::take(&mut self.live.missed_talk));
        if missed { crate::discussions_ui::read_again(ctx, None); }
        for Talk { activity, name, you } in talk {
            crate::discussions_ui::read_again(ctx, Some(&activity));
            if let Some(name) = name.filter(|_| !you) { self.report(Ok(format!("{name} commented on {activity}."))); }
        }
    }

    /// Reads a newer version in the background and puts it in place when that interrupts nobody.
    fn read_live_version(&mut self, ctx: &egui::Context, now: f64, client: &sam_lan_client::Client, id: &str) {
        let Some(mine) = self.lan.live_revision() else { return };
        if let Some(answer) = self.live.reading.as_ref().map(|reading| reading.try_recv()) {
            match answer {
                Ok(Ok(opened)) => { self.live.reading = None; self.live.ready = Some(opened); }
                Ok(Err(_)) | Err(TryRecvError::Disconnected) => { self.live.reading = None; self.live.read_again_at = now + 5.; }
                Err(TryRecvError::Empty) => {}
            }
        }
        // Somebody gave this person another role, or showed or hid the costs: the same version reads differently now.
        let changed_role = self.lan.access_changed(&self.live.access);
        // This person's own save, or a refresh, may have brought a version at least as new meanwhile.
        if self.live.ready.as_ref().is_some_and(|opened| opened.read.revision() < mine || (opened.read.revision() == mine && !changed_role)) { self.live.ready = None; }
        if (self.live.newest > mine || changed_role) && self.live.ready.is_none() && self.live.reading.is_none() && !self.lan.busy() {
            if now < self.live.read_again_at {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(self.live.read_again_at - now));
            } else {
                let (client, id) = (client.clone(), id.to_owned());
                let base = (!changed_role).then(|| self.lan.steps_base()).flatten();
                self.live.reading = spawn("sam-live-version", ctx, job!(move {
                    // The changes alone where the server knows them; the whole project where not, or where they lead elsewhere.
                    if let Some(OpenedVisibleProject { read: ProjectRead::Full(project), role, baseline_match, access, .. }) = base
                        && let Some(steps) = wait!(client.steps_since(&id, project.revision))
                        && let Ok(project) = sam_commands::live_steps::apply(*project, steps)
                    {
                        return Ok(OpenedVisibleProject { read: ProjectRead::Full(Box::new(project)), role, baseline_match, access, large_text: None });
                    }
                    wait!(client.open_visible(&id))
                })).ok();
            }
        }
        if self.live.ready.is_some() && self.live_can_take() && let Some(opened) = self.live.ready.take() {
            let finish = |app: &Self| app.session.as_ref().and_then(|s| s.scheduled_finish()).map(str::to_owned);
            let before = finish(self).or_else(|| self.live.finish.take());
            let same = opened.read.revision() == mine;
            // A role that changed once more while this was read is looked at again a little later, not at every frame.
            if same { self.live.read_again_at = now + 1.; }
            let taken = self.accept_live_version(opened).map(|()| {
                if same { return "What you can do in this project has changed.".to_owned(); }
                let after = finish(self);
                self.live.finish = after.clone().or_else(|| before.clone());
                let who = self.live.news.take().as_ref().map_or_else(|| "Somebody".to_owned(), who);
                match (&before, &after) {
                    (Some(a), Some(b)) if a[..10.min(a.len())] != b[..10.min(b.len())] => format!(
                        "{who} changed the project. The finish moved from {} to {}.", crate::gantt::display_date(a, false), crate::gantt::display_date(b, false)),
                    _ => format!("{who} changed the project."),
                }
            });
            self.report(taken);
        }
    }

    /// Whether a newer version may take the place of this one now: nothing typed, open or on its way here.
    fn live_can_take(&self) -> bool {
        self.lan.idle() && self.lan.looking_at().is_none() && self.dialog.is_none() && self.pending.is_none() && !self.dirty() && !self.issue_draft_changed()
            && !self.notebook_draft.has_changes() && !self.step_draft.has_changes()
            // A saved cell whose change waits for this version must not wait for the next cell to be finished too.
            && (self.lan.waiting() || [crate::cell_edit::Table::Activities, crate::cell_edit::Table::Wbs].into_iter().all(|table| self.cells.get(table).editing.is_none()))
    }

    fn live_place(&self, ctx: &egui::Context) -> Place {
        let mut place = Place { page: page_of(self.view).into(), ..Place::default() };
        if self.view != View::Activities { return place; }
        let grid = self.cells.get(crate::cell_edit::Table::Activities);
        // While a cell is being edited the pointer may rest anywhere: the cell is where this person is.
        if grid.editing.is_none() && let Some((activity, day)) = guests::pointed(ctx) {
            (place.activity, place.day) = (Some(activity), Some(day.to_string()));
            return place;
        }
        let in_cell = grid.table == Some(crate::cell_edit::Table::Activities) && !grid.row.is_empty() && grid.row == self.selected;
        place.activity = Some(self.selected.clone()).filter(|id| !id.is_empty());
        if in_cell && let Some(crate::cell_edit::Column::Activity(column)) = grid.columns.get(grid.col) { place.column = column_id(*column); }
        place.typing = grid.editing.as_ref().filter(|e| in_cell && e.row == grid.row && e.value() != e.original)
.map(|e| e.value().chars().filter(|c| !c.is_control()).take(100).collect());
        place
    }

    fn tell_live_place(&mut self, ctx: &egui::Context, now: f64, client: sam_lan_client::Client, id: String) {
        if self.live.telling.as_ref().is_some_and(|telling| !matches!(telling.try_recv(), Err(TryRecvError::Empty))) { self.live.telling = None; }
        // Nobody to tell; whoever comes in is told where this person is when they next move.
        if self.live.me == 0 || self.live.lines.is_none() || self.live.others().next().is_none() { return; }
        let place = self.live_place(ctx);
        if place == self.live.told { return; }
        if self.live.telling.is_some() || now - self.live.told_at < SEND_EVERY {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(SEND_EVERY));
            return;
        }
        (self.live.told, self.live.told_at) = (place.clone(), now);
        let to = Move { id: self.live.me, place };
        // A move that does not arrive is not worth a word: the next one says where this person is then.
        self.live.telling = spawn("sam-live-place", ctx, job!(move { let _ = wait!(client.move_live(&id, &to)); })).ok();
    }

    /// Shows what the person being followed looks at, until this person does something themselves.
    fn follow_live(&mut self, ctx: &egui::Context) {
        let Some(id) = self.live.following else { return };
        let acted = ctx.input(|i| i.pointer.any_pressed() || i.events.iter().any(|e| matches!(e, egui::Event::Key { pressed: true, .. } | egui::Event::MouseWheel { .. })));
        let Some(place) = self.live.person(id).filter(|_| !acted).map(|person| person.place.clone()) else { self.live.following = None; return };
        if let Some((view, _)) = view_of(&place.page) { self.view = view; }
        if self.view == View::Activities && let Some(activity) = place.activity { self.find_scroll_to = Some(activity); }
    }

    fn live_guests(&self) -> Vec<Guest> {
        self.live.others().filter(|person| person.place.page == "activities").filter_map(|person| Some(Guest {
            name: person.name.clone(),
            colour: colour(person),
            activity: person.place.activity.clone()?,
            column: person.place.column.as_deref().and_then(column_of),
            day: person.place.day.as_deref().and_then(|day| day.parse().ok()),
            typing: person.place.typing.clone(),
        })).collect()
    }

    /// The right end of the menu bar: a circle for everybody else and for this person last, then Share (share_ui.rs).
    pub(crate) fn live_people(&mut self, ui: &mut egui::Ui) {
        if !self.can_share_project() { return; }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            self.share_button(ui);
            self.history_button(ui);
            self.exercises_button(ui);
            self.progress_links_button(ui);
            if self.live.others().next().is_none() { return; }
            ui.add_space(4.);
            if let Some(me) = self.live.people.iter().find(|person| person.id == self.live.me) { circle(ui, &initials(&me.name), colour(me), false, "You"); }
            let others: Vec<Person> = self.live.others().cloned().collect();
            if others.len() > CIRCLES {
                let rest: Vec<&str> = others[CIRCLES..].iter().map(|person| person.name.as_str()).collect();
                circle(ui, &format!("+{}", rest.len()), crate::theme::BLUE_DEEP, false, &rest.join("\n"));
            }
            for person in others.iter().take(CIRCLES).rev() {
                let followed = self.live.following == Some(person.id);
                let mut hint = person.name.clone();
                if let Some((_, page)) = view_of(&person.place.page) { hint.push_str(&format!(" · {page}")); }
                if let Some(activity) = &person.place.activity { hint.push_str(&format!(", {activity}")); }
                hint.push_str(if followed { "\nClick to stop following" } else { "\nClick to follow" });
                if circle(ui, &initials(&person.name), colour(person), followed, &hint).clicked() { self.live.following = (!followed).then_some(person.id); }
            }
        });
    }

    /// The frame around the window while this person follows somebody, in that person's colour.
    pub(crate) fn live_frame(&self, ctx: &egui::Context) {
        let Some(person) = self.live.following.and_then(|id| self.live.person(id)) else { return };
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("sam-live-frame")));
        let screen = ctx.content_rect();
        painter.rect_stroke(screen, 0., egui::Stroke::new(3., colour(person)), egui::StrokeKind::Inside);
        let galley = painter.layout_no_wrap(trs(format!("Following {}", person.name)), egui::FontId::proportional(crate::theme::BODY), Color32::WHITE);
        let tab = egui::Rect::from_center_size(egui::pos2(screen.center().x, screen.top() + 14.), galley.size() + egui::vec2(24., 10.));
        painter.rect_filled(tab, egui::CornerRadius::same(5), colour(person));
        painter.galley(tab.center() - galley.size() / 2., galley, Color32::WHITE);
    }
}

pub(crate) fn circle(ui: &mut egui::Ui, letters: &str, colour: Color32, ringed: bool, hint: &str) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(24., 24.), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Button, true, told(hint)));
    if ringed { ui.painter().circle_filled(rect.center(), 13., crate::theme::HIGH_SELECT); }
    ui.painter().circle_filled(rect.center(), 11.5, Color32::WHITE);
    ui.painter().circle_filled(rect.center(), 10., colour);
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, letters, egui::FontId::proportional(crate::theme::CHART), Color32::WHITE);
    response.on_hover_text(told(hint))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn people_and_changes_in_words() {
        assert_eq!([initials("Dana Reid"), initials("dana"), initials("luis.ortega"), initials("")], ["DR", "D", "LO", ""]);
        assert_eq!(names(&["Dana", "Luis"]), "Dana and Luis");
        assert_eq!(names(&["Dana", "Luis", "Mia", "Tom"]), "Dana, Luis and 2 others");
        let change = |name: Option<&str>, app: Option<&str>| who(&Change { revision: 2, account: None, name: name.map(Into::into), app: app.map(Into::into) });
        assert_eq!([change(Some("Dana"), None), change(Some("Dana"), Some("Claude")), change(None, None)], ["Dana", "Claude, for Dana,", "The server"]);
    }

    #[test]
    fn a_column_travels_by_its_layout_name() {
        assert_eq!(column_id(ActivityColumn::OriginalDurationHours).as_deref(), Some("original_duration_hours"));
        assert_eq!(column_of("original_duration_hours"), Some(ActivityColumn::OriginalDurationHours));
        assert_eq!(column_of("a_column_of_a_later_version"), None);
    }
}
