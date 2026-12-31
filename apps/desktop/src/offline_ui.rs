//! The Work Offline window (Admin > Work Offline...): deliberate offline shared editing (ADMINISTRATION-019, SAM only).
//! SAM's own server and cache; the database Cloud Connect "Work Offline" behaviour is documented but not captured, so
//! no parity is claimed. The rules are `sam_storage::offline` (cache file, offline sign-in, allowed and unavailable
//! operations, reconciliation) and the server's offline routes through `sam_lan_client`; this window only gathers
//! the inputs and shows the plain sentences. Each call runs on its own thread so the window never blocks. The account
//! token is SAM_LAN_TOKEN (as everywhere in the planner); the account name is typed because the cache is signed in to
//! by account and token after a restart, with no server.
//! The edited copy is an editable workspace beside a copy file (the same shape as a check-out): Open Edit Workspace
//! writes it from the cache and opens it, Save Edits puts its project back into the cache, Reconnect reconciles.
use crate::lang::{told, tr};
use crate::app::{Action, App};
use eframe::egui;
use sam_lan_client::{Client, offline::WireConflict};
use sam_storage::{
    checkout_copy::CheckoutCopy,
    offline::{self, OfflineCache, Operation, SignIn},
};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Step {
    Status,
    Take,
    SignIn,
    Show,
    OpenEdit,
    SaveEdits,
    Reconnect,
    Cancel,
    AdminList,
    AdminProject(bool),
    AdminAccount(bool),
}

#[derive(Clone, Debug)]
struct Target {
    server: String,
    project: String,
    account: String,
    folder: PathBuf,
    copy: PathBuf,
    choices: String,
    admin_id: String,
}

struct Done {
    message: String,
    open_workspace: Option<PathBuf>,
}

fn say(message: impl Into<String>) -> Result<Done, String> {
    Ok(Done { message: message.into(), open_workspace: None })
}

fn token() -> Result<String, String> {
    std::env::var("SAM_LAN_TOKEN").map_err(|_| "SAM_LAN_TOKEN must be set to this SAM account's token.".to_string())
}

fn need<'a>(value: &'a str, what: &str) -> Result<&'a str, String> {
    let value = value.trim();
    if value.is_empty() { Err(format!("Type the {what}.")) } else { Ok(value) }
}

fn signed_in(target: &Target) -> Result<OfflineCache, String> {
    let (server, id, account) = (need(&target.server, "SAM Server")?, need(&target.project, "project ID")?, need(&target.account, "account name")?);
    let cache = OfflineCache::read(&target.folder, server, id)?
.ok_or_else(|| format!("There is no offline copy of {id} from {server}. Take one while online with Take Offline Copy."))?;
    match cache.sign_in(account, &token()?) {
        SignIn::Ok => Ok(cache),
        other => Err(OfflineCache::sign_in_sentence(&other).to_owned()),
    }
}

fn operations_text(rows: impl Iterator<Item = (String, bool)>) -> String {
    rows.map(|(label, ok)| format!("{} {label}", if ok { "Works offline:" } else { "Needs the server:" })).collect::<Vec<_>>().join("\n")
}

fn conflicts_text(conflicts: &[WireConflict]) -> String {
    conflicts.iter().map(|c| format!("\n{} - {}", c.path, c.sentence)).collect()
}

fn parse_choices(text: &str) -> Result<BTreeMap<String, offline::Side>, String> {
    let mut raw = BTreeMap::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let (path, side) = line.rsplit_once('=').ok_or_else(|| format!("{line} is not PATH=mine or PATH=theirs."))?;
        raw.insert(path.trim().to_owned(), side.trim().to_owned());
    }
    offline::parse_choices(&raw)
}

fn listing_text(listing: &sam_lan_client::offline::OfflineAdminListing) -> String {
    let join = |v: &[String]| if v.is_empty() { "none".to_owned() } else { v.join(", ") };
    let mut text = format!("Projects enabled: {}. Accounts enabled: {}.", join(&listing.projects), join(&listing.accounts));
    for s in &listing.sessions {
        text.push_str(&format!("\nOpen offline session: {} by {} from revision {}.", s.project_id, s.account_id, s.base_revision));
    }
    text
}

