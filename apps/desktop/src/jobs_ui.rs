//! Tools > Job Services... (CONTROLS-014): the shared server's jobs, as the standard Job Services
//! dialog lists them. Each job shows its type, interval, enabled state, projects and next run; select one
//! to edit it (Preview, then Commit), run it now, or see its recent runs with their state and message, and
//! cancel or retry a run. Types: Schedule, Apply Actuals, Summarize (by period), Export (XER), Batch Reports
//! and the shared backup. Administrators, or accounts whose global profile holds Job Services. A standalone
//! workspace has no job runner, so the window only says so.
use crate::lang::{told, tr, trs, word};
use crate::grid_role::CellWidth;
use crate::app::App;
use eframe::egui;
use serde_json::{Value, json};

const KINDS: &[(&str, &str)] = &[
    ("schedule", "Schedule"),
    ("apply-actuals", "Apply Actuals"),
    ("summarize-totals", "Summarize (totals)"),
    ("summarize-week", "Summarize by week"),
    ("summarize-month", "Summarize by month"),
    ("summarize-quarter", "Summarize by quarter"),
    ("summarize-year", "Summarize by year"),
    ("xer-export", "Export (XER)"),
    ("report-export", "Batch Reports"),
    ("shared-backup", "Shared backup"),
];

fn label(kind: &str) -> &str {
    KINDS.iter().find(|k| k.0 == kind).map(|k| k.1).unwrap_or(kind)
}

#[derive(Debug, Default)]
pub(crate) struct Jobs {
    jobs: Vec<Value>,
    runs: Vec<Value>,
    selected: Option<String>,
    form: Form,
    preview: Option<Value>,
    error: Option<String>,
    note: Option<String>,
    loaded: bool,
    /// Browser only: the server has not answered the last reload yet; the window asks again each frame.
    #[cfg(target_arch = "wasm32")]
    reloading: bool,
}

#[derive(Debug, Clone)]
struct Form {
    job_id: String,
    name: String,
    kind: String,
    interval: String,
    enabled: bool,
    attempts: String,
    retry: String,
    projects: String,
    /// EPS nodes as namespace/source ID, comma separated.
    eps: String,
    /// interval, daily, weekly or monthly.
    every: String,
    at: String,
    days: [bool; 7],
    day: String,
    revision: i64,
    new: bool,
    time_zone: String,
    use_server_time_zone: bool,
}
impl Default for Form {
    fn default() -> Self {
        Self {
            job_id: String::new(),
            name: String::new(),
            kind: "schedule".into(),
            interval: "86400".into(),
            enabled: true,
            attempts: "1".into(),
            retry: "300".into(),
            projects: String::new(),
            eps: String::new(),
            every: "interval".into(),
            at: "02:00".into(),
            days: [true, false, false, false, false, false, false],
            day: "1".into(),
            revision: 0,
            new: true,
            time_zone: "server".into(),
            use_server_time_zone: false,
        }
    }
}

fn client(app: &App) -> Result<sam_lan_client::Client, String> {
    let (origin, _) = app.lan.target();
    if origin.is_empty() {
        return Err("No shared server is open".into());
    }
    sam_lan_client::Client::from_env(&origin).map_err(|e| e.to_string())
}

