//! History of a shared project (the History button beside the people in it, and Admin > Project Revision History): who changed
//! what and when, newest first, and bringing an earlier version back. Drawn on design\cloud-and-history.
//!
//! The server saves as people work, so versions that one person saved close together are one line (`lan::history_lines`). What a
//! line changed is asked for when it is in view, one line at a time, because the server compares two whole versions for it the
//! first time. Restore shows what would change before anything is saved, and saves the earlier version as a new one.
use crate::lang::{told, tr, trs};
use crate::{app::{Action, App, View}, dialogs::Dialog, jobs::{job, spawn, wait}, kit::{self, Btn, Col}, layout::{SP_MD, SP_SM, SP_XS}, rate_display, theme};
use eframe::egui::{self, Color32, Stroke};
use sam_commands::{lan::{HistoryLine, RevisionChanges, RevisionHistory, history_lines}, version_changes::{Row, VersionChanges}, version_restore::{Preview, Restored}};
use sam_lan_client::Client;
use std::collections::BTreeMap;
use std::sync::mpsc::{Receiver, TryRecvError};

const LIST_W: f32 = 264.;
/// The whole window where there is room for it; narrower on a small screen.
const WINDOW_W: f32 = 940.;
const LINE_H: f32 = 44.;
const DAY_H: f32 = 24.;
const BODY_H: f32 = 420.;
const OLDER: &str = "This server is older than your SAM. It lists the versions, and says what changed in them once it is updated.";
/// Lines read for one activity at a time.
const LOOK: usize = 30;
const STOPPED: &str = "The request stopped before the server answered. Try again.";

pub(crate) type Answer<T> = Receiver<Result<T, String>>;

/// The answer of a call once it is there. A call that ended without one says so.
pub(crate) fn heard<T>(slot: &mut Option<Answer<T>>) -> Option<Result<T, String>> {
    let answer = match slot.as_ref()?.try_recv() {
        Ok(answer) => answer,
        Err(TryRecvError::Empty) => return None,
        Err(TryRecvError::Disconnected) => Err(STOPPED.into()),
    };
    *slot = None;
    Some(answer)
}

pub(crate) struct History {
    origin: String,
    project: String,
    name: String,
    reading: Option<Answer<RevisionHistory>>,
    history: Option<RevisionHistory>,
    lines: Vec<HistoryLine>,
    /// The version that ends the picked line.
    picked: i64,
    /// Only this person's, or this app's, changes.
    only: Option<String>,
    /// What each line changed, by the version that ends it.
    changes: BTreeMap<i64, Result<Option<VersionChanges>, String>>,
    asking: Option<(i64, Option<Answer<RevisionChanges>>)>,
    asked_restore: Option<Answer<Preview>>,
    restore: Option<Preview>,
    saving: Option<Answer<Restored>>,
    /// How many lines the Changes tab reads before it asks.
    looked: usize,
    error: Option<String>,
}

impl std::fmt::Debug for History {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.debug_struct("History").field("project", &self.project).field("picked", &self.picked).finish_non_exhaustive() }
}

/// What the window asked for.
#[derive(Default)]
pub(crate) struct Shown {
    pub(crate) close: bool,
    pub(crate) outcome: Option<Result<String, String>>,
    pub(crate) action: Option<Action>,
    /// An activity to go to.
    pub(crate) go: Option<String>,
    /// A version to open and look at, and what to call it.
    pub(crate) look: Option<(i64, String)>,
}

/// Who a line is by, and for whom an app worked.
pub(crate) fn by(line: &HistoryLine) -> (String, Option<String>) {
    let person = line.last.name.clone().or_else(|| line.last.saved_by.clone()).unwrap_or_else(|| tr("The server").to_owned());
    match &line.last.via_app { Some(app) => (app.clone(), Some(person)), None => (person, None) }
}

use rate_display::here as local;

fn clock(at: chrono::NaiveDateTime) -> String {
    let day_and_night = rate_display::date_format().is_some_and(|dates| dates.clock_24_hour);
    at.format(if day_and_night { "%H:%M" } else { "%-I:%M %p" }).to_string()
}

fn day_name(day: chrono::NaiveDate, today: chrono::NaiveDate) -> String {
    match (today - day).num_days() { 0 => tr("Today").to_owned(), 1 => tr("Yesterday").to_owned(), _ => rate_display::day_text(day) }
}

/// A server's UTC time as people say it: "today at 2:31 PM".
pub(crate) fn when_text(utc: &str) -> String { local(utc).map_or_else(String::new, |at| said_at(at)) }

