//! The Project Access window (Admin > Project Access...): exclusive project access and check-out / check-in
//! (ADMINISTRATION-004 and -005, SAM only; the standard behaviour has no equivalent window). With a SAM server named it works on that
//! server's project through the planner's own account; with the server left empty it works on the open standalone
//! workspace, where the holder is this operating system user (SAM_ACTOR when set). The rules are
//! crates/storage locks.rs; each call runs on its own thread so the window never blocks.
//! A check-out writes the project to a copy file and an editable workspace beside it, then opens that workspace; a
//! check-in sends the workspace's current project (or the copy file's own project when there is no workspace).
use crate::lang::{told, tr, trs};
use crate::app::{Action, App};
use eframe::egui;
use sam_lan_client::Client;
use sam_storage::{
    Workspace,
    checkout_transfer::{Baselines, CheckIn, CheckOut, Review},
    locks::{self, LockKind},
};
use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Operation {
    Status,
    TakeExclusive,
    CheckOut,
    CheckIn,
    Release,
    Break,
}

#[derive(Clone, Debug)]
struct Target {
    /// Empty: the standalone workspace.
    server: String,
    workspace: PathBuf,
    project: String,
    copy: PathBuf,
    baselines: String,
}

struct Done {
    message: String,
    open_workspace: Option<PathBuf>,
    /// ADMINISTRATION-005: the project just checked in, to show its new revision when it is the open one.
    reopen: Option<String>,
    /// The revision the check-in made (shown when the open project is the one checked in).
    revision: Option<i64>,
    /// The project whose lock or stored state this step changed: the open project reads it again at once (r35-C).
    touched: Option<String>,
    preview: Option<Transfer>,
}

fn say(message: impl Into<String>) -> Result<Done, String> {
    Ok(Done { message: message.into(), open_workspace: None, reopen: None, revision: None, touched: None, preview: None })
}

/// A step that changed a project's lock (exclusive access, release, break): the open project's read-only mark and the
/// Projects list follow it.
fn locked(message: impl Into<String>, project: &str) -> Result<Done, String> {
    Ok(Done { message: message.into(), open_workspace: None, reopen: None, revision: None, touched: Some(project.to_owned()), preview: None })
}

fn kind_words(kind: LockKind) -> &'static str {
    match kind {
        LockKind::Exclusive => "open exclusively",
        LockKind::CheckedOut => "checked out",
    }
}

fn line(project: &str, kind: &str, holder: &str, base: i64, yours: bool) -> String {
    let who = if yours { format!("you ({holder})") } else { holder.to_owned() };
    let words = LockKind::parse(kind).map_or_else(|| kind.to_owned(), |k| kind_words(k).to_owned());
    format!("{project} is {words} by {who}, from revision {base}.")
}

fn release_note(kind: LockKind) -> &'static str {
    match kind {
        LockKind::Exclusive => "others can commit again.",
        LockKind::CheckedOut => "the checked-out copy is abandoned and its changes will not be accepted.",
    }
}

fn need_project(target: &Target) -> Result<&str, String> {
    let id = target.project.trim();
    if id.is_empty() {
        return Err("Type the project ID.".into());
    }
    Ok(id)
}

enum Transfer {
    LocalOut(PathBuf, CheckOut),
    LocalIn(PathBuf, CheckIn),
    SharedOut(Client, sam_lan_client::CheckoutStage),
    SharedIn(Client, sam_lan_client::CheckinStage),
}

impl std::fmt::Debug for Transfer {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_tuple("Transfer").field(self.review()).finish()
    }
}

impl Transfer {
    fn review(&self) -> &Review {
        match self {
            Self::LocalOut(_, stage) => stage.review(),
            Self::LocalIn(_, stage) => stage.review(),
            Self::SharedOut(_, stage) => stage.review(),
            Self::SharedIn(_, stage) => stage.review(),
        }
    }

    fn is_checkout(&self) -> bool {
        matches!(self, Self::LocalOut(..) | Self::SharedOut(..))
    }

