//! File > Open Shared Project... (SAM's own shared server; design\0.4\SHARED-SERVER.md, 4 Dec 2026): the server, who is
//! signed in, the projects this account can open as the server's EPS tree (Project ID, name, status, data date, your
//! access), and Open. Built on the 0.4 kit: the list panel at the left, the command column at the right. The list reads
//! itself when the window opens; Sign In opens its own window and comes back here.
use crate::lang::{told, tr, trs};
use crate::app::{Action, App};
use crate::dialogs::Dialog;
use crate::kit::{self, Btn};
use crate::layout::SP_XS;
use crate::shared_catalog::Picker;
use crate::theme;
use eframe::egui;

/// The command column's buttons.
enum Pressed {
    Open,
    Cancel,
    SignIn,
    SignOut,
    Refresh,
    New,
    CheckLock,
    Exercises,
}

/// The browser cannot block the window on a server call, so the calls this window makes run as jobs. The window's own
/// state (the `Picker`) lives in shared_catalog.rs, so the receivers of the running calls are kept here, one set for the
/// page (the browser has one thread and one of these windows at a time). Polled each frame in `show`.
#[cfg(target_arch = "wasm32")]
#[derive(Default)]
struct Pending {
    portfolios: Option<std::sync::mpsc::Receiver<Result<sam_domain::portfolios::Listing, String>>>,
    lock: Option<std::sync::mpsc::Receiver<String>>,
    sign_out: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
}

#[cfg(target_arch = "wasm32")]
thread_local! {
    static PENDING: std::cell::RefCell<Pending> = std::cell::RefCell::new(Pending::default());
}

/// Takes the answer of a running call when it has arrived: Some(Some(answer)) arrived, Some(None) the call stopped,
/// None still running (or none started).
#[cfg(target_arch = "wasm32")]
fn arrived<T>(slot: &mut Option<std::sync::mpsc::Receiver<T>>, ctx: &egui::Context) -> Option<Option<T>> {
    use std::sync::mpsc::TryRecvError;
    match slot.as_ref()?.try_recv() {
        Ok(answer) => {
            *slot = None;
            Some(Some(answer))
        }
        Err(TryRecvError::Empty) => {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            None
        }
        Err(TryRecvError::Disconnected) => {
            *slot = None;
            Some(None)
        }
    }
}

/// Applies the answers of the calls started from this window (browser only); the status line to show, if any.
#[cfg(target_arch = "wasm32")]
fn poll_pending(picker: &mut Picker, ctx: &egui::Context) -> Option<Result<String, String>> {
    const STOPPED: &str = "The request stopped before the server answered. Try again.";
    PENDING.with(|cell| {
        let mut pending = cell.borrow_mut();
        let mut outcome = None;
        match arrived(&mut pending.portfolios, ctx) {
            Some(Some(Ok(l))) => picker.portfolios = Some(l.portfolios.iter().map(|p| (p.id.clone(), p.name.clone(), l.members.get(&p.id).cloned().unwrap_or_default())).collect()),
            Some(Some(Err(e))) => outcome = Some(Err(e)),
            Some(None) => outcome = Some(Err(STOPPED.into())),
            None => {}
        }
        match arrived(&mut pending.lock, ctx) {
            Some(Some(line)) => picker.lock_note = Some(line),
            Some(None) => picker.lock_note = Some(STOPPED.into()),
            None => {}
        }
        match arrived(&mut pending.sign_out, ctx) {
            Some(Some(result)) => outcome = Some(result),
            Some(None) => outcome = Some(Err(STOPPED.into())),
            None => {}
        }
        outcome
    })
}

/// True while the portfolios are being read (the browser; the desktop reads them on the spot).
fn portfolios_busy() -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        PENDING.with(|cell| cell.borrow().portfolios.is_some())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        false
    }
}

