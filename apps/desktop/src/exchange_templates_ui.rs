//! File exchange template catalog for a connected shared server.
use crate::lang::{told, tr, trs};
use crate::app::App;
use eframe::egui;
use sam_commands::{
    exchange_templates::{Catalog, Change, Definition, Family, Key, Preview, Request, Scope},
    lan::PreviewCommit,
};
use sam_lan_client::Client;

#[derive(Default, Debug)]
pub(crate) struct State {
    loaded_origin: Option<String>,
    catalog: Catalog,
    selected: Option<Key>,
    name: String,
    family: Option<Family>,
    scope: Option<Scope>,
    settings: String,
    review: Option<(Request, Preview)>,
    error: Option<String>,
}

/// The error to show for `result`: none while the browser waits for the server (it asks again each frame).
fn calm(result: Result<(), String>) -> Option<String> {
    result.err().filter(|e| !crate::dialogs::browser_call::is_busy(e))
}

impl State {
    fn load(&mut self, origin: String) -> Result<(), String> {
        #[cfg(not(target_arch = "wasm32"))]
        let catalog = ui_blocking!(Client::from_env(&origin)?
.exchange_templates()
.map_err(|error| error.to_string()))?;
        // The browser asks as a job; the window runs this again each frame until the server answers.
        #[cfg(target_arch = "wasm32")]
        let catalog = {
            let client = Client::from_env(&origin)?;
            crate::dialogs::browser_call::call("templates-load", || async move {
                client.exchange_templates().await.map_err(|error| error.to_string())
            })?
        };
        self.catalog = catalog;
        self.loaded_origin = Some(origin);
        self.selected = None;
        self.review = None;
        Ok(())
    }

