//! File > Open Shared Project... (SAM's own shared server; design\0.4\SHARED-SERVER.md, 4 Dec 2026): the server, who is
//! signed in, the projects this account can open as the server's EPS tree (Project ID, name, status, data date, your
//! access), and Open. Built on the 0.4 kit: the list panel at the left, the command column at the right. The list reads
//! itself when the window opens; Sign In opens its own window and comes back here.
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
    // The list reads itself once when the window opens (and after Sign In, which reopens the window).
    if !picker.asked && !origin.trim().is_empty() && !app.lan.busy() {
        picker.asked = true;
        if let Err(error) = app.start_shared_catalog(origin.trim().into(), ctx) {
            shown.outcome = Some(Err(error));
        }
    }
    let busy = app.lan.busy();
    let open_here = app.lan.active();
    let signed = crate::sign_in_ui::signed_in_as(origin);
    theme::heading(ui, "Open Shared Project");
    let old_origin = origin.clone();
    crate::layout::form_grid("open-shared-server").show(ui, |ui| {
        let caption = ui.label("SAM server");
        // A fixed size: a box that only asks for "up to" a width never widens its grid column (end test pass).
        ui.add_enabled_ui(!open_here, |ui| ui.add_sized([crate::layout::W_LONG + 60., ui.spacing().interact_size.y], egui::TextEdit::singleline(origin).hint_text("https://sam.example:8443")))
.inner
.labelled_by(caption.id)
.on_disabled_hover_text("Close the open shared projects to use another server.");
        ui.end_row();
    });
    if *origin != old_origin {
        *picker = Picker::default();
        id.clear();
    }
    let who = match (&signed, picker.loaded()) {
        (Some(account), _) => format!("Signed in as {account}."),
        (None, true) => "Signed in on this computer.".to_owned(),
        (None, false) if origin.trim().is_empty() => "Type your SAM server's address (IT gives it), then Sign In.".to_owned(),
        (None, false) if busy => "Reading the projects you can open…".to_owned(),
        (None, false) => "Not signed in: choose Sign In to list the projects you can open.".to_owned(),
    };
    ui.label(egui::RichText::new(who).color(theme::SECONDARY));
    ui.add_space(SP_XS);
    let cols = picker.columns(ui);
    let display = match picker.portfolio.as_ref().and_then(|p| picker.portfolios.as_ref()?.iter().find(|x| &x.0 == p)) {
        Some((_, name, _)) => format!("Display: Portfolio {name}"),
        None => "Display: All projects".to_owned(),
    };
    let empty = if !picker.loaded() {
        Some("No projects listed yet.")
    } else if picker.project_count() == 0 {
        Some("No shared projects are open to this account. An administrator gives access in Admin > Project Access..., or create one with New Shared Project...")
    } else {
        None
    };
    let selected = picker.selected_ids();
    let can_open = !busy && !origin.trim().is_empty() && (if *together { selected.len() >= 2 } else { selected.len() == 1 });
    let server_typed = !origin.trim().is_empty();
    let signed_here = signed.is_some() || picker.loaded();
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
            if col.button(Btn::new("&Open").default().enabled(can_open).why(if *together { "Select two or more projects to open together." } else { "Select a project." })) {
                pressed = Some(Pressed::Open);
            }
            if col.button(Btn::new("Cancel")) {
                pressed = Some(Pressed::Cancel);
            }
            col.gap();
            if col.button(Btn::new("Sign &In...").enabled(server_typed && !open_here && !busy).why("Type the server's address; close the open shared projects to switch accounts.")) {
                pressed = Some(Pressed::SignIn);
            }
            if col.button(Btn::new("Sign O&ut").enabled(signed_here && !open_here && !busy).why("Close the open shared projects first.")) {
                pressed = Some(Pressed::SignOut);
            }
            if col.button(Btn::new("&Refresh List").enabled(server_typed && !busy).why("Type the server's address.")) {
                pressed = Some(Pressed::Refresh);
            }
            if col.button(Btn::new("&New Project...").enabled(server_typed && !busy).why("Type the server's address.")) {
                pressed = Some(Pressed::New);
            }
            col.gap();
            if col.button(Btn::new("Check &Lock").enabled(one && !busy).why("Select one project.").hint("Whether the project is opened exclusively or checked out, and by whom")) {
                pressed = Some(Pressed::CheckLock);
            }
            crate::dialog_help::column_help(col, "dlg-open");
            pressed
        },
);
    let mut open_now: Option<Vec<String>> = panel.inner.filter(|_| !busy).map(|project| vec![project]);
    match pressed {
        Some(Pressed::Open) => open_now = Some(selected.clone()),
        Some(Pressed::Cancel) => shown.close = true,
        Some(Pressed::SignIn) => {
            shown.replacement = Some(Dialog::SignIn(Box::new(crate::sign_in_ui::SignIn::new(origin.trim().into()))));
            shown.close = true;
        }
        Some(Pressed::SignOut) => {
            shown.outcome = Some(crate::sign_in_ui::sign_out(origin));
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
        Some(Pressed::CheckLock) => picker.lock_note = Some(lock_line(origin.trim(), &selected[0])),
        None => {}
    }
    if let Some(bar) = &panel.display {
        egui::Popup::menu(bar).show(|ui| {
            if ui.selectable_label(picker.portfolio.is_none(), "All projects").clicked() {
                picker.portfolio = None;
            }
            match picker.portfolios.clone() {
                Some(list) if list.is_empty() => {
                    ui.label(egui::RichText::new("This account sees no portfolios.").color(theme::SECONDARY));
                }
                Some(list) => {
                    for (pid, name, _) in &list {
                        if ui.selectable_label(picker.portfolio.as_deref() == Some(pid.as_str()), format!("Portfolio {name}")).clicked() {
                            picker.portfolio = Some(pid.clone());
                        }
                    }
                }
                None => {
                    if ui.button("Read the portfolios…").clicked() {
                        match sam_lan_client::Client::from_env(origin.trim()).and_then(|c| c.portfolios().map_err(|e| e.to_string())) {
                            Ok(l) => picker.portfolios = Some(l.portfolios.iter().map(|p| (p.id.clone(), p.name.clone(), l.members.get(&p.id).cloned().unwrap_or_default())).collect()),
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
        ui.label(note);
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
fn lock_line(origin: &str, project: &str) -> String {
    match sam_lan_client::Client::from_env(origin).and_then(|c| c.lock_status(project).map_err(|e| e.to_string())) {
        Ok(s) => match s.lock {
            None => format!("Project {} (revision {}) is not locked.", s.project_id, s.revision),
            Some(l) => format!(
                "Project {} is {} by {}{} (since revision {}). You can open it to read.",
                l.project_id,
                if l.kind == "checked_out" { "checked out" } else { "opened exclusively" },
                l.holder,
                if l.yours { " (you)" } else { "" },
                l.base_revision
),
        },
        Err(e) => e,
    }
}
