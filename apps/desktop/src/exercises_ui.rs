//! Exercises for a class: what there is to do and handing it in for the
//! class, and for the teacher who handed in what and how it differs from the answer. Nothing of it shows on a server that has no
//! exercises and is no class. The server's side is apps/server/src/exercises.rs, the comparison sam_commands::exercises.
//!
//! What counts is the version that is saved on the server when somebody presses Hand In.
//!
//! The teacher says who works with whom: everybody alone, in groups with one schedule each, or the whole class in one. In a class of
//! Sam&Sain Cloud they also say who may send links, and whether the students make projects of their own. Who Did What shows, for one copy,
//! each person's changes in the order they were saved.
use crate::lang::{told, tr, trs};
use crate::{app::{Action, App}, dialogs::Dialog, history_ui::{Answer, heard, value, when_text}, jobs::{job, spawn, wait}, kit::{self, Btn, Col}, layout::{SP_MD, SP_SM, SP_XS}, rate_display, theme};
use crate::icons::IconId;
use eframe::egui::{self, Color32};
use sam_commands::{exercises::{Change, Changed, Exercise, Exercises, Groups, MOST_GROUPS, MOST_TOGETHER, Results, Student, Way, Work}, lan::CatalogProject, version_changes::Row};
use sam_lan_client::Client;

