//! Shared layouts in the layout dialog (SAM-only): the layouts a user keeps for themselves and the
//! layouts shared with the project's users, held in the server's layout store. A layout shared with
//! the project is saved only through the server's Preview and Commit; a layout of your own keeps
//! the expected-revision save. A Viewer reads shared layouts and cannot change them. Each call runs
//! on its own thread so the dialog never blocks. Layouts never change project data.
use crate::lang::{told, tr, trs};
use super::Lan;
use crate::theme::HintResponse;
use eframe::egui;
use sam_commands::lan::PreviewCommit;
use sam_commands::shared_layouts::{Action, Listing, Preview, Receipt, Record, Request, Scope};
use sam_domain::layouts::ActivityLayout;
use sam_lan_client::Client;
use std::sync::mpsc::{Receiver, TryRecvError};

#[derive(Debug)]
pub(crate) enum Reply {
    List(Result<Listing, String>),
    Preview(Request, Result<Preview, String>),
    Commit(Result<Receipt, String>),
    Own(Result<Receipt, String>),
}

#[derive(Debug)]
struct Review {
    request: Request,
    preview: Preview,
}

/// The shared-layouts section of the layout dialog. Lives and dies with the dialog.
#[derive(Debug, Default)]
pub(crate) struct Panel {
    /// The dialog shows this page instead of the layout editor.
    pub(crate) page: bool,
    /// The page shows the layouts for all users and for one user instead (INTERFACE-013 scopes).
    scopes_page: bool,
    scopes: super::layout_scopes::Panel,
    listing: Option<Listing>,
    rx: Option<Receiver<Reply>>,
    review: Option<Review>,
    notice: Option<String>,
    error: Option<String>,
    asked: bool,
}

impl Lan {
    /// The open shared project's client and ID, when a shared project is open.
    fn layout_target(&self) -> Option<(Client, String)> {
        self.remote.as_ref().map(|r| (r.client.clone(), r.id.clone()))
    }
}

/// Point the open shared project's layout calls at another server (the in-process stand-in).
#[cfg(test)]
pub(crate) fn point_at(app: &mut crate::app::App, origin: &str, token: &str) {
    let remote = app.lan.remote.as_mut().expect("a shared project is open");
    remote.origin = origin.to_owned();
    remote.client = Client::with_token(origin, token).expect("a valid stand-in token");
}

fn record_revision(listing: &Listing, scope: Scope, name: &str) -> i64 {
    let owner = if scope == Scope::User { listing.account.as_str() } else { "" };
    listing.records.iter().find(|r| r.scope == scope && r.owner == owner && r.name == name).map_or(0, |r| r.revision)
}

/// r19: a server's 409 (a layout changed since it was listed, or a Preview that no longer matches) in the planner words every
/// shared window uses (lan::network::refusal), not the "SAM LAN 409 layout_revision_conflict." envelope; the other refusals keep the
/// server's own words (a 403 names the privilege that is missing).
fn plain(error: &sam_lan_client::RequestError) -> String {
    if error.status == Some(409) { super::network::refusal(error, "this layout") } else { error.to_string() }
}

