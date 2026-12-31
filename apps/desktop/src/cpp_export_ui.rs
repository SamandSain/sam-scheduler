use crate::lang::{told, tr, trs, word};
#[cfg(target_arch = "wasm32")]
use sam_commands::SessionLocal as _;
use crate::{
    app::App,
    exchange_formats_ui::Outcome,
    file_picker::{self, Kind},
};
use eframe::egui;
use sam_commands::{
    Session,
    cpp_export::{self, Preview, Request},
    lan::PreviewCommit,
};
use sam_domain::cpp::{Change, Edit, Field, Library, Mapping, Review, Template};
use sam_exchange::cpp::{self, Candidate};
use std::path::Path;

#[derive(Debug, Default)]
pub(crate) struct Page {
    library: Option<Library>,
    selected: Option<String>,
    baseline: Option<String>,
    draft: Option<Template>,
    candidates: Vec<Candidate>,
    editing: bool,
    template_review: Option<(Change, Review)>,
    export_review: Option<(String, Request, Preview)>,
}

fn library(app: &App) -> Result<Library, String> {
    if app.lan.active() {
        #[cfg(not(target_arch = "wasm32"))]
        {
            ui_blocking!(app.lan
.cpp_client()?
.0
.cpp_templates()
.map_err(|e| e.to_string()))
        }
        #[cfg(target_arch = "wasm32")]
        {
            let client = app.lan.cpp_client()?.0.clone();
            crate::dialogs::browser_call::call("cpp-library", || async move {
                client.cpp_templates().await.map_err(|e| e.to_string())
            })
        }
    } else {
        app.store
.as_ref()
.ok_or("Open a workspace first")?
.cpp_templates()
    }
}

fn session(app: &App) -> Result<Session, String> {
    if app.lan.active() {
        app.lan.saved_session()
    } else {
        let opened = app.session.as_ref().ok_or("Open a project first")?;
        if opened.dirty() {
            return Err("Save project changes before exporting CPP".into());
        }
        Session::open(
            app.store.as_ref().ok_or("Open a workspace first")?,
            &opened.document().input.project.id,
)
    }
}

