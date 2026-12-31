use crate::lang::{told, tr, trs, word};
use crate::app::App;
use eframe::egui;
use sam_commands::Command;
use sam_domain::{activity_details::{self, DocumentDetails, Edit, Record}, workspace::ProjectDocument};

#[derive(Clone)]
struct Draft {
    record: Record,
    replace: bool,
    /// Document category and status names from Admin Categories (UI-07); empty when they cannot be read here.
    categories: Vec<String>,
    statuses: Vec<String>,
    category_search: String,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            record: Record::Document {
                id: String::new(), name: String::new(), description: String::new(),
                location: String::new(), media_type: String::new(), author: None, reference_number: None, public_location: None,
                private_location: None, parent_document_id: None, details: Default::default(),
            },
            replace: false,
            categories: Vec::new(),
            statuses: Vec::new(),
            category_search: String::new(),
        }
    }
}

/// A document's reference number and details as short words for lists ("Ref 12 | Version 3 | Approved").
fn detail_words(reference: Option<&str>, details: &DocumentDetails) -> String {
    let mut words = vec![];
    if let Some(reference) = reference.filter(|r| !r.is_empty()) { words.push(format!("Ref {reference}")); }
    if !details.version.is_empty() { words.push(format!("Version {}", details.version)); }
    if !details.status.is_empty() { words.push(details.status.clone()); }
    if details.work_product { words.push("Work product".into()); }
    words.join(" | ")
}

/// Titles that begin with the typed search, ignoring case (Assign Work Products & Documents, UI-07).
fn title_matches(title: &str, search: &str) -> bool {
    let search = search.trim();
    search.is_empty() || title.to_lowercase().starts_with(&search.to_lowercase())
}

fn optional_text(ui: &mut egui::Ui, title: &str, value: &mut Option<String>) {
    let mut specified = value.is_some();
    if ui.checkbox(&mut specified, told(title)).changed() {
        *value = specified.then(String::new);
    }
    if let Some(text) = value {
        ui.add(egui::TextEdit::multiline(text).desired_width(crate::kit::within(ui, 480.0)).desired_rows(1));
    }
}

impl App {
    /// A new draft carrying the Admin Categories names a standalone workspace holds; shared projects keep stored names.
    fn document_name_lists(&self) -> Draft {
        let (categories, statuses) = if self.lan.active() {
            (vec![], vec![])
        } else {
            self.store.as_ref().and_then(|store| sam_commands::admin_categories::read(store).ok())
.map(|saved| (saved.dictionary.document_categories, saved.dictionary.document_status)).unwrap_or_default()
        };
        Draft { categories, statuses, ..Draft::default() }
    }