    pub(crate) fn show(
        &mut self,
        app: &App,
        ui: &mut egui::Ui,
) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Exchange Templates");
        crate::dialogs::browser_call::show_working(ui);
        let (origin, _) = app.lan.target();
        if origin.is_empty() {
            ui.label(tr("Open a shared project to manage its server's templates."));
            return (crate::list_dialog::close_button(ui), None);
        }
        if self.loaded_origin.as_deref() != Some(origin.as_str()) {
            self.loaded_origin = Some(origin.clone());
            self.catalog = Catalog::default();
            self.selected = None;
            self.review = None;
            self.error = calm(self.load(origin.clone()));
        }
        let reloading = crate::dialogs::browser_call::working(ui.ctx(), "templates-load");
        if ui.add(crate::kit::cmd("Reload Catalog")).clicked() || reloading {
            self.error = calm(self.load(origin.clone()));
        }
        if let Some((request, preview)) = &self.review {
            ui.label(trs(format!(
                "Review template catalog revision {}",
                preview.revision
)));
            egui::ScrollArea::vertical()
.max_height(230.)
.show(ui, |ui| {
                    for (label, entry) in [("Before", &preview.before), ("After", &preview.after)] {
                        crate::theme::strong(ui, told(label));
                        ui.monospace(
                            entry
.as_ref()
.and_then(|row| serde_json::to_string_pretty(row).ok())
.unwrap_or_else(|| "None".into()),
);
                    }
                });
            let committing = crate::dialogs::browser_call::working(ui.ctx(), "templates-commit");
            if ui.add(crate::kit::cmd("Commit Template Change")).clicked() || committing {
                let approved = PreviewCommit {
                    request: request.clone(),
                    preview_sha256: preview.preview_sha256.clone(),
                };
                #[cfg(not(target_arch = "wasm32"))]
                let result = Client::from_env(&origin).and_then(|client| {
                    ui_blocking!([sam_commands::exchange_templates::Preview] client
.commit_exchange_template(&approved)
.map_err(|error| error.to_string()))
                });
                // The browser sends it as a job and asks again each frame until the server has answered.
                #[cfg(target_arch = "wasm32")]
                let result = Client::from_env(&origin).and_then(|client| {
                    crate::dialogs::browser_call::call("templates-commit", || async move {
                        client.commit_exchange_template(&approved).await.map_err(|error| error.to_string())
                    })
                });
                match result {
                    Err(error) if crate::dialogs::browser_call::is_busy(&error) => {}
                    Ok(saved) => {
                        self.review = None;
                        self.error = calm(self.load(origin));
                        return (
                            false,
                            Some(Ok(format!(
                                "Committed template revision {}.",
                                saved.revision
))),
);
                    }
                    Err(error) => self.error = Some(error),
                }
            }
            if ui.add(crate::kit::cmd("Cancel Preview")).clicked() {
                self.review = None;
                self.error = None;
            }
        } else {
            egui::ScrollArea::vertical()
.max_height(150.)
.show(ui, |ui| {
                    for row in &self.catalog.entries {
                        let key = &row.key;
                        let text = format!("{} / {} / {}", key.family.label(), key.scope.label(), key.name);
                        if crate::file_grid::row(ui, self.selected.as_ref() == Some(key), text)
.clicked()
                        {
                            self.selected = Some(key.clone());
                            self.name.clone_from(&key.name);
                            self.family = Some(key.family);
                            self.scope = Some(key.scope);
                            if let Ok(value) = serde_json::to_value(&row.definition)
                                && let Ok(text) = serde_json::to_string_pretty(&value["settings"])
                            {
                                self.settings = text;
                            }
                        }
                    }
                });
            crate::kit::row(ui, |ui| {
                ui.label(tr("Name"));
                ui.text_edit_singleline(&mut self.name);
                egui::ComboBox::from_label(tr("Family"))
.selected_text(told(self.family.unwrap_or(Family::Excel).label()))
.show_ui(ui, |ui| {
                        for family in [Family::Microsoft, Family::Compat, Family::Excel] {
                            ui.selectable_value(
                                &mut self.family,
                                Some(family),
                                told(family.label()),
);
                        }
                    });
                egui::ComboBox::from_label(tr("Scope"))
.selected_text(told(self.scope.unwrap_or(Scope::Personal).label()))
.show_ui(ui, |ui| {
                        for scope in [Scope::Personal, Scope::Shared] {
                            ui.selectable_value(&mut self.scope, Some(scope), told(scope.label()));
                        }
                    });
            });
            let label = ui.label(tr("Template settings"));
            ui.add(
                egui::TextEdit::multiline(&mut self.settings)
.desired_width(crate::kit::within(ui, 470.))
.desired_rows(7),
)
.labelled_by(label.id);
            let key = Key {
                family: self.family.unwrap_or(Family::Excel),
                scope: self.scope.unwrap_or(Scope::Personal),
                name: self.name.trim().into(),
            };
            let existing = self.catalog.entries.iter().any(|entry| entry.key == key);
            crate::layout::button_strip(ui, |ui| {
                let occupied =
                    self.loaded_origin.as_deref() == Some(origin.as_str()) && !key.name.is_empty();
                let editing = crate::dialogs::browser_call::working(ui.ctx(), "templates-preview-edit");
                if ui
.add_enabled(
                        occupied,
                        egui::Button::new(if existing {
                            tr("Preview Edit")
                        } else {
                            tr("Preview Create")
                        }),
)
.clicked()
                    || editing
                {
                    let result = self.definition(key.family).and_then(|definition| {
                        self.preview(
                            &origin,
                            "templates-preview-edit",
                            if existing {
                                Change::Edit {
                                    key: key.clone(),
                                    definition,
                                }
                            } else {
                                Change::Create {
                                    key: key.clone(),
                                    definition,
                                }
                            },
)
                    });
                    self.error = calm(result);
                }
                let deleting = crate::dialogs::browser_call::working(ui.ctx(), "templates-preview-delete");
                if ui
.add_enabled(occupied && existing, crate::kit::cmd("Preview Delete").min_size(egui::vec2(crate::layout::STRIP_BUTTON, 0.)))
.clicked()
                    || deleting
                {
                    self.error = calm(self.preview(&origin, "templates-preview-delete", Change::Delete { key: key.clone() }));
                }
                if let Some(from) = self
.selected
.clone()
.filter(|from| from.family == key.family && from.scope != key.scope)
                {
                    let copying = crate::dialogs::browser_call::working(ui.ctx(), "templates-preview-copy");
                    if ui
.add_enabled(
                            occupied && !existing,
                            crate::kit::cmd("Preview Copy Across Scopes").min_size(egui::vec2(crate::layout::STRIP_BUTTON, 0.)),
)
.clicked()
                        || copying
                    {
                        self.error = calm(self.preview(&origin, "templates-preview-copy", Change::Copy { from, key }));
                    }
                }
            });
        }
        if let Some(error) = &self.error {
            ui.colored_label(crate::theme::CRITICAL, told(error));
        }
        (crate::list_dialog::close_button(ui), None)
    }

    fn definition(&self, family: Family) -> Result<Definition, String> {
        let bytes = self.settings.as_bytes();
        match family {
            Family::Excel => {
                sam_exchange::xlsx_template::Template::parse(bytes).map(Definition::Excel)
            }
            Family::Microsoft => sam_domain::strict_json::parse(bytes).map(Definition::Microsoft),
            Family::Compat => sam_domain::strict_json::parse(bytes).map(Definition::Compat),
        }
    }

    /// `replay_key` names this call for the browser, which asks again each frame until the server answers.
    fn preview(&mut self, origin: &str, replay_key: &str, change: Change) -> Result<(), String> {
        let request = Request {
            expected_revision: self.catalog.revision,
            change,
        };
        #[cfg(not(target_arch = "wasm32"))]
        let result = {
            let _ = replay_key;
            ui_blocking!(Client::from_env(origin)?
.preview_exchange_template(&request)
.map_err(|e| e.to_string()))?
        };
        #[cfg(target_arch = "wasm32")]
        let result = {
            let (client, request) = (Client::from_env(origin)?, request.clone());
            crate::dialogs::browser_call::call(replay_key, || async move {
                client.preview_exchange_template(&request).await.map_err(|e| e.to_string())
            })?
        };
        self.review = Some((request, result));
        Ok(())
    }
}
