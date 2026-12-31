//! File > Progress by Phone...: the planner sends the site a link, the site
//! taps Started or Finished, and the answers open in the same window an Excel progress sheet does (progress_sheet_ui.rs), to be
//! looked over and accepted. The page behind the link is the server's (apps/server/src/progress_links.rs).
use crate::icons::IconId;
use crate::lang::{told, tr, trs};
use crate::{app::App, dialogs::Dialog, history_ui::{Answer, heard, when_text}, jobs::{job, spawn, wait}, kit::{self, Btn, Col}, layout::{SP_MD, SP_SM, SP_XS}, theme};
use eframe::egui;
use sam_commands::{lan::{ProgressLink, ProgressLinkChange as Change, ProgressLinks}, progress_sheet::{ActivityChoice, phone::Sent}};
use sam_lan_client::{Client, progress_links::address};

const COLS: [Col<'static>; 4] = [Col::new("Sent to", 170.), Col::new("Asked", 170.), Col::new("Activities", 80.), Col::new("Answer", 250.)];
/// How often the open project is asked whether an answer came, in seconds.
const LOOK_EVERY: f64 = 60.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Which { StartingBy, All, Chosen }

struct Draft { person: String, which: Which }

pub(crate) struct Window {
    origin: String,
    project: String,
    /// The day the first choice goes to, as the Excel sheet proposes it, and the activities chosen in Activities.
    by: String,
    chosen: Vec<String>,
    links: Option<Vec<ProgressLink>>,
    picked: i64,
    draft: Option<Draft>,
    reading: Option<Answer<ProgressLinks>>,
    opening: Option<Answer<Sent>>,
    said: Option<String>,
    error: Option<String>,
}

impl std::fmt::Debug for Window {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.debug_struct("ProgressLinks").field("project", &self.project).finish_non_exhaustive() }
}

#[derive(Default)]
pub(crate) struct Shown {
    pub(crate) close: bool,
    pub(crate) outcome: Option<Result<String, String>>,
    /// Answers to look over: the question's number and what came back.
    pub(crate) answers: Option<(i64, Sent)>,
    pub(crate) known: Option<Vec<ProgressLink>>,
}

/// Whether an answer waits for a planner.
fn waits(link: &ProgressLink) -> bool { link.answered.is_some() && !link.taken }

/// "No answer yet", "5 activities, today at 4:12 PM", "Looked over".
fn stands(link: &ProgressLink) -> String {
    match (&link.answered, link.taken, &link.token) {
        (Some(at), false, _) => trs(if link.answers == 1 { format!("1 activity, {}", when_text(at)) } else { format!("{} activities, {}", link.answers, when_text(at)) }),
        (Some(_), true, _) => tr("Looked over").to_owned(),
        (None, _, Some(_)) => tr("No answer yet").to_owned(),
        (None, _, None) => tr("Ended without an answer").to_owned(),
    }
}

impl Window {
    pub(crate) fn new(origin: String, project: String, by: String, chosen: Vec<String>, links: Option<Vec<ProgressLink>>) -> Self {
        let mut window = Self { origin, project, by, chosen, links: None, picked: 0, draft: None, reading: None, opening: None, said: None, error: None };
        if let Some(links) = links { window.take(links); }
        window
    }

    #[cfg(test)]
    pub(crate) fn write(&mut self) { self.draft = Some(Draft { person: String::new(), which: Which::StartingBy }); }

    #[cfg(test)]
    pub(crate) fn settled(&self) -> bool { !self.busy() }

    fn take(&mut self, links: Vec<ProgressLink>) {
        if !links.iter().any(|l| l.id == self.picked) { self.picked = links.iter().find(|l| waits(l)).or(links.first()).map_or(0, |l| l.id); }
        self.links = Some(links);
    }

    fn busy(&self) -> bool { self.reading.is_some() || self.opening.is_some() }

    fn started<T>(&mut self, work: Result<Answer<T>, impl std::fmt::Display>) -> Option<Answer<T>> {
        work.map_err(|error| self.error = Some(format!("Could not start the request: {error}"))).ok()
    }

