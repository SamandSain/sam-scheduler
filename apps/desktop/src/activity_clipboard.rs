//! Drafts for the activity paste and renumber workflow.
use crate::lang::{told, tr};
use crate::{
    app::{App, View},
    dialogs::Dialog,
    review::{Follow, Staged},
};
use eframe::egui;
use sam_commands::{
    ActivityClipboard, Command, CopyOptions, ReviewRoute, RenumberMode, RenumberRow, renumber_duplicates,
    renumber_proposal,
};

#[derive(Clone, Debug)]
pub struct CopyDraft {
    pub clipboard: ActivityClipboard,
    pub wbs: String,
    pub options: CopyOptions,
    pub skip_next: bool,
}

#[derive(Clone, Debug)]
pub enum Destination {
    Paste {
        clipboard: ActivityClipboard,
        wbs: String,
        options: CopyOptions,
    },
    Renumber,
}

#[derive(Clone, Debug)]
pub struct RenumberDraft {
    pub ids: Vec<String>,
    pub destination: Destination,
    pub mode: usize,
    pub increment: String,
    pub prefix: String,
    pub suffix: String,
    pub step: String,
    pub characters: String,
    pub replacement: String,
}

#[derive(Clone, Debug)]
pub struct DuplicateDraft {
    pub destination: Destination,
    pub rows: Vec<RenumberRow>,
    pub occupied: Vec<String>,
    pub duplicated: Vec<usize>,
}

impl App {
    pub fn ordered_activity_selection(&self) -> Vec<String> {
        self.activity_rows
.items
.iter()
.filter(|r| {
                !r.group
                    && (self.selected_activities.contains(&r.id)
                        || self.selected_activities.is_empty() && r.id == self.selected)
            })
.map(|r| r.id.clone())
.collect()
    }

    pub fn copy_selected_activities(&mut self, cut: bool) {
        let ids = self.ordered_activity_selection();
        let count = ids.len();
        let result = self
.session
.as_ref()
.ok_or("No project is open".to_string())
.and_then(|s| s.copy_activities(ids, cut));
        match result {
            Ok(clip) => {
                self.activity_clipboard = Some(clip);
                self.report(Ok(match (cut, count) {
                    (true, 1) => "Cut 1 activity. Click the activity or WBS group to put it with, then choose Edit > Paste.".to_owned(),
                    (true, _) => format!("Cut {count} activities. Click the activity or WBS group to put them with, then choose Edit > Paste."),
                    (false, 1) => "Copied 1 activity. Click the activity or WBS group to put it with, then choose Edit > Paste.".to_owned(),
                    (false, _) => format!("Copied {count} activities. Click the activity or WBS group to put them with, then choose Edit > Paste."),
                }));
            }
            Err(e) => self.report(Err(e)),
        }
    }

    pub fn paste_selected_activities(&mut self) {
        if self.view != View::Activities {
            self.report(Err("Activities are pasted in the Activities window.".into()));
            return;
        }
        match self.activity_clipboard.clone() {
            Some(clipboard) => {
                // On a selected activity the pasted ones go into its group, as rows are pasted beside a row elsewhere.
                let beside = self.session.as_ref().and_then(|s| s.document().input.activities.iter().find(|a| a.id == self.selected)).map(|a| a.wbs.clone());
                let wbs = beside.unwrap_or_else(|| self.selected_wbs.clone());
                if let Some(options) = self.copy_options_preference.clone() {
                    let destination = Destination::Paste {
                        clipboard: clipboard.clone(),
                        wbs,
                        options,
                    };
                    match self.renumber_draft(clipboard.activities.clone(), destination) {
                        Ok(draft) => self.open_dialog(Dialog::RenumberActivities {
                            draft: Box::new(draft),
                        }),
                        Err(e) => self.report(Err(e)),
                    }
                } else {
                    self.open_dialog(Dialog::CopyActivityOptions {
                        draft: Box::new(CopyDraft {
                            clipboard,
                            wbs,
                            options: CopyOptions::default(),
                            skip_next: false,
                        }),
                    });
                }
            }
            None => self.report(Err("Copy or cut activities first".into())),
        }
    }