impl Jobs {
    fn reload(&mut self, app: &App) {
        self.loaded = true;
        let c = match client(app) {
            Ok(c) => c,
            Err(e) => {
                self.error = Some(e);
                return;
            }
        };
        // The browser asks for the jobs and the runs as one job (the desktop asks one after the other and uses both).
        #[cfg(target_arch = "wasm32")]
        {
            let path = match &self.selected {
                Some(id) => format!("/api/v1/admin/job-runs?job={id}"),
                None => "/api/v1/admin/job-runs".into(),
            };
            let answer = crate::dialogs::browser_call::call("jobs-reload", || async move {
                let jobs = c.admin_get::<Value>("/api/v1/admin/jobs").await.map_err(|e| e.to_string());
                let runs = c.admin_get::<Value>(&path).await.map_err(|e| e.to_string());
                Ok::<_, String>((jobs, runs))
            });
            match answer {
                Err(e) if crate::dialogs::browser_call::is_busy(&e) => self.reloading = true,
                Err(e) => {
                    self.reloading = false;
                    self.error = Some(e);
                }
                Ok((jobs, runs)) => {
                    self.reloading = false;
                    match jobs {
                        Ok(Value::Array(a)) => self.jobs = a,
                        Ok(_) => {}
                        Err(e) => self.error = Some(e),
                    }
                    match runs {
                        Ok(Value::Array(a)) => self.runs = a.into_iter().rev().collect(),
                        Ok(_) => {}
                        Err(e) => self.error = Some(e),
                    }
                }
            }
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            match ui_blocking!([Value] c.admin_get::<Value>("/api/v1/admin/jobs")) {
                Ok(Value::Array(a)) => self.jobs = a,
                Ok(_) => {}
                Err(e) => self.error = Some(e.to_string()),
            }
            let path = match &self.selected {
                Some(id) => format!("/api/v1/admin/job-runs?job={id}"),
                None => "/api/v1/admin/job-runs".into(),
            };
            match ui_blocking!([Value] c.admin_get::<Value>(&path)) {
                Ok(Value::Array(a)) => self.runs = a.into_iter().rev().collect(),
                Ok(_) => {}
                Err(e) => self.error = Some(e.to_string()),
            }
        }
    }

    fn request(&self, action: &str) -> Result<Value, String> {
        let f = &self.form;
        let n = |t: &str, what: &str| t.trim().parse::<i64>().map_err(|_| format!("{what} must be a whole number"));
        let projects: Vec<String> = f.projects.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
        let mut definition = json!({
            "name": f.name.trim(), "kind": f.kind, "interval_seconds": n(&f.interval, "The interval")?,
            "enabled": f.enabled, "max_attempts": n(&f.attempts, "Attempts")?, "retry_seconds": n(&f.retry, "The retry wait")?,
        });
        if !projects.is_empty() {
            definition["projects"] = json!(projects);
        }
        let eps: Vec<String> = f.eps.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
        if !eps.is_empty() {
            definition["eps"] = json!(eps);
        }
        match f.every.as_str() {
            "daily" => definition["recurrence"] = json!({"every": "daily", "at": f.at.trim()}),
            "weekly" => {
                let days: Vec<u32> = (0..7).filter(|i| f.days[*i]).map(|i| i as u32 + 1).collect();
                definition["recurrence"] = json!({"every": "weekly", "at": f.at.trim(), "days": days});
            }
            "monthly" => definition["recurrence"] = json!({"every": "monthly", "at": f.at.trim(), "day": n(&f.day, "The day of the month")?}),
            _ => {}
        }
        let mut r = json!({"action": action, "job_id": f.job_id.trim(), "expected_revision": if f.new { 0 } else { f.revision }});
        if matches!(action, "create" | "edit") {
            r["definition"] = definition;
            r["use_server_time_zone"] = json!(!f.new && f.use_server_time_zone);
        }
        Ok(r)
    }