    fn ask(&mut self, ctx: &egui::Context, change: Option<Change>) {
        let (origin, project) = (self.origin.clone(), self.project.clone());
        self.error = None;
        let work = spawn("sam-progress-links", ctx, job!(move {
            match (Client::from_env(&origin), change) {
                (Ok(client), None) => wait!(client.progress_links(&project)).map_err(|e| if matches!(e.status, Some(404 | 405)) { OLDER.to_owned() } else { e.plain().to_owned() }),
                (Ok(client), Some(change)) => wait!(client.change_progress_links(&project, &change)).map_err(|e| e.plain().to_owned()),
                (Err(error), _) => Err(error),
            }
        }));
        self.reading = self.started(work);
    }

    fn open(&mut self, ctx: &egui::Context, link: i64) {
        let (origin, project) = (self.origin.clone(), self.project.clone());
        self.error = None;
        let work = spawn("sam-progress-answers", ctx, job!(move {
            match Client::from_env(&origin) { Ok(client) => wait!(client.progress_link_answers(&project, link)).map_err(|e| e.plain().to_owned()), Err(error) => Err(error) }
        }));
        self.opening = self.started(work);
    }

    fn hear(&mut self, ctx: &egui::Context, shown: &mut Shown) {
        match heard(&mut self.reading) {
            Some(Ok(found)) => {
                shown.known = Some(found.links.clone());
                let made = found.made.and_then(|id| found.links.iter().find(|l| l.id == id)).cloned();
                self.take(found.links);
                self.said = found.message.clone();
                if let Some(link) = made {
                    (self.picked, self.draft) = (link.id, None);
                    // Whoever makes a link sends it next.
                    if let Some(token) = &link.token { ctx.copy_text(address(&self.origin, token)); self.said = Some(format!("The link for {} is copied. Paste it into a message to them.", link.person)); }
                }
            }
            Some(Err(error)) => self.error = Some(error),
            None => {}
        }
        match heard(&mut self.opening) {
            Some(Ok(sent)) => (shown.close, shown.answers) = (true, Some((self.picked, sent))),
            Some(Err(error)) => self.error = Some(error),
            None => {}
        }
    }

    pub(crate) fn show(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) -> Shown {
        let mut shown = Shown::default();
        self.hear(ctx, &mut shown);
        if shown.close { return shown; }
        if self.links.is_none() && !self.busy() && self.error.is_none() { self.ask(ctx, None); }
        if self.busy() { ctx.request_repaint_after(std::time::Duration::from_millis(100)); }
        if self.draft.is_some() { self.writing(ui, ctx); } else { self.list(ui, ctx, &mut shown); }
        crate::dialog_help::topic_text(ui, "dlg-progress-phone");
        shown
    }

    fn line(&self, ui: &mut egui::Ui) {
        let (text, colour) = match (&self.error, &self.said) {
            (Some(error), _) => (told(error.as_str()).into_owned(), theme::CRITICAL),
            (None, Some(said)) => (told(said.as_str()).into_owned(), theme::GREEN_TEXT),
            (None, None) => (" ".to_owned(), theme::INK),
        };
        ui.add(egui::Label::new(egui::RichText::new(text).color(colour)).wrap());
    }

