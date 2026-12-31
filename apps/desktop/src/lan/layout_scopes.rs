//! Layouts for all users and layouts handed to one user (SAM's own layout scopes, INTERFACE-013),
//! a page of the layout dialog in a shared project. Everyone signed in sees the layouts available to
//! all users and the ones handed to them and can Open one into the editor; only a SAM administrator
//! changes them, through the server's Preview and Commit. A SAM PLF file can be exported (what you
//! see) or imported (administrator, reviewed first). Each call runs on its own thread so the dialog
//! never blocks. Layouts never change project data. The standard layout sharing was never observed, so
//! this claims no parity.
use crate::lang::{told, tr, trs};
use crate::theme::HintResponse;
use eframe::egui;
use sam_commands::lan::PreviewCommit;
use sam_domain::layout_scopes::{Change, Listing, Preview, Receipt, Record, Request, Scope};
use sam_domain::layouts::ActivityLayout;
use sam_domain::plf::LayoutView;
use sam_lan_client::Client;
use std::sync::mpsc::{Receiver, TryRecvError};

/// The biggest PLF file the page will read, the same limit the file format has.
const MAX_FILE: u64 = 4 << 20;

#[derive(Debug)]
enum Reply {
    List(Result<Listing, String>),
    /// A review, or the plain reason there is none (a bad file, a refusal). Nothing is written either way.
    Preview(Result<(Request, Preview), String>),
    Commit(Result<Receipt, String>),
    Exported(Result<String, String>),
}

#[derive(Debug)]
struct Review {
    request: Request,
    preview: Preview,
}

/// Where the page sends the dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ScopeExit {
    Stay,
    /// Back to the Shared layouts page.
    Shared,
    /// Back to the layout editor (a layout was opened into it).
    Editor,
    Close,
}

/// The page's state. Lives and dies with the layout dialog.
#[derive(Debug)]
pub(crate) struct Panel {
    listing: Option<Listing>,
    rx: Option<Receiver<Reply>>,
    review: Option<Review>,
    notice: Option<String>,
    error: Option<String>,
    asked: bool,
    scope: Scope,
    account: String,
    file_path: String,
}

impl Default for Panel {
    fn default() -> Self {
        Self {
            listing: None, rx: None, review: None, notice: None, error: None, asked: false,
            scope: Scope::Global, account: String::new(), file_path: String::new(),
        }
    }
}

/// The revision of a layout in a scope (0 when there is none), the number a Save must carry.
pub(crate) fn record_revision(listing: &Listing, scope: Scope, account: &str, name: &str) -> i64 {
    listing.records.iter()
.find(|r| r.scope == scope && r.account == account && r.view == LayoutView::Activities && r.name == name)
.map_or(0, |r| r.revision)
}

/// The account a request names: none for all users, the typed account for one user.
fn target_account(scope: Scope, typed: &str) -> String {
    if scope == Scope::Global { String::new() } else { typed.trim().to_owned() }
}

/// Save the draft layout into a scope, at the revision the listing last showed.
pub(crate) fn save_request(listing: &Listing, scope: Scope, typed_account: &str, name: &str, layout: &ActivityLayout) -> Request {
    let account = target_account(scope, typed_account);
    let expected_revision = record_revision(listing, scope, &account, name);
    Request {
        scope,
        account,
        change: Change::Save { view: LayoutView::Activities, name: name.to_owned(), expected_revision, layout: layout.clone() },
    }
}

/// Delete one listed layout at the revision shown.
pub(crate) fn delete_request(record: &Record) -> Request {
    Request {
        scope: record.scope,
        account: record.account.clone(),
        change: Change::Delete { view: record.view, name: record.name.clone(), expected_revision: record.revision },
    }
}

/// The words of a receipt.
pub(crate) fn receipt_words(receipt: &Receipt) -> String {
    let who = sam_lan_client::layouts::scope_label(receipt.scope, &receipt.account);
    let names = receipt.names.join(", ");
    if receipt.writes == 1 { format!("1 layout written for {who}: {names}.") } else { format!("{} layouts written for {who}: {names}.", receipt.writes) }
}

/// Read a PLF file (at most 4 MiB) and build the import request from it, or say plainly why not.
fn read_import(scope: Scope, account: &str, path: &str) -> Result<Request, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("Could not read {path}: {e}"))?;
    if meta.len() > MAX_FILE {
        return Err(format!("A layout file is at most {} MiB.", MAX_FILE >> 20));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("Could not read {path}: {e}"))?;
    sam_lan_client::layouts::import_request(scope, account, &bytes)
}