fn said_at(at: chrono::NaiveDateTime) -> String {
    let day = match (chrono::Local::now().date_naive() - at.date()).num_days() { 0 => tr("today").to_owned(), 1 => tr("yesterday").to_owned(), _ => rate_display::day_text(at.date()) };
    trs(format!("{day} at {}", clock(at)))
}

/// "2 changes", "Scheduled", in the list.
pub(crate) fn in_short(line: &HistoryLine, changes: Option<&Result<Option<VersionChanges>, String>>) -> String {
    if let Some(from) = line.last.restored_from { return trs(format!("Brought back version {from}")); }
    match changes {
        None => "…".to_owned(),
        Some(Err(_)) => tr("Could not be read").to_owned(),
        Some(Ok(None)) => tr("Brought the project in").to_owned(),
        Some(Ok(Some(found))) => match (found.total + found.parts.len(), found.scheduled) {
            (0, true) => tr("Scheduled").to_owned(),
            (0, false) => tr("No changes you can see").to_owned(),
            (1, false) => tr("1 change").to_owned(),
            (n, false) => trs(format!("{n} changes")),
            (1, true) => tr("1 change, and scheduled").to_owned(),
            (n, true) => trs(format!("{n} changes, and scheduled")),
        },
    }
}

/// A value as this person reads dates: a date alone, or at the end ("Start On or After 2027-01-05 08:00").
pub(crate) fn value(text: &str) -> String {
    let is_date = |t: &str| t.len() >= 10 && chrono::NaiveDate::parse_from_str(&t[..10], "%Y-%m-%d").is_ok();
    if text.is_ascii() {
        for length in [16, 10] {
            if let Some(at) = text.len().checked_sub(length) && is_date(&text[at..]) && (at == 0 || text.as_bytes()[at - 1] == b' ') {
                return format!("{}{}", told(text[..at].trim_end()), if at == 0 { rate_display::date(text) } else { format!(" {}", rate_display::date(&text[at..])) });
            }
        }
    }
    told(text).into_owned()
}

/// What the dates did, in one sentence; empty when they did nothing.
fn dates_said(found: &VersionChanges) -> String {
    let mut said = Vec::new();
    if let Some((was, is)) = &found.finish { said.push(trs(format!("The project finish moved from {} to {}.", rate_display::date(was), rate_display::date(is)))); }
    match found.moved {
        0 if found.scheduled && found.finish.is_none() => said.push(tr("Scheduled. No dates moved.").to_owned()),
        0 => {}
        1 => said.push(tr("1 activity has new dates.").to_owned()),
        n => said.push(trs(format!("{n} activities have new dates."))),
    }
    said.join(" ")
}

impl History {
    pub(crate) fn new(origin: String, project: String, name: String) -> Self {
        Self {
            origin, project, name, reading: None, history: None, lines: Vec::new(), picked: 0, only: None, changes: BTreeMap::new(), asking: None,
            asked_restore: None, restore: None, saving: None, looked: LOOK, error: None,
        }
    }

    /// The window as it is when the server has answered (history_headless.rs).
    #[cfg(test)]
    pub(crate) fn answered(name: &str, history: RevisionHistory, changes: impl IntoIterator<Item = (i64, Option<VersionChanges>)>) -> Self {
        let mut window = Self::new(String::new(), history.project_id.clone(), name.to_owned());
        window.lines = history_lines(&history);
        window.picked = window.lines[0].last.revision;
        window.history = Some(history);
        window.changes = changes.into_iter().map(|(revision, found)| (revision, Ok(found))).collect();
        window
    }

    #[cfg(test)]
    pub(crate) fn answer_restore(&mut self, preview: Preview) { self.restore = Some(preview); }

    /// The call under way, or why there is none.
    fn started<T>(&mut self, work: Result<Answer<T>, impl std::fmt::Display>) -> Option<Answer<T>> {
        work.map_err(|error| self.error = Some(format!("Could not start the request: {error}"))).ok()
    }

    fn read(&mut self, ctx: &egui::Context) {
        let (origin, project) = (self.origin.clone(), self.project.clone());
        let work = spawn("sam-history", ctx, job!(move {
            match Client::from_env(&origin) { Ok(client) => wait!(client.revision_history(&project)).map_err(|e| e.plain().to_owned()), Err(error) => Err(error) }
        }));
        self.reading = self.started(work);
    }