    fn list(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, shown: &mut Shown) {
        theme::heading(ui, "Progress by Phone");
        let links = self.links.clone().unwrap_or_default();
        let one = links.iter().find(|l| l.id == self.picked).cloned();
        let busy = self.busy();
        let empty = if self.links.is_some() { "Nobody was asked yet. Choose New, send the link, and the answers come back here." } else if busy { "Reading the questions…" } else { "The questions could not be read." };
        enum Press { Review, New, Copy, Stop, Close }
        let mut twice = false;
        let (_, press) = kit::list_window(ui, "progress-links", &COLS, 8, None, links.is_empty().then_some(empty), |ui| {
            for link in &links {
                let ink = if waits(link) { theme::GAIN_TEXT } else if link.token.is_some() { theme::INK } else { theme::SECONDARY };
                let cells = [(link.person.clone(), theme::INK), (when_text(&link.asked), theme::INK), (link.activities.to_string(), theme::INK), (stands(link), ink)];
                let response = kit::list_row_tinted(ui, &COLS, link.id == self.picked, None, &cells.iter().map(|(t, c)| (t.as_str(), *c)).collect::<Vec<_>>());
                if response.clicked() { (self.picked, self.said, self.error) = (link.id, None, None); }
                twice |= response.double_clicked();
            }
        }, |col| {
            let mut press = None;
            let wait = "Wait for the server's answer.";
            let answered = one.as_ref().is_some_and(|l| l.answered.is_some());
            let main = one.as_ref().is_some_and(waits);
            let review = Btn::new("&Look Over...").icon(IconId::Ok).enabled(!busy && answered).why(if busy { wait } else { "There is no answer yet." }).hint("What the answers would change. Nothing changes before you accept it");
            if col.button(if main { review.default() } else { review }) { press = Some(Press::Review); }
            col.gap();
            let new = Btn::new("&New...").enabled(!busy).why(wait);
            if col.button(if main { new } else { new.default() }) { press = Some(Press::New); }
            let works = one.as_ref().is_some_and(|l| l.token.is_some());
            if col.button(Btn::new("&Copy Link").enabled(works).why("This link no longer works.")) { press = Some(Press::Copy); }
            if col.button(Btn::new("&Stop Link").enabled(!busy && works).why(if busy { wait } else { "This link no longer works." }).hint("Nobody can open it any more. What was answered stays")) { press = Some(Press::Stop); }
            col.gap();
            if col.button(Btn::new("Close")) { press = Some(Press::Close); }
            crate::dialog_help::column_help(col, "dlg-progress-phone");
            press
        });
        self.line(ui);
        match (press, one) {
            (Some(Press::Close), _) => shown.close = true,
            (Some(Press::New), _) => (self.draft, self.said, self.error) = (Some(Draft { person: String::new(), which: if self.chosen.len() > 1 { Which::Chosen } else { Which::StartingBy } }), None, None),
            (Some(Press::Review), Some(link)) => self.open(ctx, link.id),
            (None, Some(link)) if twice && !busy && link.answered.is_some() => self.open(ctx, link.id),
            (Some(Press::Copy), Some(ProgressLink { token: Some(token), person, .. })) => { ctx.copy_text(address(&self.origin, &token)); self.said = Some(format!("The link for {person} is copied. Paste it into a message to them.")); }
            (Some(Press::Stop), Some(link)) => self.ask(ctx, Some(Change::Stop { id: link.id })),
            _ => {}
        }
    }

    fn writing(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let Some(mut draft) = self.draft.take() else { return };
        let (busy, mut keep, mut make) = (self.busy(), true, false);
        theme::heading(ui, "Ask for Progress");
        crate::kit::beside(ui, |ui| {
            ui.spacing_mut().item_spacing.x = kit::COLUMN_GAP;
            ui.vertical(|ui| {
                // As wide as the list this page takes the place of, so the window and its buttons stay where they are.
                crate::kit::set_width(ui, kit::beside_commands(ui, COLS.iter().map(|c| c.width).sum::<f32>() + 11.));
                ui.spacing_mut().item_spacing.y = SP_SM;
                crate::kit::row(ui, |ui| {
                    let caption = ui.label(tr("Who is it for?"));
                    let field = ui.add_sized([crate::kit::within(ui, 260.), ui.spacing().interact_size.y], egui::TextEdit::singleline(&mut draft.person).char_limit(60).hint_text(tr("Marco, site superintendent"))).labelled_by(caption.id);
                    if draft.person.is_empty() && !ui.ctx().memory(|m| m.focused().is_some()) { field.request_focus(); }
                });
                kit::option_group(ui, "Activities", |ui| {
                    ui.radio_value(&mut draft.which, Which::StartingBy, trs(format!("Unfinished work starting by {}", crate::rate_display::date(&self.by))));
                    ui.radio_value(&mut draft.which, Which::All, tr("All unfinished work"));
                    ui.add_enabled_ui(!self.chosen.is_empty(), |ui| ui.radio_value(&mut draft.which, Which::Chosen, trs(format!("The activities chosen in Activities ({})", self.chosen.len()))));
                });
                ui.add(egui::Label::new(egui::RichText::new(tr("They open the link on their phone, without an app or an account, and tap Started or Finished. They see the names and dates of these activities and nothing else. The link works for 14 days, and nothing changes until you have looked it over.")).color(theme::SECONDARY)).wrap());
                self.line(ui);
            });
            kit::command_column(ui, |col| {
                make = col.button(Btn::new("&Make Link").icon(IconId::Send).default().enabled(!busy && !draft.person.trim().is_empty()).why(if busy { "Wait for the server's answer." } else { "Write who it is for." }));
                if col.button(Btn::new("Cancel")) { keep = false; }
                col.gap();
                crate::dialog_help::column_help(col, "dlg-progress-phone");
            });
        });
        if make {
            let activities = match draft.which {
                Which::StartingBy => ActivityChoice::StartingBy { date: self.by.clone() },
                Which::All => ActivityChoice::AllUnfinished,
                Which::Chosen => ActivityChoice::Given { ids: self.chosen.clone() },
            };
            self.ask(ctx, Some(Change::Ask { person: draft.person.trim().to_owned(), activities }));
        }
        if keep { self.draft = Some(draft); } else { self.error = None; }
    }
}

