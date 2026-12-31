//! Admin > Users and Global Profiles... (ADMINISTRATION-001, -002), for a shared server's administrator.
//! Global Profiles: The standard shipped global profiles with SAM's global privileges; add, edit, delete.
//! Users: each account's global profile, and its OBS assignments with the project security profile each
//! gives on the projects that OBS element (or one below it) is responsible for. A standalone workspace has
//! no accounts, so the window only says so.
use crate::lang::{told, tr, trs, word};
use crate::app::App;
use eframe::egui;
use sam_domain::global_security::{Change, GLOBAL_PRIVILEGES, GlobalProfile, NO_GLOBAL_PRIVILEGES, Settings, UserObs};
use std::collections::BTreeMap;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Tab {
    #[default]
    Users,
    Profiles,
}

#[derive(Debug, Default)]
pub(crate) struct GlobalSecurity {
    tab: Tab,
    saved: Option<Settings>,
    draft: Option<Settings>,
    accounts: Vec<String>,
    project_profiles: Vec<String>,
    obs: Vec<(usize, String, String)>,
    account: String,
    profile: String,
    new_profile: String,
    add_obs: (String, String),
    error: Option<String>,
    note: Option<String>,
    loaded: bool,
    /// Browser only: the server has not answered the reload yet / the OBS list is still to be read.
    #[cfg(target_arch = "wasm32")]
    loading: bool,
    #[cfg(target_arch = "wasm32")]
    obs_waiting: bool,
    approval: Option<(Change, sam_lan_client::global_security::Preview)>,
}

fn client(app: &App) -> Result<sam_lan_client::Client, String> {
    let (origin, _) = app.lan.target();
    if origin.is_empty() {
        return Err("No shared server is open".into());
    }
    sam_lan_client::Client::from_env(&origin).map_err(|e| e.to_string())
}

/// The profiles, the people and their places as the server has them now, for the built-in reports.
pub(crate) fn saved(app: &App) -> Result<Settings, String> {
    client(app).and_then(|c| ui_blocking!([sam_lan_client::global_security::GlobalSecurity] c.global_security().map_err(|e| e.to_string()))).map(|s| s.settings)
}

impl GlobalSecurity {
    fn reload(&mut self, app: &App) {
        self.loaded = true;
        self.approval = None;
        #[cfg(not(target_arch = "wasm32"))]
        let answer = client(app).and_then(|c| ui_blocking!([sam_lan_client::global_security::GlobalSecurity] c.global_security().map_err(|e| e.to_string())));
        // The browser asks as a job; the window comes back each frame until the server answers.
        #[cfg(target_arch = "wasm32")]
        let answer = client(app).and_then(|c| {
            crate::dialogs::browser_call::call("security-load", || async move { c.global_security().await.map_err(|e| e.to_string()) })
        });
        #[cfg(target_arch = "wasm32")]
        {
            if matches!(&answer, Err(e) if crate::dialogs::browser_call::is_busy(e)) {
                self.loading = true;
                return;
            }
            self.loading = false;
        }
        match answer {
            Ok(g) => {
                self.saved = Some(g.settings.clone());
                self.draft = Some(g.settings);
                self.accounts = g.accounts;
                self.project_profiles = g.project_profiles;
                self.error = None;
            }
            Err(e) => self.error = Some(e),
        }
        #[cfg(target_arch = "wasm32")]
        {
            self.obs_waiting = true;
            self.read_obs(app);
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.obs = crate::obs_ui::load(app)
.map(|d| d.tree().into_iter().map(|(depth, id)| { let n = d.nodes[&id].name.clone(); (depth, id, n) }).collect())
.unwrap_or_default();
        }
    }

    /// Browser only: the OBS list, once the server has answered.
    #[cfg(target_arch = "wasm32")]
    fn read_obs(&mut self, app: &App) {
        let answer = crate::obs_ui::load(app);
        if matches!(&answer, Err(e) if crate::dialogs::browser_call::is_busy(e)) {
            return;
        }
        self.obs_waiting = false;
        self.obs = answer
.map(|d| d.tree().into_iter().map(|(depth, id)| { let n = d.nodes[&id].name.clone(); (depth, id, n) }).collect())
.unwrap_or_default();
    }

