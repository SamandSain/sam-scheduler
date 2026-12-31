//! Usage Profile dialog: one resource's or one activity's planned/remaining units per bucket, as a chart and a table.
use crate::lang::{told, tr, trs, word};
use crate::theme::*;
use crate::{app::App, dialogs::Dialog};
use eframe::egui;
use crate::grid_role::GridRole as _;
use sam_domain::usage_grid::Timescale;
use sam_domain::usage_profile::{Measure, Profile, ProfileRequest, Subject};
use sam_domain::workspace::ResourceType;

/// Dialog state. The profile is a read-only report; it is rebuilt when a choice changes or Refresh is pressed.
#[derive(Debug)]
pub struct State {
    pub profile: Profile,
    pub request: ProfileRequest,
    pub from: String,
    pub to: String,
    pub cumulative: bool,
    pub table: bool,
    pub error: Option<String>,
    roles: Option<Result<sam_commands::usage_grid::role_limits::RoleLimits, String>>,
    role_chart: Option<String>,
    /// Drawn inside a layout pane rather than a dialog: no heading, no Close button.
    pub embedded: bool,
    /// Role Profile Options as the window opened (kept in User Preferences; changed in the Role Profile Options window).
    pub options: sam_domain::user_preferences::RoleProfileOptions,
    /// "Role Profile Options..." was pressed: the dialog host swaps this window for the options window.
    pub want_options: bool,
}
impl State {
    pub fn new(profile: Profile, request: ProfileRequest) -> Self {
        Self { from: request.from.clone().unwrap_or_default(), to: request.to.clone().unwrap_or_default(), profile, request, cumulative: false, table: false, error: None, roles: None, role_chart: None, embedded: false, options: crate::rate_display::role_profile_options(), want_options: false }
    }
}
/// Request with the typed window boxes: empty means open-ended.
pub fn request_from(subject: Subject, measure: Measure, scale: Timescale, from: &str, to: &str) -> ProfileRequest {
    let clean = |s: &str| { let s = s.trim(); (!s.is_empty()).then(|| s.to_string()) };
    ProfileRequest { subject, measure, timescale: scale, from: clean(from), to: clean(to) }
}
/// Drawing-only value of an exact "n" or "n/d" text; the table and hover keep the exact text.
pub fn plot_value(text: &str) -> f32 {
    match text.split_once('/') {
        Some((n, d)) => match (n.parse::<f64>(), d.parse::<f64>()) { (Ok(n), Ok(d)) if d != 0. => (n / d) as f32, _ => 0. },
        None => text.parse::<f64>().unwrap_or(0.) as f32,
    }
}
impl App {
    /// Opens the profile for a resource (Resources, Units & Prices) over the weekly timescale.
    pub fn open_usage_profile(&mut self, resource_id: &str) {
        self.open_profile_for(Subject::Resource { resource_id: resource_id.into() });
    }
    /// A role's usage profile, opened with the user's Role Profile Options (units, timescale, running total).
    pub fn open_role_usage_profile(&mut self, role_id: &str) {
        let options = crate::rate_display::role_profile_options();
        let Some(s) = &self.session else { return };
        let request = ProfileRequest::new(Subject::Role { role_id: role_id.into() }, options.measure, options.timescale);
        let result = self.usage_role_limit_source().and_then(|source| sam_commands::usage_profile::report_with(s.document(), &request, source));
        match result {
            Ok(profile) => {
                let mut state = State::new(profile, request);
                state.cumulative = state.options.show_cumulative;
                self.open_dialog(Dialog::UsageProfile { state: Box::new(state) });
            }
            Err(e) => self.report(Err(e)),
        }
    }
    /// View > Show on Bottom > Activity Usage Profile (U2): the same profile for one activity.
    pub fn open_activity_usage_profile(&mut self, activity_id: &str) {
        self.open_profile_for(Subject::Activity { activity_id: activity_id.into() });
    }
    /// A profile state for a layout pane: the subject's report over the weekly timescale.
    pub(crate) fn embedded_profile_state(&self, subject: Subject) -> Result<State, String> {
        let s = self.session.as_ref().ok_or("Open a project to see its usage.")?;
        let request = ProfileRequest::new(subject, Measure::Remaining, Timescale::Week);
        let profile = sam_commands::usage_profile::report(s.document(), &request)?;
        let mut state = State::new(profile, request);
        state.embedded = true;
        Ok(state)
    }
    fn open_profile_for(&mut self, subject: Subject) {
        let Some(s) = &self.session else { return };
        let request = ProfileRequest::new(subject, Measure::Remaining, Timescale::Week);
        match sam_commands::usage_profile::report(s.document(), &request) {
            Ok(profile) => self.open_dialog(Dialog::UsageProfile { state: Box::new(State::new(profile, request)) }),
            Err(e) => self.report(Err(e)),
        }
    }
    /// Draws the dialog; returns true when it should close.
    pub fn show_usage_profile(&self, ui: &mut egui::Ui, state: &mut State) -> bool {
        if !state.embedded { crate::theme::heading(ui, "Usage Profile"); }
        let current = self.session.as_ref().and_then(|s| serde_json::to_vec(s.document()).ok()).is_some_and(|b| sam_domain::sha256(&b) == state.profile.document_sha256);
        if !current { ui.colored_label(CRITICAL, tr("Inputs changed. Press Refresh; previous values are hidden.")); }
        ui.small(tr("Read-only exact hours per time bucket for one resource or one activity. Full scope (hover).")).with_hint(sam_domain::usage_profile::SCOPE);
        ui.label(trs(format!("Project {} / Data Date {}", state.profile.project_id, crate::gantt::display_date_time(&state.profile.data_date, false))));
        let mut refresh = false;
        let doc = self.session.as_ref().map(|s| s.document());
        ui.horizontal_wrapped(|ui| {
            let is_resource = matches!(state.request.subject, Subject::Resource { .. });
            if ui.add(egui::Button::selectable(is_resource, tr("Resource")).frame_when_inactive(true)).clicked() && !is_resource {
                if let Some(r) = doc.map(sam_commands::resource_copy::view_directory).and_then(|d| d.into_iter().find(|r| r.resource_type != ResourceType::Material)) {
                    state.request.subject = Subject::Resource { resource_id: r.id.clone() };
                    refresh = true;
                }
            }
            let is_role = matches!(state.request.subject, Subject::Role { .. });
            if ui.add(egui::Button::selectable(is_role, tr("Role")).frame_when_inactive(true)).clicked() && !is_role {
                let first = doc.and_then(|d| sam_domain::resource_details::read(d).ok()).and_then(|records| records.into_iter().find_map(|r| match r {
                    sam_domain::resource_details::Record::Role { id, .. } => Some(id),
                    _ => None,
                }));
                if let Some(id) = first {
                    state.request.subject = Subject::Role { role_id: id };
                    state.request.measure = state.options.measure;
                    state.request.timescale = state.options.timescale;
                    state.cumulative = state.options.show_cumulative;
                    refresh = true;
                } else {
                    state.error = Some("No roles are defined.".into());
                }
            }
            if ui.add(egui::Button::selectable(!is_resource && !is_role, tr("Activity")).frame_when_inactive(true)).clicked() && (is_resource || is_role) {
                if let Some(a) = doc.and_then(|d| d.input.activities.first()) {
                    state.request.subject = Subject::Activity { activity_id: a.id.clone() };
                    refresh = true;
                }
            }
            let shown = match &state.request.subject { Subject::Resource { resource_id } => self.usage_profile_resource_name(resource_id), Subject::Activity { activity_id } => activity_id.clone(), Subject::Role { role_id } => role_id.clone() };
            egui::ComboBox::from_label(tr("Subject")).selected_text(word(shown)).show_ui(ui, |ui| {
                let Some(doc) = doc else { return };
                match &mut state.request.subject {
                    Subject::Resource { resource_id } => {
                        for r in sam_commands::resource_copy::view_directory(doc).iter().filter(|r| r.resource_type != ResourceType::Material) {
                            refresh |= ui.selectable_value(resource_id, r.id.clone(), format!("{} - {}", r.id, r.name)).clicked();
                        }
                    }
                    Subject::Activity { activity_id } => {
                        for a in &doc.input.activities { refresh |= ui.selectable_value(activity_id, a.id.clone(), &a.id).clicked(); }
                    }
                    Subject::Role { role_id } => {
                        for r in sam_domain::resource_details::read(doc).unwrap_or_default() {
                            if let sam_domain::resource_details::Record::Role { id, name, .. } = r {
                                refresh |= ui.selectable_value(role_id, id.clone(), format!("{id} - {name}")).clicked();
                            }
                        }
                    }
                }
            });
            egui::ComboBox::from_label(tr("Timescale")).selected_text(word(state.request.timescale.name())).show_ui(ui, |ui| {
                for t in Timescale::ALL { refresh |= ui.selectable_value(&mut state.request.timescale, t, t.name()).clicked(); }
            });
            refresh |= ui.selectable_value(&mut state.request.measure, Measure::Planned, tr("Planned")).clicked();
            refresh |= ui.selectable_value(&mut state.request.measure, Measure::Remaining, tr("Remaining")).clicked();
            if ui.checkbox(&mut state.cumulative, tr("Cumulative")).changed() { state.roles = None; }
            ui.checkbox(&mut state.table, tr("Table"));
            // Role Profile Options (the standard options window for a role's profile): kept in User Preferences and changed through Preview and Commit.
            if ui.add_enabled(matches!(state.request.subject, Subject::Role { .. }), crate::kit::cmd("Role Profile Options...")).clicked() { state.want_options = true; }
        });
        crate::kit::row(ui, |ui| {
            let l = ui.label(tr("From (YYYY-MM-DD)"));
            ui.add(crate::date_picker::DateEdit::new(&mut state.from, crate::date_picker::Kind::Date).name("From (YYYY-MM-DD)")).labelled_by(l.id);
            let l = ui.label(tr("To"));
            ui.add(crate::date_picker::DateEdit::new(&mut state.to, crate::date_picker::Kind::Date).name("To")).labelled_by(l.id);
            refresh |= ui.add(crate::kit::cmd("Refresh")).clicked();
        });
        if refresh {
            let request = request_from(state.request.subject.clone(), state.request.measure, state.request.timescale, &state.from, &state.to);
            match self.session.as_ref().map(|s| self.usage_role_limit_source().and_then(|source| sam_commands::usage_profile::report_with(s.document(), &request, source))) {
                Some(Ok(profile)) => { state.profile = profile; state.request = request; state.error = None; state.roles = None; }
                Some(Err(e)) => state.error = Some(e),
                None => {}
            }
        }
        if let Some(e) = &state.error { if e.starts_with("No roles") { ui.colored_label(crate::theme::SECONDARY, told(e)); } else { ui.colored_label(CRITICAL, told(e)); } }
        if current && state.profile.points.is_empty() {
            ui.label(tr("No Labor/Nonlabor hours in this window."));
        } else if current {
            ui.label(trs(format!("Total {} h (displays as {})", crate::rate_display::exact(&state.profile.total_units_hours), crate::rate_display::units(&state.profile.total_units_hours))));
            if state.table { Self::usage_profile_table(ui, state); } else { Self::usage_profile_chart(ui, state); }
            ui.small(&state.profile.display_note);
            if !state.profile.contributors.is_empty() {
                let what = match state.profile.subject { Subject::Resource { .. } => "Activities", Subject::Activity { .. } => "Resources", Subject::Role { .. } => "Primary resources" };
                ui.label(told(what));
                for c in &state.profile.contributors { ui.label(format!("    {}: {}", c.id, crate::rate_display::units(&c.total_units_hours))).on_hover_text(format!("{} h", crate::rate_display::exact(&c.total_units_hours))); }
            }
        }
        if current && state.error.is_none() {
            ui.collapsing(tr("Role limits"), |ui| {
                if let Some(doc) = doc {
                    let request = sam_domain::usage_grid::Request {
                        timescale: state.request.timescale, from: state.request.from.clone(),
                        to: state.request.to.clone(), cumulative: state.cumulative,
                    };
                    let limits = state.roles.get_or_insert_with(|| self.usage_role_limit_source().and_then(|source|
                        sam_commands::usage_profile::role_limits(doc, &request, source)
));
                    crate::usage_grid::show_role_limits(ui, limits, &mut state.role_chart);
                }
            });
        }
        !state.embedded && crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked() || state.want_options
    }
    /// Bars for each bucket, plus the running total as a line scaled to its own maximum.
    fn usage_profile_chart(ui: &mut egui::Ui, state: &State) {
        let points = &state.profile.points;
        let bars: Vec<f32> = points.iter().map(|p| plot_value(&p.units_hours)).collect();
        let running: Vec<f32> = points.iter().map(|p| plot_value(&p.cumulative_units_hours)).collect();
        let top = bars.iter().cloned().fold(0., f32::max).max(f32::MIN_POSITIVE);
        let run_top = running.iter().cloned().fold(0., f32::max).max(f32::MIN_POSITIVE);
        let size = egui::vec2(ui.available_width().max(320.), 220.);
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 2., PANEL);
        painter.rect_stroke(rect, 2., egui::Stroke::new(1., BORDER), egui::StrokeKind::Inside);
        let n = points.len().max(1) as f32;
        let slot = rect.width() / n;
        let plot = rect.shrink2(egui::vec2(0., 6.));
        // A role profile shares one scale with its limit line so the line reads against the bars.
        let limits: Option<Vec<Option<f32>>> = if state.options.show_limit {
            state.profile.limit_hours.as_ref().map(|l| l.iter().map(|v| v.as_deref().map(plot_value)).collect())
        } else { None };
        let top = limits.iter().flatten().flatten().copied().fold(top, f32::max);
        for (i, v) in bars.iter().enumerate() {
            let h = plot.height() * v / top;
            let x = rect.left() + slot * i as f32;
            let bar = egui::Rect::from_min_max(egui::pos2(x + slot * 0.1, plot.bottom() - h), egui::pos2(x + slot * 0.9, plot.bottom()));
            let over = state.options.mark_over_limit && state.profile.over_limit.get(i).copied().unwrap_or(false);
            painter.rect_filled(bar, 0., if over { CRITICAL } else if state.request.measure == Measure::Planned { BLUE } else { REMAINING });
        }
        if let Some(limits) = &limits {
            // One step per bucket; a bucket with no available capacity leaves a gap.
            for (i, v) in limits.iter().enumerate() {
                let Some(v) = v else { continue };
                let y = plot.bottom() - plot.height() * v / top;
                let x = rect.left() + slot * i as f32;
                painter.line_segment([egui::pos2(x, y), egui::pos2(x + slot, y)], egui::Stroke::new(2., CRITICAL));
            }
        }
        if state.cumulative {
            let line: Vec<egui::Pos2> = running.iter().enumerate().map(|(i, v)| egui::pos2(rect.left() + slot * (i as f32 + 0.5), plot.bottom() - plot.height() * v / run_top)).collect();
            painter.add(egui::Shape::line(line, egui::Stroke::new(2., COPPER)));
        }
        if let Some(pos) = response.hover_pos() {
            let i = (((pos.x - rect.left()) / slot) as usize).min(points.len().saturating_sub(1));
            if let Some(p) = points.get(i) {
                response.on_hover_text(trs(format!("{} ({} to {})\n{} h (displays as {})\nrunning {}", p.label, crate::rate_display::date(&p.start), crate::rate_display::date(&p.finish), crate::rate_display::exact(&p.units_hours), crate::rate_display::units(&p.units_hours), crate::rate_display::units(&p.cumulative_units_hours))));
            }
        }
        if state.profile.limit_hours.is_some() && state.options.show_limit { ui.small(tr("Red line: the role's limit per bucket. Red bars: demand above the limit.")); }
        ui.small(trs(format!("Tallest bar {} per bucket{}.", crate::rate_display::units_number(top), if state.cumulative { format!("; line is the running total, scaled to {}", crate::rate_display::units_number(run_top)) } else { String::new() })));
    }
    fn usage_profile_table(ui: &mut egui::Ui, state: &State) {
        egui::ScrollArea::both().max_height(260.).show(ui, |ui| {
            crate::layout::table_grid("usage-profile").striped(true).show(ui, |ui| {
                for h in ["Bucket", "Units (exact)", "Shown", "Running (exact)", "Shown"] { crate::theme::strong(ui, h); }
                ui.end_row();
                for p in &state.profile.points {
                    ui.label(&p.label);
                    ui.label(crate::rate_display::exact(&p.units_hours));
                    // Shown in the user's Units Format (fmtsweep).
                    ui.label(crate::rate_display::units(&p.units_hours));
                    ui.label(crate::rate_display::exact(&p.cumulative_units_hours));
                    ui.label(crate::rate_display::units(&p.cumulative_units_hours));
                    ui.end_row();
                }
            }).as_grid(ui, "Usage Profile");
        });
    }
    fn usage_profile_resource_name(&self, id: &str) -> String {
        self.session.as_ref().and_then(|s| sam_commands::resource_copy::view_directory(s.document()).into_iter().find(|r| r.id == id)).map(|r| format!("{} - {}", r.id, r.name)).unwrap_or_else(|| id.into())
    }
}
#[cfg(test)]
mod tests {
    use super::plot_value;
    #[test]
    fn plot_values_read_exact_text() {
        assert_eq!(plot_value("7"), 7.);
        assert_eq!(plot_value("3/2"), 1.5);
        assert_eq!(plot_value("x/0"), 0.);
    }
}