const LIST: [Col<'static>; 3] = [Col::new("Exercise", 270.), Col::new("Put up by", 130.), Col::new("Yours", 220.)];
const LIST_WITH: [Col<'static>; 4] = [Col::new("Exercise", 220.), Col::new("Put up by", 105.), Col::new("Together with", 145.), Col::new("Yours", 215.)];
const TAUGHT: [Col<'static>; 4] = [Col::new("Exercise", 270.), Col::new("Started", 80.), Col::new("Handed in", 100.), Col::new("Status", 150.)];
const CLASS: [Col<'static>; 4] = [Col::new("Student", 170.), Col::new("Handed in", 170.), Col::new("Finish", 100.), Col::new("Different", 260.)];
const CLASS_GROUPS: [Col<'static>; 5] = [Col::new("Student", 150.), Col::new("In Group", 70.), Col::new("Handed in", 150.), Col::new("Finish", 90.), Col::new("Different", 240.)];
const MEMBERS: [Col<'static>; 3] = [Col::new("Student", 230.), Col::new("In Group", 120.), Col::new("Can Send Links", 130.)];
const DID: [Col<'static>; 4] = [Col::new("Who", 160.), Col::new("When", 170.), Col::new("Saves", 60.), Col::new("Changes", 310.)];
const CHANGED: [Col<'static>; 4] = [Col::new("Where", 236.), Col::new("What", 134.), Col::new("Before", 165.), Col::new("After", 165.)];
const FOUND: [Col<'static>; 4] = [Col::new("Where", 236.), Col::new("What", 134.), Col::new("Answer", 165.), Col::new("Handed in", 165.)];
const NO_ANSWER: &str = "No answer";

/// The exercise being written.
#[derive(Clone, Debug, Default)]
struct Draft { id: Option<i64>, name: String, start: String, answer: Option<String> }

pub(crate) struct Window {
    origin: String,
    /// The project that is open, and whether it has changes that are not on the server yet.
    here: Option<(String, bool)>,
    exercises: Option<Exercises>,
    picked: i64,
    draft: Option<Draft>,
    /// The projects that can be chosen: ID and name.
    projects: Option<Vec<(String, String)>>,
    /// The exercise whose class is shown.
    class: Option<i64>,
    results: Option<Results>,
    student: String,
    removing: bool,
    reading: Option<Answer<Exercises>>,
    changing: Option<Answer<Changed>>,
    listing: Option<Answer<Vec<CatalogProject>>>,
    comparing: Option<Answer<Results>>,
    /// The exercise whose groups are made, and the groups.
    grouping: Option<i64>,
    groups: Option<Groups>,
    grouped: Option<Answer<Groups>>,
    /// How many people Mix puts into a group.
    size: u32,
    /// The copy whose work is shown: its project and what it is called.
    work_of: Option<(String, String)>,
    work: Option<Work>,
    working: Option<Answer<Work>>,
    /// Whose changes are shown, none for everybody's, and the line that is picked.
    whose: Option<String>,
    line: usize,
    /// Asked for when the window opens.
    first: Option<Change>,
    said: Option<String>,
    error: Option<String>,
}

impl std::fmt::Debug for Window {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.debug_struct("Exercises").field("picked", &self.picked).field("class", &self.class).finish_non_exhaustive() }
}

#[derive(Default)]
pub(crate) struct Shown {
    pub(crate) close: bool,
    pub(crate) outcome: Option<Result<String, String>>,
    pub(crate) action: Option<Action>,
    /// What there is now, for the buttons of the menu bar.
    pub(crate) known: Option<Exercises>,
}

/// "Not started", "Started", "Handed in today at 4:12 PM".
fn yours(exercise: &Exercise) -> String {
    match &exercise.yours {
        None => tr("Not started").to_owned(),
        Some(copy) => match &copy.handed_in { None => tr("Started").to_owned(), Some(at) => trs(format!("Handed in {}", when_text(at))) },
    }
}

/// "Ana, Chen" or "The whole class"; nothing for somebody who works alone.
fn with(exercise: &Exercise) -> String {
    match exercise.way { Way::Everybody => tr("The whole class").to_owned(), Way::Groups => exercise.with.join(", "), Way::Alone => String::new() }
}

/// Where a student is, in the teacher's list.
fn stands(student: &Student) -> String {
    match (&student.project, &student.handed_in) { (None, _) => tr("not started").to_owned(), (_, None) => tr("working on it").to_owned(), (_, Some(at)) => when_text(at) }
}

fn finish(student: &Student) -> String {
    match &student.found { None => String::new(), Some(found) => found.finish.as_deref().map_or_else(|| tr("Not scheduled").to_owned(), rate_display::date) }
}

/// How somebody's work differs, and whether it does.
fn different(student: &Student) -> (String, bool) {
    if student.handed_in.is_none() { return (String::new(), false); }
    match &student.found { None => ("…".into(), false), Some(found) => found.different.as_ref().map_or((String::new(), false), |d| (d.words(), !d.counts.is_empty())) }
}

impl Window {
    pub(crate) fn new(origin: String, here: Option<(String, bool)>, exercises: Option<Exercises>) -> Self {
        let mut window = Self {
            origin, here, exercises: None, picked: 0, draft: None, projects: None, class: None, results: None, student: String::new(), removing: false,
            reading: None, changing: None, listing: None, comparing: None, grouping: None, groups: None, grouped: None, size: 3, work_of: None, work: None, working: None, whose: None, line: 0,
            first: None, said: None, error: None,
        };
        if let Some(exercises) = exercises { window.take(exercises); }
        window
    }

    /// Opens and hands in the project that is open.
    pub(crate) fn handing_in(mut self, project: String) -> Self {
        self.first = Some(Change::HandIn { project });
        self
    }

    #[cfg(test)]
    pub(crate) fn answer(&mut self, results: Results) { (self.class, self.results) = (Some(results.exercise.id), Some(results)); }

    #[cfg(test)]
    pub(crate) fn answer_groups(&mut self, groups: Groups) { (self.grouping, self.groups) = (Some(groups.exercise), Some(groups)); }

    #[cfg(test)]
    pub(crate) fn answer_work(&mut self, called: &str, work: Work) { (self.work_of, self.work) = (Some((work.project.clone(), called.into())), Some(work)); }

    /// Every answer that was asked for is there.
    #[cfg(test)]
    pub(crate) fn settled(&self) -> bool { !self.busy() }

    #[cfg(test)]
    pub(crate) fn write(&mut self, projects: Vec<(String, String)>) { (self.draft, self.projects) = (Some(Draft::default()), Some(projects)); }

    fn take(&mut self, exercises: Exercises) {
        let here = self.here.as_ref().map(|(project, _)| project.as_str());
        if !exercises.exercises.iter().any(|e| e.id == self.picked) {
            // The one that is open, else the newest that is still to do.
            let of = |pick: &dyn Fn(&&Exercise) -> bool| exercises.exercises.iter().find(pick).map(|e| e.id);
            self.picked = of(&|e| here.is_some() && e.yours.as_ref().map(|y| y.project.as_str()) == here)
.or_else(|| of(&|e| e.open && e.yours.as_ref().is_none_or(|y| y.handed_in.is_none()))).or_else(|| of(&|_| true)).unwrap_or_default();
        }
        self.exercises = Some(exercises);
    }

    fn started<T>(&mut self, work: Result<Answer<T>, impl std::fmt::Display>) -> Option<Answer<T>> {
        work.map_err(|error| self.error = Some(format!("Could not start the request: {error}"))).ok()
    }

    fn read(&mut self, ctx: &egui::Context) {
        let origin = self.origin.clone();
        let work = spawn("sam-exercises", ctx, job!(move {
            match Client::from_env(&origin) { Ok(client) => wait!(client.exercises()).map_err(|e| e.plain().to_owned()), Err(error) => Err(error) }
        }));
        self.reading = self.started(work);
    }

    fn change(&mut self, ctx: &egui::Context, change: Change) {
        let origin = self.origin.clone();
        (self.said, self.error, self.removing) = (None, None, false);
        let work = spawn("sam-exercise-change", ctx, job!(move {
            match Client::from_env(&origin) { Ok(client) => wait!(client.change_exercises(&change)).map_err(|e| e.plain().to_owned()), Err(error) => Err(error) }
        }));
        self.changing = self.started(work);
    }

    fn compare(&mut self, ctx: &egui::Context, id: i64) {
        let origin = self.origin.clone();
        let work = spawn("sam-exercise-results", ctx, job!(move {
            match Client::from_env(&origin) { Ok(client) => wait!(client.exercise_results(id)).map_err(|e| e.plain().to_owned()), Err(error) => Err(error) }
        }));
        self.comparing = self.started(work);
    }

    fn read_groups(&mut self, ctx: &egui::Context, id: i64) {
        let origin = self.origin.clone();
        let work = spawn("sam-exercise-groups", ctx, job!(move {
            match Client::from_env(&origin) { Ok(client) => wait!(client.exercise_groups(id)).map_err(|e| e.plain().to_owned()), Err(error) => Err(error) }
        }));
        self.grouped = self.started(work);
    }

    fn read_work(&mut self, ctx: &egui::Context, id: i64, project: String) {
        let origin = self.origin.clone();
        let work = spawn("sam-exercise-work", ctx, job!(move {
            match Client::from_env(&origin) { Ok(client) => wait!(client.exercise_work(id, &project)).map_err(|e| e.plain().to_owned()), Err(error) => Err(error) }
        }));
        self.working = self.started(work);
    }

    fn list_projects(&mut self, ctx: &egui::Context) {
        let origin = self.origin.clone();
        let work = spawn("sam-exercise-projects", ctx, job!(move {
            match Client::from_env(&origin) { Ok(client) => wait!(client.project_catalog()).map(|catalog| catalog.projects).map_err(|e| e.plain().to_owned()), Err(error) => Err(error) }
        }));
        self.listing = self.started(work);
    }

    fn busy(&self) -> bool { self.reading.is_some() || self.changing.is_some() || self.listing.is_some() || self.comparing.is_some() || self.grouped.is_some() || self.working.is_some() }

    fn hear(&mut self, shown: &mut Shown) {
        match heard(&mut self.reading) {
            Some(Ok(exercises)) => { shown.known = Some(exercises.clone()); self.take(exercises); }
            Some(Err(error)) => self.error = Some(error),
            None => {}
        }
        match heard(&mut self.changing) {
            Some(Ok(done)) => {
                shown.known = Some(done.exercises.clone());
                self.take(done.exercises);
                self.draft = None;
                if done.groups.is_some() { self.groups = done.groups; }
                // Who may send links is said for the whole class, so the groups shown are read again.
                else if self.grouping.is_some() { self.groups = None; }
                if let Some(id) = done.project {
                    (shown.close, shown.action, shown.outcome) = (true, Some(Action::OpenShared { origin: self.origin.clone(), id }), Some(Ok(done.message)));
                } else {
                    shown.outcome = Some(Ok(done.message.lines().next().unwrap_or_default().to_owned()));
                    self.said = Some(done.message);
                }
            }
            Some(Err(error)) => self.error = Some(error),
            None => {}
        }
        match heard(&mut self.listing) {
            // What the class works on was shared with the teacher by each of them, and is nothing to start from.
            Some(Ok(projects)) => self.projects = Some(projects.into_iter().filter(|p| p.shared_by.is_none()).map(|p| (p.id, p.name)).collect()),
            Some(Err(error)) => self.error = Some(error),
            None => {}
        }
        match heard(&mut self.comparing) {
            Some(Ok(results)) => if self.class == Some(results.exercise.id) { self.results = Some(results); },
            Some(Err(error)) => self.error = Some(error),
            None => {}
        }
        match heard(&mut self.grouped) {
            Some(Ok(groups)) => if self.grouping == Some(groups.exercise) { self.groups = Some(groups); },
            Some(Err(error)) => self.error = Some(error),
            None => {}
        }
        match heard(&mut self.working) {
            Some(Ok(work)) => if self.work_of.as_ref().is_some_and(|(project, _)| *project == work.project) { self.work = Some(work); },
            Some(Err(error)) => self.error = Some(error),
            None => {}
        }
    }

    pub(crate) fn show(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) -> Shown {
        let mut shown = Shown::default();
        self.hear(&mut shown);
        if shown.close { return shown; }
        if let Some(first) = self.first.take() { self.change(ctx, first); }
        else if self.exercises.is_none() && !self.busy() && self.error.is_none() { self.read(ctx); }
        // The server compares for a few seconds at a time; the rest is asked for until all is there.
        if let Some(id) = self.grouping && self.groups.is_none() && !self.busy() && self.error.is_none() { self.read_groups(ctx, id); }
        if let (Some(id), Some((project, _))) = (self.class, self.work_of.clone()) && self.working.is_none() && self.error.is_none() && self.work.as_ref().is_none_or(|work| work.waiting > 0) { self.read_work(ctx, id, project); }
        if let Some(id) = self.class && self.work_of.is_none() && self.comparing.is_none() && self.error.is_none() && self.results.as_ref().is_none_or(|results| results.waiting > 0) { self.compare(ctx, id); }
        if self.busy() { ctx.request_repaint_after(std::time::Duration::from_millis(100)); }
        if self.draft.is_some() { self.writing(ui, ctx); }
        else if self.grouping.is_some() { self.groups_page(ui, ctx); }
        else if self.work_of.is_some() { self.work_page(ui); }
        else if self.class.is_some() { self.class_page(ui, ctx, &mut shown); }
        else { self.list(ui, ctx, &mut shown); }
        crate::dialog_help::topic_text(ui, if self.grouping.is_some() || self.work_of.is_some() { "class-groups" } else { "dlg-exercises" });
        shown
    }

    /// One line under the list, so the window keeps its size: what was just done, or what went wrong.
    fn line(&self, ui: &mut egui::Ui) {
        let (text, colour) = match (&self.error, &self.said) {
            (Some(error), _) => (told(error.as_str()).into_owned(), theme::CRITICAL),
            _ if self.changing.is_some() => (tr("Saving…").to_owned(), theme::SECONDARY),
            (None, Some(said)) => (told(said.as_str()).into_owned(), theme::GREEN_TEXT),
            (None, None) => (" ".to_owned(), theme::INK),
        };
        ui.add(egui::Label::new(egui::RichText::new(text).color(colour)).wrap());
    }

    fn list(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, shown: &mut Shown) {
        theme::heading(ui, "Exercises");
        let teacher = self.exercises.as_ref().is_some_and(|e| e.teacher);
        let rows = self.exercises.as_ref().map(|e| e.exercises.clone()).unwrap_or_default();
        let one = rows.iter().find(|e| e.id == self.picked).cloned();
        let busy = self.busy();
        let empty = if self.exercises.is_none() { if busy { "Reading the exercises…" } else { "The exercises could not be read." } }
            else if teacher { "Nothing for the class yet. Choose New to put up an exercise." } else { "Your teacher has not put up an exercise yet." };
        let together = rows.iter().any(|e| e.way != Way::Alone);
        let cols: &[Col] = if teacher { &TAUGHT } else if together { &LIST_WITH } else { &LIST };
        let mut twice = false;
        let (_, wanted) = kit::list_window(ui, "exercises", cols, 9, None, rows.is_empty().then_some(empty), |ui| {
            for exercise in &rows {
                let cells = match &exercise.teaching {
                    Some(taught) if teacher => vec![exercise.name.clone(), taught.started.to_string(), taught.handed_in.to_string(), if exercise.open { String::new() } else { tr("Handing in stopped").to_owned() }],
                    _ if together => vec![exercise.name.clone(), exercise.by.clone(), with(exercise), yours(exercise)],
                    _ => vec![exercise.name.clone(), exercise.by.clone(), yours(exercise)],
                };
                let response = kit::list_row(ui, cols, exercise.id == self.picked, None, &cells.iter().map(String::as_str).collect::<Vec<_>>());
                if response.clicked() { (self.picked, self.removing, self.said, self.error) = (exercise.id, false, None, None); }
                twice |= response.double_clicked();
            }
        }, |col| if teacher { teachers(col, one.as_ref(), busy) } else { students(col, one.as_ref(), self.here.as_ref(), busy) });
        let wanted = if twice && !busy { one.as_ref().map(|e| if teacher { Wanted::Results } else if e.yours.is_some() { Wanted::Open } else { Wanted::Start }) } else { wanted };
        if self.removing && let Some(one) = &one {
            crate::kit::row(ui, |ui| {
                ui.label(trs(format!("Remove {}? What the class handed in stays as their own projects.", one.name)));
                if ui.add(kit::cmd("Remove")).clicked() { self.change(ctx, Change::Remove { id: one.id }); }
                if ui.add(kit::cmd("Keep it")).clicked() { self.removing = false; }
            });
        } else { self.line(ui); }
        let Some(wanted) = wanted else { return };
        if matches!(wanted, Wanted::Close) { shown.close = true; return; }
        if matches!(wanted, Wanted::New) { self.draft = Some(Draft::default()); (self.said, self.error) = (None, None); return; }
        let Some(one) = one else { return };
        match wanted {
            Wanted::Start => self.change(ctx, Change::Start { id: one.id }),
            Wanted::Open => if let Some(copy) = one.yours { (shown.close, shown.action) = (true, Some(Action::OpenShared { origin: self.origin.clone(), id: copy.project })); },
            Wanted::HandIn => if let Some(copy) = one.yours { self.change(ctx, Change::HandIn { project: copy.project }); },
            Wanted::Groups => (self.grouping, self.groups, self.said, self.error) = (Some(one.id), None, None, None),
            Wanted::Results => (self.class, self.results, self.student, self.said, self.error) = (Some(one.id), None, String::new(), None, None),
            Wanted::Edit => {
                let taught = one.teaching.clone();
                self.draft = Some(Draft { id: Some(one.id), name: one.name, start: taught.as_ref().and_then(|t| t.start.clone()).unwrap_or_default(), answer: taught.and_then(|t| t.answer) });
                (self.said, self.error) = (None, None);
            }
            Wanted::Switch => self.change(ctx, Change::Open { id: one.id, open: !one.open }),
            Wanted::Remove => self.removing = true,
            Wanted::New | Wanted::Close => {}
        }
    }

    fn writing(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.projects.is_none() && self.listing.is_none() && self.error.is_none() { self.list_projects(ctx); }
        let busy = self.busy();
        let Some(mut draft) = self.draft.take() else { return };
        theme::heading(ui, if draft.id.is_some() { "Change Exercise" } else { "New Exercise" });
        let projects = self.projects.clone().unwrap_or_default();
        let named = |id: &str| projects.iter().find(|p| p.0 == id).map_or_else(|| id.to_owned(), |(id, name)| format!("{id} {name}"));
        let (mut keep, mut save) = (true, false);
        crate::kit::beside(ui, |ui| {
            ui.spacing_mut().item_spacing.x = kit::COLUMN_GAP;
            ui.vertical(|ui| {
                crate::kit::set_width(ui, 520.);
                crate::layout::form_grid("exercise").show(ui, |ui| {
                    let caption = ui.label(tr("Name"));
                    ui.add_sized([crate::kit::within(ui, 360.), ui.spacing().interact_size.y], egui::TextEdit::singleline(&mut draft.name).char_limit(120)).labelled_by(caption.id);
                    ui.end_row();
                    let caption = ui.label(tr("The class starts from"));
                    let shown = if draft.start.is_empty() { if projects.is_empty() && busy { tr("Reading your projects…").to_owned() } else { tr("Choose a project").to_owned() } } else { named(&draft.start) };
                    egui::ComboBox::from_id_salt("exercise-start").width(crate::kit::within(ui, 360.)).selected_text(shown).truncate().show_ui(ui, |ui| {
                        for (id, _) in &projects { if ui.selectable_label(draft.start == *id, named(id)).clicked() { draft.start.clone_from(id); } }
                    }).response.labelled_by(caption.id);
                    ui.end_row();
                    let caption = ui.label(tr("Your answer"));
                    egui::ComboBox::from_id_salt("exercise-answer").width(crate::kit::within(ui, 360.)).selected_text(draft.answer.as_deref().map_or_else(|| tr(NO_ANSWER).to_owned(), named)).truncate().show_ui(ui, |ui| {
                        if ui.selectable_label(draft.answer.is_none(), tr(NO_ANSWER)).clicked() { draft.answer = None; }
                        for (id, _) in projects.iter().filter(|p| p.0 != draft.start) { if ui.selectable_label(draft.answer.as_ref() == Some(id), named(id)).clicked() { draft.answer = Some(id.clone()); } }
                    }).response.labelled_by(caption.id);
                    ui.end_row();
                });
                ui.add_space(SP_SM);
                ui.add(egui::Label::new(egui::RichText::new(tr("Everybody gets a copy of the first project. The answer is a project you finished yourself; the class never sees it, and SAM compares what they hand in with it.")).color(theme::SECONDARY)).wrap());
                self.line(ui);
            });
            kit::command_column(ui, |col| {
                let why = if draft.name.trim().is_empty() { "Give the exercise a name." } else { "Choose the project the class starts from." };
                save = col.button(Btn::new("&Save").default().enabled(!busy && !draft.name.trim().is_empty() && !draft.start.is_empty()).why(if busy { "Wait for the server's answer." } else { why }));
                if col.button(Btn::new("Cancel")) { keep = false; }
                col.gap();
                crate::dialog_help::column_help(col, "dlg-exercises");
            });
        });
        if save { self.change(ctx, Change::Save { id: draft.id, name: draft.name.trim().to_owned(), start: draft.start.clone(), answer: draft.answer.clone() }); }
        if keep { self.draft = Some(draft); } else { (self.error, self.projects) = (None, None); }
    }

    fn class_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, shown: &mut Shown) {
        let name = self.exercises.iter().flat_map(|e| &e.exercises).find(|e| Some(e.id) == self.class).map(|e| e.name.clone()).or_else(|| self.results.as_ref().map(|r| r.exercise.name.clone())).unwrap_or_default();
        theme::heading(ui, &name);
        let results = self.results.clone();
        let students = results.as_ref().map(|r| r.students.clone()).unwrap_or_default();
        if !students.iter().any(|s| s.account == self.student) { self.student = students.iter().find(|s| s.handed_in.is_some()).or(students.first()).map_or_else(String::new, |s| s.account.clone()); }
        let one = students.iter().find(|s| s.account == self.student).cloned();
        let answer = results.as_ref().and_then(|r| r.answer_finish.clone());
        let compared = results.as_ref().is_some_and(|r| r.exercise.teaching.as_ref().is_some_and(|t| t.answer.is_some()));
        let empty = if results.is_none() { if self.error.is_some() { "What was handed in could not be read." } else { "Reading what was handed in…" } } else { "Nobody is in this class yet. Invite them on your company's Team page." };
        #[derive(PartialEq)]
        enum Press { Open, Work, Export, Refresh, Back }
        let mut press = None;
        let grouped = results.as_ref().is_some_and(|r| r.exercise.way == Way::Groups);
        let cols: &[Col] = if grouped { &CLASS_GROUPS } else { &CLASS };
        crate::kit::beside(ui, |ui| {
            ui.spacing_mut().item_spacing.x = kit::COLUMN_GAP;
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = SP_XS;
                kit::list_panel(ui, "exercise-class", cols, 236., None, students.is_empty().then_some(empty), |ui| {
                    kit::rows_in_view(ui, students.len(), |ui, n| {
                        let student = &students[n];
                        let (words, off) = different(student);
                        let ended = finish(student);
                        let late = answer.is_some() && student.found.as_ref().is_some_and(|found| found.finish != answer);
                        let quiet = if student.handed_in.is_some() { theme::INK } else { theme::SECONDARY };
                        let mut cells = vec![(student.name.clone(), theme::INK), (stands(student), quiet), (ended, if late { theme::LATE_TEXT } else { theme::INK }), (words, if off { theme::LATE_TEXT } else { theme::GAIN_TEXT })];
                        if grouped { cells.insert(1, (group_text(student.group), theme::INK)); }
                        let cells: Vec<(&str, Color32)> = cells.iter().map(|(text, colour)| (text.as_str(), *colour)).collect();
                        if kit::list_row_tinted(ui, cols, student.account == self.student, None, &cells).clicked() { self.student = student.account.clone(); }
                    });
                });
                ui.add_space(SP_SM);
                self.found(ui, one.as_ref(), compared, answer.as_deref());
                if self.error.is_some() { self.line(ui); }
            });
            kit::command_column(ui, |col| {
                let has = one.as_ref().is_some_and(|s| s.project.is_some());
                if col.button(Btn::new("&Open Copy").default().enabled(has).why("Pick somebody who has started.").hint("Opens what this person works on. You can look, comment, and work in it together")) { press = Some(Press::Open); }
                if col.button(Btn::new("&Who Did What").enabled(has).why("Pick somebody who has started.").hint("Each person's changes in this schedule, in the order they were saved")) { press = Some(Press::Work); }
                if col.button(Btn::new("&Export to Excel").enabled(!students.is_empty()).why("There is nothing to export yet.")) { press = Some(Press::Export); }
                col.gap();
                if col.button(Btn::new("&Refresh").enabled(self.comparing.is_none()).why("Reading what was handed in…")) { press = Some(Press::Refresh); }
                if col.button(Btn::new("&Back")) { press = Some(Press::Back); }
                crate::dialog_help::column_help(col, "dlg-exercises");
            });
        });
        match press {
            Some(Press::Open) => if let Some(id) = one.and_then(|s| s.project) { (shown.close, shown.action) = (true, Some(Action::OpenShared { origin: self.origin.clone(), id })); },
            Some(Press::Work) => if let Some(student) = one && let Some(project) = student.project.clone() {
                let called = match (grouped, student.group) { (_, Some(0)) => tr("The whole class").to_owned(), (true, Some(n)) => trs(format!("Group {n}")), _ => student.name.clone() };
                (self.work_of, self.work, self.whose, self.line, self.error) = (Some((project, called)), None, None, 0, None);
            },
            Some(Press::Export) => {
                let name = format!("{}.xlsx", crate::schedule_health_view::file_safe(&name));
                if let Some(path) = crate::file_picker::pick(crate::file_picker::Kind::Save, "Export to Excel", &name) {
                    match workbook(&students).and_then(|bytes| crate::files::write_new(&path, &bytes)) { Ok(()) => shown.outcome = Some(Ok(format!("Wrote {path}."))), Err(error) => self.error = Some(error) }
                }
            }
            Some(Press::Refresh) => { self.error = None; if let Some(id) = self.class { self.compare(ctx, id); } }
            Some(Press::Back) => { (self.class, self.results, self.error, self.said) = (None, None, None, None); self.read(ctx); }
            None => {}
        }
    }

    /// Who works with whom on one exercise, and in a class who may send links.
    fn groups_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let Some(id) = self.grouping else { return };
        let name = self.exercises.iter().flat_map(|e| &e.exercises).find(|e| e.id == id).map(|e| e.name.clone()).unwrap_or_default();
        theme::heading(ui, &name);
        let class = self.exercises.as_ref().and_then(|e| e.class.clone());
        let busy = self.busy();
        let groups = self.groups.clone();
        let (way, begun) = groups.as_ref().map_or((Way::Alone, false), |g| (g.way, g.begun));
        let members = groups.as_ref().map(|g| g.members.clone()).unwrap_or_default();
        let last = members.iter().filter_map(|m| m.group).max().unwrap_or(0);
        let mut change = None;
        crate::kit::row(ui, |ui| {
            ui.spacing_mut().item_spacing.x = SP_MD;
            theme::strong(ui, tr("Who works together?"));
            for one in Way::ALL {
                let ready = !busy && groups.is_some() && (!begun || one == way);
                let radio = ui.add_enabled(ready, egui::RadioButton::new(way == one, tr(one.label()))).on_disabled_hover_text(tr(if begun { "Somebody has started it, so this stays." } else { "Wait for the server's answer." }));
                if radio.clicked() && one != way { change = Some(Change::Way { id, way: one }); }
            }
        });
        ui.add_space(SP_SM);
        let empty = if groups.is_none() { if self.error.is_some() { "The class could not be read." } else { "Reading the class…" } } else { "Nobody is in this class yet. Invite them on your company's Team page." };
        let cols: &[Col] = if class.is_some() { &MEMBERS } else { &MEMBERS[..2] };
        let mut size = self.size;
        let mut pressed = None;
        let (_, back) = kit::list_window(ui, "exercise-groups", cols, 12, None, members.is_empty().then_some(empty), |ui| {
            kit::rows_in_view(ui, members.len(), |ui, n| {
                let member = &members[n];
                let row = kit::list_row(ui, cols, false, None, &[member.name.as_str()]);
                let cell = |from: f32, wide: f32| egui::Rect::from_min_size(row.rect.min + egui::vec2(from + SP_XS, 1.), egui::vec2(wide - 2. * SP_XS, kit::ROW_H - 2.));
                let shown = match (way, member.group) { (Way::Groups, Some(n)) => n.to_string(), (Way::Everybody, _) => tr("Everybody").to_owned(), _ => tr("Alone").to_owned() };
                // Children of their own, so that the row stays as high as every other.
                let child = |ui: &mut egui::Ui, at: egui::Rect| ui.new_child(egui::UiBuilder::new().id_salt(("exercise-member", &member.account, at.left() as i32)).max_rect(at).layout(egui::Layout::left_to_right(egui::Align::Center)));
                {
                    let ui = &mut child(ui, cell(MEMBERS[0].width, MEMBERS[1].width));
                    if way != Way::Groups { ui.label(egui::RichText::new(shown).color(theme::SECONDARY)); }
                    else {
                    (ui.spacing_mut().interact_size.y, ui.spacing_mut().button_padding.y) = (kit::ROW_H - 4., 0.);
                    ui.add_enabled_ui(!busy, |ui| {
                        egui::ComboBox::from_id_salt(("exercise-group", &member.account)).width(MEMBERS[1].width - 3. * SP_SM).selected_text(shown).show_ui(ui, |ui| {
                            for group in std::iter::once(None).chain((1..=(last + 1).min(MOST_GROUPS)).map(Some)) {
                                let caption = group.map_or_else(|| tr("Alone").to_owned(), |n| n.to_string());
                                if ui.selectable_label(member.group == group, caption).clicked() && member.group != group { change = Some(Change::Group { id, account: member.account.clone(), group }); }
                            }
                        }).response.accessible_name(trs(format!("Group of {}", member.name)));
                    });
                    }
                }
                if class.is_some() {
                    let ui = &mut child(ui, cell(MEMBERS[0].width + MEMBERS[1].width, MEMBERS[2].width));
                    (ui.spacing_mut().interact_size.y, ui.spacing_mut().button_padding.y) = (kit::ROW_H - 4., 0.);
                    let mut on = member.links;
                    if ui.add_enabled(!busy, egui::Checkbox::without_text(&mut on)).accessible_name(trs(format!("{} can send links", member.name))).changed() { change = Some(Change::Links { account: Some(member.account.clone()), on }); }
                }
            });
        }, |col| {
            let wait = "Wait for the server's answer.";
            let free = members.iter().any(|m| !m.started);
            let mixes = !busy && free && (!begun || way == Way::Groups);
            if col.button(Btn::new("&Mix").enabled(mixes).why(if busy { wait } else { "Everybody has started already." }).hint("Makes the groups by chance, from everybody who has not started")) { pressed = Some(Change::Mix { id, size }); }
            col.ui().horizontal(|ui| {
                let caption = ui.label(tr("People"));
                ui.add_enabled(mixes, egui::DragValue::new(&mut size).range(2..=MOST_TOGETHER)).labelled_by(caption.id);
            });
            if class.is_some() {
                col.gap();
                let all = !members.is_empty() && members.iter().all(|m| m.links);
                if col.button(Btn::new(if all { "Links for &None" } else { "Links for &All" }).enabled(!busy && !members.is_empty()).why(wait).hint("Who may share their work by link, by email or by phone. This is for every exercise")) { pressed = Some(Change::Links { account: None, on: !all }); }
            }
            col.gap();
            let back = col.button(Btn::new("&Back"));
            crate::dialog_help::column_help(col, "dlg-exercises");
            back
        });
        self.size = size;
        change = change.or(pressed);
        if let Some(class) = &class {
            let mut own = class.own_projects;
            if ui.add_enabled(!busy, egui::Checkbox::new(&mut own, tr("Students may make projects of their own, beside the exercises"))).changed() { change = Some(Change::OwnProjects { on: own }); }
        }
        self.line(ui);
        if let Some(change) = change { self.change(ctx, change); }
        if back { (self.grouping, self.groups, self.said, self.error) = (None, None, None, None); }
    }

    /// Who did what in one copy.
    fn work_page(&mut self, ui: &mut egui::Ui) {
        let called = self.work_of.as_ref().map(|(_, called)| called.clone()).unwrap_or_default();
        theme::heading(ui, &called);
        let work = self.work.clone().unwrap_or_default();
        let mut people: Vec<(String, String)> = Vec::new();
        for did in &work.did { if !people.iter().any(|p| p.0 == did.account) { people.push((did.account.clone(), did.name.clone())); } }
        people.sort_by_key(|p| p.1.to_lowercase());
        crate::kit::row(ui, |ui| {
            let caption = ui.label(tr("Changes by"));
            let name = |account: &Option<String>| account.as_ref().and_then(|a| people.iter().find(|p| p.0 == *a)).map_or_else(|| tr("Everybody").to_owned(), |p| p.1.clone());
            egui::ComboBox::from_id_salt("exercise-work-whose").width(crate::kit::within(ui, 220.)).selected_text(name(&self.whose)).show_ui(ui, |ui| {
                for one in std::iter::once(None).chain(people.iter().map(|p| Some(p.0.clone()))) {
                    if ui.selectable_label(self.whose == one, name(&one)).clicked() { (self.whose, self.line) = (one, 0); }
                }
            }).response.labelled_by(caption.id);
        });
        ui.add_space(SP_XS);
        let shown: Vec<_> = work.did.iter().filter(|did| self.whose.as_ref().is_none_or(|who| did.account == *who)).collect();
        let empty = if self.work.is_none() { if self.error.is_some() { "The changes could not be read." } else { "Reading who did what…" } } else { "Nothing is changed yet." };
        let (mut back, mut refresh) = (false, false);
        crate::kit::beside(ui, |ui| {
            ui.spacing_mut().item_spacing.x = kit::COLUMN_GAP;
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = SP_XS;
                kit::list_panel(ui, "exercise-did", &DID, 236., None, shown.is_empty().then_some(empty), |ui| {
                    kit::rows_in_view(ui, shown.len(), |ui, n| {
                        let did = shown[n];
                        let first = did.rows.first().map(|row| if row.activity.is_empty() { tr(&row.what).to_owned() } else { format!("{} {}: {}", row.activity, row.name, tr(&row.what)) }).unwrap_or_default();
                        let words = match (did.changes, first.is_empty()) { (0, _) => tr("nothing").to_owned(), (_, true) => did.changes.to_string(), (1, _) => first, (n, _) => trs(format!("{first} and {} more", n - 1)) };
                        if kit::list_row(ui, &DID, n == self.line, None, &[&did.name, &when_text(&did.at), &did.saves.to_string(), &words]).clicked() { self.line = n; }
                    });
                });
                ui.add_space(SP_SM);
                let rows: &[Row] = shown.get(self.line).map_or(&[], |did| did.rows.as_slice());
                kit::list_panel(ui, "exercise-did-rows", &CHANGED, 190., None, rows.is_empty().then_some(" "), |ui| changed_rows(ui, &CHANGED, rows, [theme::INK; 2]));
                if self.error.is_some() { self.line(ui); }
            });
            kit::command_column(ui, |col| {
                refresh = col.button(Btn::new("&Refresh").enabled(self.working.is_none()).why("Reading who did what…"));
                back = col.button(Btn::new("&Back").default());
                crate::dialog_help::column_help(col, "dlg-exercises");
            });
        });
        if refresh { (self.work, self.error) = (None, None); }
        if back { (self.work_of, self.work, self.whose, self.error) = (None, None, None, None); }
    }

    /// What the picked person's work has differently.
    fn found(&self, ui: &mut egui::Ui, one: Option<&Student>, compared: bool, answer: Option<&str>) {
        let title = one.map(|s| s.name.clone()).unwrap_or_default();
        crate::kit::row(ui, |ui| {
            theme::strong(ui, if title.is_empty() { " " } else { title.as_str() });
            let more = match one {
                Some(s) if s.changed => tr("Has worked on it since. What was handed in counts.").to_owned(),
                _ => answer.map(|finish| trs(format!("The answer finishes {}.", rate_display::date(finish)))).unwrap_or_default(),
            };
            ui.label(egui::RichText::new(more).size(theme::SMALL).color(theme::SECONDARY));
        });
        let rows: &[Row] = one.and_then(|s| s.found.as_ref()).and_then(|f| f.different.as_ref()).map_or(&[], |d| d.rows.as_slice());
        let empty = match one {
            None => " ",
            Some(s) if s.project.is_none() => "Has not started.",
            Some(s) if s.handed_in.is_none() => "Is working on it. What is handed in shows here.",
            Some(_) if !compared => "This exercise has no answer to compare with. Choose Change to give it one.",
            Some(s) if s.found.is_none() => "Comparing with the answer…",
            Some(_) => "The same as the answer.",
        };
        kit::list_panel(ui, "exercise-found", &FOUND, 190., None, rows.is_empty().then_some(empty), |ui| {
            changed_rows(ui, &FOUND, rows, [theme::GAIN_TEXT, theme::LATE_TEXT]);
        });
    }
}

/// One row for each thing that changed or differs: where, what, before and after, each in its colour.
fn changed_rows(ui: &mut egui::Ui, cols: &[Col], rows: &[Row], [was, is]: [Color32; 2]) {
    kit::rows_in_view(ui, rows.len(), |ui, n| {
        let row = &rows[n];
        let place = if row.activity.is_empty() { tr("Project").to_owned() } else { format!("{} {}", row.activity, row.name) };
        let (before, after) = (value(&row.before), value(&row.after));
        kit::list_row_tinted(ui, cols, false, None, &[(place.as_str(), theme::INK), (tr(&row.what), theme::INK), (before.as_str(), was), (after.as_str(), is)]);
    });
}

/// The group of somebody in the results: its number, or that they work alone.
fn group_text(group: Option<u32>) -> String { group.filter(|n| *n > 0).map_or_else(|| tr("Alone").to_owned(), |n| n.to_string()) }

#[derive(Clone, Copy)]
enum Wanted { Start, Open, HandIn, Results, Groups, New, Edit, Switch, Remove, Close }

fn students(col: &mut kit::Column, one: Option<&Exercise>, here: Option<&(String, bool)>, busy: bool) -> Option<Wanted> {
    let mut wanted = None;
    let copy = one.and_then(|e| e.yours.as_ref());
    let wait = "Wait for the server's answer.";
    let open = one.is_some_and(|e| e.open);
    let is_here = copy.is_some_and(|copy| here.is_some_and(|(project, _)| *project == copy.project));
    // Whoever has it open is here to hand it in.
    let main = |btn: Btn<'static>, main: bool| if main { btn.default() } else { btn };
    if copy.is_some() {
        if col.button(main(Btn::new("&Open"), !is_here).enabled(!busy && !is_here).why(if busy { wait } else { "It is open already." })) { wanted = Some(Wanted::Open); }
    } else if col.button(Btn::new("&Start").default().enabled(!busy && open).why(if busy { wait } else if one.is_none() { "Pick an exercise." } else { "This exercise is closed." }).hint(match one.map(|e| (e.way, e.with.is_empty())) { Some((Way::Everybody, _)) => "Opens the schedule the whole class works in", Some((Way::Groups, false)) => "Opens the schedule your group works in", _ => "Makes your own copy and opens it" })) { wanted = Some(Wanted::Start); }
    let unsaved = is_here && here.is_some_and(|(_, unsaved)| *unsaved);
    let same = copy.is_some_and(|copy| copy.handed_in.is_some() && !copy.changed);
    let why = if busy { wait } else if copy.is_none() { "Start it first." } else if !open { "This exercise is closed." } else if unsaved { "Save your changes first." } else { "You handed this in, and nothing has changed since." };
    if col.button(main(Btn::new("&Hand In").icon(IconId::Send), is_here).enabled(!busy && copy.is_some() && open && !unsaved && !same).why(why).hint("Your teacher sees it as it is saved now. You can hand it in again later")) { wanted = Some(Wanted::HandIn); }
    col.gap();
    if col.button(Btn::new("Close")) { wanted = Some(Wanted::Close); }
    crate::dialog_help::column_help(col, "dlg-exercises");
    wanted
}

fn teachers(col: &mut kit::Column, one: Option<&Exercise>, busy: bool) -> Option<Wanted> {
    let mut wanted = None;
    let ready = !busy && one.is_some();
    let why = if busy { "Wait for the server's answer." } else { "Pick an exercise." };
    let results = Btn::new("&Results").icon(IconId::ReportActivity).enabled(ready).why(why).hint("Who handed in, and what is different from your answer");
    if col.button(if one.is_some() { results.default() } else { results }) { wanted = Some(Wanted::Results); }
    if col.button(Btn::new("&Groups...").enabled(ready).why(why).hint("Alone, in groups or all together, and who may send links")) { wanted = Some(Wanted::Groups); }
    col.gap();
    let new = Btn::new("&New...").enabled(!busy).why(why);
    if col.button(if one.is_none() { new.default() } else { new }) { wanted = Some(Wanted::New); }
    if col.button(Btn::new("Chan&ge...").enabled(ready).why(why)) { wanted = Some(Wanted::Edit); }
    let (caption, hint) = if one.is_none_or(|e| e.open) { ("S&top Handing In", "Nobody can start it or hand it in any more") } else { ("&Open Again", "The class can start it and hand it in again") };
    if col.button(Btn::new(caption).enabled(ready).why(why).hint(hint)) { wanted = Some(Wanted::Switch); }
    if col.button(Btn::new("Re&move...").enabled(ready).why(why)) { wanted = Some(Wanted::Remove); }
    col.gap();
    if col.button(Btn::new("Close")) { wanted = Some(Wanted::Close); }
    crate::dialog_help::column_help(col, "dlg-exercises");
    wanted
}

/// The class as a workbook: one line for each person, then what is different, one line for each difference.
pub(crate) fn workbook(students: &[Student]) -> Result<Vec<u8>, String> {
    use sam_exchange::xlsx_table::{SheetData, workbook_sheets};
    let words = |titles: &[&str]| titles.iter().map(|title| tr(title).to_owned()).collect::<Vec<_>>();
    let class = SheetData {
        name: tr("Class").to_owned(), headers: words(&["Student", "In Group", "Handed in", "Finish", "Different", "Saves", "Last saved"]),
        rows: students.iter().map(|s| {
            let group = match s.group { Some(0) => tr("Everybody").to_owned(), other => group_text(other) };
            vec![s.name.clone(), group, stands(s), finish(s), different(s).0, s.saves.to_string(), s.last.as_deref().map(when_text).unwrap_or_default()]
        }).collect(),
    };
    let found = SheetData {
        name: tr("Different").to_owned(), headers: words(&["Student", "Activity ID", "Activity Name", "What", "Answer", "Handed in"]),
        rows: students.iter().flat_map(|s| s.found.iter().filter_map(|f| f.different.as_ref()).flat_map(|d| &d.rows)
.map(|row| vec![s.name.clone(), row.activity.clone(), row.name.clone(), tr(&row.what).to_owned(), value(&row.before), value(&row.after)])).collect(),
    };
    workbook_sheets(&[class, found])
}

/// The buttons this adds to the right end of the menu bar, on a server that has exercises.
#[derive(Default)]
pub(crate) struct Known {
    /// The server, who is signed in and the project that is open when it was asked.
    asked: Option<(String, Option<String>, String)>,
    answer: Option<Answer<Exercises>>,
    pub(crate) exercises: Option<Exercises>,
}

impl App {
    /// Asks the server once for each project that is opened, and when the list of its projects is read.
    pub(crate) fn learn_exercises(&mut self, ctx: &egui::Context, origin: &str, project: &str) {
        let asked = (origin.to_owned(), crate::sign_in_ui::signed_in_as(origin), project.to_owned());
        if self.exercises.asked.as_ref() != Some(&asked) {
            // Another project of the same server: what is known holds until the answer is there.
            if self.exercises.asked.as_ref().is_none_or(|before| (&before.0, &before.1) != (&asked.0, &asked.1)) { self.exercises.exercises = None; }
            let server = origin.to_owned();
            self.exercises.answer = spawn("sam-exercises-known", ctx, job!(move {
                match Client::from_env(&server) { Ok(client) => wait!(client.exercises()).map_err(|e| e.plain().to_owned()), Err(error) => Err(error) }
            })).ok();
            self.exercises.asked = Some(asked);
        }
        // A server from before exercises, or a guest: no answer is no exercises, and nobody is told.
        if let Some(Ok(exercises)) = heard(&mut self.exercises.answer) { self.exercises.exercises = Some(exercises); self.sign_prints(); }
    }

    /// What stands at the foot of every print and page from now on: where the project was made, when it is a class's or was.
    pub(crate) fn sign_prints(&self) {
        let here = self.lan.active().then(|| self.exercises.exercises.as_ref()?.class.as_ref().map(sam_commands::exercises::Class::mark)).flatten();
        crate::lang::sign_with(here.or_else(|| sam_commands::exercises::mark_of(self.session.as_ref()?.document())));
    }

    /// Exercises to open, not only the right to give some out: the administrator of a new server has none yet.
    pub(crate) fn exercises_to_open(&self) -> bool { self.exercises.exercises.as_ref().is_some_and(|e| !e.exercises.is_empty()) }

    pub(crate) fn has_exercises(&self) -> bool { self.exercises.exercises.as_ref().is_some_and(|e| e.teacher || !e.exercises.is_empty()) }

    pub(crate) fn exercises_window(&self, origin: String) -> Window {
        let here = self.lan.active().then(|| (self.lan.target().1, self.lan.dirty()));
        Window::new(origin, here, self.exercises.exercises.clone())
    }

    /// Hand In for whoever has an exercise open, Exercises for a teacher: left of History.
    pub(crate) fn exercises_button(&mut self, ui: &mut egui::Ui) {
        if !self.can_share_project() || self.visiting() { return; }
        let (origin, project) = self.lan.target();
        let ctx = ui.ctx().clone();
        self.learn_exercises(&ctx, &origin, &project);
        if !self.has_exercises() { return; }
        let Some(known) = &self.exercises.exercises else { return };
        let mine = known.exercises.iter().find(|e| e.yours.as_ref().is_some_and(|y| y.project == project)).cloned();
        if mine.is_none() && !known.teacher { return; }
        let hand_in = mine.as_ref().is_some_and(|e| e.open);
        let (caption, hint) = if hand_in { ("Hand In", "Your teacher sees this project as it is saved now. You can hand it in again later") } else { ("Exercises", "The exercises of your class") };
        let ready = !hand_in || !self.lan.dirty();
        let text = egui::RichText::new(tr(caption)).color(if ready { theme::BLUE_DEEP } else { theme::DISABLED_TEXT }).family(theme::semibold(theme::BODY).family);
        ui.spacing_mut().button_padding = egui::vec2(SP_MD, SP_XS);
        let response = ui.add_enabled(ready, egui::Button::new(text).fill(theme::CANVAS).corner_radius(4)).on_hover_text(tr(hint)).on_disabled_hover_text(tr("Save your changes first."));
        if response.clicked() {
            let window = self.exercises_window(origin);
            self.open_dialog(Dialog::Exercises(Box::new(if hand_in { window.handing_in(project) } else { window })));
        }
    }
}