    fn read_changes(&mut self, ctx: &egui::Context, line: &HistoryLine) {
        let (origin, project, since, last) = (self.origin.clone(), self.project.clone(), line.since, line.last.revision);
        let work = spawn("sam-history-changes", ctx, job!(move {
            match Client::from_env(&origin) { Ok(client) => wait!(client.revision_changes(&project, since, last)).map_err(|e| if matches!(e.status, Some(404 | 405)) { OLDER.into() } else { e.plain().to_owned() }), Err(error) => Err(error) }
        }));
        match work {
            Ok(answer) => self.asking = Some((last, Some(answer))),
            Err(error) => { self.changes.insert(last, Err(format!("Could not start the request: {error}"))); }
        }
    }

    fn ask_restore(&mut self, ctx: &egui::Context) {
        let Some(head) = self.history.as_ref().map(|h| h.head_revision) else { return };
        let (origin, project, revision) = (self.origin.clone(), self.project.clone(), self.picked);
        self.error = None;
        let work = spawn("sam-restore-preview", ctx, job!(move {
            match Client::from_env(&origin) { Ok(client) => wait!(client.preview_restore(&project, revision, head)).map_err(|e| e.plain().to_owned()), Err(error) => Err(error) }
        }));
        self.asked_restore = self.started(work);
    }

    fn save_restore(&mut self, ctx: &egui::Context, preview: Preview) {
        let origin = self.origin.clone();
        self.error = None;
        let work = spawn("sam-restore", ctx, job!(move {
            match Client::from_env(&origin) { Ok(client) => wait!(client.commit_restore(&preview)).map_err(|e| e.plain().to_owned()), Err(error) => Err(error) }
        }));
        self.saving = self.started(work);
    }

    /// Takes in what the server answered. The result of a restore, when it is there.
    fn hear(&mut self) -> Option<Restored> {
        match heard(&mut self.reading) {
            Some(Ok(history)) => {
                self.lines = history_lines(&history);
                if !self.lines.iter().any(|line| line.last.revision == self.picked) { self.picked = self.lines.first().map_or(0, |line| line.last.revision); }
                self.history = Some(history);
            }
            Some(Err(error)) => self.error = Some(error),
            None => {}
        }
        if let Some((revision, answer)) = &mut self.asking && let Some(answer) = heard(answer) {
            self.changes.insert(*revision, answer.map(|found| found.changes));
            self.asking = None;
        }
        match heard(&mut self.asked_restore) { Some(Ok(preview)) => self.restore = Some(preview), Some(Err(error)) => self.error = Some(error), None => {} }
        match heard(&mut self.saving) {
            Some(Ok(done)) => return Some(done),
            // What was shown may no longer be true: it is asked for again.
            Some(Err(error)) => { self.error = Some(error); self.restore = None; self.changes.clear(); self.history = None; }
            None => {}
        }
        None
    }

    fn busy(&self) -> bool { self.reading.is_some() || self.asking.is_some() || self.asked_restore.is_some() || self.saving.is_some() }

    /// `unsaved`: the open project has changes here that are not on the server yet.
    pub(crate) fn show(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, unsaved: bool) -> Shown {
        let mut shown = Shown::default();
        if let Some(done) = self.hear() {
            shown.outcome = Some(Ok(format!("Version {} is back, saved as version {}. Schedule to get its dates.", done.restored_from, done.revision)));
            (shown.close, shown.action) = (true, Some(Action::Refresh));
            return shown;
        }
        if self.history.is_none() && self.reading.is_none() && self.error.is_none() { self.read(ctx); }
        if self.busy() { ctx.request_repaint_after(std::time::Duration::from_millis(100)); }
        theme::heading(ui, trs(format!("History: {}", self.name)));
        let wide = WINDOW_W.min(crate::dialogs::dialog_room(ui).x - 4.);
        self.tools(ui, ctx, wide, unsaved, &mut shown);
        match self.restore.clone() {
            Some(preview) => restoring(ui, &preview, self.when(preview.revision).as_deref(), wide),
            None => crate::kit::beside(ui, |ui| {
                ui.spacing_mut().item_spacing.x = kit::COLUMN_GAP;
                if let Some(id) = self.body(ui, ctx, wide) { shown.go = Some(id); }
            }).inner,
        }
        if let Some(error) = &self.error { ui.add(egui::Label::new(egui::RichText::new(told(error.as_str())).color(theme::CRITICAL)).wrap()); }
        crate::dialog_help::topic_text(ui, "dlg-history");
        shown
    }

    /// "today at 2:31 PM", for the version `revision`.
    fn when(&self, revision: i64) -> Option<String> {
        local(&self.lines.iter().find(|line| line.last.revision == revision)?.last.saved_at).map(said_at)
    }