    fn commit(self) -> Result<Done, String> {
        let review = self.review().clone();
        let actor = locks::local_actor();
        let (work, revision) = match self {
            Self::LocalOut(db, stage) => (Some(Workspace::open(&db)?.commit_check_out(&review, stage, &actor)?), review.source.revision),
            Self::SharedOut(client, stage) => (Some(client.commit_checkout(&review.digest()?, stage)?), review.source.revision),
            Self::LocalIn(db, stage) => (None, Workspace::open(&db)?.commit_check_in(&review, stage, &actor)?),
            Self::SharedIn(client, stage) => (None, client.commit_checkin(&review.digest()?, stage)?.revision),
        };
        let project = review.source.project;
        let touched = Some(project.clone());
        let (message, reopen, made) = match &work {
            Some(work) => (format!("Checked out {project}. Edit the copy in {}.", work.display()), None, None),
            None => (format!("Checked in {project}."), Some(project), Some(revision)),
        };
        Ok(Done { message, reopen, revision: made, touched, open_workspace: work, preview: None })
    }
}

fn staged(transfer: Transfer) -> Result<Done, String> {
    Ok(Done {
        message: transfer.review().sentence(), preview: Some(transfer), reopen: None, revision: None, touched: None, open_workspace: None,
    })
}

fn shared(target: &Target, operation: Operation) -> Result<Done, String> {
    let server = target.server.trim();
    let client = Client::from_env(server)?;
    let fail = |e: sam_lan_client::RequestError| e.to_string();
    match operation {
        Operation::Status => {
            let id = need_project(target)?;
            let status = client.lock_status(id).map_err(fail)?;
            match status.lock {
                None => say(format!("{id} is open to everyone at revision {}.", status.revision)),
                Some(l) => say(format!(
                    "{} The project is at revision {}.",
                    line(&l.project_id, &l.kind, &l.holder, l.base_revision, l.yours),
                    status.revision
)),
            }
        }
        Operation::TakeExclusive => {
            let l = client.take_exclusive(need_project(target)?).map_err(fail)?.lock;
            locked(line(&l.project_id, &l.kind, &l.holder, l.base_revision, l.yours), &l.project_id)
        }
        Operation::CheckOut => {
            let stage = client.preview_checkout(need_project(target)?, &target.copy, Baselines::parse(&target.baselines)?)?;
            staged(Transfer::SharedOut(client, stage))
        }
        Operation::CheckIn => {
            let stage = client.preview_checkin(&target.copy)?;
            staged(Transfer::SharedIn(client, stage))
        }
        Operation::Release => {
            let released = client.release_lock(need_project(target)?).map_err(fail)?.released;
            let kind = LockKind::parse(&released.kind).unwrap_or(LockKind::Exclusive);
            locked(format!("Released {}: {}", released.project_id, release_note(kind)), &released.project_id)
        }
        Operation::Break => {
            let released = client.break_lock(need_project(target)?).map_err(fail)?.released;
            locked(format!("Broke the lock on {} held by {}.", released.project_id, released.holder), &released.project_id)
        }
    }
}

fn local(target: &Target, operation: Operation) -> Result<Done, String> {
    let actor = locks::local_actor();
    let open = |write: bool| {
        if write { Workspace::open(&target.workspace) } else { Workspace::open_read_only(&target.workspace) }
    };
    match operation {
        Operation::Status => {
            let id = need_project(target)?;
            let store = open(false)?;
            let head = store.load(id)?.revision;
            match store.project_lock(id)? {
                None => say(format!("{id} is open to everyone at revision {head}.")),
                Some(l) => say(format!(
                    "{} The project is at revision {head}.",
                    line(&l.project_id, l.kind.id(), &l.holder, l.base_revision, l.holder == actor)
)),
            }
        }
        Operation::TakeExclusive => {
            let l = open(true)?.take_project_lock(need_project(target)?, LockKind::Exclusive, &actor)?;
            locked(line(&l.project_id, l.kind.id(), &l.holder, l.base_revision, true), &l.project_id)
        }
        Operation::CheckOut => {
            let stage = open(false)?.preview_check_out(need_project(target)?, &actor, &target.copy, Baselines::parse(&target.baselines)?)?;
            staged(Transfer::LocalOut(target.workspace.clone(), stage))
        }
        Operation::CheckIn => {
            let stage = open(false)?.preview_check_in_copy(&target.copy, &actor)?;
            staged(Transfer::LocalIn(target.workspace.clone(), stage))
        }
        Operation::Release | Operation::Break => {
            let lock = open(true)?.release_project_lock(need_project(target)?, &actor, operation == Operation::Break)?;
            locked(format!("Released {}: {}", lock.project_id, release_note(lock.kind)), &lock.project_id)
        }
    }
}