impl Panel {
    pub(crate) fn busy(&self) -> bool {
        self.rx.is_some()
    }
    pub(crate) fn records(&self) -> &[Record] {
        self.listing.as_ref().map_or(&[], |l| l.records.as_slice())
    }
    pub(crate) fn role(&self) -> Option<&str> {
        self.listing.as_ref().map(|l| l.role.as_str())
    }
    pub(crate) fn review_text(&self) -> Option<&Preview> {
        self.review.as_ref().map(|r| &r.preview)
    }
    pub(crate) fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn start(&mut self, ctx: &egui::Context, job: impl FnOnce() -> Reply + Send + 'static) {
        match crate::jobs::spawn("sam-layouts", ctx, job) {
            Ok(rx) => self.rx = Some(rx),
            Err(error) => self.error = Some(format!("Could not start the layouts request: {error}")),
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn start(&mut self, ctx: &egui::Context, job: impl std::future::Future<Output = Reply> + 'static) {
        match crate::jobs::spawn("sam-layouts", ctx, job) {
            Ok(rx) => self.rx = Some(rx),
            Err(error) => self.error = Some(format!("Could not start the layouts request: {error}")),
        }
    }

    fn refresh(&mut self, ctx: &egui::Context, client: Client, id: String) {
        self.start(ctx, crate::jobs::job!(move { Reply::List(crate::jobs::wait!(client.shared_layouts(&id)).map_err(|e| e.to_string())) }));
    }

    fn poll(&mut self, ctx: &egui::Context, target: &Option<(Client, String)>) {
        let Some(rx) = &self.rx else { return };
        let reply = match rx.try_recv() {
            Ok(reply) => reply,
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(50));
                return;
            }
            Err(TryRecvError::Disconnected) => {
                self.rx = None;
                self.error = Some("The layouts request stopped. Reload the layouts before retrying.".into());
                return;
            }
        };
        self.rx = None;
        let mut reload = false;
        match reply {
            Reply::List(Ok(listing)) => self.listing = Some(listing),
            Reply::List(Err(error)) => self.error = Some(error),
            Reply::Preview(request, Ok(preview)) => {
                self.error = None;
                self.review = Some(Review { request, preview });
            }
            Reply::Preview(_, Err(error)) => {
                self.review = None;
                self.error = Some(error);
                reload = true;
            }
            Reply::Commit(Ok(receipt)) | Reply::Own(Ok(receipt)) => {
                self.review = None;
                self.error = None;
                self.notice = Some(match receipt.revision {
                    Some(revision) => format!("Layout \"{}\" saved in {} at revision {revision}.", receipt.name, receipt.scope.words()),
                    None => format!("Layout \"{}\" removed from {}.", receipt.name, receipt.scope.words()),
                });
                reload = true;
            }
            Reply::Commit(Err(error)) | Reply::Own(Err(error)) => {
                self.review = None;
                self.error = Some(error);
                reload = true;
            }
        }
        if reload && let Some((client, id)) = target.clone() {
            self.refresh(ctx, client, id);
        }
    }

    /// Ask the server to review a layout shared with the project, or save a layout of your own.
    fn send(&mut self, ctx: &egui::Context, client: Client, id: String, request: Request) {
        self.notice = None;
        self.error = None;
        let source_uses_estimates = match &request.action {
            Action::Copy { from_scope, from_name, .. } => self.records().iter().any(|r| &r.scope == from_scope
                && &r.name == from_name && r.layout.uses_estimates()),
            Action::Rename { .. } => self.records().iter().any(|r| r.scope == request.scope
                && r.name == request.name && r.layout.uses_estimates()),
            _ => false,
        };
        if sam_commands::shared_layouts::needs_review(&request)
            || self.listing.as_ref().is_some_and(|listing| sam_commands::shared_layouts::touches_reviewed_layout(&request, &listing.records))
            || source_uses_estimates
        {
            self.start(ctx, crate::jobs::job!(move {
                let result = crate::jobs::wait!(client.preview_shared_layout(&id, &request)).map_err(|e| plain(&e));
                Reply::Preview(request, result)
            }));
        } else {
            self.start(ctx, crate::jobs::job!(move { Reply::Own(crate::jobs::wait!(client.save_own_layout(&id, &request)).map_err(|e| plain(&e))) }));
        }
    }

