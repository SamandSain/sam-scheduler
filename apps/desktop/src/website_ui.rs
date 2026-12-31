//! Tools > Publish Project Website... (INTERFACE-024): choose the website's title, description and
//! sections (Activities, saved reports, Issues) and write it as plain HTML into a new folder. The
//! pages come from `sam_commands::Session::build_website`, so the website, the PDF and the CSV show
//! the same rows. Standalone projects only; a shared project refuses the command, as Reports does.
//! UI-07 (gap audit item 12): the dialog is laid out in the standard four tabs, General, Topics, Graphics and
//! Reports. Graphics holds
//! Select Activity Layouts to Publish and Select Tracking Layouts to Publish: each chosen saved layout
//! is published as its own table page (SAM publishes tables, not chart images).
use crate::lang::{told, tr, trs, word};
use crate::app::App;
use crate::theme::*;
use eframe::egui;
use sam_commands::WebsiteOptions;

/// The dialog's tabs, in the standard order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    General,
    Topics,
    Graphics,
    Reports,
}

#[derive(Debug)]
pub struct Draft {
    pub options: WebsiteOptions,
    /// Every saved report name, with whether it is published.
    pub reports: Vec<(String, bool)>,
    /// Saved activity layouts and saved Tracking layouts, each with whether it is published (off by default).
    pub layouts: Vec<(String, bool)>,
    pub tracking: Vec<(String, bool)>,
    pub tab: Tab,
    pub folder: String,
    pub preview: Option<Result<String, String>>,
}

/// The saved-report choices the options hold, in saved order; `None` when every report is chosen
/// (the options then follow the project's reports as they change).
pub fn chosen_reports(reports: &[(String, bool)]) -> Option<Vec<String>> {
    if reports.iter().all(|(_, on)| *on) {
        None
    } else {
        Some(reports.iter().filter(|(_, on)| *on).map(|(n, _)| n.clone()).collect())
    }
}
/// The options as the dialog's fields now stand.
pub fn options_of(draft: &Draft) -> WebsiteOptions {
    let mut o = draft.options.clone();
    o.reports = chosen_reports(&draft.reports);
    o.layouts = chosen_layouts(&draft.layouts);
    o.tracking_layouts = chosen_layouts(&draft.tracking);
    o
}
/// The layouts ticked on the Graphics tab, in listed order.
pub fn chosen_layouts(list: &[(String, bool)]) -> Vec<String> {
    list.iter().filter(|(_, on)| *on).map(|(n, _)| n.clone()).collect()
}
/// A folder name beside the project's other exports that does not exist yet.
pub fn fresh_folder(base: &std::path::Path) -> String {
    let name = base.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "project".into());
    let mut index = 0;
    loop {
        let tail = if index == 0 { String::new() } else { format!("-{index}") };
        let path = base.with_file_name(format!("{name}-website{tail}"));
        if !path.exists() {
            return path.display().to_string();
        }
        index += 1;
    }
}

/// A colour field: a clickable swatch beside the #rrggbb text, label above like every other field.
fn colour_field(ui: &mut egui::Ui, label: &str, value: &mut String) {
    let name = ui.label(told(label));
    crate::kit::row(ui, |ui| {
        let parsed = {
            let t = value.trim().trim_start_matches('#');
            (t.len() == 6).then(|| u32::from_str_radix(t, 16).ok()).flatten().map(|n| [(n >> 16) as u8, (n >> 8) as u8, n as u8])
        };
        let mut rgb = parsed.unwrap_or([128, 128, 128]);
        if ui.color_edit_button_srgb(&mut rgb).changed() {
            *value = format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]);
        }
        ui.add(egui::TextEdit::singleline(value).desired_width(crate::layout::W_SHORT)).labelled_by(name.id);
    });
}

impl App {
    pub fn open_website_dialog(&mut self) {
        let Some(s) = &self.session else { return };
        let options = s.website_default_options();
        let reports = s.report_definitions().keys().map(|n| (n.clone(), true)).collect();
        let tracking_names = s.tracking_layout_names();
        let tracking = tracking_names.iter().map(|n| (n.clone(), false)).collect();
        let layouts = s.state().activity_layouts.saved.keys()
.filter(|n| !tracking_names.contains(n)).map(|n| (n.clone(), false)).collect();
        let base = std::path::PathBuf::from(self.default_activity_report_path());
        let draft = Draft { options, reports, layouts, tracking, tab: Tab::General, folder: fresh_folder(&base), preview: None };
        self.open_dialog(crate::dialogs::Dialog::Website { draft: Box::new(draft) });
    }