fn start(ctx: &egui::Context, operation: impl FnOnce() -> Result<Done, String> + Send + 'static) -> Result<Receiver<Result<Done, String>>, String> {
    let (tx, rx) = mpsc::channel();
    let context = ctx.clone();
    std::thread::Builder::new()
.name("sam-project-access".into())
.spawn(move || {
            let result = operation();
            let _ = tx.send(result);
            context.request_repaint();
        })
.map_err(|error| format!("Could not start the project access request: {error}"))?;
    Ok(rx)
}

fn start_transfer(ctx: &egui::Context, target: Target, operation: Operation) -> Result<Receiver<Result<Done, String>>, String> {
    start(ctx, move || {
        if target.server.is_empty() { local(&target, operation) } else { shared(&target, operation) }
    })
}

#[derive(Debug)]
pub(crate) struct Access {
    server: String,
    project: String,
    copy: String,
    baselines: String,
    preview: Option<Transfer>,
    baseline_selection: Vec<bool>,
    status: Option<String>,
    waiting: Option<Receiver<Result<Done, String>>>,
    open_workspace: Option<PathBuf>,
    /// A standalone project to open again after its check-in.
    open_project: Option<String>,
}

impl Access {
    pub(crate) fn new(app: &App) -> Self {
        let (server, shared_id) = app.lan.target();
        let project = if shared_id.is_empty() {
            app.session.as_ref().map(|s| s.document().input.project.id.clone()).unwrap_or_default()
        } else {
            shared_id
        };
        let folder = app.workspace_path.parent().map(Path::to_path_buf).unwrap_or_default();
        let copy = if project.is_empty() { String::new() } else { folder.join(format!("{project}-checkout.json")).display().to_string() };
        Self { server, project, copy, baselines: "all".into(), preview: None, baseline_selection: Vec::new(), status: None, waiting: None, open_workspace: None, open_project: None }
    }

    fn target(&self, app: &App) -> Target {
        Target {
            server: self.server.trim().to_owned(),
            workspace: app.workspace_path.clone(),
            project: self.project.trim().to_owned(),
            copy: PathBuf::from(self.copy.trim()),
            baselines: self.baselines.clone(),
        }
    }