    fn change(saved: &Settings, draft: &Settings) -> Change {
        let profiles: BTreeMap<String, GlobalProfile> =
            draft.profiles.iter().filter(|(k, v)| saved.profiles.get(*k) != Some(*v)).map(|(k, v)| (k.clone(), v.clone())).collect();
        let remove_profiles = saved.profiles.keys().filter(|k| !draft.profiles.contains_key(*k)).cloned().collect();
        let mut accounts = BTreeMap::new();
        for (a, p) in &draft.accounts {
            if saved.accounts.get(a) != Some(p) {
                accounts.insert(a.clone(), Some(p.clone()));
            }
        }
        for a in saved.accounts.keys() {
            if !draft.accounts.contains_key(a) {
                accounts.insert(a.clone(), None);
            }
        }
        Change {
            expected_revision: saved.revision,
            profiles,
            remove_profiles,
            accounts,
            add_user_obs: draft.user_obs.difference(&saved.user_obs).cloned().collect(),
            remove_user_obs: saved.user_obs.difference(&draft.user_obs).cloned().collect(),
        }
    }

    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui, _ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Users and Global Profiles");
        let mut close = false;
        if !app.lan.active() {
            ui.label(tr("A standalone workspace has no accounts. Open a shared project to manage its server's users and global profiles."));
            if crate::list_dialog::close_button(ui) {
                close = true;
            }
            return (close, None);
        }
        #[cfg(target_arch = "wasm32")]
        {
            crate::dialogs::browser_call::set_ctx(ui.ctx());
            if self.loading {
                self.reload(app);
            } else if self.obs_waiting {
                self.read_obs(app);
            }
        }
        crate::dialogs::browser_call::show_working(ui);
        if !self.loaded {
            crate::obs_ui::forget_kept();
            self.reload(app);
        }
        crate::kit::row(ui, |ui| {
            if crate::theme::tab(ui, self.tab == Tab::Users, "Users").clicked() { self.tab = Tab::Users; }
            if crate::theme::tab(ui, self.tab == Tab::Profiles, "Global Profiles").clicked() { self.tab = Tab::Profiles; }
        });
        crate::kit::rule(ui);
        if let Some(draft) = self.draft.as_mut() {
            match self.tab {
                Tab::Users => {
                    crate::kit::row(ui, |ui| {
                        egui::ScrollArea::vertical().id_salt("gs-accounts").max_height(300.).show(ui, |ui| {
                            crate::kit::set_width(ui, 180.);
                            if self.accounts.is_empty() {
                                crate::file_grid::empty_note(ui, "There are no users yet. Add one with the user fields beside this list.");
                            }
                            for a in &self.accounts {
                                if crate::file_grid::row(ui, self.account == *a, a).clicked() {
                                    self.account = a.clone();
                                }
                            }
                        });
                        crate::kit::rule(ui);
                        ui.vertical(|ui| {
                            if self.account.is_empty() {
                                ui.label(tr("Select an account."));
                                return;
                            }
                            let account = self.account.clone();
                            crate::kit::row(ui, |ui| {
                                ui.label(tr("Global profile"));
                                let current = draft.accounts.get(&account).cloned().unwrap_or_else(|| NO_GLOBAL_PRIVILEGES.into());
                                let mut choice = current.clone();
                                egui::ComboBox::from_id_salt("gs-global").selected_text(word(&current)).show_ui(ui, |ui| {
                                    for name in draft.profiles.keys() {
                                        ui.selectable_value(&mut choice, name.clone(), word(name));
                                    }
                                }).response.accessible_name(tr("Global profile"));
                                if choice != current {
                                    if choice == NO_GLOBAL_PRIVILEGES {
                                        draft.accounts.remove(&account);
                                    } else {
                                        draft.accounts.insert(account.clone(), choice);
                                    }
                                }
                            });
                            crate::theme::strong(ui, tr("OBS assignments (project access)"));
                            let mine: Vec<UserObs> = draft.user_obs.iter().filter(|u| u.account == account).cloned().collect();
                            for u in mine {
                                crate::kit::row(ui, |ui| {
                                    let name = self.obs.iter().find(|o| o.1 == u.obs).map(|o| o.2.clone()).unwrap_or_else(|| u.obs.clone());
                                    ui.label(format!("{name}: {}", u.profile));
                                    if ui.small_button(tr("Remove")).clicked() {
                                        draft.user_obs.remove(&u);
                                    }
                                });
                            }
                            crate::kit::row(ui, |ui| {
                                egui::ComboBox::from_id_salt("gs-obs")
.selected_text(self.obs.iter().find(|o| o.1 == self.add_obs.0).map(|o| o.2.clone()).unwrap_or_else(|| "OBS element".into()))
.show_ui(ui, |ui| {
                                        for (depth, id, name) in &self.obs {
                                            ui.selectable_value(&mut self.add_obs.0, id.clone(), format!("{}{name}", "  ".repeat(*depth)));
                                        }
                                    }).response.accessible_name(tr("OBS element"));
                                egui::ComboBox::from_id_salt("gs-proj-profile")
.selected_text(told(if self.add_obs.1.is_empty() { "Project profile".to_string() } else { self.add_obs.1.clone() }))
.show_ui(ui, |ui| {
                                        for p in &self.project_profiles {
                                            ui.selectable_value(&mut self.add_obs.1, p.clone(), told(p));
                                        }
                                    }).response.accessible_name(tr("Project profile"));
                                let ready = !self.add_obs.0.is_empty() && !self.add_obs.1.is_empty();
                                if ui.add_enabled(ready, crate::kit::cmd("Assign")).clicked() {
                                    draft.user_obs.insert(UserObs { account: account.clone(), obs: self.add_obs.0.clone(), profile: self.add_obs.1.clone() });
                                }
                            });
                            ui.small(tr("An OBS assignment gives the profile on every project whose responsible manager is that element or one below it. An explicit project grant (SAM Accounts) wins."));
                        });
                    });
                }
                Tab::Profiles => {
                    crate::kit::row(ui, |ui| {
                        egui::ScrollArea::vertical().id_salt("gs-profiles").max_height(300.).show(ui, |ui| {
                            crate::kit::set_width(ui, 200.);
                            if draft.profiles.is_empty() {
                                crate::file_grid::empty_note(ui, "There are no security profiles yet. Add one with the profile fields beside this list.");
                            }
                            for name in draft.profiles.keys() {
                                if crate::file_grid::row(ui, self.profile == *name, name).clicked() {
                                    self.profile = name.clone();
                                }
                            }
                        });
                        crate::kit::rule(ui);
                        ui.vertical(|ui| {
                            let name = self.profile.clone();
                            if let Some(p) = draft.profiles.get_mut(&name) {
                                crate::theme::strong(ui, &name);
                                ui.checkbox(&mut p.superuser, tr("Superuser (every global privilege)"));
                                ui.add_enabled_ui(!p.superuser, |ui| {
                                    for (id, label) in GLOBAL_PRIVILEGES {
                                        let mut on = p.privileges.contains(*id);
                                        if ui.checkbox(&mut on, told(*label)).changed() {
                                            if on { p.privileges.insert(id.to_string()); } else { p.privileges.remove(*id); }
                                        }
                                    }
                                });
                                if ui.add(crate::kit::cmd("Delete Profile")).clicked() {
                                    draft.profiles.remove(&name);
                                    self.profile.clear();
                                }
                            } else {
                                ui.label(tr("Select a profile."));
                            }
                            crate::kit::row(ui, |ui| {
                                ui.text_edit_singleline(&mut self.new_profile);
                                let free = !self.new_profile.trim().is_empty() && !draft.profiles.contains_key(self.new_profile.trim());
                                if ui.add_enabled(free, crate::kit::cmd("Add Profile")).clicked() {
                                    let n = self.new_profile.trim().to_string();
                                    draft.profiles.insert(n.clone(), GlobalProfile::default());
                                    self.profile = n;
                                    self.new_profile.clear();
                                }
                            });
                        });
                    });
                }
            }
        }
        crate::kit::rule(ui);
        if let Some(e) = &self.error {
            ui.colored_label(crate::theme::CRITICAL, told(e));
        } else if let Some(n) = &self.note {
            ui.label(n);
        }
        let change = self.saved.as_ref().zip(self.draft.as_ref())
.filter(|(saved, draft)| saved != draft)
.map(|(saved, draft)| Self::change(saved, draft));
        if self.approval.as_ref().is_some_and(|(approved, _)| change.as_ref() != Some(approved)) {
            self.approval = None;
        }
        if let Some((change, preview)) = &self.approval {
            ui.label(trs(format!("Review the global security change")));
            ui.collapsing(tr("Approved profiles, accounts and OBS assignments"), |ui| {
                egui::ScrollArea::vertical().max_height(200.).show(ui, |ui| {
                    if let Ok(text) = serde_json::to_string_pretty(change) {
                        ui.monospace(told(text));
                    }
                });
            });
        }
        crate::kit::row(ui, |ui| {
            if let Some((request, preview)) = &self.approval {
                let committing = crate::dialogs::browser_call::working(ui.ctx(), "security-commit");
                if ui.add(crate::kit::cmd("Commit Global Security")).clicked() || committing {
                    let approval = sam_commands::lan::PreviewCommit {
                        request: request.clone(),
                        preview_sha256: preview.preview_sha256.clone(),
                    };
                    #[cfg(not(target_arch = "wasm32"))]
                    let sent = client(app).and_then(|c| ui_blocking!([sam_domain::global_security::Settings] c.commit_global_security(&approval).map_err(|e| e.to_string())));
                    // The browser sends it as a job and asks again each frame until the server answers.
                    #[cfg(target_arch = "wasm32")]
                    let sent = client(app).and_then(|c| {
                        crate::dialogs::browser_call::call("security-commit", || async move { c.commit_global_security(&approval).await.map_err(|e| e.to_string()) })
                    });
                    match sent {
                        Err(e) if crate::dialogs::browser_call::is_busy(&e) => {}
                        Ok(s) => {
                            self.saved = Some(s.clone());
                            self.draft = Some(s);
                            self.approval = None;
                            self.note = Some("Saved. OBS project access was brought up to date.".into());
                            self.error = None;
                        }
                        Err(e) => self.error = Some(e),
                    }
                }
            } else if let Some(change) = change {
                let previewing = crate::dialogs::browser_call::working(ui.ctx(), "security-preview");
                if ui.add(crate::kit::cmd("Preview Global Security")).clicked() || previewing {
                    #[cfg(not(target_arch = "wasm32"))]
                    let sent = client(app).and_then(|c| ui_blocking!(c.preview_global_security(&change).map_err(|e| e.to_string())));
                    // The browser sends it as a job and asks again each frame until the server answers.
                    #[cfg(target_arch = "wasm32")]
                    let sent = client(app).and_then(|c| {
                        let change = change.clone();
                        crate::dialogs::browser_call::call("security-preview", || async move { c.preview_global_security(&change).await.map_err(|e| e.to_string()) })
                    });
                    match sent {
                        Err(e) if crate::dialogs::browser_call::is_busy(&e) => {}
                        Ok(preview) => {
                            self.approval = Some((change, preview));
                            self.error = None;
                        }
                        Err(e) => self.error = Some(e),
                    }
                }
            }
            if ui.add(crate::kit::cmd("Reload")).clicked() {
                crate::obs_ui::forget_kept();
                self.reload(app);
            }
            if crate::list_dialog::close_button(ui) {
                close = true;
            }
        });
        (close, None)
    }
}