impl Page {
    pub(crate) fn show(
        &mut self,
        app: &mut App,
        ui: &mut egui::Ui,
        path: &mut String,
        mut out: Outcome,
) -> Outcome {
        crate::dialogs::browser_call::set_ctx(ui.ctx());
        if self.library.is_none() {
            match library(app) {
                Ok(library) => self.library = Some(library),
                Err(e) => {
                    ui.label(told(e));
                    out.close = crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked();
                    return out;
                }
            }
        }
        if let Some((change, review)) = &self.template_review {
            crate::theme::strong(ui, trs(format!(
                "Review CPP templates · revision {} → {}",
                review.before.revision, review.after.revision
)));
            egui::ScrollArea::vertical()
.max_height(260.)
.show(ui, |ui| {
                    if let Ok(text) = serde_json::to_string_pretty(&change.edit) {
                        ui.monospace(told(text));
                    }
                });
            let (commit, back) = crate::dialogs::footer(ui, "Commit Template Change");
            if commit || crate::dialogs::browser_call::working(ui.ctx(), "cpp-commit") {
                let result = commit_template(app, change, review);
                match result {
                    Err(e) if crate::dialogs::browser_call::is_busy(&e) => {}
                    Ok(library) => {
                        self.selected = match &change.edit {
                            Edit::Delete { .. } => None,
                            Edit::Create { template } | Edit::Replace { template, .. } => {
                                Some(template.name.to_lowercase())
                            }
                        };
                        self.library = Some(library);
                        self.template_review = None;
                        self.draft = None;
                        out.result = Some(Ok("Saved CPP template library.".into()));
                    }
                    Err(e) => out.result = Some(Err(e)),
                }
            }
            if back {
                self.template_review = None;
            }
            return out;
        }
        if let Some((target, request, review)) = &self.export_review {
            crate::theme::strong(ui, tr("CPP Package Preview"));
            ui.label(target);
            ui.label(trs(format!(
                "Saved project revision {}",
                review.project_revision
)));
            if let Some(revision) = review.baseline_revision {
                ui.label(trs(format!("Baseline revision {revision}")));
            }
            for (dataset, count) in &review.report.datasets {
                ui.label(trs(format!("{dataset} · {count} rows")));
            }
            ui.label(trs(format!(
                "{} assignments → {} rows · {} combined groups · {} full-path mappings",
                review.report.assignment_inputs,
                review.report.assignment_groups,
                review.report.combined_groups,
                review.report.code_path_mappings
)));
            for notice in &review.report.notices {
                ui.small(told(notice));
            }
            let (write, back) = crate::dialogs::footer(ui, "Create CPP Package");
            if write || crate::dialogs::browser_call::working(ui.ctx(), "cpp-read") {
                let written = write_package(app, target, request, review)
.map(|()| format!("Exported CPP package to {target}."));
                if !matches!(&written, Err(e) if crate::dialogs::browser_call::is_busy(e)) {
                    out.result = Some(written);
                    if out.result.as_ref().is_some_and(Result::is_ok) {
                        out.close = true;
                    }
                }
            }
            if back {
                self.export_review = None;
            }
            return out;
        }
        if let Some(draft) = &mut self.draft {
            mapping_editor(ui, draft, &self.candidates);
            let current = app.session.as_ref().map(Session::document);
            if let Some(doc) = current {
                crate::kit::row(ui, |ui| {
                    for (label, replace) in [
                        ("Auto Map Unmapped Fields", false),
                        ("Auto Map All Fields", true),
                    ] {
                        if ui.button(told(label)).clicked() {
                            if let Err(e) = cpp::auto_map(doc, draft, replace) {
                                out.result = Some(Err(e));
                            }
                        }
                    }
                });
            }
            let (preview, back) = crate::dialogs::footer(ui, "Preview Template Change");
            if preview || crate::dialogs::browser_call::working(ui.ctx(), "cpp-stage") {
                let template = draft.clone();
                let edit = if self.editing {
                    Edit::Replace {
                        name: self.selected.clone().unwrap_or_default(),
                        template,
                    }
                } else {
                    Edit::Create { template }
                };
                out.result = self.stage(app, edit).err().filter(|e| !crate::dialogs::browser_call::is_busy(e)).map(Err);
            }
            if back {
                self.draft = None;
            }
            return out;
        }

        let state = self.library.as_ref().expect("CPP template library loaded");
        let selected = self
.selected
.as_ref()
.and_then(|id| state.templates.get(id));
        let label = selected
.map_or("Select a template", |template| template.name.as_str())
.to_owned();
        egui::ComboBox::from_label(tr("Template"))
.selected_text(told(label))
.show_ui(ui, |ui| {
                for (key, template) in &state.templates {
                    ui.selectable_value(&mut self.selected, Some(key.clone()), &template.name);
                }
            });
        let selected = self
.selected
.as_ref()
.and_then(|id| state.templates.get(id));
        let (mut create, mut edit, mut delete, mut refresh) = (false, false, false, false);
        crate::kit::row(ui, |ui| {
            create = ui.add(crate::kit::cmd("Add Template")).clicked();
            edit = ui
.add_enabled(selected.is_some(), crate::kit::cmd("Edit Template"))
.clicked();
            delete = ui
.add_enabled(selected.is_some(), crate::kit::cmd("Review Delete"))
.clicked();
            refresh = ui.add(crate::kit::cmd("Refresh Templates")).clicked();
        });
        if create {
            self.editing = false;
            let date = app
.session
.as_ref()
.and_then(|s| s.document().input.project.data_date.get(..10))
.unwrap_or_default()
.into();
            self.draft = Some(Template::draft(date));
        }
        if edit {
            self.editing = true;
            self.draft = selected.cloned();
        }
        if (create || edit)
            && let Some(session) = &app.session
        {
            self.candidates.clear();
            match cpp::candidates(session.document()) {
                Ok(candidates) => self.candidates = candidates,
                Err(e) => out.result = Some(Err(e)),
            }
            return out;
        }
        if delete || crate::dialogs::browser_call::working(ui.ctx(), "cpp-stage") {
            let name = self.selected.clone().unwrap_or_default();
            out.result = self.stage(app, Edit::Delete { name }).err().filter(|e| !crate::dialogs::browser_call::is_busy(e)).map(Err);
            return out;
        }
        if refresh || crate::dialogs::browser_call::working(ui.ctx(), "cpp-library") {
            match library(app) {
                Ok(state) => self.library = Some(state),
                Err(e) if crate::dialogs::browser_call::is_busy(&e) => {}
                Err(e) => out.result = Some(Err(e)),
            }
            return out;
        }
        let baselines = app
.session
.as_ref()
.map(Session::list_baselines)
.unwrap_or_default();
        let name = baselines
.iter()
.find(|b| Some(&b.id) == self.baseline.as_ref())
.map_or("Forecast only", |b| b.name.as_str())
.to_owned();
        egui::ComboBox::from_label(tr("Baseline"))
.selected_text(word(name))
.show_ui(ui, |ui| {
                ui.selectable_value(&mut self.baseline, None, tr("Forecast only"));
                for baseline in baselines {
                    ui.selectable_value(&mut self.baseline, Some(baseline.id), baseline.name);
                }
            });
        ui.label(tr("New ZIP file"));
        file_picker::path_box(ui, path, Kind::Save, "CPP package", 420.);
        let (preview, close) =
            crate::dialogs::footer_why(ui, "Preview CPP Package", selected.is_none().then_some("Choose a template first."));
        out.close = close;
        if preview || crate::dialogs::browser_call::working(ui.ctx(), "cpp-preview") {
            if let Some(template) = selected {
                match plan(app, path.trim(), template, self.baseline.clone()) {
                    Ok(review) => self.export_review = Some(review),
                    Err(e) if crate::dialogs::browser_call::is_busy(&e) => {}
                    Err(e) => out.result = Some(Err(e)),
                }
            }
        }
        out
    }

