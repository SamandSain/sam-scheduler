//! What the command line and the MCP operation may change for one pack, on top of the project's saved pack settings and the
//! window's defaults. One place builds the request from them, so the two give the same file list.
use super::settings::{PackSettings, file_safe};
#[cfg(feature = "local-store")]
use super::{BuildRequest, setup};
use crate::schedule_reports::{Options, ReportKind};
use crate::Result;
#[cfg(feature = "local-store")]
use crate::Session;
use serde::{Deserialize, Serialize};
#[cfg(feature = "local-store")]
use std::path::Path;

/// Every field is optional: what is left out stays as the project's saved pack settings (or the default) have it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Choices {
    /// The pack's name ("UP04, May 2027"); default: the next number and the data date's month.
    pub name: Option<String>,
    /// The folder to build into; default: `Submission Packs\<project id>\<short name>` beside the workspace.
    pub folder: Option<String>,
    /// The recorded submission to compare with (its short name, "UP03"); default: the last recorded.
    pub compared_with: Option<String>,
    /// Compare with nothing: this is the first submission.
    pub first: bool,
    pub xer: Option<bool>,
    pub xer_version: Option<String>,
    pub health: Option<bool>,
    pub changes: Option<bool>,
    pub layouts: Option<bool>,
    /// The saved layouts of the project to print (by name), replacing the saved choice; empty means the layout the
    /// Activities view shows. Naming one switches the layouts on (unless `layouts` is false).
    pub layout_names: Option<Vec<String>>,
    pub reports: Option<bool>,
    /// The reports to include ("milestones", "variance", "critical"...), replacing the saved choice.
    pub report_kinds: Option<Vec<String>>,
    pub narrative: Option<bool>,
    /// A saved Window Analysis of the project, by name; includes it.
    pub window_analysis: Option<String>,
    pub zip: Option<bool>,
}

impl Choices {
    /// Whether any pack setting (not the name, folder or comparison) is chosen.
    pub fn changes_settings(&self) -> bool {
        self.xer.is_some()
            || self.xer_version.is_some()
            || self.health.is_some()
            || self.changes.is_some()
            || self.layouts.is_some()
            || self.layout_names.is_some()
            || self.reports.is_some()
            || self.report_kinds.is_some()
            || self.narrative.is_some()
            || self.window_analysis.is_some()
            || self.zip.is_some()
    }

    /// The saved settings with these choices on top.
    pub fn apply(&self, mut s: PackSettings) -> Result<PackSettings> {
        if let Some(v) = self.xer {
            s.xer = v;
        }
        if let Some(v) = &self.xer_version {
            // A version no build accepts is refused where it is chosen, not saved and then refused by every build.
            if !sam_exchange::xer_version::is_known(sam_exchange::xer_version::canonical(v)) {
                return Err(format!(
                    "XER version {v} is not one of the supported export versions ({}). Nothing was saved.",
                    sam_exchange::xer_version::accepted_words()
));
            }
            s.xer_version = sam_exchange::xer_version::canonical(v).to_owned();
        }
        if let Some(v) = self.health {
            s.health = v;
        }
        if let Some(v) = self.changes {
            s.changes = v;
        }
        if let Some(v) = self.layouts {
            s.layouts = v;
        }
        if let Some(names) = &self.layout_names {
            s.layout_names = names.clone();
            if !names.is_empty() && self.layouts != Some(false) {
                s.layouts = true;
            }
        }
        if let Some(v) = self.reports {
            s.reports = v;
        }
        if let Some(words) = &self.report_kinds {
            let mut options = vec![];
            for word in words {
                options.push(Options::new(ReportKind::parse(word)?));
            }
            s.reports = !options.is_empty() && self.reports != Some(false);
            s.report_options = options;
        }
        if let Some(v) = self.narrative {
            s.narrative = v;
        }
        if let Some(name) = &self.window_analysis {
            // An empty name clears the choice (the command line's --no-window-analysis).
            if name.trim().is_empty() {
                s.window_analysis = false;
                s.window_analysis_file = None;
            } else {
                s.window_analysis = true;
                s.window_analysis_file = Some(name.clone());
            }
        }
        if let Some(v) = self.zip {
            s.zip = v;
        }
        Ok(s)
    }
}

/// The request one pack is built from: the window's default for this project, with the choices on top (no layout files:
/// the desktop prints those; the layouts named here are listed as printed by the desktop). A layout named that the project
/// does not have is refused in plain words.
#[cfg(feature = "local-store")]
pub fn resolve(session: &Session, workspace: &Path, choices: &Choices) -> Result<BuildRequest> {
    let setup = setup(session, workspace)?;
    let mut request = setup.default_request;
    request.settings = choices.apply(request.settings)?;
    if let Some(names) = &choices.layout_names {
        let saved = &session.state().activity_layouts.saved;
        if let Some(missing) = names.iter().find(|n| !saved.contains_key(*n)) {
            let have = if saved.is_empty() { "This project has no saved layouts.".to_owned() } else { format!("Its layouts are: {}.", saved.keys().cloned().collect::<Vec<_>>().join(", ")) };
            return Err(format!("The project has no layout named \"{missing}\". {have}"));
        }
    }
    // A Window Analysis named here must exist for the project: refused where it is chosen, not saved and then refused by every
    // build.
    if let Some(name) = choices.window_analysis.as_deref().filter(|n| !n.trim().is_empty()) {
        let project = session.document().input.project.id.clone();
        let have = super::build::window_analyses_of(Some(workspace), &project);
        if !have.iter().any(|n| n == name) {
            let list = if have.is_empty() { "This project has no saved Window Analysis.".to_owned() } else { format!("Its saved Window Analyses are: {}.", have.join(", ")) };
            return Err(format!("There is no saved Window Analysis named \"{name}\" for this project. {list} Use --no-window-analysis to leave it out. Nothing was saved."));
        }
    }
    if let Some(name) = &choices.name {
        request.name = name.clone();
    }
    match &choices.folder {
        Some(folder) => request.folder = folder.clone(),
        None if choices.name.is_some() => {
            let short = super::changes::short(&request.name);
            if let Some(parent) = Path::new(&request.folder).parent() {
                request.folder = parent.join(file_safe(&short)).display().to_string();
            }
        }
        None => {}
    }
    if choices.first {
        request.compared_with = None;
    } else if let Some(name) = &choices.compared_with {
        request.compared_with = Some(name.clone());
    }
    Ok(request)
}