    /// Draw the page. `name` and `layout` are the dialog's draft: Open loads a layout into them.
    pub(crate) fn show(&mut self, lan: &Lan, ui: &mut egui::Ui, name: &mut String, layout: &mut ActivityLayout) -> Exit {
        let target = lan.layout_target();
        let ctx = ui.ctx().clone();
        let Some((client, id)) = target.clone() else { return Exit::Back };
        if self.scopes_page {
            use super::layout_scopes::ScopeExit;
            return match self.scopes.show(&client, &lan.target().0, ui, name, layout) {
                ScopeExit::Stay => Exit::Stay,
                ScopeExit::Shared => { self.scopes_page = false; Exit::Stay }
                ScopeExit::Editor => { self.scopes_page = false; Exit::Back }
                ScopeExit::Close => { self.scopes_page = false; Exit::Close }
            };
        }
        self.poll(&ctx, &target);
        if !self.asked {
            self.asked = true;
            self.refresh(&ctx, client.clone(), id.clone());
        }
        crate::theme::heading(ui, "Shared layouts");
        let mut exit = Exit::Stay;
        let Some(listing) = self.listing.clone() else {
            match &self.error {
                Some(error) => ui.colored_label(crate::theme::COPPER_TEXT, told(error)),
                None => ui.label(tr("Loading the layouts of this shared project…")),
            };
            if ui.button(tr("Reload layouts")).clicked() {
                self.refresh(&ctx, client, id);
            }
            if ui.button(tr("Back to the layout editor")).clicked() {
                exit = Exit::Back;
            }
            return exit;
        };
        let editor = listing.role == "editor";
        let role = if editor { "project Editor" } else { "project Viewer" };
        crate::sign_in_ui::signed_line(ui, &lan.target().0, Some(&listing.account), Some(role));
        if !editor {
            ui.colored_label(
                crate::theme::COPPER_TEXT,
                tr("You are a Viewer on this project: layouts shared with the project are read-only. You can still keep layouts of your own."),
);
        }
        ui.small(tr("Layouts only change how things look; nothing here changes the project. A layout shared with the project is checked on the server before it is saved."));
        crate::dialogs::text_field(ui, "Layout name", name);
        let idle = !self.busy() && self.review.is_none();
        let mut ask: Option<Request> = None;
        let mut open: Option<Record> = None;
        egui::ScrollArea::vertical().id_salt("shared-layout-list").max_height(120.).show(ui, |ui| {
            crate::layout::table_grid("shared-layout-grid").striped(true).show(ui, |ui| {
                if listing.records.is_empty() {
                    ui.label(tr("No layouts are saved on the server for this project yet."));
                    ui.end_row();
                }
                for record in &listing.records {
                    let shared = record.scope == Scope::Project;
                    ui.label(if shared { tr("Shared with project") } else { tr("Mine") });
                    ui.label(format!("{}", record.name));
                    if ui.button(tr("Open")).with_hint(format!("Load {} into the editor above", record.name)).clicked() {
                        open = Some(record.clone());
                    }
                    let (to, label) = if shared { (Scope::User, "Copy to mine") } else { (Scope::Project, "Copy to project") };
                    let copy_allowed = idle && (to == Scope::User || editor);
                    if ui.add_enabled(copy_allowed, egui::Button::new(told(label)))
.with_disabled_hint(if idle { "Only a project Editor can share a layout with the project" } else { "Finish the open review first" })
.clicked()
                    {
                        let existing = record_revision(&listing, to, &record.name);
                        ask = Some(Request { scope: to, name: record.name.clone(), expected_revision: existing,
                            action: Action::Copy { from_scope: record.scope, from_name: record.name.clone(), from_revision: record.revision } });
                    }
                    let change_allowed = idle && (!shared || editor);
                    if ui.add_enabled(change_allowed, egui::Button::new(tr("Delete")))
.with_disabled_hint(if idle { "Only a project Editor can delete a layout shared with the project" } else { "Finish the open review first" })
.clicked()
                    {
                        ask = Some(Request { scope: record.scope, name: record.name.clone(), expected_revision: record.revision, action: Action::Delete });
                    }
                    if ui.add_enabled(change_allowed && !name.is_empty() && *name != record.name, egui::Button::new(tr("Rename to Layout name")))
.with_disabled_hint("Type a different Layout name above, then rename")
.clicked()
                    {
                        ask = Some(Request { scope: record.scope, name: record.name.clone(), expected_revision: record.revision, action: Action::Rename { to: name.clone() } });
                    }
                    ui.end_row();
                }
            });
        });
        if let Some(record) = open {
            *layout = record.layout.migrated();
            *name = record.name.clone();
            self.notice = Some(format!("Opened \"{}\" in the layout editor. Preview shows it in the Activities view; nothing was saved.", record.name));
            exit = Exit::Back;
        }
        crate::layout::button_strip(ui, |ui| {
            let can_name = !name.is_empty() && layout.validate().is_ok();
            if ui.add_enabled(idle && can_name, egui::Button::new(tr("Save to my layouts")).min_size(egui::vec2(crate::layout::STRIP_BUTTON, 0.)))
.with_disabled_hint("Give the layout a name and a valid setup first")
.clicked()
            {
                ask = Some(Request { scope: Scope::User, name: name.clone(), expected_revision: record_revision(&listing, Scope::User, name),
                    action: Action::Save { layout: layout.clone() } });
            }
            if ui.add_enabled(idle && can_name && editor, egui::Button::new(tr("Share with project…")).min_size(egui::vec2(crate::layout::STRIP_BUTTON, 0.)))
.with_disabled_hint(if editor { "Give the layout a name and a valid setup first" } else { "Viewers cannot change layouts shared with the project" })
.clicked()
            {
                ask = Some(Request { scope: Scope::Project, name: name.clone(), expected_revision: record_revision(&listing, Scope::Project, name),
                    action: Action::Save { layout: layout.clone() } });
            }
            if crate::layout::strip_button(ui, "Reload layouts").clicked() && !self.busy() {
                self.refresh(&ctx, client.clone(), id.clone());
            }
            if crate::layout::strip_button(ui, "All users and one user…").with_hint("Layouts for all users or handed to one user, set by a SAM administrator").clicked() {
                self.scopes_page = true;
            }
        });
        if let Some(request) = ask {
            self.send(&ctx, client.clone(), id.clone(), request);
        }
        if let Some(review) = &self.review {
            crate::layout::section(ui, "Review before saving", |ui| {
                ui.label(&review.preview.action);
                ui.label(trs(format!("Seen by: {}", review.preview.who_sees)));
                for line in &review.preview.settings {
                    ui.small(told(line));
                }
                if !review.preview.replaces.is_empty() {
                    ui.label(tr("This replaces:"));
                    for line in &review.preview.replaces {
                        ui.small(told(line));
                    }
                }
            });
            let mut approve = false;
            let mut cancel = false;
            crate::kit::row(ui, |ui| {
                let label = if review.request.scope == Scope::Project { "Approve and save shared layout" } else { "Approve and save layout" };
                approve = ui.add_enabled(!self.busy(), egui::Button::new(told(label))).clicked();
                cancel = ui.button(tr("Cancel review")).clicked();
            });
            if approve {
                let approval = PreviewCommit { request: review.request.clone(), preview_sha256: review.preview.preview_sha256.clone() };
                let (client, id) = (client.clone(), id.clone());
                self.start(&ctx, crate::jobs::job!(move { Reply::Commit(crate::jobs::wait!(client.commit_shared_layout(&id, &approval)).map_err(|e| plain(&e))) }));
            } else if cancel {
                self.review = None;
                self.notice = Some("Review cancelled. Nothing was saved.".into());
            }
        }
        if let Some(error) = &self.error {
            ui.colored_label(crate::theme::COPPER_TEXT, told(error));
        }
        if let Some(notice) = &self.notice {
            ui.small(told(notice));
        }
        ui.separator();
        crate::kit::row(ui, |ui| {
            if ui.button(tr("Back to the layout editor")).clicked() {
                exit = Exit::Back;
            }
            if ui.button(tr("Close")).clicked() {
                exit = Exit::Close;
            }
        });
        exit
    }
}