/// What the window asked for this frame.
#[derive(Default)]
pub(crate) struct Shown {
    pub(crate) close: bool,
    pub(crate) action: Option<Action>,
    pub(crate) replacement: Option<Dialog>,
    pub(crate) outcome: Option<Result<String, String>>,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn show(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context, origin: &mut String, id: &mut String, together: &mut bool, picker: &mut Picker) -> Shown {
    let mut shown = Shown::default();
    // However this window was opened, the browser's server is the page's own address.
    *origin = crate::sign_in_ui::fixed_origin(std::mem::take(origin));
    #[cfg(target_arch = "wasm32")]
    {
        shown.outcome = poll_pending(picker, ctx);
    }
    // The list reads itself once when the window opens (and after Sign In, which reopens the window).
    if !picker.asked && !origin.trim().is_empty() && !app.lan.busy() {
        picker.asked = true;
        if let Err(error) = app.start_shared_catalog(origin.trim().into(), ctx) {
            shown.outcome = Some(Err(error));
        }
    }
    let busy = app.lan.busy();
    #[cfg(target_arch = "wasm32")]
    let busy = busy || PENDING.with(|cell| cell.borrow().sign_out.is_some());
    let open_here = app.lan.active();
    theme::heading(ui, if crate::menus::browser() { "Open Project" } else { "Open Shared Project" });
    let old_origin = origin.clone();
    crate::layout::form_grid("open-shared-server").show(ui, |ui| {
        let caption = ui.label(tr("SAM server"));
        // The browser's server is the page's own address: shown, not editable.
        #[cfg(target_arch = "wasm32")]
        {
            ui.add_sized([crate::kit::within(ui, crate::layout::W_LONG + 60.), ui.spacing().interact_size.y], egui::Label::new(origin.as_str()))
.labelled_by(caption.id);
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            // A fixed size: a box that only asks for "up to" a width never widens its grid column (end test pass).
            ui.add_enabled_ui(!open_here, |ui| ui.add_sized([crate::kit::within(ui, crate::layout::W_LONG + 60.), ui.spacing().interact_size.y], egui::TextEdit::singleline(origin).hint_text(tr("https://sam.example:8443"))))
.inner
.labelled_by(caption.id)
.on_disabled_hover_text(tr("Close the open shared projects to use another server."));
        }
        ui.end_row();
    });
    // A project's address or link pasted here opens it: its server and the project are both in it.
    if let Some((server, target)) = sam_domain::sharing::read_address(origin) {
        *origin = server.clone();
        shown.action = Some(Action::OpenTarget { origin: server, target });
        shown.close = true;
        return shown;
    }
    if *origin != old_origin {
        *picker = Picker::default();
        id.clear();
    }
    // Read the edited address and the session together, even on the frame the server changes.
    let server_typed = !origin.trim().is_empty();
    let signed = crate::sign_in_ui::catalog_status(ui, origin, picker.loaded());
    // A class finds its exercises here, before it has a project to open.
    if signed && picker.loaded() && !open_here { app.learn_exercises(ctx, origin.trim(), ""); }
    let exercises = signed && app.has_exercises();
    let controls = crate::sign_in_ui::Controls::new(signed, server_typed, busy, open_here);
    ui.add_space(SP_XS);
    let cols = picker.columns(ui);
    let display = match picker.portfolio.as_ref().and_then(|p| picker.portfolios.as_ref()?.iter().find(|x| &x.0 == p)) {
        Some((_, name, _)) => format!("Display: Portfolio {name}"),
        None if picker.shared_with_me => "Display: Shared with me".to_owned(),
        None => "Display: All projects".to_owned(),
    };
    let empty = if !server_typed {
        Some("Type your SAM server address, then choose Sign In. Or paste the link to a project.")
    } else if busy && !picker.loaded() {
        Some("Waiting for the server…")
    } else if !signed {
        Some("Choose Sign In to list the projects you can open.")
    } else if !picker.loaded() {
        Some("No projects listed yet.")
    } else if picker.project_count() == 0 {
        Some(if picker.shared_with_me { "Nobody has shared a project with you on this server yet." } else if app.exercises_to_open() { "You have no projects here yet. Choose Exercises to start one." } else { "No shared projects are open to this account. An administrator gives access in Admin > Project Access..., or create one with New Project..." })
    } else {
        None
    };
    // Somebody new in a class: the exercises are what there is to open.
    let to_exercises = exercises && app.exercises_to_open() && picker.project_count() == 0;
    let selected = picker.selected_ids();
    let can_open = !busy && !origin.trim().is_empty() && (if *together { selected.len() >= 2 } else { selected.len() == 1 });
    let one = selected.len() == 1 && !*together;
    let (panel, pressed) = kit::list_window(
        ui,
        "open-shared",
        &cols,
        12,
        Some(&display),
        empty,
        |ui| picker.rows_ui(ui, &cols, *together).1,
        |col| {
            let mut pressed = None;
            let open = Btn::new("&Open").enabled(can_open).why(if *together { "Select two or more projects to open together." } else { "Select a project." });
            if col.button(if signed && !to_exercises { open.default() } else { open }) {
                pressed = Some(Pressed::Open);
            }
            // The browser has nothing to go back to until a project is open.
            #[cfg(target_arch = "wasm32")]
            let can_cancel = app.session.is_some() || open_here;
            #[cfg(not(target_arch = "wasm32"))]
            let can_cancel = true;
            if can_cancel && col.button(Btn::new("Cancel")) {
                pressed = Some(Pressed::Cancel);
            }
            col.gap();
            if col.button(if signed { controls.sign_in } else { controls.sign_in.default() }) {
                pressed = Some(Pressed::SignIn);
            }
            if col.button(controls.sign_out) {
                pressed = Some(Pressed::SignOut);
            }
            if col.button(Btn::new("&Refresh List").enabled(server_typed && !busy).why("Type the server's address.")) {
                pressed = Some(Pressed::Refresh);
            }
            if col.button(Btn::new("&New Project...").enabled(server_typed && !busy).why("Type the server's address.")) {
                pressed = Some(Pressed::New);
            }
            let to_do = Btn::new("E&xercises...");
            if exercises && col.button((if to_exercises { to_do.default() } else { to_do }).enabled(!busy).why("Wait for the server's answer.").hint("The exercises of your class")) {
                pressed = Some(Pressed::Exercises);
            }
            col.gap();
            if col.button(Btn::new("Check &Lock").enabled(one && !busy).why("Select one project.").hint("Whether the project is opened exclusively or checked out, and by whom")) {
                pressed = Some(Pressed::CheckLock);
            }
            crate::dialog_help::column_help(col, "dlg-open");
            pressed
        },
);
    // Whoever has no server to type gets one here instead of a dead end: in the empty list, so nothing moves once an address is typed.
    if !server_typed && crate::welcome_ui::offers_the_cloud(ui) {
        let middle = panel.room.center();
        let room = egui::Rect::from_min_max(egui::pos2(middle.x - 140., middle.y - 40.), egui::pos2(middle.x + 140., panel.room.bottom()));
        crate::welcome_ui::cloud_offer(&mut ui.new_child(egui::UiBuilder::new().max_rect(room)), egui::vec2(280., 30.));
    }
    let mut open_now: Option<Vec<String>> = panel.inner.filter(|_| !busy).map(|project| vec![project]);
    match pressed {
        Some(Pressed::Open) => open_now = Some(selected.clone()),
        Some(Pressed::Cancel) => shown.close = true,
        Some(Pressed::SignIn) => {
            shown.replacement = Some(Dialog::SignIn(Box::new(crate::sign_in_ui::SignIn::new(origin.trim().into()))));
            shown.close = true;
        }
        Some(Pressed::SignOut) => {
            #[cfg(not(target_arch = "wasm32"))]
            {
                let result = crate::sign_in_ui::sign_out(origin);
                if result.is_err() {
                    shown.outcome = Some(result);
                    return shown;
                }
                shown.outcome = Some(result);
            }
            #[cfg(target_arch = "wasm32")]
            {
                shown.outcome = Some(match crate::sign_in_ui::start_sign_out(origin, ctx) {
                    Ok(receive) => {
                        PENDING.with(|cell| cell.borrow_mut().sign_out = Some(receive));
                        Ok("Signing out…".into())
                    }
                    Err(error) => Err(error),
                });
            }
            *picker = Picker::default();
            picker.asked = true;
        }
        Some(Pressed::Refresh) => {
            *picker = Picker::default();
            picker.asked = true;
            shown.outcome = Some(app.start_shared_catalog(origin.trim().into(), ctx));
        }
        Some(Pressed::New) => {
            shown.replacement = Some(Dialog::NewProject { wizard: Box::new(crate::new_project_ui::Wizard::for_server(origin.trim().into(), ctx)) });
            shown.close = true;
        }
        Some(Pressed::Exercises) => {
            shown.replacement = Some(Dialog::Exercises(Box::new(app.exercises_window(origin.trim().into()))));
            shown.close = true;
        }
        #[cfg(not(target_arch = "wasm32"))]
        Some(Pressed::CheckLock) => picker.lock_note = Some(lock_line(origin.trim(), &selected[0])),
        #[cfg(target_arch = "wasm32")]
        Some(Pressed::CheckLock) => {
            picker.lock_note = Some("Checking the lock…".into());
            match start_lock_line(origin.trim(), &selected[0], ctx) {
                Ok(receive) => PENDING.with(|cell| cell.borrow_mut().lock = Some(receive)),
                Err(error) => picker.lock_note = Some(error),
            }
        }
        None => {}
    }
    if let Some(bar) = &panel.display {
        egui::Popup::menu(bar).show(|ui| {
            if ui.selectable_label(picker.portfolio.is_none() && !picker.shared_with_me, tr("All projects")).clicked() {
                (picker.portfolio, picker.shared_with_me) = (None, false);
            }
            if ui.selectable_label(picker.shared_with_me, tr("Shared with me")).clicked() {
                (picker.portfolio, picker.shared_with_me) = (None, true);
            }
            match picker.portfolios.clone() {
                Some(list) if list.is_empty() => {
                    ui.label(egui::RichText::new(tr("This account sees no portfolios.")).color(theme::SECONDARY));
                }
                Some(list) => {
                    for (pid, name, _) in &list {
                        if ui.selectable_label(picker.portfolio.as_deref() == Some(pid.as_str()), trs(format!("Portfolio {name}"))).clicked() {
                            (picker.portfolio, picker.shared_with_me) = (Some(pid.clone()), false);
                        }
                    }
                }
                None if portfolios_busy() => {
                    ui.label(egui::RichText::new(tr("Reading the portfolios…")).color(theme::SECONDARY));
                }
                None => {
                    if ui.button(tr("Read the portfolios…")).clicked() {
                        #[cfg(not(target_arch = "wasm32"))]
                        {
                            // web: blocking server call on the UI thread
                            match sam_lan_client::Client::from_env(origin.trim()).and_then(|c| ui_blocking!([sam_domain::portfolios::Listing] c.portfolios().map_err(|e| e.to_string()))) {
                                Ok(l) => picker.portfolios = Some(l.portfolios.iter().map(|p| (p.id.clone(), p.name.clone(), l.members.get(&p.id).cloned().unwrap_or_default())).collect()),
                                Err(e) => shown.outcome = Some(Err(e)),
                            }
                        }
                        #[cfg(target_arch = "wasm32")]
                        match start_portfolios(origin.trim(), ctx) {
                            Ok(receive) => PENDING.with(|cell| cell.borrow_mut().portfolios = Some(receive)),
                            Err(e) => shown.outcome = Some(Err(e)),
                        }
                    }
                }
            }
        });
    }
    if kit::mn_checkbox(ui, together, "Open projects &together").changed() {
        picker.clear_selection();
        id.clear();
    }
    if let Some(note) = &picker.lock_note {
        ui.label(told(note));
    }
    *id = picker.selected_ids().join("\n");
    if let Some(ids) = open_now {
        let origin = origin.trim().to_owned();
        shown.action = Some(if *together && ids.len() > 1 {
            Action::OpenSharedGroup { origin, ids }
        } else {
            Action::OpenShared { origin, id: ids[0].clone() }
        });
        shown.close = true;
    }
    shown
}

/// Who holds the project, in one plain line (ADMINISTRATION-004).
fn lock_text(s: sam_lan_client::lock_state::LockStatus) -> String {
    match s.lock {
        None => format!("Project {} (revision {}) is not locked.", s.project_id, s.revision),
        Some(l) => format!(
            "Project {} is {} by {}{} (since revision {}). You can open it to read.",
            l.project_id,
            if l.kind == "checked_out" { "checked out" } else { "opened exclusively" },
            l.holder,
            if l.yours { " (you)" } else { "" },
            l.base_revision
),
    }
}

/// Who holds the project, in one plain line (ADMINISTRATION-004).
#[cfg(not(target_arch = "wasm32"))]
fn lock_line(origin: &str, project: &str) -> String {
    // web: blocking server call on the UI thread
    match sam_lan_client::Client::from_env(origin).and_then(|c| c.lock_status(project).map_err(|e| e.to_string())) {
        Ok(s) => lock_text(s),
        Err(e) => e,
    }
}

/// The browser's Check Lock: the same server call as a job; its line arrives on the receiver.
#[cfg(target_arch = "wasm32")]
fn start_lock_line(origin: &str, project: &str, ctx: &egui::Context) -> Result<std::sync::mpsc::Receiver<String>, String> {
    let (origin, project) = (origin.to_owned(), project.to_owned());
    crate::jobs::spawn("sam-check-lock", ctx, crate::jobs::job!(move {
        match sam_lan_client::Client::from_env(&origin) {
            Ok(c) => match crate::jobs::wait!(c.lock_status(&project)) {
                Ok(s) => lock_text(s),
                Err(e) => e.to_string(),
            },
            Err(e) => e,
        }
    }))
.map_err(|error| format!("Could not start the request: {error}"))
}

/// The browser's Read the portfolios: the same server call as a job.
#[cfg(target_arch = "wasm32")]
fn start_portfolios(origin: &str, ctx: &egui::Context) -> Result<std::sync::mpsc::Receiver<Result<sam_domain::portfolios::Listing, String>>, String> {
    let origin = origin.to_owned();
    crate::jobs::spawn("sam-portfolios", ctx, crate::jobs::job!(move {
        match sam_lan_client::Client::from_env(&origin) {
            Ok(c) => crate::jobs::wait!(c.portfolios()).map_err(|e| e.to_string()),
            Err(e) => Err(e),
        }
    }))
.map_err(|error| format!("Could not start the request: {error}"))
}