    pub fn website_body(&mut self, ui: &mut egui::Ui, draft: &mut Draft) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Publish Project Website");
        if self.session.is_none() {
            ui.label(tr("Open a project to publish its website."));
            return (crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked(), None);
        }
        crate::kit::row(ui, |ui| {
            for (tab, label) in [(Tab::General, "General"), (Tab::Topics, "Topics"), (Tab::Graphics, "Graphics"), (Tab::Reports, "Reports")] {
                if crate::theme::tab(ui, draft.tab == tab, label).clicked() { draft.tab = tab; }
            }
        });
        // Every tab body is as tall as the tallest, so the dialog keeps its size and its top edge when the tab changes.
        ui.set_min_height(330.);
        crate::kit::tab_body(ui, |ui| match draft.tab {
            Tab::General => {
                crate::dialogs::text_field(ui, "Website title", &mut draft.options.title);
                let label = ui.label(tr("Description (shown on the home page)"));
                ui.add(egui::TextEdit::multiline(&mut draft.options.description).desired_rows(3).desired_width(f32::INFINITY)).labelled_by(label.id);
                crate::dialogs::text_field(ui, "New folder", &mut draft.folder);
                ui.small(tr("The folder must not exist or must be empty. Pages are plain HTML with one stylesheet, with no scripts or outside links."));
                crate::kit::rule(ui);
                // Web Site Display Properties (UI-07): a built-in colour scheme, then any colour changed by hand.
                crate::theme::strong(ui, tr("Display"));
                let display = &mut draft.options.display;
                let scheme_label = ui.label(tr("Colour scheme"));
                egui::ComboBox::from_id_salt("website-colour-scheme").selected_text(told(if display.scheme.is_empty() { "(custom)".to_owned() } else { display.scheme.clone() })).show_ui(ui, |ui| {
                    for (name, ..) in sam_commands::WEBSITE_SCHEMES {
                        if ui.selectable_label(display.scheme == name, word(name)).clicked() {
                            if let Some(scheme) = sam_commands::SiteDisplay::scheme(name) { *display = scheme; }
                        }
                    }
                }).response.labelled_by(scheme_label.id);
                let before = display.clone();
                colour_field(ui, "Banner colour", &mut display.banner);
                colour_field(ui, "Navigation colour", &mut display.navigation);
                colour_field(ui, "Table heading colour", &mut display.table_heading);
                if *display != before && sam_commands::SiteDisplay::scheme(&display.scheme).is_some_and(|s| s != *display) {
                    display.scheme = format!("{} (changed)", before.scheme.trim_end_matches(" (changed)"));
                }
                ui.small(tr("Click a swatch to pick a colour, or type it as #rrggbb. Display choices apply to this publication only; they are not saved with the project."));
            }
            Tab::Topics => {
                crate::theme::strong(ui, tr("Topics"));
                ui.checkbox(&mut draft.options.activities, tr("Activities (the selected layout)"));
                ui.checkbox(&mut draft.options.issues, tr("Issues"));
                ui.checkbox(&mut draft.options.wbs, tr("WBS"));
                ui.checkbox(&mut draft.options.documents, tr("Work products and documents (locations are not published)"));
            }
            Tab::Graphics => {
                crate::theme::strong(ui, tr("Activity layouts to publish"));
                if draft.layouts.is_empty() {
                    ui.small(tr("No saved activity layouts yet. Save a layout in the Activities window and it is listed here."));
                }
                for (name, on) in &mut draft.layouts {
                    ui.checkbox(on, name.as_str());
                }
                crate::kit::rule(ui);
                crate::theme::strong(ui, tr("Tracking layouts to publish"));
                if draft.tracking.is_empty() {
                    ui.small(tr("No saved Tracking layouts yet. Save one in the Tracking window and it is listed here."));
                }
                for (name, on) in &mut draft.tracking {
                    ui.checkbox(on, name.as_str());
                }
                ui.small(tr("Each chosen layout is published as its own table page."));
            }
            Tab::Reports => {
                if draft.reports.is_empty() {
                    ui.small(tr("No saved reports yet. Save a report from Tools > Reports... and it is listed here."));
                }
                for (name, on) in &mut draft.reports {
                    ui.checkbox(on, trs(format!("Report: {name}")));
                }
            }
        });
        crate::kit::rule(ui);
        if ui.add(crate::kit::cmd("Preview")).clicked() {
            let options = options_of(draft);
            draft.preview = Some(self.session.as_ref().map_or_else(
                || Err("Open a project first.".to_string()),
                |s| {
                    s.build_website(&options).map(|w| {
                        format!(
                            "{} pages, {} files, {} bytes: {}",
                            w.pages.len(),
                            w.files.len(),
                            w.bytes(),
                            w.pages.iter().map(|(f, l)| format!("{l} ({f})")).collect::<Vec<_>>().join(", ")
)
                    })
                },
));
        }
        match &draft.preview {
            Some(Ok(text)) => {
                ui.label(told(text));
            }
            Some(Err(e)) => {
                ui.colored_label(CRITICAL, told(e));
            }
            None => {}
        }
        let (publish, cancel) = crate::dialogs::footer(ui, "Publish");
        let outcome = publish.then(|| {
            let options = options_of(draft);
            let s = self.session.as_ref().ok_or_else(|| "Open a project first.".to_string())?;
            s.publish_website(&options, std::path::Path::new(&draft.folder))
.map(|files| format!("Website published: {} files in {}", files.len(), draft.folder))
        });
        (cancel, outcome)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_reports_chosen_follows_the_project() {
        let all = vec![("A".to_string(), true), ("B".to_string(), true)];
        assert_eq!(chosen_reports(&all), None);
        assert_eq!(chosen_reports(&[]), None);
    }
    /// UI-07 Graphics tab: only ticked layouts are published, in listed order. Not run yet.
    #[test]
    fn ticked_layouts_are_published_in_order() {
        let list = vec![("B".to_string(), true), ("A".to_string(), false), ("C".to_string(), true)];
        assert_eq!(chosen_layouts(&list), vec!["B".to_string(), "C".to_string()]);
        assert!(chosen_layouts(&[]).is_empty());
    }
    #[test]
    fn some_reports_chosen_names_them() {
        let some = vec![("A".to_string(), true), ("B".to_string(), false), ("C".to_string(), true)];
        assert_eq!(chosen_reports(&some), Some(vec!["A".to_string(), "C".to_string()]));
        let none = vec![("A".to_string(), false)];
        assert_eq!(chosen_reports(&none), Some(vec![]));
    }
}
