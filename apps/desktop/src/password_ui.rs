//! Change Password (Edit > User Preferences > Password > Change Password..., design\0.4\SHARED-SERVER.md; 4 Dec 2026):
//! a signed-in planner changes their own SAM server password: the current one, the new one twice, the server's preview,
//! then Confirm. Administrators set other people's passwords in Admin > SAM Accounts... Passwords are dropped as soon as
//! they are sent. Built on the 0.4 kit.
use crate::lang::{told, tr};
use crate::kit::{self, Btn};
use crate::layout::SP_XS;
use crate::theme;
use eframe::egui;
use serde_json::{Value, json};
use std::sync::mpsc::{Receiver, TryRecvError};

#[derive(Default)]
struct Hidden(String);

impl std::fmt::Debug for Hidden {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<hidden>")
    }
}

impl Drop for Hidden {
    fn drop(&mut self) {
        self.0.clear();
    }
}

/// The client for the account signed in to `origin`: the sign-in kept by this computer on the desktop, the one this page
/// holds in the browser.
#[cfg(not(target_arch = "wasm32"))]
fn saved_client(origin: &str) -> Result<sam_lan_client::Client, String> {
    sam_lan_client::Client::from_saved_session(origin)
}

#[cfg(target_arch = "wasm32")]
fn saved_client(origin: &str) -> Result<sam_lan_client::Client, String> {
    sam_lan_client::Client::from_env(origin)
}

enum Reply {
    Preview(Result<Value, String>),
    Commit(Result<Value, String>),
}

impl std::fmt::Debug for Reply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self { Reply::Preview(_) => "Preview", Reply::Commit(_) => "Commit" })
    }
}

#[derive(Debug)]
pub(crate) struct ChangePassword {
    origin: String,
    current: Hidden,
    new: Hidden,
    confirm: Hidden,
    /// The server's preview: its lines, and the approval Confirm sends.
    review: Option<(Vec<String>, Value)>,
    waiting: Option<Receiver<Reply>>,
    error: Option<String>,
}

impl ChangePassword {
    pub(crate) fn new(origin: String) -> Self {
        Self { origin, current: Hidden::default(), new: Hidden::default(), confirm: Hidden::default(), review: None, waiting: None, error: None }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn run(&mut self, ctx: &egui::Context, job: impl FnOnce() -> Reply + Send + 'static) {
        match crate::jobs::spawn("sam-change-password", ctx, job) {
            Ok(receive) => {
                self.error = None;
                self.waiting = Some(receive);
            }
            Err(error) => self.error = Some(format!("Could not start the request: {error}")),
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn run(&mut self, ctx: &egui::Context, job: impl std::future::Future<Output = Reply> + 'static) {
        match crate::jobs::spawn("sam-change-password", ctx, job) {
            Ok(receive) => {
                self.error = None;
                self.waiting = Some(receive);
            }
            Err(error) => self.error = Some(format!("Could not start the request: {error}")),
        }
    }

    /// Draws the window: (close, a status line).
    pub(crate) fn show(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        let mut close = false;
        let mut outcome = None;
        if let Some(receiver) = &self.waiting {
            match receiver.try_recv() {
                Ok(Reply::Preview(Ok(value))) => {
                    self.waiting = None;
                    let lines = value["effects"].as_array().map(|e| e.iter().filter_map(|l| l.as_str().map(str::to_owned)).collect()).unwrap_or_default();
                    match (value.get("request"), value["preview_sha256"].as_str()) {
                        (Some(request), Some(sha)) => self.review = Some((lines, json!({"request": request, "preview_sha256": sha}))),
                        _ => self.error = Some("The server's preview was incomplete. Try again.".into()),
                    }
                }
                Ok(Reply::Commit(Ok(_))) => {
                    self.waiting = None;
                    return (true, Some(Ok("Your SAM password is changed. Use the new one next time you sign in.".into())));
                }
                Ok(Reply::Preview(Err(e)) | Reply::Commit(Err(e))) => {
                    self.waiting = None;
                    self.error = Some(e);
                }
                Err(TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(100)),
                Err(TryRecvError::Disconnected) => {
                    self.waiting = None;
                    self.error = Some("The request stopped before the server answered. Try again.".into());
                }
            }
        }
        let busy = self.waiting.is_some();
        let filled = !self.current.0.is_empty() && !self.new.0.is_empty() && !self.confirm.0.is_empty();
        let (mut review, mut confirm) = (false, false);
        theme::heading(ui, "Change Password");
        crate::sign_in_ui::status(ui, &self.origin);
        crate::kit::beside(ui, |ui| {
            ui.spacing_mut().item_spacing.x = kit::COLUMN_GAP;
            ui.vertical(|ui| {
                crate::kit::set_width(ui, 400.);
                ui.spacing_mut().item_spacing.y = SP_XS + 2.;
                if let Some((lines, _)) = &self.review {
                    kit::band_section(ui, "What the server will change", 400., |ui| {
                        for line in lines {
                            ui.add(egui::Label::new(told(line)).wrap());
                        }
                    });
                } else {
                    crate::layout::form_grid("change-password").show(ui, |ui| {
                        crate::sign_in_ui::password_field(ui, "Current password", &mut self.current.0);
                        ui.end_row();
                        crate::sign_in_ui::password_field(ui, "New password", &mut self.new.0);
                        ui.end_row();
                        crate::sign_in_ui::password_field(ui, "Confirm new password", &mut self.confirm.0);
                        ui.end_row();
                    });
                }
                if busy {
                    ui.label(tr("Contacting the SAM server…"));
                }
                if let Some(error) = &self.error {
                    ui.add(egui::Label::new(egui::RichText::new(told(error)).color(theme::CRITICAL)).wrap());
                }
            });
            kit::command_column(ui, |col| {
                if self.review.is_some() {
                    confirm = col.button(Btn::new("&Confirm").default().enabled(!busy));
                } else {
                    review = col.button(Btn::new("Review Changes…").default().enabled(!busy && filled).why("Type the current password and the new one twice."));
                }
                if col.button(Btn::new("Cancel")) {
                    close = true;
                }
                col.gap();
                crate::dialog_help::column_help(col, "dlg-preferences");
            });
        });
        if review {
            if self.new.0 != self.confirm.0 {
                self.error = Some("The new password and its confirmation are not the same.".into());
            } else {
                let (current, new) = (std::mem::take(&mut self.current.0), std::mem::take(&mut self.new.0));
                self.confirm.0.clear();
                let origin = self.origin.trim().to_owned();
                self.run(ctx, crate::jobs::job!(move {
                    let (mut current, mut new) = (current, new);
                    let result = match saved_client(&origin) {
                        Ok(c) => crate::jobs::wait!(c.preview_own_password::<Value>(&current, &new)).map_err(|e| e.to_string()),
                        Err(e) => Err(e),
                    };
                    current.clear();
                    new.clear();
                    Reply::Preview(result)
                }));
                outcome = Some(Ok("Asking the server for its preview…".into()));
            }
        }
        if confirm && let Some((_, approval)) = self.review.take() {
            let origin = self.origin.trim().to_owned();
            self.run(ctx, crate::jobs::job!(move {
                Reply::Commit(match saved_client(&origin) {
                    Ok(c) => crate::jobs::wait!(c.commit_own_password::<Value>(&approval)).inspect(|_| {
                        crate::sign_in_ui::forget(&origin);
                    }).map_err(|e| e.to_string()),
                    Err(e) => Err(e),
                })
            }));
        }
        (close, outcome)
    }
}