    /// "Version 35, saved yesterday at 2:31 PM by Mia Chen."
    fn called(&self, revision: i64) -> String {
        let who = self.lines.iter().find(|line| line.last.revision == revision).map(|line| by(line).0);
        match (self.when(revision), who) {
            (Some(when), Some(who)) => trs(format!("Version {revision}, saved {when} by {who}.")),
            _ => trs(format!("Version {revision}.")),
        }
    }

    /// Above the list: whose changes, and at the right the window's commands.
    fn tools(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, wide: f32, unsaved: bool, shown: &mut Shown) {
        ui.allocate_ui_with_layout(egui::vec2(wide, kit::BUTTON_H + SP_XS), egui::Layout::right_to_left(egui::Align::Center), |ui| {
            crate::kit::set_width(ui, wide);
            ui.spacing_mut().item_spacing.x = SP_SM;
            if let Some(preview) = self.restore.clone() {
                let saving = self.saving.is_some();
                crate::dialog_help::column_button(ui, "dlg-history", egui::vec2(0., kit::BUTTON_H));
                if kit::button(ui, Btn::new("&Back").enabled(!saving).why("Saving…")).clicked() { self.restore = None; }
                if kit::button(ui, Btn::new("&Restore").default().enabled(!saving).why("Saving…")).clicked() { self.save_restore(ctx, preview); }
                return;
            }
            crate::dialog_help::column_button(ui, "dlg-history", egui::vec2(0., kit::BUTTON_H));
            if kit::button(ui, Btn::new("Close")).clicked() { shown.close = true; }
            let head = self.history.as_ref().map_or(0, |h| h.head_revision);
            let why = if !self.lines.is_empty() && self.picked == head { "This is the project as it is now." }
                else if unsaved { "Save your own changes first." }
                else { "Wait for the server's answer." };
            let ready = !self.lines.is_empty() && self.picked != head && !unsaved && self.asked_restore.is_none();
            if kit::button(ui, Btn::new("&Restore This Version...").enabled(ready).why(why).hint("Shows what would change first")).clicked() { self.ask_restore(ctx); }
            if kit::button(ui, Btn::new("&Open This Version").enabled(ready).why(why).hint("Opens it to look at, print or export. Nothing in it can be changed")).clicked() {
                shown.look = Some((self.picked, self.called(self.picked)));
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| self.filter(ui));
        });
    }

    fn filter(&mut self, ui: &mut egui::Ui) {
        let mut people: Vec<String> = Vec::new();
        for line in &self.lines { let (who, _) = by(line); if !people.contains(&who) { people.push(who); } }
        let caption = ui.label(tr("Show"));
        let now = self.only.clone().unwrap_or_else(|| tr("Everybody").to_owned());
        egui::ComboBox::from_id_salt("history-who").selected_text(now).show_ui(ui, |ui| {
            if ui.selectable_label(self.only.is_none(), tr("Everybody")).clicked() { self.only = None; }
            for who in people { if ui.selectable_label(self.only.as_deref() == Some(who.as_str()), &who).clicked() { self.only = Some(who); } }
        }).response.labelled_by(caption.id);
        if self.only.is_some() && !self.lines.iter().any(|line| line.last.revision == self.picked && self.shown(line))
            && let Some(first) = self.lines.iter().find(|line| self.shown(line)) { self.picked = first.last.revision; }
    }