    /// The workspace a check-out just made, for the app to open once this window closes.
    pub(crate) fn take_action(&mut self) -> Option<Action> {
        self.open_workspace
.take()
.map(|path| Action::Workspace(path, false))
            // A reload of the open project (Action::Open of the open project only refocuses it, so it never re-read it).
.or_else(|| self.open_project.take().map(|_| Action::Refresh))
    }

    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Project Access");
        if !self.server.trim().is_empty() {
            crate::sign_in_ui::status(ui, &self.server);
        }
        let mut outcome = None;
        if let Some(receiver) = &self.waiting {
            match receiver.try_recv() {
                Ok(result) => {
                    self.waiting = None;
                    let (mut reopen, mut touched, mut revision) = (None, None, None);
                    outcome = Some(result.map(|done| {
                        self.status = Some(done.message.clone());
                        self.open_workspace = done.open_workspace;
                        reopen = done.reopen;
                        touched = done.touched;
                        revision = done.revision;
                        self.baseline_selection = done.preview.as_ref()
.filter(|draft| draft.is_checkout())
.map_or_else(Vec::new, |draft| draft.review().after.baselines.iter().map(|entry| entry.included).collect());
                        self.preview = done.preview;
                        done.message
                    }));
                    // The open project is the one just changed (checked in or out, released, held exclusively): read it
                    // again now, so its name, data, title and read-only mark follow, whether this window stays or closes.
                    let mut extra = None;
                    if let Some(project) = touched {
                        let open = app.session.as_ref().is_some_and(|s| s.document().input.project.id == project);
                        let number = revision.map(|n| n.to_string()).unwrap_or_default();
                        if open && app.lan.active() {
                            if let Err(e) = app.start_shared_refresh(ctx) {
                                app.report(Err(e));
                            } else if reopen.is_some() {
                                extra = Some(format!("The open project is reading revision {number} now."));
                            }
                        } else if open && reopen.is_some() {
                            self.open_project = Some(project);
                            extra = Some(format!("The open project now shows revision {number}."));
                        } else if !app.lan.active() {
                            // A lock changed (or a copy went out): the read-only mark and the Projects list.
                            app.refresh_rows();
                            if let Err(e) = app.refresh_projects() {
                                app.report(Err(e));
                            }
                        }
                    }
                    if let Some(extra) = extra {
                        if let Some(status) = &mut self.status {
                            status.push(' ');
                            status.push_str(&extra);
                        }
                        if let Some(Ok(message)) = &mut outcome {
                            message.push(' ');
                            message.push_str(&extra);
                        }
                    }
                    if self.open_workspace.is_some() {
                        return (true, outcome);
                    }
                }
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(50));
                }
                Err(TryRecvError::Disconnected) => {
                    self.waiting = None;
                    outcome = Some(Err("The project access request stopped. Check the status and try again.".into()));
                }
            }
        }
        // Built on the 0.4 kit (design\0.4\SHARED-SERVER.md): the fields and the status at the left, one command column at the right.
        let idle = self.waiting.is_none();
        let mut operation = None;
        let mut close = false;
        enum Step { Reselect, Commit, Back }
        let mut step = None;
        crate::kit::beside(ui, |ui| {
            ui.spacing_mut().item_spacing.x = crate::kit::COLUMN_GAP;
            ui.vertical(|ui| {
                crate::kit::set_width(ui, 520.);
                ui.spacing_mut().item_spacing.y = crate::layout::SP_XS + 2.;
                ui.label(egui::RichText::new(
                    tr("Exclusive access lets only you save the project while others read it. A check-out takes a copy away: nobody saves the \
                     project until you check the copy in or release it. Nothing expires."),
).color(crate::theme::SECONDARY));
                if let Some(preview) = &self.preview {
                    let entries = &preview.review().after.baselines;
                    crate::kit::band_section(ui, if preview.is_checkout() { "Review the check-out" } else { "Review the check-in" }, 520., |ui| {
                        if let Some(status) = &self.status {
                            ui.add(egui::Label::new(told(status.as_str())).wrap());
                        }
                        if preview.is_checkout() && !entries.is_empty() {
                            ui.add_space(crate::layout::SP_XS);
                            crate::theme::strong(ui, tr("Baselines to take with the copy"));
                            egui::ScrollArea::vertical().max_height(200.0).show(ui, |ui| {
                                for (entry, include) in entries.iter().zip(&mut self.baseline_selection) {
                                    ui.checkbox(include, entry.name.as_deref().unwrap_or(&entry.id))
.on_hover_text(format!("{} · {}", entry.id, entry.slots.iter().map(|s| crate::baselines::slot_label(*s)).collect::<Vec<_>>().join(", ")));
                                }
                            });
                        }
                    });
                } else {
                    crate::layout::form_grid("project-access").show(ui, |ui| {
                        let shared = !self.server.trim().is_empty();
                        let caption = ui.label(tr("Where"));
                        ui.label(told(if shared { trs(format!("SAM server {}", self.server.trim())) } else { "This computer's workspace".to_owned() })).labelled_by(caption.id);
                        ui.end_row();
                        let caption = ui.label(tr("Project ID"));
                        ui.add_sized([crate::kit::within(ui, crate::layout::W_LONG - 60.), ui.spacing().interact_size.y], egui::TextEdit::singleline(&mut self.project)).labelled_by(caption.id);
                        ui.end_row();
                        let caption = ui.label(tr("Copy file (check-out)"));
                        ui.add_sized([crate::kit::within(ui, 380.), ui.spacing().interact_size.y], egui::TextEdit::singleline(&mut self.copy)).labelled_by(caption.id);
                        ui.end_row();
                        let caption = ui.label(tr("Baselines to take"));
                        ui.add_sized([crate::kit::within(ui, crate::layout::W_LONG - 60.), ui.spacing().interact_size.y], egui::TextEdit::singleline(&mut self.baselines).hint_text(tr("all, none, or IDs"))).labelled_by(caption.id);
                        ui.end_row();
                    });
                    if let Some(status) = &self.status {
                        crate::kit::band_section(ui, "Status", 520., |ui| {
                            ui.add(egui::Label::new(told(status.as_str())).wrap());
                        });
                    }
                }
                if !idle {
                    ui.label(tr("Contacting the project…"));
                }
            });
            crate::kit::command_column(ui, |col| {
                use crate::kit::Btn;
                if let Some(preview) = &self.preview {
                    let changed = preview.review().after.baselines.iter().zip(&self.baseline_selection).any(|(entry, include)| entry.included != *include);
                    if col.button(Btn::new("&Commit").default().enabled(idle && !changed).why("Preview the new baseline choice first.")) { step = Some(Step::Commit); }
                    if changed && col.button(Btn::new("&Preview Baselines").enabled(idle)) { step = Some(Step::Reselect); }
                    if col.button(Btn::new("&Back").enabled(idle)) { step = Some(Step::Back); }
                } else {
                    if col.button(Btn::new("Check &Status").default().enabled(idle)) { operation = Some(Operation::Status); }
                    col.gap();
                    if col.button(Btn::new("Take &Exclusive Access").enabled(idle)) { operation = Some(Operation::TakeExclusive); }
                    if col.button(Btn::new("&Release").enabled(idle)) { operation = Some(Operation::Release); }
                    col.gap();
                    if col.button(Btn::new("Check &Out...").enabled(idle)) { operation = Some(Operation::CheckOut); }
                    if col.button(Btn::new("Check &In...").enabled(idle)) { operation = Some(Operation::CheckIn); }
                    col.gap();
                    if col.button(Btn::new("&Break Lock").enabled(idle).hint("An administrator ends someone else's exclusive access or check-out")) { operation = Some(Operation::Break); }
                }
                col.gap();
                if col.button(Btn::new("Close")) { close = true; }
                crate::dialog_help::column_help(col, "dlg-project-access");
            });
        });
        match step {
            Some(Step::Reselect) => {
                if let Some(preview) = &self.preview {
                    let entries = &preview.review().after.baselines;
                    self.baselines = entries.iter().zip(&self.baseline_selection)
.filter(|(_, include)| **include).map(|(entry, _)| entry.id.as_str()).collect::<Vec<_>>().join(",");
                }
                if self.baselines.is_empty() {
                    self.baselines = "none".into();
                }
                self.preview = None;
                operation = Some(Operation::CheckOut);
            }
            Some(Step::Commit) => {
                if let Some(preview) = self.preview.take() {
                    match start(ctx, move || preview.commit()) {
                        Ok(receiver) => self.waiting = Some(receiver),
                        Err(error) => outcome = Some(Err(error)),
                    }
                }
            }
            Some(Step::Back) => {
                self.preview = None;
                self.status = None;
            }
            None => {}
        }
        if let Some(operation) = operation {
            let target = self.target(app);
            match start_transfer(ctx, target, operation) {
                Ok(receiver) => self.waiting = Some(receiver),
                Err(error) => outcome = Some(Err(error)),
            }
        }
        (close, outcome)
    }
}

