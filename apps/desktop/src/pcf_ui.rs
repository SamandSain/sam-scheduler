//! Tools > Global Change specification: export the project's rules to a SAM specification file
//! and import one (CONTROLS-016). The standard.pcf file form (one specification per line); SAM's earlier SAM-PCF file is still read.
//! Import is reviewed: choose how name collisions are handled, read the per-rule list, then apply.
use crate::lang::{told, tr, word};
use crate::app::App;
use eframe::egui;
use sam_commands::{global_change::{self, PcfCollision}, Session};
use std::path::PathBuf;

#[derive(Debug)]
pub struct Draft {
    path: String,
    policy: PcfCollision,
    text: Option<String>,
    review: Vec<String>,
}

impl Draft {
    pub fn new(session: &Session, workspace: &std::path::Path) -> Self {
        let folder = workspace.parent().unwrap_or(std::path::Path::new("."));
        let name = format!("{}-global-change.pcf", session.document().input.project.id);
        Self { path: folder.join(name).display().to_string(), policy: PcfCollision::Refuse, text: None, review: vec![] }
    }
}

fn label(p: PcfCollision) -> &'static str {
    match p {
        PcfCollision::Refuse => "Refuse the import if an ID exists",
        PcfCollision::Replace => "Replace the project's rule",
        PcfCollision::Skip => "Keep the project's rule, skip the file's",
        PcfCollision::Rename => "Import under a new ID (ID-2, ID-3...)",
    }
}

impl App {
    pub(crate) fn pcf_body(&mut self, ui: &mut egui::Ui, draft: &mut Draft) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Global Change specification");
        ui.label(tr("Export the project's Global Change rules to a file, or import rules from one. A rule that uses a field or test the file format cannot hold is rejected, and the rule is named."));
        let mut outcome = None;
        let mut close = false;
        crate::kit::row(ui, |ui| {
            let l = ui.label(tr("File"));
            crate::file_picker::path_box(ui, &mut draft.path, crate::file_picker::Kind::Save, "Global Change file", f32::INFINITY).labelled_by(l.id);
        });
        if self.lan.active() {
            ui.label(tr("A company project can export its Global Change rules to a file here. Add rules to a company project in Global Change."));
        }
        if draft.text.is_none() {
            crate::kit::row(ui, |ui| {
                if ui.add(crate::kit::cmd("Export rules")).clicked() {
                    let path = PathBuf::from(draft.path.trim());
                    outcome = Some(
                        self.session
.as_ref()
.ok_or_else(|| "No project is open".to_string())
.and_then(|s| global_change::pcf_export(s.document()))
.and_then(|text| crate::files::write_io(&path, text.as_bytes()).map_err(|e| format!("Could not write {}: {e}", path.display())))
.map(|()| format!("Exported rules to {}", path.display())),
);
                }
                if ui.add_enabled(!self.lan.active(), crate::kit::cmd("Read file to import")).on_disabled_hover_text(tr("Importing a file is for a local project. Add rules to a company project in Global Change.")).clicked() {
                    let path = PathBuf::from(draft.path.trim());
                    match crate::files::read_to_string(&path).map_err(|e| format!("Could not read {}: {e}", path.display())) {
                        Ok(text) => match self.pcf_review(&text, draft.policy) {
                            Ok(review) => {
                                draft.review = review;
                                draft.text = Some(text);
                            }
                            Err(e) => outcome = Some(Err(e)),
                        },
                        Err(e) => outcome = Some(Err(e)),
                    }
                }
            });
        } else {
            crate::theme::strong(ui, tr("Name collisions"));
            let before = draft.policy;
            for p in [PcfCollision::Refuse, PcfCollision::Replace, PcfCollision::Skip, PcfCollision::Rename] {
                ui.radio_value(&mut draft.policy, p, word(label(p)));
            }
            if draft.policy != before {
                let text = draft.text.clone().unwrap_or_default();
                draft.review = match self.pcf_review(&text, draft.policy) {
                    Ok(review) => review,
                    Err(e) => vec![e],
                };
            }
            crate::theme::strong(ui, tr("Review"));
            egui::ScrollArea::vertical().max_height(260.).show(ui, |ui| {
                for line in &draft.review {
                    ui.label(told(line));
                }
            });
            crate::kit::row(ui, |ui| {
                if ui.add(crate::kit::cmd("Apply import")).clicked() {
                    let text = draft.text.take().unwrap_or_default();
                    outcome = Some(self.pcf_apply(&text, draft.policy).map(|n| format!("Imported {n} global change rule(s); Commit to save.")));
                }
                if ui.add(crate::kit::cmd("Choose another file")).clicked() {
                    draft.text = None;
                    draft.review.clear();
                }
            });
        }
        if crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked() {
            close = true;
        }
        (close, outcome)
    }

    fn pcf_review(&self, text: &str, policy: PcfCollision) -> Result<Vec<String>, String> {
        if self.lan.active() {
            return Err("A company project can export its Global Change rules to a file here. Importing a file is for a local project: add rules to a company project in Global Change.".into());
        }
        let session = self.session.as_ref().ok_or("No project is open")?;
        global_change::pcf_import_summary(session.document(), text, policy)
    }

    fn pcf_apply(&mut self, text: &str, policy: PcfCollision) -> Result<usize, String> {
        if self.lan.active() {
            return Err("A company project can export its Global Change rules to a file here. Importing a file is for a local project: add rules to a company project in Global Change.".into());
        }
        self.require_modal_drafts_saved()?;
        self.require_project_editable()?;
        let lines = self.session.as_mut().ok_or("No project is open")?.import_global_change_file(text, policy)?;
        Ok(lines.iter().filter(|l| !l.contains("skipped")).count())
    }
}