/// What the page asks of the dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Exit {
    Stay,
    Back,
    Close,
}

/// An in-process stand-in for the server's layout routes, for desktop tests. It decides every
/// request with the same `shared_layouts::plan` the server's store uses.
#[cfg(test)]
pub(crate) mod stand_in {
    use super::*;
    use sam_commands::shared_layouts::{self as sl, Actor, Standing};
    use sam_domain::workspace::ProjectDocument;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}};

    pub(crate) struct State {
        pub doc: ProjectDocument,
        pub project_id: String,
        pub book: Vec<Record>,
        /// token to (account, standing)
        pub accounts: Vec<(String, String, Standing)>,
        pub previews: usize,
        pub commits: usize,
        pub writes: usize,
        /// The Preview approvals the server has issued, newest last.
        pub last_preview: Option<String>,
    }

    pub(crate) struct Server {
        pub origin: String,
        pub state: Arc<Mutex<State>>,
        stop: Arc<AtomicBool>,
    }

    impl Drop for Server {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
            let _ = std::net::TcpStream::connect(self.origin.trim_start_matches("http://"));
        }
    }

    fn error(status: u16, kind: &str, message: &str, revision: Option<i64>) -> (u16, String) {
        (status, serde_json::json!({"error": kind, "message": message, "current_revision": revision}).to_string())
    }

    fn refused(r: sl::Refusal) -> (u16, String) {
        match r {
            sl::Refusal::NotAllowed(m) => error(403, "read_only", &m, None),
            sl::Refusal::Stale { current, message } => error(409, "layout_revision_conflict", &message, Some(current)),
            sl::Refusal::Invalid(m) => error(422, "invalid_edit", &m, None),
        }
    }

    fn book_for(s: &State, account: &str) -> Vec<Record> {
        s.book.iter().filter(|r| r.scope == Scope::Project || r.owner == account).cloned().collect()
    }

    fn handle(state: &Mutex<State>, line: &str, token: &str, body: &[u8]) -> (u16, String) {
        let mut s = state.lock().unwrap();
        let Some((account, standing)) = s.accounts.iter().find(|(t, ..)| t == token).map(|(_, a, st)| (a.clone(), *st)) else {
            return error(401, "unauthorized", "A valid SAM account token is required.", None);
        };
        let actor = Actor { account: account.clone(), standing };
        let path = line.split_whitespace().nth(1).unwrap_or("");
        let route = path.rsplit('/').next().unwrap_or("");
        let bad = || error(400, "bad_request", "Malformed request", None);
        match (line.split_whitespace().next().unwrap_or(""), route) {
            ("GET", "layouts") => {
                let role = if standing == Standing::Editor { "editor" } else { "viewer" };
                (200, serde_json::to_string(&Listing { project_id: s.project_id.clone(), account, role: role.into(), records: book_for(&s, &actor.account) }).unwrap())
            }
            ("POST", "layouts-preview") => {
                s.previews += 1;
                let Ok(request) = serde_json::from_slice::<Request>(body) else { return bad() };
                let book = book_for(&s, &actor.account);
                match sl::plan(&book, &actor, &s.doc, &request) {
                    Ok(plan) => {
                        let preview = sl::preview(&s.project_id, &actor, &request, &plan).unwrap();
                        s.last_preview = Some(preview.preview_sha256.clone());
                        (200, serde_json::to_string(&preview).unwrap())
                    }
                    Err(r) => refused(r),
                }
            }
            ("POST", "layouts") => {
                s.commits += 1;
                let Ok(approval) = serde_json::from_slice::<PreviewCommit<Request>>(body) else { return bad() };
                let request = approval.request;
                let book = book_for(&s, &actor.account);
                match sl::plan(&book, &actor, &s.doc, &request) {
                    Ok(plan) => {
                        let preview = sl::preview(&s.project_id, &actor, &request, &plan).unwrap();
                        if preview.preview_sha256 != approval.preview_sha256 {
                            return error(409, "preview_mismatch", "The server's result differs from the preview. Refresh, review the change again and then commit.", None);
                        }
                        s.writes += plan.writes.len();
                        sl::apply(&mut s.book, &plan.writes);
                        (200, serde_json::to_string(&sl::receipt(&plan)).unwrap())
                    }
                    Err(r) => refused(r),
                }
            }
            ("POST", "layouts-own") => {
                let Ok(request) = serde_json::from_slice::<Request>(body) else { return bad() };
                if sl::needs_review(&request) {
                    return error(422, "invalid_edit", "A layout shared with the project is saved only through Preview and Commit. Nothing was written.", None);
                }
                let book = book_for(&s, &actor.account);
                match sl::plan(&book, &actor, &s.doc, &request) {
                    Ok(plan) if sl::touches_reviewed_layout(&request, &plan.read) =>
                        error(422, "invalid_edit", "This layout change needs Preview and Commit.", None),
                    Ok(plan) => {
                        s.writes += plan.writes.len();
                        sl::apply(&mut s.book, &plan.writes);
                        (200, serde_json::to_string(&sl::receipt(&plan)).unwrap())
                    }
                    Err(r) => refused(r),
                }
            }
            _ => error(404, "not_found", "No such route.", None),
        }
    }

    pub(crate) fn start(doc: ProjectDocument, accounts: Vec<(&str, &str, Standing)>) -> Server {
        let project_id = doc.input.project.id.clone();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let state = Arc::new(Mutex::new(State {
            doc, project_id, book: Vec::new(),
            accounts: accounts.into_iter().map(|(t, a, s)| (t.to_owned(), a.to_owned(), s)).collect(),
            previews: 0, commits: 0, writes: 0, last_preview: None,
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let (shared, halt) = (state.clone(), stop.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                if halt.load(Ordering::SeqCst) {
                    return;
                }
                let Ok(mut stream) = stream else { continue };
                let mut bytes = Vec::new();
                let mut chunk = [0u8; 8192];
                let (head_end, length) = loop {
                    let n = stream.read(&mut chunk).unwrap_or(0);
                    if n == 0 {
                        break (bytes.len(), 0);
                    }
                    bytes.extend_from_slice(&chunk[..n]);
                    if let Some(end) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&bytes[..end]).to_ascii_lowercase();
                        let length = head.lines().find_map(|l| l.strip_prefix("content-length: ")).map_or(0, |v| v.trim().parse::<usize>().unwrap_or(0));
                        break (end + 4, length);
                    }
                };
                while bytes.len() < head_end + length {
                    let n = stream.read(&mut chunk).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    bytes.extend_from_slice(&chunk[..n]);
                }
                let head = String::from_utf8_lossy(&bytes[..head_end.min(bytes.len())]).to_string();
                let line = head.lines().next().unwrap_or("").to_string();
                let token = head.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("authorization: bearer ").map(str::to_owned)).unwrap_or_default();
                let body = bytes.get(head_end..).unwrap_or(&[]);
                let (status, json) = handle(&shared, &line, token.trim(), body);
                let reply = format!("HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{json}", json.len());
                let _ = stream.write_all(reply.as_bytes());
            }
        });
        Server { origin, state, stop }
    }
}