    pub(crate) fn document_details(&mut self, ui: &mut egui::Ui, doc: &ProjectDocument, activity: Option<&str>) {
        let rows = match activity_details::editable(doc) {
            Ok(rows) => rows,
            Err(error) => { ui.colored_label(crate::theme::CRITICAL, told(error)); return; }
        };
        let shared = self.lan.active();
        let can_edit = !shared || self.lan.can_edit();
        let key = ui.scope_id().with(("document-draft", &doc.input.project.id, activity));
        let mut draft = ui.data_mut(|data| data.get_temp::<Draft>(key));
        let mut change = None;
        if let Some(activity_id) = activity {
            // The standard WPs & Docs tab: the documents assigned to the activity (Title, Status Code, Work Product) with
            // Assign, Remove and Details... under the list.
            let pick_key = egui::Id::new(("activity-doc-pick", activity_id));
            let mut picked: Option<String> = ui.data(|d| d.get_temp::<String>(pick_key));
            let assigned: Vec<&Record> = rows.iter().filter(|r| matches!(r, Record::Document { id, .. }
                if rows.iter().any(|l| matches!(l, Record::Link { activity_id: a, document_id, .. } if a == activity_id && document_id == id)))).collect();
            if picked.as_ref().is_some_and(|id| !assigned.iter().any(|r| matches!(r, Record::Document { id: d, .. } if d == id))) {
                picked = None;
            }
            crate::kit::tab_table(ui, "activity-documents", "WPs & Docs", &["Title", "Status Code", "Work Product"], 110., |ui| {
                for row in &assigned {
                    let Record::Document { id, name, details, .. } = row else { continue };
                    if crate::file_grid::cell(ui, picked.as_ref() == Some(id), name.as_str()).clicked() {
                        picked = Some(id.clone());
                    }
                    ui.label(told(details.status.as_str()));
                    ui.label(if details.work_product { tr("Yes") } else { "" });
                    ui.end_row();
                }
            });
            crate::kit::row(ui, |ui| {
                let unassigned: Vec<&Record> = rows.iter().filter(|r| matches!(r, Record::Document { id, .. }
                    if !rows.iter().any(|l| matches!(l, Record::Link { activity_id: a, document_id, .. } if a == activity_id && document_id == id)))).collect();
                ui.add_enabled_ui(can_edit && !unassigned.is_empty(), |ui| {
                    ui.menu_button(tr("Assign"), |ui| {
                        let label = ui.label(tr("Search titles"));
                        ui.add(egui::TextEdit::singleline(&mut self.control_windows.document_search).desired_width(crate::kit::within(ui, crate::layout::W_MEDIUM))).labelled_by(label.id);
                        let search = self.control_windows.document_search.clone();
                        for row in unassigned.iter().filter(|r| matches!(r, Record::Document { name, .. } if title_matches(name, &search))) {
                            let Record::Document { id, name, .. } = row else { continue };
                            if ui.button(format!("{name} ({id})")).clicked() {
                                change = Some(Edit::Save { record: Record::Link {
                                    activity_id: activity_id.into(), document_id: id.clone(), wbs_id: None,
                                    work_product: None, source_id: None,
                                }, replace: false });
                                ui.close();
                            }
                        }
                    });
                });
                if ui.add_enabled(can_edit && picked.is_some(), crate::kit::cmd("Remove")).on_hover_text(tr("Unassign the picked document from the activity")).clicked() {
                    if let Some(id) = &picked {
                        change = Some(Edit::UnlinkDocument { activity_id: activity_id.into(), document_id: id.clone() });
                    }
                }
                if ui.add_enabled(picked.is_some(), crate::kit::cmd("Details...")).clicked() {
                    if let Some(row) = assigned.iter().find(|r| matches!(r, Record::Document { id, .. } if Some(id) == picked.as_ref())) {
                        draft = Some(Draft { record: (*row).clone(), replace: true, ..self.document_name_lists() });
                    }
                }
            });
            match &picked {
                Some(id) => { ui.data_mut(|d| d.insert_temp(pick_key, id.clone())); }
                None => { ui.data_mut(|d| d.remove::<String>(pick_key)); }
            }
        } else {
            crate::theme::strong(ui, tr("Work Products and Documents"));
        }
        let search = self.control_windows.document_search.clone();
        for row in rows.iter().filter(|_| activity.is_none()) {
            let Record::Document { id, name, description, location, author, reference_number, public_location, private_location, parent_document_id, details, .. } = row else { continue };
            if activity.is_some() && !title_matches(name, &search) { continue; }
            // Activities using this document (A1 network: the project-level list shows them, and a
            // linked document cannot be removed until it is unlinked, as the command also requires).
            let used_by: Vec<&str> = rows.iter().filter_map(|r| match r {
                Record::Link { activity_id, document_id, .. } if document_id == id => Some(activity_id.as_str()),
                _ => None,
            }).collect();
            let linked = activity.is_some_and(|activity| used_by.contains(&activity));
            ui.push_id(id, |ui| {
                let words = detail_words(reference_number.as_deref(), details);
                let heading = if words.is_empty() { format!("{name} ({id})") } else { format!("{name} ({id}) · {words}") };
                ui.collapsing(told(heading), |ui| {
                    if !description.is_empty() { ui.label(description); }
                    for (label, value) in [
                        ("Reference no.", reference_number.as_deref().unwrap_or_default()), ("Version", details.version.as_str()),
                        ("Author", author.as_deref().unwrap_or_default()), ("Revision date", details.revision_date.as_str()),
                        ("Category", details.category.as_str()), ("Status", details.status.as_str()),
                    ] {
                        if !value.is_empty() { ui.label(format!("{label}  {value}")); }
                    }
                    if !details.wbs_ids.is_empty() { ui.label(trs(format!("WBS  {}", details.wbs_ids.join(", ")))); }
                    if let Some(path) = public_location { ui.label(trs(format!("Public location  {path}"))); }
                    if !shared && let Some(path) = private_location { ui.label(trs(format!("Private location  {path}"))); }
                    if !location.is_empty() { ui.label(trs(format!("Saved location  {location}"))); }
                    if let Some(parent) = parent_document_id { ui.label(trs(format!("Parent document  {parent}"))); }
                    if activity.is_none() && !used_by.is_empty() {
                        ui.label(trs(format!("Used by {}", used_by.join(", "))));
                    }
                    if can_edit {
                        crate::layout::button_strip(ui, |ui| {
                            if ui.small_button(tr("Edit")).clicked() {
                                draft = Some(Draft { record: row.clone(), replace: true, ..self.document_name_lists() });
                            }
                            if crate::dialogs::side_button(ui, used_by.is_empty(), crate::kit::cmd("Remove").min_size(egui::vec2(crate::layout::STRIP_BUTTON, 0.)).small())
.on_disabled_hover_text(tr("Unlink the document from its activities first"))
.clicked()
                            {
                                change = Some(Edit::RemoveDocument { id: id.clone() });
                            }
                            if let Some(activity_id) = activity {
                                if linked {
                                    if ui.small_button(tr("Unlink from activity")).clicked() {
                                        change = Some(Edit::UnlinkDocument { activity_id: activity_id.into(), document_id: id.clone() });
                                    }
                                } else if ui.small_button(tr("Link to activity")).clicked() {
                                    change = Some(Edit::Save { record: Record::Link {
                                        activity_id: activity_id.into(), document_id: id.clone(), wbs_id: None,
                                        work_product: None, source_id: None,
                                    }, replace: false });
                                }
                            }
                        });
                    }
                });
            });
        }
        if can_edit && ui.small_button(tr("New document")).clicked() {
            draft = Some(self.document_name_lists());
        }
        if let Some(edit) = draft.as_mut() {
            if let Record::Document { id, name, description, author, reference_number, public_location, private_location, parent_document_id, details, .. } = &mut edit.record {
                let label = ui.label(tr("Document ID"));
                let first = ui.add_enabled(!edit.replace, egui::TextEdit::singleline(id)).labelled_by(label.id);
                crate::kit::first_field(ui, &first);
                let label = ui.label(tr("Title"));
                ui.text_edit_singleline(name).labelled_by(label.id);
                let label = ui.label(tr("Description"));
                ui.text_edit_multiline(description).labelled_by(label.id);
                optional_text(ui, "Reference number", reference_number);
                optional_text(ui, "Author", author);
                // UI-07 details.
                let label = ui.label(tr("Version"));
                ui.text_edit_singleline(&mut details.version).labelled_by(label.id);
                let label = ui.label(tr("Revision date (YYYY-MM-DD)"));
                ui.add(crate::date_picker::DateEdit::new(&mut details.revision_date, crate::date_picker::Kind::Date).name("Revision date (YYYY-MM-DD)")).labelled_by(label.id);
                ui.checkbox(&mut details.work_product, tr("Work product (a deliverable)"));
                // Select Document Category: search, Select and Clear over the Admin Categories names.
                crate::kit::row(ui, |ui| {
                    ui.label(tr("Category"));
                    let shown = if details.category.is_empty() { "(none)".to_owned() } else { details.category.clone() };
                    egui::ComboBox::from_id_salt("document-category").selected_text(word(shown)).show_ui(ui, |ui| {
                        ui.add(egui::TextEdit::singleline(&mut edit.category_search).hint_text(tr("Search categories")));
                        for name in edit.categories.iter().filter(|n| title_matches(n, &edit.category_search)) {
                            ui.selectable_value(&mut details.category, name.clone(), name.as_str());
                        }
                        if edit.categories.is_empty() { ui.label(tr("No document categories are available here (Admin > Admin Categories).")); }
                    }).response.accessible_name(tr("Category"));
                    if ui.add_enabled(!details.category.is_empty(), crate::kit::cmd("Clear Category")).clicked() { details.category.clear(); }
                });
                crate::kit::row(ui, |ui| {
                    ui.label(tr("Status"));
                    let shown = if details.status.is_empty() { "(none)".to_owned() } else { details.status.clone() };
                    egui::ComboBox::from_id_salt("document-status").selected_text(word(shown)).show_ui(ui, |ui| {
                        ui.selectable_value(&mut details.status, String::new(), tr("(none)"));
                        for name in &edit.statuses { ui.selectable_value(&mut details.status, name.clone(), name.as_str()); }
                        if edit.statuses.is_empty() { ui.label(tr("No document statuses are available here (Admin > Admin Categories).")); }
                    }).response.accessible_name(tr("Status"));
                });
                if shared {
                    ui.small(tr("On a shared project the Admin Categories lists are not read here; the stored category and status are kept."));
                }
                ui.label(tr("WBS assignments"));
                let mut remove = None;
                for (index, wbs) in details.wbs_ids.iter().enumerate() {
                    crate::kit::row(ui, |ui| { ui.label(trs(format!("WBS {wbs}"))); if ui.small_button(tr("Remove")).clicked() { remove = Some(index); } });
                }
                if let Some(index) = remove { details.wbs_ids.remove(index); }
                egui::ComboBox::from_label(tr("Assign to WBS")).selected_text(tr("Choose a WBS element")).show_ui(ui, |ui| {
                    let assigned = details.wbs_ids.clone();
                    for wbs in doc.input.wbs.iter().filter(|w| !assigned.contains(&w.id)) {
                        if ui.selectable_label(false, wbs.id.as_str()).clicked() { details.wbs_ids.push(wbs.id.clone()); }
                    }
                });
                optional_text(ui, "Public location", public_location);
                if !shared {
                    optional_text(ui, "Private location", private_location);
                }
                egui::ComboBox::from_id_salt("parent-document")
.selected_text(parent_document_id.as_deref().unwrap_or("No parent document"))
.show_ui(ui, |ui| {
                        ui.selectable_value(parent_document_id, None, tr("No parent document"));
                        for row in &rows {
                            if let Record::Document { id: parent, name, .. } = row && parent != id {
                                ui.selectable_value(parent_document_id, Some(parent.clone()), word(name));
                            }
                        }
                    }).response.accessible_name(tr("Parent document"));
            }
            crate::kit::row(ui, |ui| {
                if ui.add(crate::kit::cmd("Review document")).clicked() {
                    change = Some(Edit::Save { record: edit.record.clone(), replace: edit.replace });
                }
            });
            if ui.small_button(tr("Discard draft")).clicked() { draft = None; }
        }
        if let Some(edit) = change {
            let result = self.apply(Command::EditActivityDetails { edit }).map(|()| "Document change ready for review".into());
            self.report(result);
        }
        ui.data_mut(|data| match draft {
            Some(draft) => { data.insert_temp(key, draft); }
            None => { data.remove::<Draft>(key); }
        });
    }
}