    fn stage(&mut self, app: &App, edit: Edit) -> Result<(), String> {
        let state = self
.library
.as_ref()
.ok_or("Load the CPP template library first")?;
        let change = Change {
            expected_revision: state.revision,
            edit,
        };
        let review = if app.lan.active() {
            #[cfg(not(target_arch = "wasm32"))]
            {
                ui_blocking!(app.lan
.cpp_client()?
.0
.preview_cpp_templates(&change)
.map_err(|e| e.to_string()))?
            }
            #[cfg(target_arch = "wasm32")]
            {
                let client = app.lan.cpp_client()?.0.clone();
                let change = change.clone();
                crate::dialogs::browser_call::call("cpp-stage", || async move {
                    client.preview_cpp_templates(&change).await.map_err(|e| e.to_string())
                })?
            }
        } else {
            app.store
.as_ref()
.ok_or("Open a workspace first")?
.preview_cpp_templates(&change)?
        };
        self.template_review = Some((change, review));
        Ok(())
    }
}

fn commit_template(app: &mut App, change: &Change, review: &Review) -> Result<Library, String> {
    if app.lan.active() {
        #[cfg(not(target_arch = "wasm32"))]
        {
            ui_blocking!(app.lan
.cpp_client()?
.0
.commit_cpp_templates(&PreviewCommit {
                    request: change.clone(),
                    preview_sha256: review.preview_sha256.clone(),
                })
.map_err(|e| e.to_string()))
        }
        #[cfg(target_arch = "wasm32")]
        {
            let client = app.lan.cpp_client()?.0.clone();
            let commit = PreviewCommit {
                request: change.clone(),
                preview_sha256: review.preview_sha256.clone(),
            };
            crate::dialogs::browser_call::call("cpp-commit", || async move {
                client.commit_cpp_templates(&commit).await.map_err(|e| e.to_string())
            })
        }
    } else {
        app.store
.as_mut()
.ok_or("Open a workspace first")?
.commit_cpp_templates(change, &review.preview_sha256)
    }
}