    /// The changes of one activity, newest first, for the Changes tab of the Activity Details: line after line is asked for until
    /// `looked` of them are read.
    fn of_activity(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, activity: &str, head: Option<i64>) {
        self.hear();
        // Somebody saved since: the list is read again, and what is known of the older versions stays.
        let behind = self.history.as_ref().is_none_or(|history| head.is_some_and(|head| head > history.head_revision));
        if behind && self.reading.is_none() && self.error.is_none() { self.read(ctx); }
        let next = self.lines.iter().take(self.looked).find(|line| !self.changes.contains_key(&line.last.revision)).cloned();
        if self.asking.is_none() && let Some(line) = &next { self.read_changes(ctx, line); }
        if self.busy() { ctx.request_repaint_after(std::time::Duration::from_millis(100)); }
        let rows: Vec<(&HistoryLine, &Row)> = self.lines.iter().filter_map(|line| Some((line, self.changes.get(&line.last.revision)?.as_ref().ok()?.as_ref()?)))
.flat_map(|(line, found)| found.rows.iter().filter(|row| row.activity == activity).map(move |row| (line, row))).collect();
        let whole = ui.available_width().clamp(520., 1100.) - 14.;
        let part = |share: f32| (whole * share).floor();
        let cols = [Col::new("When", part(0.17)), Col::new("Who", part(0.21)), Col::new("What", part(0.18)), Col::new("Before", part(0.22)), Col::new("After", part(0.22))];
        let waiting = next.is_some() || self.reading.is_some();
        let empty = if waiting { "Reading what changed…" } else { "Nobody changed this activity in the versions read." };
        let height = (ui.available_height() - 34.).clamp(90., 420.);
        kit::list_panel(ui, "activity-changes", &cols, height, None, rows.is_empty().then_some(empty), |ui| {
            kit::rows_in_view(ui, rows.len(), |ui, n| {
                let (line, row) = rows[n];
                let (who, person) = by(line);
                let cells = [local(&line.last.saved_at).map(said_at).unwrap_or_default(), person.map_or_else(|| who.clone(), |person| trs(format!("{who}, for {person}"))), tr(&row.what).to_owned(), value(&row.before), value(&row.after)];
                let colours = [theme::INK, theme::INK, theme::INK, theme::LATE_TEXT, theme::GAIN_TEXT];
                let cells: Vec<(&str, Color32)> = cells.iter().map(String::as_str).zip(colours).collect();
                kit::list_row_tinted(ui, &cols, false, None, &cells);
            });
        });
        crate::kit::row(ui, |ui| {
            if let Some(error) = &self.error { ui.label(egui::RichText::new(told(error.as_str())).color(theme::CRITICAL)); return; }
            if waiting && !rows.is_empty() { ui.spinner(); ui.label(tr("Reading older versions…")); return; }
            if !waiting && self.lines.len() > self.looked && ui.add(kit::cmd("Look Further Back")).clicked() { self.looked += LOOK; }
        });
    }

    fn shown(&self, line: &HistoryLine) -> bool { self.only.as_ref().is_none_or(|only| by(line).0 == *only) }

    /// The list and, beside it, what the picked line changed. An activity to go to.
    fn body(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, wide: f32) -> Option<String> {
        let mut wanted = Vec::new();
        // The scroll bar has its own strip right of the lines, as in every list (kit::list_panel).
        let bar = { let scroll = &ui.spacing().scroll; scroll.bar_width + scroll.bar_inner_margin + scroll.bar_outer_margin };
        egui::Frame::new().stroke(Stroke::new(1., theme::BORDER)).fill(theme::CANVAS).show(ui, |ui| {
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                crate::kit::set_width(ui, LIST_W);
                ui.set_height(BODY_H);
                ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                if self.lines.is_empty() && self.error.is_none() { ui.add_space(SP_SM); crate::kit::row(ui, |ui| { ui.add_space(SP_SM); ui.label(tr("Reading the versions from the server...")); }); }
                let original = theme::solid_bars(ui);
                egui::ScrollArea::vertical().id_salt("history-lines").auto_shrink([false, false]).show(ui, |ui| {
                    ui.set_style(original);
                    crate::kit::set_width(ui, LIST_W - bar);
                    let (today, clip) = (chrono::Local::now().date_naive(), ui.clip_rect());
                    let mut day = None;
                    let mut pick = None;
                    for line in self.lines.iter().filter(|line| self.shown(line)) {
                        let at = local(&line.last.saved_at);
                        if let Some(date) = at.map(|at| at.date()) && day != Some(date) { day = Some(date); day_band(ui, &day_name(date, today)); }
                        let found = self.changes.get(&line.last.revision);
                        let (rect, clicked) = entry(ui, line, at.map(clock).unwrap_or_default().as_str(), &in_short(line, found), line.last.revision == self.picked);
                        if clicked { pick = Some(line.last.revision); }
                        if found.is_none() && rect.intersects(clip) { wanted.push(line.clone()); }
                    }
                    if self.history.as_ref().is_some_and(|h| h.more) {
                        ui.add_space(SP_SM);
                        crate::kit::row(ui, |ui| { ui.add_space(SP_SM); ui.add(egui::Label::new(egui::RichText::new(tr("Older versions are on the server and not listed here.")).size(theme::SMALL).color(theme::SECONDARY)).wrap()); });
                    }
                    if let Some(revision) = pick { self.picked = revision; self.error = None; }
                });
            });
        });
        // The picked line first, then those in view.
        if self.asking.is_none() && self.history.is_some() {
            let picked = self.lines.iter().find(|line| line.last.revision == self.picked && !self.changes.contains_key(&line.last.revision)).cloned();
            if let Some(line) = picked.or_else(|| wanted.into_iter().next()) { self.read_changes(ctx, &line); }
        }
        let line = self.lines.iter().find(|line| line.last.revision == self.picked)?.clone();
        let right = wide - LIST_W - kit::COLUMN_GAP;
        ui.vertical(|ui| {
            crate::kit::set_width(ui, right);
            ui.spacing_mut().item_spacing.y = SP_XS;
            let (who, person) = by(&line);
            let when = self.when(self.picked).unwrap_or_default();
            theme::strong(ui, match person { Some(person) => trs(format!("{who}, for {person}, {when}")), None => format!("{who}, {when}") });
            let version = match (line.versions, line.since) {
                (1, _) => trs(format!("Version {}", line.last.revision)),
                (n, since) => trs(format!("Versions {} to {}", since.map_or(line.last.revision - n as i64 + 1, |since| since + 1), line.last.revision)),
            };
            let quiet = |ui: &mut egui::Ui, text: String| { ui.add(egui::Label::new(egui::RichText::new(text).size(theme::SMALL).color(theme::SECONDARY)).wrap()); };
            match self.changes.get(&self.picked) {
                None => { quiet(ui, version); ui.label(tr("Reading what changed…")); None }
                Some(Err(error)) => { quiet(ui, version); ui.add(egui::Label::new(egui::RichText::new(told(error.as_str())).color(theme::CRITICAL)).wrap()); None }
                Some(Ok(None)) => { quiet(ui, version); ui.label(tr("The project was brought in with this version, so there is nothing before it.")); None }
                Some(Ok(Some(found))) => {
                    let dates = dates_said(found);
                    quiet(ui, if dates.is_empty() { version } else { format!("{version}. {dates}") });
                    changes_table(ui, "history", found, right, BODY_H - 44., found_empty(found))
                }
            }
        }).inner
    }
}