    pub fn open_activity_renumber(&mut self) {
        let ids = self.ordered_activity_selection();
        if ids.is_empty() {
            self.report(Err("Select activities to renumber".into()));
            return;
        }
        match self.renumber_draft(ids, Destination::Renumber) {
            Ok(draft) => self.open_dialog(Dialog::RenumberActivities {
                draft: Box::new(draft),
            }),
            Err(e) => self.report(Err(e)),
        }
    }

    fn renumber_draft(
        &self,
        ids: Vec<String>,
        destination: Destination,
) -> Result<RenumberDraft, String> {
        let doc = self
.session
.as_ref()
.ok_or("No project is open")?
.document();
        let n = sam_commands::activity_numbering_defaults(doc)?;
        let integral = |value: &str| -> String {
            if let Some((whole, fraction)) = value.split_once('.') {
                if !whole.is_empty()
                    && whole.bytes().all(|b| b.is_ascii_digit())
                    && fraction.bytes().all(|b| b == b'0')
                {
                    return whole.into();
                }
            }
            value.into()
        };
        let base = integral(&n.base);
        let step = integral(&n.step);
        Ok(RenumberDraft {
            ids,
            destination,
            mode: 1,
            increment: step.clone(),
            prefix: n.prefix,
            suffix: base,
            step,
            characters: "1".into(),
            replacement: String::new(),
        })
    }

    pub fn copy_options_body(
        &mut self,
        ui: &mut egui::Ui,
        draft: &mut CopyDraft,
) -> (bool, Option<Dialog>, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Copy Activity Options");
        ui.label(tr("Specify the activity information to be copied"));
        // The standard behaviour hides chkReuse on this form; its OK handler does not read it.
        crate::kit::set_min_width(ui, 480.);
        ui.columns(2, |columns| {
            let left = &mut columns[0];
            left.checkbox(&mut draft.options.resources, tr("Resource & Role Assignments"));
            left.add_enabled_ui(draft.options.resources, |ui| {
                ui.checkbox(&mut draft.options.assignment_codes, tr("Assignment Codes"));
            });
            left.checkbox(&mut draft.options.relationships, tr("Relationships"));
            left.add_enabled_ui(draft.options.relationships, |ui| {
                ui.checkbox(&mut draft.options.only_between, tr("Only between copied activities"));
            });
            left.checkbox(&mut draft.options.expenses, tr("Expenses"));
            left.checkbox(&mut draft.options.activity_codes, tr("Activity Codes"));
            let right = &mut columns[1];
            right.checkbox(&mut draft.options.specifications, tr("Specifications"));
            right.checkbox(&mut draft.options.steps, tr("Steps"));
            right.checkbox(&mut draft.options.attributes, tr("Attributes"));
            right.checkbox(&mut draft.options.documents, tr("WPs & Docs"));
            right.checkbox(&mut draft.options.risks, tr("Risks"));
        });
        ui.checkbox(&mut draft.skip_next, tr("Do not show this dialog again."));
        let mut next = None;
        let mut outcome = None;
        let mut cancel = false;
        crate::kit::row(ui, |ui| {
            if crate::dialogs::column_button(ui, crate::theme::primary_button("OK")).clicked() || crate::dialogs::enter_pressed(ui) {
                if draft.skip_next {
                    self.copy_options_preference = Some(draft.options.clone());
                }
                let destination = Destination::Paste {
                    clipboard: draft.clipboard.clone(),
                    wbs: draft.wbs.clone(),
                    options: draft.options.clone(),
                };
                match self.renumber_draft(draft.clipboard.activities.clone(), destination) {
                    Ok(draft) => {
                        next = Some(Dialog::RenumberActivities {
                            draft: Box::new(draft),
                        })
                    }
                    Err(e) => outcome = Some(Err(e)),
                }
            }
            cancel = crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked();
        });
        (cancel, next, outcome)
    }