const OLDER: &str = "This server is older than your SAM. Progress by phone works once it is updated.";

/// What is known about the open project's questions, for the button in the menu bar.
#[derive(Default)]
pub(crate) struct Known {
    asked: Option<(String, String)>,
    at: f64,
    answer: Option<Answer<ProgressLinks>>,
    pub(crate) links: Vec<ProgressLink>,
}

impl App {
    /// The open project is on a server and this person may change it.
    pub(crate) fn can_ask_for_progress(&self) -> bool { self.can_share_project() && !self.visiting() && self.lan.can_edit() && !self.lan.group_active() && self.session.is_some() }

    pub(crate) fn open_progress_links(&mut self) {
        let (origin, project) = self.lan.target();
        let by = match self.session.as_ref().map(|s| sam_commands::progress_sheet::summary(s, None)) { Some(Ok(summary)) => summary.default_date, Some(Err(error)) => return self.report(Err(error)), None => return };
        let mut chosen: Vec<String> = self.selected_activities.iter().cloned().collect();
        chosen.sort();
        let known = (self.progress_links.asked.as_ref() == Some(&(origin.clone(), project.clone())) && !self.progress_links.links.is_empty()).then(|| self.progress_links.links.clone());
        let mut window = Window::new(origin, project, by, chosen, known);
        // What is shown at once may be a minute old.
        window.said = None;
        self.open_dialog(Dialog::ProgressLinks(Box::new(window)));
    }

    /// The answers of a question were accepted: they no longer wait.
    pub(crate) fn progress_answers_taken(&mut self, ctx: &egui::Context, link: i64) {
        let (origin, project) = self.lan.target();
        self.progress_links.answer = spawn("sam-progress-taken", ctx, job!(move {
            match Client::from_env(&origin) { Ok(client) => wait!(client.change_progress_links(&project, &Change::Taken { id: link })).map_err(|e| e.plain().to_owned()), Err(error) => Err(error) }
        })).ok();
    }

    /// "Progress (1)" beside History while an answer waits to be looked over; nothing otherwise.
    pub(crate) fn progress_links_button(&mut self, ui: &mut egui::Ui) {
        if !self.can_ask_for_progress() { return; }
        let (target, now, ctx) = (self.lan.target(), ui.input(|i| i.time), ui.ctx().clone());
        if self.progress_links.asked.as_ref() != Some(&target) { self.progress_links = Known::default(); }
        if self.progress_links.answer.is_none() && (self.progress_links.asked.is_none() || now - self.progress_links.at > LOOK_EVERY) {
            let (origin, project) = target.clone();
            self.progress_links.answer = spawn("sam-progress-look", &ctx, job!(move {
                match Client::from_env(&origin) { Ok(client) => wait!(client.progress_links(&project)).map_err(|e| e.plain().to_owned()), Err(error) => Err(error) }
            })).ok();
            (self.progress_links.asked, self.progress_links.at) = (Some(target), now);
        }
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(LOOK_EVERY));
        // A server from before this feature: no answer is no questions, and nobody is told.
        if let Some(Ok(found)) = heard(&mut self.progress_links.answer) { self.progress_links.links = found.links; }
        let waiting = self.progress_links.links.iter().filter(|l| waits(l)).count();
        if waiting == 0 { return; }
        let text = egui::RichText::new(trs(format!("Progress ({waiting})"))).color(theme::BLUE_DEEP).family(theme::semibold(theme::BODY).family);
        ui.spacing_mut().button_padding = egui::vec2(SP_MD, SP_XS);
        if ui.add(egui::Button::new(text).fill(theme::CANVAS).corner_radius(4)).on_hover_text(tr("Somebody on the site sent progress. Look it over")).clicked() { self.open_progress_links(); }
    }
}