fn run(target: &Target, step: Step) -> Result<Done, String> {
    let server = target.server.trim();
    let fail = |e: sam_lan_client::RequestError| e.to_string();
    match step {
        Step::AdminList | Step::AdminProject(_) | Step::AdminAccount(_) => {
            let client = Client::from_env(need(server, "SAM Server")?)?;
            let listing = match step {
                Step::AdminProject(on) => client.admin_offline_project(need(&target.admin_id, "project ID to change")?, on),
                Step::AdminAccount(on) => client.admin_offline_account(need(&target.admin_id, "account to change")?, on),
                _ => client.admin_offline(),
            }
.map_err(fail)?;
            say(listing_text(&listing))
        }
        Step::Status => {
            let id = need(&target.project, "project ID")?;
            let status = Client::from_env(need(server, "SAM Server")?)?.offline_status(id).map_err(fail)?;
            let mut text = format!(
                "{id} is at revision {}. Offline editing: project {}; this account {}.",
                status.revision,
                if status.project_enabled { "enabled" } else { "not enabled" },
                if status.account_eligible { "eligible" } else { "not eligible" }
);
            match status.session_base_revision {
                Some(base) => text.push_str(&format!("\nYou have an offline session open from revision {base}.")),
                None if status.can_work_offline => text.push_str("\nYou can take an offline copy."),
                None => text.push_str("\nYou cannot work offline on this project; ask an administrator to enable the project and your account."),
            }
            text.push('\n');
            text.push_str(&operations_text(status.operations.iter().map(|o| (o.label.clone(), o.available_offline))));
            for h in &status.history {
                text.push_str(&format!(
                    "\nReconciled by {}: copy from revision {}, project was at {}, saved as {}; {} offline changes, {} conflicts settled.{}",
                    h.account, h.base_revision, h.head_before, h.saved_revision, h.offline_changes, h.conflicts_settled.len(),
                    conflicts_text(&h.conflicts_settled)
));
            }
            say(text)
        }
        Step::Take => {
            let (server, id, account) = (need(server, "SAM Server")?, need(&target.project, "project ID")?, need(&target.account, "account name")?);
            let token = token()?;
            if OfflineCache::read(&target.folder, server, id)?.is_some() {
                return Err(format!("There is already an offline copy of {id}. Reconnect or cancel it first; taking another would lose its offline edits."));
            }
            let started = Client::from_env(server)?.offline_start(id).map_err(fail)?;
            let cache = OfflineCache::new(server, account, &token, started.base_revision, started.project.state);
            let path = cache.write(&target.folder).map_err(|e| format!("{e} The offline session is open on the server; use Cancel Offline to give it up."))?;
            say(format!(
                "Took an offline copy of {id} at revision {} into {}.\nUnavailable while offline:\n{}",
                started.base_revision,
                path.display(),
                operations_text(started.operations.iter().filter(|o| !o.available_offline).map(|o| (o.label.clone(), false)))
))
        }
        Step::SignIn => {
            let cache = signed_in(target)?;
            say(format!(
                "{} Copy taken at revision {}; {}.",
                OfflineCache::sign_in_sentence(&SignIn::Ok),
                cache.base_revision,
                if cache.edited { "edited offline" } else { "not edited yet" }
))
        }
        Step::Show => {
            let cache = signed_in(target)?;
            say(format!(
                "Offline copy of {}: taken at revision {}, {}. Projects in the copy: {}.\n{}",
                cache.project_id,
                cache.base_revision,
                if cache.edited { "edited offline" } else { "not edited yet" },
                cache.scope.join(", "),
                operations_text(Operation::ALL.iter().map(|o| (o.label().to_owned(), offline::check_operation(*o).is_ok())))
))
        }
        Step::OpenEdit => {
            let cache = signed_in(target)?;
            if target.copy.as_os_str().is_empty() {
                return Err("Type the copy file to write.".into());
            }
            if target.copy.exists() {
                return Err(format!("{} already exists. Choose a new file name; nothing was written.", target.copy.display()));
            }
            let copy = CheckoutCopy::new(Some(server.to_owned()), cache.base_revision, cache.working.clone());
            copy.write_new(&target.copy)?;
            let work = copy.create_work(&target.copy)?;
            Ok(Done {
                message: format!("Opened the offline copy of {} for editing in {}. Save Edits puts your changes back into the offline cache.", cache.project_id, work.display()),
                open_workspace: Some(work),
            })
        }
        Step::SaveEdits => {
            let mut cache = signed_in(target)?;
            let copy = CheckoutCopy::read(&target.copy)?;
            copy.require_origin(Some(server))?;
            if copy.project_id != cache.project_id || copy.base_revision != cache.base_revision {
                return Err("This copy file was not made from this offline copy. Nothing was saved.".into());
            }
            let (state, _) = copy.state_to_check_in(&target.copy)?;
            cache.edit(state)?;
            let path = cache.write(&target.folder)?;
            say(format!("Saved the edited copy to the offline cache {}. Reconnect when you are back online.", path.display()))
        }
        Step::Reconnect => {
            let cache = signed_in(target)?;
            let choices = parse_choices(&target.choices)?;
            let client = Client::from_env(server)?;
            let older_server = client.reconnect_server_warning(&cache.working, cache.base_revision);
            let answer = client
.offline_reconnect(&cache.project_id, cache.base_revision, &cache.working, &choices)
.map_err(fail)?;
            if answer.reconciled {
                OfflineCache::remove(&target.folder, server, &cache.project_id)?;
                let warning = older_server.filter(|_| !answer.changed_nothing()).map(|text| format!("\nWarning: {text}")).unwrap_or_default();
                say(format!(
                    "{}{}\n{} Open the project again to see it.{warning}",
                    answer.sentence,
                    conflicts_text(&answer.conflicts),
                    answer.closing_line(&cache.project_id)
))
            } else {
                let lines: String = answer.unresolved.iter().map(|p| format!("\n{p}=mine  or  {p}=theirs")).collect();
                say(format!(
                    "{}{}\nNothing was saved and the offline cache is kept. Put one line for each of these in the Choices box, then Reconnect again:{lines}",
                    answer.sentence,
                    conflicts_text(&answer.conflicts)
))
            }
        }
        Step::Cancel => {
            let cache = signed_in(target)?;
            let cancelled = Client::from_env(server)?.offline_cancel(&cache.project_id).map_err(fail)?.cancelled;
            OfflineCache::remove(&target.folder, server, &cache.project_id)?;
            say(format!(
                "{} The offline copy and its edits were removed; the shared project is untouched.",
                if cancelled { "The offline session was closed." } else { "The server had no open offline session." }
))
        }
    }
}

