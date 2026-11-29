//! Enterprise > External Applications: links from a
//! project to its project in an external application, with the standard columns Project ID, Application Name and External
//! Project Name/Identifier, and the standard General tab (Application, Project) and Login tab. SAM keeps the links in the
//! workspace (sam_storage) and never starts a program from them. Of the Login tab's two choices SAM keeps "Prompt for
//! login name and password when logging in."; it does not store a login name and password.
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// The standard Application list.
pub const APPLICATIONS: [&str; 1] = ["External Application"];
pub const MAX_LINKS: usize = 500;
pub const MAX_TEXT_CHARS: usize = 255;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ExternalLink {
    pub project_id: String,
    pub application: String,
    /// The standard External Project Name/Identifier: the project's name or ID in the external application.
    #[serde(default)]
    pub external_project: String,
}

/// The workspace's links: the revision a change must name, and the list in its order.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Links {
    #[serde(default)]
    pub revision: i64,
    #[serde(default)]
    pub links: Vec<ExternalLink>,
}

impl ExternalLink {
    /// Add: a new link for `project_id` to the standard one application.
    pub fn new(project_id: &str) -> Self {
        Self { project_id: project_id.to_owned(), application: APPLICATIONS[0].to_owned(), external_project: String::new() }
    }
}

impl Links {
    /// Valid when every link names a project (one of `projects`, when given), one of the standard applications and an external
    /// project of at most 255 characters, and no project is linked twice to the same external project.
    pub fn validate(&self, projects: Option<&BTreeSet<String>>) -> Result<(), String> {
        if self.links.len() > MAX_LINKS {
            return Err(format!("External Applications holds at most {MAX_LINKS} links."));
        }
        let mut seen = BTreeSet::new();
        for link in &self.links {
            if link.project_id.trim().is_empty() {
                return Err("Every external application link names a project.".into());
            }
            if projects.is_some_and(|known| !known.contains(&link.project_id)) {
                return Err(format!("Project {} is not in this workspace.", link.project_id));
            }
            if !APPLICATIONS.contains(&link.application.as_str()) {
                return Err(format!("The application is one of: {}.", APPLICATIONS.join(", ")));
            }
            if link.external_project.chars().count() > MAX_TEXT_CHARS || link.external_project.chars().any(char::is_control) {
                return Err(format!("An External Project Name/Identifier is at most {MAX_TEXT_CHARS} characters, with no control characters."));
            }
            if !seen.insert((link.project_id.clone(), link.application.clone(), link.external_project.trim().to_lowercase())) {
                return Err(format!("Project {} is linked twice to the same external project.", link.project_id));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_name_a_known_project_and_reference_application_once() {
        let known: BTreeSet<String> = ["P1".to_owned(), "P2".to_owned()].into();
        let mut links = Links::default();
        links.links.push(ExternalLink::new("P1"));
        links.links[0].external_project = "EXT-100".into();
        links.links.push(ExternalLink::new("P2"));
        links.validate(Some(&known)).unwrap();
        assert_eq!(links.links[0].application, "External Application");
        let mut unknown = links.clone();
        unknown.links[1].project_id = "P9".into();
        assert!(unknown.validate(Some(&known)).unwrap_err().contains("not in this workspace"));
        let mut twice = links.clone();
        twice.links.push(ExternalLink { external_project: "ext-100".into(), ..ExternalLink::new("P1") });
        assert!(twice.validate(None).unwrap_err().contains("linked twice"));
        let mut other = links;
        other.links[0].application = "Unifier".into();
        assert!(other.validate(None).unwrap_err().contains("External Application"));
    }
}