/// Write bytes to a new file through the shared safe writer (temporary name, then rename; an existing file is never
/// overwritten; a name Windows would misread is refused).
fn write_new(path: &str, bytes: &[u8]) -> Result<(), String> {
    sam_domain::safe_files::write_new(std::path::Path::new(path), bytes)
}

impl Panel {
    fn busy(&self) -> bool {
        self.rx.is_some()
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn start(&mut self, ctx: &egui::Context, job: impl FnOnce() -> Reply + Send + 'static) {
        match crate::jobs::spawn("sam-layout-scopes", ctx, job) {
            Ok(rx) => self.rx = Some(rx),
            Err(error) => self.error = Some(format!("Could not start the layouts request: {error}")),
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn start(&mut self, ctx: &egui::Context, job: impl std::future::Future<Output = Reply> + 'static) {
        match crate::jobs::spawn("sam-layout-scopes", ctx, job) {
            Ok(rx) => self.rx = Some(rx),
            Err(error) => self.error = Some(format!("Could not start the layouts request: {error}")),
        }
    }

    fn refresh(&mut self, ctx: &egui::Context, client: Client) {
        self.start(ctx, crate::jobs::job!(move { Reply::List(crate::jobs::wait!(client.layout_scopes()).map_err(|e| e.to_string())) }));
    }

    fn poll(&mut self, ctx: &egui::Context, client: &Client) {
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
            Reply::Preview(Ok((request, preview))) => {
                self.error = None;
                self.review = Some(Review { request, preview });
            }
            Reply::Preview(Err(error)) => {
                self.review = None;
                self.error = Some(error);
                reload = true;
            }
            Reply::Commit(Ok(receipt)) => {
                self.review = None;
                self.error = None;
                self.notice = Some(receipt_words(&receipt));
                reload = true;
            }
            Reply::Commit(Err(error)) => {
                self.review = None;
                self.error = Some(error);
                reload = true;
            }
            Reply::Exported(Ok(path)) => {
                self.error = None;
                self.notice = Some(format!("The layouts you see were written to {path}."));
            }
            Reply::Exported(Err(error)) => self.error = Some(error),
        }
        if reload {
            self.refresh(ctx, client.clone());
        }
    }

    fn preview(&mut self, ctx: &egui::Context, client: Client, request: Request) {
        self.notice = None;
        self.error = None;
        self.start(ctx, crate::jobs::job!(move {
            Reply::Preview(crate::jobs::wait!(client.preview_layout_scope(&request)).map(|p| (request, p)).map_err(|e| e.to_string()))
        }));
    }

    /// Read a PLF file, check it whole, then ask the server to review the import.
    fn import(&mut self, ctx: &egui::Context, client: Client) {
        self.notice = None;
        self.error = None;
        let (scope, account, path) = (self.scope, target_account(self.scope, &self.account), self.file_path.trim().to_owned());
        self.start(ctx, crate::jobs::job!(move {
            Reply::Preview(match read_import(scope, &account, &path) {
                Ok(request) => {
                    crate::jobs::wait!(client.preview_layout_scope(&request)).map(|p| (request, p)).map_err(|e| e.to_string())
                }
                Err(error) => Err(error),
            })
        }));
    }

    /// Write what this account sees to a new file.
    fn export(&mut self, ctx: &egui::Context, client: Client) {
        self.notice = None;
        self.error = None;
        let path = self.file_path.trim().to_owned();
        self.start(ctx, crate::jobs::job!(move {
            let result = match crate::jobs::wait!(client.layout_scopes_plf()).map_err(|e| e.to_string()) {
                Ok(bytes) => write_new(&path, &bytes).map(|()| path.clone()),
                Err(error) => Err(error),
            };
            Reply::Exported(result)
        }));
    }

    /// Draw the page. `name` and `layout` are the dialog's draft: Open loads a layout into them and Save sends them.
    pub(crate) fn show(&mut self, client: &Client, origin: &str, ui: &mut egui::Ui, name: &mut String, layout: &mut ActivityLayout) -> ScopeExit {
        let ctx = ui.ctx().clone();
        self.poll(&ctx, client);
        if !self.asked {
            self.asked = true;
            self.refresh(&ctx, client.clone());
        }
        crate::theme::heading(ui, "Layouts for all users and for one user");
        let mut exit = ScopeExit::Stay;
        let Some(listing) = self.listing.clone() else {
            match &self.error {
                Some(error) => ui.colored_label(crate::theme::COPPER_TEXT, told(error)),
                None => ui.label(tr("Loading the layouts…")),
            };
            if ui.button(tr("Reload layouts")).clicked() && !self.busy() {
                self.refresh(&ctx, client.clone());
            }
            if ui.button(tr("Back to shared layouts")).clicked() {
                exit = ScopeExit::Shared;
            }
            return exit;
        };
        let admin = listing.administrator;
        let role = if admin { "SAM administrator" } else { "not an administrator" };
        crate::sign_in_ui::signed_line(ui, origin, Some(&listing.account), Some(role));
        ui.small(tr("Layouts change how the project looks. The server checks each layout change before saving it."));
        if !admin {
            ui.colored_label(
                crate::theme::COPPER_TEXT,
                tr("Only a SAM administrator changes these layouts. You can open them and export them."),
);
        }
        let idle = !self.busy() && self.review.is_none();
        let mut ask: Option<Request> = None;
        let mut open: Option<Record> = None;
        egui::ScrollArea::vertical().id_salt("layout-scope-list").max_height(140.).show(ui, |ui| {
            crate::layout::table_grid("layout-scope-grid").striped(true).show(ui, |ui| {
                if listing.records.is_empty() {
                    ui.label(tr("No layouts are available to all users or handed to you."));
                    ui.end_row();
                }
                for record in &listing.records {
                    ui.label(told(sam_lan_client::layouts::scope_label(record.scope, &record.account)));
                    ui.label(trs(format!("{} (by {})", record.name, record.updated_by)));
                    if ui.button(tr("Open")).with_hint(format!("Load {} into the editor", record.name)).clicked() {
                        open = Some(record.clone());
                    }
                    if ui.add_enabled(idle && admin, egui::Button::new(tr("Delete")))
.with_disabled_hint(if admin { "Finish the open review first" } else { "Only a SAM administrator can delete these layouts" })
.clicked()
                    {
                        ask = Some(delete_request(record));
                    }
                    ui.end_row();
                }
            });
        });
        if let Some(record) = open {
            *layout = record.layout.migrated();
            *name = record.name.clone();
            self.notice = Some(format!(
                "Opened \"{}\" in the layout editor. Preview shows it in the Activities view; nothing was saved.",
                record.name
));
            exit = ScopeExit::Editor;
        }
        ui.separator();
        crate::dialogs::text_field(ui, "File path", &mut self.file_path);
        if admin {
            ui.strong(tr("Save the editor's layout, or import a file"));
            crate::kit::row(ui, |ui| {
                ui.radio_value(&mut self.scope, Scope::Global, tr("All users"));
                ui.radio_value(&mut self.scope, Scope::Account, tr("One user"));
            });
            if self.scope == Scope::Account {
                crate::dialogs::text_field(ui, "Account", &mut self.account);
            }
            let account_ok = self.scope == Scope::Global || !self.account.trim().is_empty();
            crate::dialogs::text_field(ui, "Layout name", name);
            let can_save = idle && account_ok && !name.is_empty() && layout.validate().is_ok();
            crate::layout::button_strip(ui, |ui| {
                if ui.add_enabled(can_save, egui::Button::new(tr("Save layout…")).min_size(egui::vec2(crate::layout::STRIP_BUTTON, 0.)))
.with_disabled_hint("Choose who gets it, give the layout a name and a valid setup first")
.clicked()
                {
                    ask = Some(save_request(&listing, self.scope, &self.account, name, layout));
                }
                if ui.add_enabled(idle && account_ok && !self.file_path.trim().is_empty(), egui::Button::new(tr("Import file…")).min_size(egui::vec2(crate::layout::STRIP_BUTTON, 0.)))
.with_disabled_hint("Type the path of a SAM layout file and choose who gets it")
.clicked()
                {
                    self.import(&ctx, client.clone());
                }
            });
        }
        if ui.add_enabled(idle && !self.file_path.trim().is_empty(), egui::Button::new(tr("Export what I see to a new file")))
.with_disabled_hint("Type the path of a new file")
.clicked()
        {
            self.export(&ctx, client.clone());
        }
        if let Some(request) = ask {
            self.preview(&ctx, client.clone(), request);
        }
        if let Some(review) = &self.review {
            crate::layout::section(ui, "Review before saving", |ui| {
                for line in &review.preview.lines {
                    ui.small(told(line));
                }
            });
            let mut approve = false;
            let mut cancel = false;
            crate::kit::row(ui, |ui| {
                approve = ui.add_enabled(!self.busy(), egui::Button::new(tr("Approve and save"))).clicked();
                cancel = ui.button(tr("Cancel review")).clicked();
            });
            if approve {
                let approval = PreviewCommit { request: review.request.clone(), preview_sha256: review.preview.preview_sha256.clone() };
                let client = client.clone();
                self.start(&ctx, crate::jobs::job!(move { Reply::Commit(crate::jobs::wait!(client.commit_layout_scope(&approval)).map_err(|e| e.to_string())) }));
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
            if ui.button(tr("Reload layouts")).clicked() && !self.busy() {
                self.refresh(&ctx, client.clone());
            }
            if ui.button(tr("Back to shared layouts")).clicked() {
                exit = ScopeExit::Shared;
            }
            if ui.button(tr("Close")).clicked() {
                exit = ScopeExit::Close;
            }
        });
        exit
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(scope: Scope, account: &str, name: &str, revision: i64) -> Record {
        Record {
            scope, account: account.into(), view: LayoutView::Activities, name: name.into(),
            revision, updated_by: "admin".into(), layout: ActivityLayout::default(),
        }
    }

    fn listing() -> Listing {
        Listing {
            account: "ana".into(),
            administrator: true,
            records: vec![record(Scope::Global, "", "Shared view", 3), record(Scope::Account, "ana", "Shared view", 1)],
        }
    }

    #[test]
    fn a_save_carries_the_revision_of_its_own_scope() {
        let layout = ActivityLayout::default();
        let all = save_request(&listing(), Scope::Global, "ignored", "Shared view", &layout);
        let one = save_request(&listing(), Scope::Account, " ana ", "Shared view", &layout);
        let Change::Save { expected_revision: all_rev, .. } = all.change else { panic!("a save") };
        let Change::Save { expected_revision: one_rev, .. } = one.change else { panic!("a save") };
        assert_eq!((all.account.as_str(), all_rev), ("", 3), "all users names no account");
        assert_eq!((one.account.as_str(), one_rev), ("ana", 1));
    }

    #[test]
    fn a_new_name_is_created_at_revision_zero() {
        let request = save_request(&listing(), Scope::Global, "", "Another", &ActivityLayout::default());
        let Change::Save { expected_revision, .. } = request.change else { panic!("a save") };
        assert_eq!(expected_revision, 0);
    }

    #[test]
    fn a_delete_carries_the_revision_shown() {
        let request = delete_request(&record(Scope::Account, "ana", "Shared view", 4));
        assert_eq!((request.scope, request.account.as_str()), (Scope::Account, "ana"));
        let Change::Delete { name, expected_revision, .. } = request.change else { panic!("a delete") };
        assert_eq!((name.as_str(), expected_revision), ("Shared view", 4));
    }

    #[test]
    fn a_receipt_is_worded_with_its_scope_and_names() {
        let receipt = Receipt { scope: Scope::Account, account: "ana".into(), names: vec!["A".into(), "B".into()], writes: 2 };
        assert_eq!(receipt_words(&receipt), "2 layouts written for Handed to ana: A, B.");
        let one = Receipt { scope: Scope::Global, account: String::new(), names: vec!["A".into()], writes: 1 };
        assert_eq!(receipt_words(&one), "1 layout written for All users: A.");
    }

    #[test]
    fn a_file_is_never_overwritten_and_a_bad_file_is_refused_whole() {
        let dir = std::env::temp_dir().join(format!("sam-layout-scopes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("scratch folder");
        let path = dir.join("out.plf");
        let path = path.to_str().expect("utf-8 path");
        write_new(path, b"first").expect("a new file is written");
        assert!(write_new(path, b"second").is_err(), "an existing file is refused");
        assert_eq!(std::fs::read(path).expect("read back"), b"first");
        assert!(read_import(Scope::Global, "", path).is_err(), "text that is not a layout file is refused");
        assert!(read_import(Scope::Global, "", dir.join("missing.plf").to_str().expect("utf-8 path")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