fn start(ctx: &egui::Context, target: Target, step: Step) -> Result<Receiver<Result<Done, String>>, String> {
    let (tx, rx) = mpsc::channel();
    let context = ctx.clone();
    std::thread::Builder::new()
.name("sam-work-offline".into())
.spawn(move || {
            let _ = tx.send(run(&target, step));
            context.request_repaint();
        })
.map_err(|error| format!("Could not start the offline request: {error}"))?;
    Ok(rx)
}

#[derive(Debug)]
pub(crate) struct WorkOffline {
    server: String,
    project: String,
    account: String,
    folder: String,
    copy: String,
    choices: String,
    admin_id: String,
    status: Option<String>,
    waiting: Option<Receiver<Result<Done, String>>>,
    open_workspace: Option<PathBuf>,
}

impl WorkOffline {
    pub(crate) fn new(app: &App) -> Self {
        let (server, shared_id) = app.lan.target();
        let server = crate::sign_in_ui::initial_server(server);
        let folder = app.workspace_path.parent().map(Path::to_path_buf).unwrap_or_default();
        let copy = if shared_id.is_empty() { String::new() } else { folder.join(format!("{shared_id}-offline.json")).display().to_string() };
        Self {
            server,
            project: shared_id,
            account: std::env::var("SAM_LAN_ACCOUNT").unwrap_or_default(),
            folder: folder.join("offline-cache").display().to_string(),
            copy,
            choices: String::new(),
            admin_id: String::new(),
            status: None,
            waiting: None,
            open_workspace: None,
        }
    }

    fn target(&self) -> Target {
        Target {
            server: self.server.trim().to_owned(),
            project: self.project.trim().to_owned(),
            account: self.account.trim().to_owned(),
            folder: PathBuf::from(self.folder.trim()),
            copy: PathBuf::from(self.copy.trim()),
            choices: self.choices.clone(),
            admin_id: self.admin_id.trim().to_owned(),
        }
    }

    /// The editing workspace Open Edit Workspace just wrote, for the app to open once this window closes.
    pub(crate) fn take_action(&mut self) -> Option<Action> {
        self.open_workspace.take().map(|path| Action::Workspace(path, false))
    }