    pub fn renumber_activities_body(
        &mut self,
        ui: &mut egui::Ui,
        draft: &mut RenumberDraft,
) -> (bool, Option<Dialog>, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Renumber Activity IDs");
        // r18: each choice with its fields indented under it, the captions in one column and the boxes sized to what they
        // hold (they were 280 wide); OK and Cancel in the window's column above Help.
        let field = |ui: &mut egui::Ui, caption: &str, value: &mut String, width: f32| {
            crate::kit::row(ui, |ui| {
                ui.add_space(crate::layout::SP_LG);
                let label = crate::theme::left_cell(ui, [150., 22.], egui::Label::new(told(caption)));
                ui.add(egui::TextEdit::singleline(value).desired_width(crate::kit::within(ui, width))).labelled_by(label.id);
            });
        };
        ui.radio_value(&mut draft.mode, 0, tr("Increment Activity ID based on selected activities"));
        field(ui, "Increment Value", &mut draft.increment, 70.);
        ui.add_space(crate::layout::SP_SM);
        ui.radio_value(&mut draft.mode, 1, tr("Auto-number"));
        field(ui, "Activity ID Prefix", &mut draft.prefix, 110.);
        field(ui, "Activity ID Suffix", &mut draft.suffix, 110.);
        field(ui, "Increment", &mut draft.step, 70.);
        ui.add_space(crate::layout::SP_SM);
        ui.radio_value(&mut draft.mode, 2, tr("Replace beginning characters"));
        field(ui, "Number of characters", &mut draft.characters, 70.);
        field(ui, "Replace With", &mut draft.replacement, 110.);
        let (ok, cancel) = crate::dialogs::button_row(ui, "OK", true);
        let ok = ok || crate::dialogs::enter_pressed(ui);
        if !ok {
            return (cancel, None, None);
        }
        let result = (|| {
            let mode = match draft.mode {
                0 => RenumberMode::Increment {
                    value: draft
.increment
.parse()
.map_err(|_| "Increment Value must be a non-negative integer")?,
                },
                1 => RenumberMode::AutoNumber {
                    prefix: draft.prefix.clone(),
                    suffix: draft.suffix.clone(),
                    increment: draft
.step
.parse()
.map_err(|_| "Increment must be a non-negative integer")?,
                },
                _ => RenumberMode::ReplaceBeginning {
                    characters: draft
.characters
.parse()
.map_err(|_| "Number of characters must be a non-negative integer")?,
                    replacement: draft.replacement.clone(),
                },
            };
            let rows = renumber_proposal(&draft.ids, &mode)?;
            let session = self.session.as_ref().ok_or("No project is open")?;
            let excluded = match &draft.destination {
                Destination::Renumber => true,
                Destination::Paste { clipboard, .. } => clipboard.cut,
            };
            let occupied = session
.document()
.input
.activities
.iter()
.filter(|a| !excluded || !draft.ids.contains(&a.id))
.map(|a| a.id.clone())
.collect::<Vec<_>>();
            let duplicated = renumber_duplicates(&rows, &occupied);
            if duplicated.is_empty() {
                self.apply_numbered_activities(&draft.destination, &rows)
.map(|s| (None, Some(Ok(s))))
            } else {
                Ok((
                    Some(Dialog::DuplicateActivityIds {
                        draft: Box::new(DuplicateDraft {
                            destination: draft.destination.clone(),
                            rows,
                            occupied,
                            duplicated,
                        }),
                    }),
                    None,
))
            }
        })();
        match result {
            Ok((next, outcome)) => (false, next, outcome),
            Err(e) => (false, None, Some(Err(e))),
        }
    }

