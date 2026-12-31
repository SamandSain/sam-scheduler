use crate::lang::{told, tr, trs};
use crate::{
    jobs::{job, spawn, wait},
    theme,
};
use eframe::egui;
use sam_lan_client::{Client, connections::Connection};
use std::sync::mpsc::{Receiver, TryRecvError};

enum Action {
    List,
    Make(String, bool, i32),
    Revoke(String),
}
enum Reply {
    Listed(Vec<Connection>),
    Created(String),
    Revoked,
}

#[derive(Default)]
pub(crate) struct Panel {
    target: Option<(String, Option<String>)>,
    rows: Vec<Connection>,
    waiting: Option<Receiver<Result<Reply, String>>>,
    name: String,
    days: i32,
    allow_save: bool,
    once: Option<String>,
    confirm: Option<String>,
    message: Option<String>,
}

// A parent dialog can be logged for diagnostics. Never print its token.
impl std::fmt::Debug for Panel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Connected apps")
    }
}

impl Panel {
    fn start(&mut self, ctx: &egui::Context, action: Action) {
        let Some((origin, account)) = self.target.clone() else {
            return;
        };
        self.message = None;
        let result = spawn(
            "sam-connections",
            ctx,
            job!(move {
                let client = Client::from_env(&origin)?;
                match action {
                    Action::List => wait!(client.connections(account.as_deref())).map(Reply::Listed),
                    Action::Make(name,read_only,days) => wait!(client.personal_token(&name,read_only,days)).map(Reply::Created),
                    Action::Revoke(id) => wait!(client.disconnect_app(&id)).map(|_|Reply::Revoked),
                }.map_err(|e|e.to_string())
            }),
);
        match result {
            Ok(receiver) => self.waiting = Some(receiver),
            Err(e) => self.message = Some(e.to_string()),
        }
    }

    pub(crate) fn show(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, origin: &str, account: Option<&str>) {
        let target = (origin.trim().to_owned(), account.map(str::to_owned));
        if self.target.as_ref() != Some(&target) {
            *self = Self {
                target: Some(target),
                days: 30,
..Self::default()
            };
            self.start(ctx, Action::List);
        }
        if let Some(rx) = &self.waiting {
            match rx.try_recv() {
                Ok(result) => {
                    self.waiting = None;
                    match result {
                        Ok(Reply::Listed(rows)) => self.rows = rows,
                        Ok(Reply::Created(value)) => {
                            self.once = Some(value);
                            self.name.clear();
                            self.start(ctx, Action::List);
                        }
                        Ok(Reply::Revoked) => {
                            self.once = None;
                            self.start(ctx, Action::List);
                        }
                        Err(e) => self.message = Some(e),
                    }
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.waiting = None;
                    self.message = Some("Could not reach the server. Refresh the list.".into());
                }
            }
        }
        let mut action = None;
        if let Some(value) = &self.once {
            ui.strong(tr("Copy this token now. You cannot see it again after you close this window."));
            super::code_block(ui, value);
            if ui.button(tr("Copy token and hide")).clicked() {
                ctx.copy_text(value.clone());
                self.once = None;
            }
        }
        if let Some(msg) = &self.message {
            ui.colored_label(theme::CRITICAL, told(msg));
        }
        if self.waiting.is_some() {
            ui.label(tr("Contacting SAM…"));
            return;
        }
        crate::kit::row(ui, |ui| {
            ui.strong(tr("Connected apps and tokens"));
            if ui.button(tr("Refresh list")).clicked() {
                action = Some(Action::List);
            }
        });
        if self.rows.is_empty() && self.message.is_none() {
            ui.label(tr("No connected apps or tokens."));
        }
        egui::ScrollArea::vertical().max_height(145.).show(ui, |ui| {
            for row in &self.rows {
                ui.push_id(&row.id, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(&row.name);
                        ui.label(if row.oauth { tr("App") } else { tr("Token") });
                        ui.monospace(format!("{}…", row.prefix));
                        ui.label(if row.read_only { tr("Read only") } else { tr("Reviewed saves") });
                        if self.confirm.as_ref() == Some(&row.id) {
                            if ui.button(tr("Confirm revoke")).clicked() {
                                action = Some(Action::Revoke(row.id.clone()));
                                self.confirm = None;
                            }
                            if ui.button(tr("Cancel")).clicked() {
                                self.confirm = None;
                            }
                        } else if ui.button(tr("Revoke")).clicked() {
                            self.confirm = Some(row.id.clone());
                        }
                    });
                    ui.small(trs(format!(
                        "Last used {}   ·   Expires {}",
                        row.last_used.as_deref().map_or_else(|| tr("never").to_owned(), crate::rate_display::moment),
                        crate::rate_display::moment(&row.expires)
)));
                });
            }
        });
        if account.is_none() && self.once.is_none() {
            ui.separator();
            ui.strong(tr("Personal token for an app that takes a header"));
            ui.label(tr("Keep it private. Use it as the Bearer value in the Authorization header."));
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.name)
.hint_text(tr("Token name"))
.desired_width(crate::kit::within(ui, 170.)),
);
                ui.label(tr("Expires in"));
                ui.add(egui::DragValue::new(&mut self.days).range(1..=365).suffix(tr(" days")));
            });
            ui.checkbox(&mut self.allow_save, tr("Allow reviewed saves. Leave off for read only."));
            if ui
.add_enabled(!self.name.trim().is_empty(), egui::Button::new(tr("Make token")))
.clicked()
            {
                action = Some(Action::Make(self.name.trim().into(), !self.allow_save, self.days));
            }
        }
        if let Some(action) = action {
            self.start(ctx, action);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_token_never_appears_in_diagnostics() {
        let panel = Panel {
            once: Some("private value".into()),
..Panel::default()
        };
        assert_eq!(format!("{panel:?}"), "Connected apps");
    }
}