    pub(crate) fn show(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Work Offline");
        crate::sign_in_ui::status(ui, &self.server);
        let mut outcome = None;
        if let Some(receiver) = &self.waiting {
            match receiver.try_recv() {
                Ok(result) => {
                    self.waiting = None;
                    outcome = Some(result.map(|done| {
                        self.status = Some(done.message.clone());
                        self.open_workspace = done.open_workspace;
                        done.message
                    }));
                    if self.open_workspace.is_some() {
                        return (true, outcome);
                    }
                }
                Err(TryRecvError::Empty) => {
                    ui.label(tr("Contacting the project…"));
                    ctx.request_repaint_after(std::time::Duration::from_millis(50));
                    return (false, None);
                }
                Err(TryRecvError::Disconnected) => {
                    self.waiting = None;
                    outcome = Some(Err("The offline request stopped. Check the status and try again.".into()));
                }
            }
        }
        ui.label(
            tr("Take a copy of a shared project away while an administrator has enabled offline editing for the project and \
             your account. Sign In to Copy checks your offline copy with your account and token, even without a server. Edit it, \
             then Reconnect: changes to different things merge, changes to the same thing are listed and nothing is saved \
             until you choose yours or the shared project's. Opening other projects, locks, server administration and \
             other users' history need the server."),
);
        for (text, value, width) in [
            ("SAM Server", &mut self.server, 480.),
            ("Project ID", &mut self.project, 320.),
            ("Account name", &mut self.account, 320.),
            ("Offline cache folder", &mut self.folder, 480.),
            ("Edit copy file", &mut self.copy, 480.),
        ] {
            let label = ui.label(told(text));
            ui.add(egui::TextEdit::singleline(value).desired_width(crate::kit::within(ui, width))).labelled_by(label.id);
        }
        let label = ui.label(tr("Choices after a conflict (one line each: PATH=mine or PATH=theirs)"));
        ui.add(egui::TextEdit::multiline(&mut self.choices).desired_rows(2).desired_width(crate::kit::within(ui, 480.))).labelled_by(label.id);
        if let Some(status) = &self.status {
            ui.label(told(status.as_str()));
        }
        let idle = self.waiting.is_none();
        let mut chosen = None;
        crate::layout::button_strip(ui, |ui| {
            for (label, step) in [
                ("Check Status", Step::Status),
                ("Take Offline Copy", Step::Take),
                ("Sign In to Copy", Step::SignIn),
                ("Show Copy", Step::Show),
                ("Open Edit Workspace", Step::OpenEdit),
                ("Save Edits", Step::SaveEdits),
                ("Reconnect", Step::Reconnect),
                ("Cancel Offline", Step::Cancel),
            ] {
                if ui.add_enabled(idle, crate::kit::cmd(label)).clicked() {
                    chosen = Some(step);
                }
            }
        });
        crate::kit::rule(ui);
        ui.label(tr("Administrator: enable offline editing"));
        let label = ui.label(tr("Project ID or account to change"));
        ui.add(egui::TextEdit::singleline(&mut self.admin_id).desired_width(crate::kit::within(ui, crate::layout::W_LONG))).labelled_by(label.id);
        crate::layout::button_strip(ui, |ui| {
            for (label, step) in [
                ("List Enabled", Step::AdminList),
                ("Enable Project", Step::AdminProject(true)),
                ("Disable Project", Step::AdminProject(false)),
                ("Enable Account", Step::AdminAccount(true)),
                ("Disable Account", Step::AdminAccount(false)),
            ] {
                if ui.add_enabled(idle, crate::kit::cmd(label)).clicked() {
                    chosen = Some(step);
                }
            }
        });
        let close = crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked();
        if let Some(step) = chosen {
            match start(ctx, self.target(), step) {
                Ok(receiver) => self.waiting = Some(receiver),
                Err(error) => outcome = Some(Err(error)),
            }
        }
        (close, outcome)
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_read_one_per_line_and_refuse_an_unknown_word() {
        let parsed = parse_choices("/a/b=mine\n\n /c = theirs \n").unwrap();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed["/c"], offline::Side::Theirs);
        assert!(parse_choices("/a=both").is_err());
        assert!(parse_choices("no equals sign").is_err());
    }

    #[test]
    fn every_operation_has_a_sentence_and_only_the_cache_ones_work() {
        let works: Vec<_> = Operation::ALL.iter().filter(|o| offline::check_operation(**o).is_ok()).map(|o| o.id()).collect();
        assert_eq!(works, ["read-cached-project", "edit-cached-project", "save-to-cache"]);
        let text = operations_text(Operation::ALL.iter().map(|o| (o.label().to_owned(), offline::check_operation(*o).is_ok())));
        assert_eq!(text.lines().count(), Operation::ALL.len());
    }

    #[test]
    fn a_step_with_no_server_or_cache_says_what_to_type() {
        let target = Target {
            server: String::new(), project: String::new(), account: String::new(),
            folder: PathBuf::from("no-such-folder"), copy: PathBuf::new(), choices: String::new(), admin_id: String::new(),
        };
        // The project ID is asked for first, then the server.
        let error = run(&target, Step::Status).err().unwrap();
        assert!(error.contains("SAM Server") || error.contains("project ID"), "{error}");
        let error = run(&target, Step::Show).err().unwrap();
        assert!(error.contains("SAM Server") || error.contains("project ID"), "{error}");
    }
}