    pub fn duplicate_activity_ids_body(
        &mut self,
        ui: &mut egui::Ui,
        draft: &mut DuplicateDraft,
) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Duplicates");
        ui.label(tr("Specify a different value for each duplicate Activity ID."));
        egui::ScrollArea::vertical()
.max_height(300.)
.show(ui, |ui| {
                for index in &draft.duplicated {
                    crate::kit::row(ui, |ui| {
                        ui.label(draft.rows[*index].original.as_str());
                        let label = ui.label(tr("New Activity ID"));
                        ui.text_edit_singleline(&mut draft.rows[*index].proposed)
.labelled_by(label.id);
                    });
                }
            });
        let (ok, cancel) = crate::dialogs::button_row(ui, "OK", true);
        let ok = ok || crate::dialogs::enter_pressed(ui);
        if !ok {
            return (cancel, None);
        }
        let remaining = renumber_duplicates(&draft.rows, &draft.occupied);
        if !remaining.is_empty() {
            for index in remaining {
                if !draft.duplicated.contains(&index) {
                    draft.duplicated.push(index);
                }
            }
            return (
                false,
                Some(Err("Enter a unique Activity ID for each duplicate".into())),
);
        }
        (
            false,
            Some(self.apply_numbered_activities(&draft.destination, &draft.rows)),
)
    }

    fn apply_numbered_activities(
        &mut self,
        destination: &Destination,
        rows: &[RenumberRow],
) -> Result<String, String> {
        self.require_modal_drafts_saved()?;
        let s = self.session.as_mut().ok_or("No project is open")?;
        // Activities that carry resource hours move only through the reviewed activity-network
        // route: stage the same command the CLI uses, show the Preview, apply on Confirm.
        // Anything the ordinary route accepts keeps its direct path and gets no extra window.
        let (command, follow) = match destination {
            Destination::Paste { clipboard, wbs, options } => {
                if !s.clipboard_is_current(clipboard) {
                    return Err("The copied project changed; copy the activities again".into());
                }
                let ids: Vec<String> = rows.iter().map(|r| r.proposed.clone()).collect();
                (
                    Command::PasteActivities { ids: clipboard.activities.clone(), cut: clipboard.cut, wbs: wbs.clone(), rows: rows.to_vec(), options: options.clone() },
                    Follow::Paste { clipboard: clipboard.clone(), wbs: wbs.clone(), ids },
)
            }
            Destination::Renumber => (
                Command::RenumberActivities { rows: rows.to_vec() },
                Follow::Renumber { ids: rows.iter().map(|r| r.proposed.clone()).collect() },
),
        };
        if self.lan.active() {
            // A shared project stages the same command on the server's reviewed route; the
            // selection and clipboard follow once the server has committed it.
            self.queue_shared_change_following(command, Some(follow))?;
            return Ok("Reading the shared preview…".into());
        }
        // A local project checked out or held by someone else is read-only here, and a waiting Preview is answered
        // first (edit_rules.rs rules 5 and 2).
        self.require_project_editable()?;
        if self.review_staged.is_some() {
            return Err("Confirm or cancel the change waiting in Review Changes first. Nothing was changed.".into());
        }
        let s = self.session.as_mut().ok_or("No project is open")?;
        if let ReviewRoute::Review(preview) = s.route_for_review(command)? {
            self.review_staged = Some(Staged { preview, done: Some("Activities updated; Undo restores them".into()), follow: Some(follow), shared: false });
            return Ok("Activities ready to review.".into());
        }
        let s = self.session.as_mut().ok_or("No project is open")?;
        match destination {
            Destination::Paste {
                clipboard,
                wbs,
                options,
            } => {
                let ids = s.paste_activities(clipboard, wbs, rows, options)?;
                self.selected_activities = ids.iter().cloned().collect();
                self.selected = ids.first().cloned().unwrap_or_default();
                self.selection_anchor = self.selected.clone();
                self.selected_wbs = wbs.clone();
                self.activity_clipboard = if clipboard.cut {
                    None
                } else {
                    Some(s.copy_activities(clipboard.activities.clone(), false)?)
                };
            }
            Destination::Renumber => {
                s.renumber_activities(rows)?;
                self.selected_activities = rows.iter().map(|r| r.proposed.clone()).collect();
                self.selected = rows.first().map(|r| r.proposed.clone()).unwrap_or_default();
                self.selection_anchor = self.selected.clone();
            }
        }
        self.refresh_rows();
        Ok("Activities updated; Undo restores them".into())
    }
}