    /// `key` names this send for the browser, which asks again each frame (`working(key)`) until the server answers.
    fn post(&mut self, app: &App, key: &str, path: &str, body: Value) -> Option<Value> {
        #[cfg(not(target_arch = "wasm32"))]
        let sent = {
            let _ = key;
            client(app).and_then(|c| ui_blocking!(c.admin_post::<Value>(path, &body).map_err(|e| e.to_string())))
        };
        #[cfg(target_arch = "wasm32")]
        let sent = client(app).and_then(|c| {
            let (path, body) = (path.to_owned(), body.clone());
            crate::dialogs::browser_call::call(key, || async move { c.admin_post::<Value>(&path, &body).await.map_err(|e| e.to_string()) })
        });
        match sent {
            Err(e) if crate::dialogs::browser_call::is_busy(&e) => None,
            Ok(v) => {
                self.error = None;
                Some(v)
            }
            Err(e) => {
                self.error = Some(e);
                None
            }
        }
    }

    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui, _ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Job Services");
        let mut close = false;
        if !app.lan.active() {
            ui.label(tr("Job Services run on a shared SAM server. Open a shared project to manage its server's jobs."));
            if crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked() {
                close = true;
            }
            return (close, None);
        }
        #[cfg(target_arch = "wasm32")]
        {
            crate::dialogs::browser_call::set_ctx(ui.ctx());
            if self.reloading {
                self.reload(app);
            }
        }
        crate::dialogs::browser_call::show_working(ui);
        if !self.loaded {
            self.reload(app);
        }
        crate::kit::row(ui, |ui| {
            egui::ScrollArea::vertical().id_salt("jobs-list").max_height(220.).show(ui, |ui| {
                crate::kit::set_width(ui, 300.);
                if self.jobs.is_empty() {
                    crate::file_grid::empty_note(ui, "There are no scheduled jobs yet. Fill in the job form and save it to add one.");
                }
                for j in self.jobs.clone() {
                    let id = j["job_id"].as_str().unwrap_or_default().to_string();
                    let on = self.selected.as_deref() == Some(id.as_str());
                    let text = format!(
                        "{}  {}  {}{}",
                        id,
                        label(j["kind"].as_str().unwrap_or_default()),
                        if j["enabled"].as_bool() == Some(true) { "on" } else { "off" },
                        j["next_due_local"].as_str().or(j["next_due"].as_str()).map(|d| {
                            let zone = j["time_zone"].as_str().unwrap_or("UTC");
                            format!("  next {d} {zone}")
                        }).unwrap_or_default()
);
                    if crate::file_grid::row(ui, on, text).clicked() {
                        self.selected = Some(id.clone());
                        self.form = Form {
                            job_id: id,
                            name: j["name"].as_str().unwrap_or_default().into(),
                            kind: j["kind"].as_str().unwrap_or_default().into(),
                            interval: j["interval_seconds"].to_string(),
                            enabled: j["enabled"].as_bool().unwrap_or(false),
                            attempts: j["max_attempts"].to_string(),
                            retry: j["retry_seconds"].to_string(),
                            projects: j["projects"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")).unwrap_or_default(),
                            eps: j["eps"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")).unwrap_or_default(),
                            every: j["recurrence"]["every"].as_str().unwrap_or("interval").to_string(),
                            at: j["recurrence"]["at"].as_str().unwrap_or("02:00").to_string(),
                            days: {
                                let mut d = [false; 7];
                                for v in j["recurrence"]["days"].as_array().into_iter().flatten() {
                                    if let Some(n) = v.as_u64().filter(|n| (1..=7).contains(n)) { d[n as usize - 1] = true; }
                                }
                                d
                            },
                            day: j["recurrence"]["day"].as_u64().map(|d| d.to_string()).unwrap_or_else(|| "1".into()),
                            revision: j["revision"].as_i64().unwrap_or(0),
                            new: false,
                            time_zone: j["time_zone"].as_str().unwrap_or("UTC").into(),
                            use_server_time_zone: false,
                        };
                        self.preview = None;
                        self.reload(app);
                    }
                }
            });
            crate::kit::rule(ui);
            ui.vertical(|ui| {
                let f = &mut self.form;
                crate::layout::form_grid("job-form").num_columns(2).show(ui, |ui| {
                    ui.label(tr("Job ID"));
                    let first = ui.add_enabled(f.new, egui::TextEdit::singleline(&mut f.job_id).cell_width(160.));
                    crate::kit::first_field(ui, &first);
                    ui.end_row();
                    ui.label(tr("Name"));
                    ui.text_edit_singleline(&mut f.name);
                    ui.end_row();
                    ui.label(tr("Type"));
                    egui::ComboBox::from_id_salt("job-kind").selected_text(label(&f.kind).to_string()).show_ui(ui, |ui| {
                        for (k, l) in KINDS {
                            ui.selectable_value(&mut f.kind, k.to_string(), word(*l));
                        }
                    }).response.accessible_name(tr("Type"));
                    ui.end_row();
                    ui.label(tr("Runs"));
                    egui::ComboBox::from_id_salt("job-every").selected_text(match f.every.as_str() { "daily" => tr("Daily"), "weekly" => tr("Weekly"), "monthly" => tr("Monthly"), _ => tr("Every N seconds") }).show_ui(ui, |ui| {
                        ui.selectable_value(&mut f.every, "interval".to_string(), tr("Every N seconds"));
                        ui.selectable_value(&mut f.every, "daily".to_string(), tr("Daily"));
                        ui.selectable_value(&mut f.every, "weekly".to_string(), tr("Weekly"));
                        ui.selectable_value(&mut f.every, "monthly".to_string(), tr("Monthly"));
                    }).response.accessible_name(tr("Runs"));
                    ui.end_row();
                    if f.every == "interval" {
                        ui.label(tr("Every (seconds)"));
                        ui.text_edit_singleline(&mut f.interval);
                        ui.end_row();
                    } else {
                        let zone = if f.use_server_time_zone { "server" } else { &f.time_zone };
                        ui.label(trs(format!("At ({zone}, HH:MM)")));
                        ui.text_edit_singleline(&mut f.at);
                        ui.end_row();
                        if f.every == "weekly" {
                            ui.label(tr("On"));
                            crate::kit::row(ui, |ui| {
                                for (i, name) in ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"].iter().enumerate() {
                                    ui.checkbox(&mut f.days[i], word(*name));
                                }
                            });
                            ui.end_row();
                        }
                        if f.every == "monthly" {
                            ui.label(tr("Day of the month"));
                            ui.text_edit_singleline(&mut f.day);
                            ui.end_row();
                        }
                    }
                    ui.label(tr("Attempts per run"));
                    ui.text_edit_singleline(&mut f.attempts);
                    ui.end_row();
                    ui.label(tr("Retry wait (seconds)"));
                    ui.text_edit_singleline(&mut f.retry);
                    ui.end_row();
                    ui.label(tr("Projects"));
                    ui.add(egui::TextEdit::singleline(&mut f.projects).hint_text(tr("blank: every project; else IDs, comma separated")));
                    ui.end_row();
                    ui.label(tr("EPS nodes"));
                    ui.add(egui::TextEdit::singleline(&mut f.eps).hint_text(tr("namespace/node ID, comma separated; their projects and those below")));
                    ui.end_row();
                });
                ui.checkbox(&mut f.enabled, tr("Enabled"));
                if !f.new {
                    ui.checkbox(&mut f.use_server_time_zone, tr("Use the server time zone"))
.on_hover_text(tr("Review how the configured zone changes this schedule before committing."));
                }
            });
        });
        crate::kit::row(ui, |ui| {
            if ui.add(crate::kit::cmd("New")).clicked() {
                self.form = Form::default();
                self.selected = None;
                self.preview = None;
            }
            let action = if self.form.new { "create" } else { "edit" };
            let previewing = crate::dialogs::browser_call::working(ui.ctx(), "jobs-preview");
            if ui.add(crate::kit::cmd("Preview")).clicked() || previewing {
                match self.request(action) {
                    Ok(r) => self.preview = self.post(app, "jobs-preview", "/api/v1/admin/jobs-preview", r),
                    Err(e) => self.error = Some(e),
                }
            }
            let sha = self.preview.as_ref().and_then(|p| p["preview_sha256"].as_str().map(str::to_owned));
            let committing = crate::dialogs::browser_call::working(ui.ctx(), "jobs-commit");
            if ui.add_enabled(sha.is_some(), crate::kit::cmd("Commit")).clicked() || committing {
                if let (Some(sha), Some(p)) = (sha, self.preview.take()) {
                    #[cfg(target_arch = "wasm32")]
                    let kept = p.clone();
                    let receipt = self.post(app, "jobs-commit", "/api/v1/admin/jobs", json!({"request": p["request"], "preview_sha256": sha}));
                    // The browser has not heard back yet: keep the preview for the next frame.
                    #[cfg(target_arch = "wasm32")]
                    if crate::dialogs::browser_call::working(ui.ctx(), "jobs-commit") {
                        self.preview = Some(kept);
                    }
                    if let Some(receipt) = receipt {
                        if let Some(zone) = receipt["after"]["time_zone"].as_str() {
                            self.form.time_zone = zone.to_owned();
                            self.form.use_server_time_zone = false;
                            self.form.new = false;
                            self.form.revision = receipt["new_revision"].as_i64().unwrap_or(self.form.revision);
                        }
                        self.note = Some("Saved.".into());
                        self.selected = Some(self.form.job_id.trim().to_string());
                        self.reload(app);
                    }
                }
            }
            let running = crate::dialogs::browser_call::working(ui.ctx(), "jobs-run");
            if ui.add_enabled(!self.form.new, crate::kit::cmd("Run Now")).clicked() || running {
                let id = self.form.job_id.clone();
                if self.post(app, "jobs-run", &format!("/api/v1/admin/jobs/{id}/run"), Value::Null).is_some() {
                    self.note = Some(format!("Job {id} queued to run now."));
                    self.reload(app);
                }
            }
            let deleting = crate::dialogs::browser_call::working(ui.ctx(), "jobs-delete-preview");
            if ui.add_enabled(!self.form.new, crate::kit::cmd("Delete…")).on_hover_text(tr("Preview a delete; Commit to delete")).clicked() || deleting {
                match self.request("delete") {
                    Ok(r) => self.preview = self.post(app, "jobs-delete-preview", "/api/v1/admin/jobs-preview", r),
                    Err(e) => self.error = Some(e),
                }
            }
            if ui.add(crate::kit::cmd("Refresh")).clicked() {
                self.reload(app);
            }
            if crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked() {
                close = true;
            }
        });
        if let Some(p) = &self.preview {
            if let Some(zone) = p["after"]["time_zone"].as_str() {
                ui.label(trs(format!("Time zone {zone}")));
            }
            if let Some(due) = p["next_due"].as_str() {
                ui.label(trs(format!("Next due {}", crate::rate_display::moment(due))));
            }
            for e in p["effects"].as_array().into_iter().flatten() {
                ui.label(e.as_str().unwrap_or_default());
            }
        }
        crate::kit::rule(ui);
        crate::theme::strong(ui, match &self.selected {
            Some(id) => trs(format!("Runs of {id}")),
            None => "Recent runs".into(),
        });
        egui::ScrollArea::vertical().id_salt("job-runs").max_height(180.).show(ui, |ui| {
            for r in self.runs.clone() {
                let id = r["run_id"].as_i64().unwrap_or(0);
                let state = r["state"].as_str().unwrap_or_default().to_string();
                crate::kit::row(ui, |ui| {
                    ui.label(format!(
                        "#{id} {} {} {}  {}",
                        r["job_id"].as_str().unwrap_or_default(),
                        state,
                        r["finished_at"].as_str().or(r["started_at"].as_str()).or(r["queued_at"].as_str()).map(crate::rate_display::moment).unwrap_or_default(),
                        r["error"].as_str().or(r["note"].as_str()).unwrap_or_default()
));
                    if let Some(due) = r["scheduled_for_local"].as_str() {
                        ui.label(trs(format!("Due {due} {}", r["time_zone"].as_str().unwrap_or("UTC"))));
                    } else if let Some(zone) = r["time_zone"].as_str() {
                        ui.label(trs(format!("Job zone {zone}")));
                    }
                    let (cancel_key, retry_key) = (format!("jobs-cancel-{id}"), format!("jobs-retry-{id}"));
                    let (cancelling, retrying) = (crate::dialogs::browser_call::working(ui.ctx(), &cancel_key), crate::dialogs::browser_call::working(ui.ctx(), &retry_key));
                    if matches!(state.as_str(), "queued" | "running") && (ui.small_button(tr("Cancel")).clicked() || cancelling) {
                        if self.post(app, &cancel_key, &format!("/api/v1/admin/job-runs/{id}/cancel"), Value::Null).is_some() {
                            self.reload(app);
                        }
                    }
                    if state == "failed" && (ui.small_button(tr("Retry")).clicked() || retrying) {
                        if self.post(app, &retry_key, &format!("/api/v1/admin/job-runs/{id}/retry"), Value::Null).is_some() {
                            self.reload(app);
                        }
                    }
                });
            }
        });
        if let Some(e) = &self.error {
            ui.colored_label(crate::theme::CRITICAL, told(e));
        } else if let Some(n) = &self.note {
            ui.label(n);
        }
        (close, None)
    }
}