fn plan(
    app: &App,
    path: &str,
    template: &Template,
    baseline_id: Option<String>,
) -> Result<(String, Request, Preview), String> {
    let target = Path::new(path);
    if target
.extension()
.and_then(|p| p.to_str())
.is_none_or(|s| !s.eq_ignore_ascii_case("zip"))
    {
        return Err("Choose a new .zip file for the CPP package.".into());
    }
    if target.exists() {
        return Err("Choose a destination that does not exist.".into());
    }
    let session = session(app)?;
    let request = Request {
        expected_revision: session.revision(),
        template: template.clone(),
        baseline_id,
    };
    let review = if app.lan.active() {
        let (client, id) = app.lan.cpp_client()?;
        #[cfg(not(target_arch = "wasm32"))]
        {
            ui_blocking!(client
.preview_cpp(id, &request)
.map_err(|e| e.to_string()))?
        }
        #[cfg(target_arch = "wasm32")]
        {
            let (client, id, request) = (client.clone(), id.to_owned(), request.clone());
            crate::dialogs::browser_call::call("cpp-preview", || async move {
                client.preview_cpp(&id, &request).await.map_err(|e| e.to_string())
            })?
        }
    } else {
        session.plan_cpp(&request)?.preview
    };
    Ok((path.into(), request, review))
}

fn write_package(app: &App, path: &str, request: &Request, review: &Preview) -> Result<(), String> {
    // In the browser the template check and the download are one job (the desktop does them one after the other).
    #[cfg(target_arch = "wasm32")]
    if app.lan.active() {
        let (client, id) = app.lan.cpp_client()?;
        let (client, id) = (client.clone(), id.to_owned());
        let (expected, sha256) = (request.template.clone(), review.report.sha256.clone());
        let commit = PreviewCommit {
            request: request.clone(),
            preview_sha256: review.preview_sha256.clone(),
        };
        let bytes = crate::dialogs::browser_call::call("cpp-read", || async move {
            let library = client.cpp_templates().await.map_err(|e| e.to_string())?;
            if library.templates.get(&expected.name.to_lowercase()) != Some(&expected) {
                return Err("The saved template changed. Preview the CPP package again.".to_owned());
            }
            let bytes = client.read_cpp(&id, &commit).await.map_err(|e| e.to_string())?;
            if sam_domain::sha256(&bytes) != sha256 {
                return Err("The received CPP package differs from the approved Preview.".to_owned());
            }
            Ok(bytes)
        })?;
        return cpp_export::publish(Path::new(path), &bytes);
    }
    let library = library(app)?;
    if library.templates.get(&request.template.name.to_lowercase()) != Some(&request.template) {
        return Err("The saved template changed. Preview the CPP package again.".into());
    }
    if app.lan.active() {
        #[cfg(not(target_arch = "wasm32"))]
        let (client, id) = app.lan.cpp_client()?;
        #[cfg(not(target_arch = "wasm32"))]
        let bytes = ui_blocking!([Vec<u8>] client
.read_cpp(
                id,
                &PreviewCommit {
                    request: request.clone(),
                    preview_sha256: review.preview_sha256.clone(),
                },
)
.map_err(|e| e.to_string()))?;
        #[cfg(target_arch = "wasm32")]
        let bytes: Vec<u8> = unreachable!("the browser downloaded the package above");
        if sam_domain::sha256(&bytes) != review.report.sha256 {
            return Err("The received CPP package differs from the approved Preview.".into());
        }
        cpp_export::publish(Path::new(path), &bytes)
    } else {
        let package = session(app)?.plan_cpp(request)?;
        cpp_export::publish(
            Path::new(path),
            package.approved_bytes(&review.preview_sha256)?,
)
    }
}