fn found_empty(found: &VersionChanges) -> &'static str {
    if !found.parts.is_empty() { "The changes are in the parts named below." }
    else if found.scheduled { "The dates were calculated again. Nobody changed anything by hand." }
    else { "Nothing changed that you can see here." }
}

/// The table's columns in `width`, the scroll bar's strip left out.
fn columns(width: f32) -> [Col<'static>; 4] {
    let rest = width - 14. - 126.;
    [Col::new("Where", (rest * 0.42).floor()), Col::new("What", 126.), Col::new("Before", (rest * 0.29).floor()), Col::new("After", (rest * 0.29).floor())]
}

/// The rows of what changed, and the parts that have none. Returns the activity that was clicked.
pub(crate) fn changes_table(ui: &mut egui::Ui, salt: &str, found: &VersionChanges, width: f32, height: f32, empty: &str) -> Option<String> {
    let cols = columns(width);
    let notes = usize::from(!found.parts.is_empty()) + usize::from(found.total > found.rows.len());
    let panel = kit::list_panel(ui, (salt, "changes"), &cols, height - 20. * notes as f32, None, found.rows.is_empty().then_some(empty), |ui| {
        let mut go = None;
        kit::rows_in_view(ui, found.rows.len(), |ui, n| if change_row(ui, &cols, &found.rows[n]) { go = Some(found.rows[n].activity.clone()); });
        go
    });
    if !found.parts.is_empty() {
        let names: Vec<_> = found.parts.iter().map(|part| tr(&part.name)).collect();
        ui.add(egui::Label::new(trs(format!("Also changed: {}", names.join(", ")))).truncate());
    }
    if found.total > found.rows.len() { ui.label(trs(format!("The first {} of {} changes are listed.", found.rows.len(), found.total))); }
    panel.inner
}

/// One change. True when its activity was clicked.
fn change_row(ui: &mut egui::Ui, cols: &[Col], row: &Row) -> bool {
    let place = if row.activity.is_empty() { tr("Project").to_owned() } else { format!("{} {}", row.activity, row.name) };
    let (before, after) = (value(&row.before), value(&row.after));
    let gone = row.what == "Deleted";
    let link = !row.activity.is_empty() && !gone;
    let cells = [(place.as_str(), if link { theme::BLUE } else { theme::INK }), (tr(&row.what), theme::INK), (before.as_str(), theme::LATE_TEXT), (after.as_str(), theme::GAIN_TEXT)];
    let response = kit::list_row_tinted(ui, cols, false, None, &cells);
    // The value it had is struck through, and an activity to go to is underlined, so neither is told by its colour alone.
    let line_at = |text: &str, left: f32, width: f32, y: f32, colour: Color32| {
        let wide = ui.painter().layout_no_wrap(text.to_owned(), theme::font(theme::BODY), colour).size().x.min(width - 2. * SP_SM);
        if wide > 0. { ui.painter().line_segment([egui::pos2(left + SP_SM, y), egui::pos2(left + SP_SM + wide, y)], Stroke::new(1., colour)); }
    };
    let (rect, middle) = (response.rect, response.rect.center().y);
    line_at(&before, rect.left() + cols[0].width + cols[1].width, cols[2].width, middle + 1., theme::LATE_TEXT);
    if link { line_at(&place, rect.left(), cols[0].width, middle + 8., theme::BLUE); }
    link && response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tr("Go to this activity")).clicked()
}

