//! View > Bars and View > Time Scale (and the Layout toolbar's Bars and Time Scale) with no project open
//!. The standard layouts belong to the user, so the Gantt chart's bars and time scale can be set before any project
//! is open. SAM keeps them in the workspace's global layout (sam_domain::global_layouts): this window edits it with the
//! same Gantt chart section the project's Layouts dialog has, and a project that holds no layout of its own shows it.
use crate::lang::{told, tr};
use crate::{app::App, layouts::Draft};
use eframe::egui;
use sam_domain::layouts::ActivityLayout;

/// The open window: the layout as edited, the revision it was read at and any refusal.
pub(crate) struct GlobalLayoutWindow {
    draft: Draft,
    revision: i64,
    message: Option<String>,
}

impl App {
    /// Reads the workspace's global layout into the cache `visible_layout` uses.
    pub(crate) fn reload_global_layout(&mut self) {
        self.global_layout = self.store.as_ref().and_then(|s| s.global_layouts().ok()).and_then(|g| g.layout());
        self.global_layout_loaded = true;
    }

    /// View > Bars / Time Scale with no project open.
    pub(crate) fn open_global_layout(&mut self, ctx: &egui::Context) {
        let Some(store) = &self.store else {
            self.report(Err("Open a workspace first: the layouts are kept in it.".into()));
            return;
        };
        match store.global_layouts() {
            Ok(g) => {
                ctx.data_mut(|d| d.insert_temp(crate::layouts::gantt_options_open_id(), true));
                self.global_layout_window = Some(GlobalLayoutWindow {
                    draft: Draft {
                        name: sam_domain::global_layouts::NAME.into(),
                        layout: g.layout().unwrap_or_else(ActivityLayout::default),
                        shared: Default::default(), file_path: String::new(), compat_builtin: String::new(),
                        file_replace: false, local_review: None,
                    },
                    revision: g.revision,
                    message: None,
                });
            }
            Err(e) => self.report(Err(e)),
        }
    }

    /// Draws the global layout window while it is open (called once a frame).
    pub(crate) fn show_global_layout_window(&mut self, ctx: &egui::Context) {
        let Some(mut w) = self.global_layout_window.take() else { return };
        let (mut ok, mut cancel) = (false, false);
        let modal = crate::theme::Modal::new(egui::Id::new("compat-global-layout")).show(ctx, |ui| {
            crate::kit::set_min_width(ui, 720.);
            crate::theme::heading(ui, "Layouts");
            ui.weak(tr("No project is open: these Gantt chart settings are the workspace's layout, shown by every project that has no layout of its own."));
            egui::ScrollArea::vertical().id_salt("global-layout-body").max_height(420.).show(ui, |ui| {
                crate::layouts::gantt_editor(ui, &mut w.draft);
            });
            if let Some(m) = &w.message {
                ui.colored_label(crate::theme::CRITICAL, told(m));
            }
            crate::kit::rule(ui);
            (ok, cancel) = crate::dialogs::button_row(ui, "OK", true);
        });
        cancel |= crate::kit::dismissed(&modal);
        if ok {
            let result = match self.store.as_mut() {
                Some(store) => store.global_layouts().and_then(|g| {
                    let set = g.with_layout(w.draft.layout.clone());
                    store.save_global_layouts(w.revision, &set).map(|_| ())
                }),
                None => Err("No workspace is open.".into()),
            };
            match result {
                Ok(()) => {
                    self.reload_global_layout();
                    self.refresh_layout();
                    self.report(Ok("Workspace layout saved.".into()));
                    return;
                }
                Err(e) => w.message = Some(e),
            }
        }
        if !cancel { self.global_layout_window = Some(w); }
    }
}