fn mapping_editor(ui: &mut egui::Ui, template: &mut Template, candidates: &[Candidate]) {
    crate::dialogs::text_field(ui, "Template name", &mut template.name);
    crate::dialogs::text_field(ui, "PARSID", &mut template.parsid);
    crate::kit::row(ui, |ui| {
        crate::dialogs::date_field(ui, "CPP status date (YYYY-MM-DD)", &mut template.status_date, crate::date_picker::Kind::Date);
    });
    crate::kit::row(ui, |ui| {
        ui.label(tr("Export revision"));
        ui.add(egui::DragValue::new(&mut template.export_revision));
    });
    egui::ScrollArea::vertical()
.max_height(340.)
.show(ui, |ui| {
            for &field in Field::ALL {
                ui.push_id(field.column(), |ui| {
                    ui.label(format!("{} · {}", field.dataset(), field.column()));
                    let mut choice = template.fields.get(&field).cloned();
                    egui::ComboBox::from_id_salt("source")
.selected_text(told(mapping_label(choice.as_ref())))
.show_ui(ui, |ui| {
                            ui.selectable_value(&mut choice, None, tr("Unmapped"));
                            if ui
.selectable_label(
                                    matches!(choice, Some(Mapping::Constant { .. })),
                                    tr("Fixed value"),
)
.clicked()
                            {
                                if !matches!(choice, Some(Mapping::Constant { .. })) {
                                    choice = Some(Mapping::Constant {
                                        value: String::new(),
                                    });
                                }
                            }
                            if field != Field::Eoc {
                                ui.selectable_value(
                                    &mut choice,
                                    Some(Mapping::ActivityName),
                                    tr("Activity Name"),
);
                                ui.selectable_value(
                                    &mut choice,
                                    Some(Mapping::WbsId),
                                    tr("Activity WBS ID"),
);
                            }
                            for candidate in candidates {
                                let eoc = matches!(
                                    candidate.mapping,
                                    Mapping::ResourceCode { .. }
                                        | Mapping::ResourceUdf { .. }
                                        | Mapping::AssignmentCode { .. }
                                        | Mapping::AssignmentUdf { .. }
);
                                if (field == Field::Eoc) == eoc
                                    && ui
.selectable_label(
                                            choice.as_ref() == Some(&candidate.mapping),
                                            format!(
                                                "{} · {}",
                                                candidate.label,
                                                mapping_label(Some(&candidate.mapping))
),
)
.clicked()
                                {
                                    choice = Some(candidate.mapping.clone());
                                }
                            }
                        }).response.accessible_name(tr("Source"));
                    if let Some(Mapping::Constant { value }) = &mut choice {
                        ui.text_edit_singleline(value);
                    }
                    if let Some(Mapping::ActivityCode { full_path, .. }) = &mut choice {
                        ui.checkbox(full_path, tr("Include code value path"));
                    }
                    if let Some(mapping) = choice {
                        template.fields.insert(field, mapping);
                    } else {
                        template.fields.remove(&field);
                    }
                });
            }
        });
}

fn mapping_label(mapping: Option<&Mapping>) -> String {
    match mapping {
        None => "Unmapped".into(),
        Some(Mapping::Constant { .. }) => "Fixed value".into(),
        Some(Mapping::ActivityName) => "Activity Name".into(),
        Some(Mapping::WbsId) => "Activity WBS ID".into(),
        Some(Mapping::ActivityCode { id, .. }) => format!("Activity code {id}"),
        Some(Mapping::ActivityUdf { id }) => format!("Activity UDF {id}"),
        Some(Mapping::WbsUdf { id }) => format!("WBS UDF {id}"),
        Some(Mapping::Notebook { id }) => format!("Notebook topic {id}"),
        Some(Mapping::ResourceCode { id }) => format!("Resource code {id}"),
        Some(Mapping::ResourceUdf { id }) => format!("Resource UDF {id}"),
        Some(Mapping::AssignmentCode { id }) => format!("Assignment code {id}"),
        Some(Mapping::AssignmentUdf { id }) => format!("Assignment UDF {id}"),
    }
}