fn day_band(ui: &mut egui::Ui, text: &str) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.max_rect().width(), DAY_H), egui::Sense::hover());
    ui.painter().rect_filled(rect, 0., theme::HEAD);
    ui.painter().text(egui::pos2(rect.left() + SP_MD, rect.center().y), egui::Align2::LEFT_CENTER, text, theme::semibold(theme::SMALL), theme::INK);
}

/// One line of the list: a circle, the name over what they did and when, and an arrow. The whole line can be clicked.
fn entry(ui: &mut egui::Ui, line: &HistoryLine, at: &str, did: &str, picked: bool) -> (egui::Rect, bool) {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.max_rect().width(), LINE_H), egui::Sense::click());
    let (who, person) = by(line);
    let under = match &person { Some(person) => format!("{at} · {}: {did}", trs(format!("For {person}"))), None => format!("{at} · {did}") };
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    if picked { theme::paint_selected(&painter, rect); } else if response.hovered() { painter.rect_filled(rect, 0., theme::BLUE_TINT); }
    painter.line_segment([egui::pos2(rect.left(), rect.bottom() - 0.5), egui::pos2(rect.right(), rect.bottom() - 0.5)], Stroke::new(1., theme::GRID_LINE));
    let colour = if person.is_some() { theme::SLATE_TEXT } else { crate::live_ui::colour_for(line.last.saved_by.as_deref().unwrap_or_default()) };
    let centre = egui::pos2(rect.left() + 26., rect.center().y);
    painter.circle_filled(centre, 13., colour);
    painter.text(centre, egui::Align2::CENTER_CENTER, crate::live_ui::initials(&who), theme::semibold(theme::SMALL), Color32::WHITE);
    let (left, room) = (rect.left() + 48., rect.width() - 48. - 26.);
    // Both lines are held to the row's width, and to its whole height: half of it cut the foot of a "g".
    let words = egui::Rect::from_min_size(egui::pos2(left - SP_SM, rect.top()), egui::vec2(room + SP_SM, LINE_H));
    kit::paint_cell_text(&painter, words, left, rect.top() + 14., &who, theme::semibold(theme::BODY), theme::INK);
    let quiet = if picked { theme::INK } else { theme::SECONDARY };
    kit::paint_cell_text(&painter, words, left, rect.bottom() - 13., &under, theme::font(theme::SMALL), quiet);
    let (x, y) = (rect.right() - 14., rect.center().y);
    let arrow = Stroke::new(1.5, if picked { theme::BLUE_DEEP } else { theme::SECONDARY });
    painter.line_segment([egui::pos2(x - 4., y - 4.), egui::pos2(x, y)], arrow);
    painter.line_segment([egui::pos2(x, y), egui::pos2(x - 4., y + 4.)], arrow);
    let name = format!("{who}, {under}");
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, picked, name.clone()));
    (rect, response.clicked())
}

/// What bringing a version back does, before it is done.
fn restoring(ui: &mut egui::Ui, preview: &Preview, when: Option<&str>, wide: f32) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = SP_XS;
        crate::kit::set_width(ui, wide);
        theme::strong(ui, match when { Some(when) => trs(format!("Bring back version {}, {when}?", preview.revision)), None => trs(format!("Bring back version {}?", preview.revision)) });
        ui.add(egui::Label::new(tr("It is saved as a new version, so nothing is lost: the versions after it stay in the history, and you can go back to them the same way. Everybody in the project sees the change at once.")).wrap());
        if !preview.kept.is_empty() {
            let kept: Vec<_> = preview.kept.iter().map(|part| tr(part)).collect();
            ui.add(egui::Label::new(trs(format!("These stay as they are today: {}", kept.join(", ")))).wrap());
        }
        ui.add_space(SP_XS);
        ui.label(tr("What changes in the project:"));
        changes_table(ui, "restore", &preview.changes, wide, BODY_H - 96., "The changes are in the parts named below.");
    });
}

impl App {
    /// Who may see the history: everybody on the project, but not somebody who only opened its link.
    pub(crate) fn can_see_history(&self) -> bool { self.lan.active() && !self.visiting() }

    pub(crate) fn open_history_window(&mut self) {
        let (origin, project) = self.lan.target();
        let name = self.shared_project_name(&project);
        self.open_dialog(Dialog::ProjectHistory(Box::new(History::new(origin, project, name))));
    }

    /// The Changes tab of the Activity Details.
    pub(crate) fn changes_details(&mut self, ui: &mut egui::Ui, activity: &str) {
        let (origin, project) = self.lan.target();
        let mut read = self.activity_changes.take().filter(|read| read.origin == origin && read.project == project)
.unwrap_or_else(|| Box::new(History::new(origin, project, String::new())));
        let ctx = ui.ctx().clone();
        read.of_activity(ui, &ctx, activity, self.lan.live_revision());
        self.activity_changes = Some(read);
    }

    /// Selects an activity in the Activities view and brings it into sight.
    pub(crate) fn go_to_activity(&mut self, id: String) {
        if !self.select_activity(id.clone()) { return; }
        self.view = View::Activities;
        self.find_scroll_to = Some(id);
    }

    /// The History button, left of Share.
    pub(crate) fn history_button(&mut self, ui: &mut egui::Ui) {
        if !self.can_share_project() || !self.can_see_history() { return; }
        let text = egui::RichText::new(tr("History")).color(theme::BLUE_DEEP).family(theme::semibold(theme::BODY).family);
        ui.spacing_mut().button_padding = egui::vec2(SP_MD, SP_XS);
        if ui.add(egui::Button::new(text).fill(theme::CANVAS).corner_radius(4)).on_hover_text(tr("Who changed what in this project, and earlier versions")).clicked() { self.open_history_window(); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sam_commands::lan::RevisionEntry;

    fn line(name: Option<&str>, app: Option<&str>, restored_from: Option<i64>) -> HistoryLine {
        let last = RevisionEntry { revision: 7, saved_at: "2027-01-05 08:00".into(), saved_by: Some("dana".into()), via_app: app.map(Into::into), name: name.map(Into::into), restored_from };
        HistoryLine { since: Some(4), first_saved_at: "2027-01-05 07:55".into(), last, versions: 3 }
    }

    #[test]
    fn a_line_says_who_and_what_in_a_few_words() {
        assert_eq!(by(&line(Some("Dana Reid"), None, None)), ("Dana Reid".into(), None));
        assert_eq!(by(&line(None, Some("Claude"), None)), ("Claude".into(), Some("dana".into())));
        let found = |total: usize, scheduled: bool| Some(Ok(Some(VersionChanges { total, scheduled, ..Default::default() })));
        let said = |found: Option<Result<Option<VersionChanges>, String>>| in_short(&line(None, None, None), found.as_ref());
        assert_eq!([said(None), said(found(1, false)), said(found(3, false)), said(found(0, true)), said(found(2, true)), said(Some(Ok(None)))],
            ["…", "1 change", "3 changes", "Scheduled", "2 changes, and scheduled", "Brought the project in"].map(str::to_owned));
        assert_eq!(in_short(&line(None, None, Some(3)), None), "Brought back version 3");
    }

    #[test]
    fn dates_inside_a_value_are_shown_as_this_person_reads_them() {
        assert_eq!(value("Start On or After 2027-01-05 08:00"), format!("Start On or After {}", rate_display::date("2027-01-05 08:00")));
        assert_eq!(value("2027-01-05 08:00"), rate_display::date("2027-01-05 08:00"));
        assert_eq!([value("16 h"), value("Größe 2027"), value("")], ["16 h", "Größe 2027", ""]);
    }

    #[test]
    fn what_the_dates_did_is_one_sentence_each() {
        let found = VersionChanges { scheduled: true, moved: 31, finish: Some(("2027-06-21 17:00".into(), "2027-06-25 17:00".into())), ..Default::default() };
        let said = dates_said(&found);
        assert!(said.starts_with("The project finish moved from ") && said.ends_with(" 31 activities have new dates."), "{said}");
        assert_eq!(dates_said(&VersionChanges { scheduled: true, ..Default::default() }), "Scheduled. No dates moved.");
        assert_eq!(dates_said(&VersionChanges::default()), "");
    }
}
