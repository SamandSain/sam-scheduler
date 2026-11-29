//! The global layout store. The standard behaviour keeps layouts for the user, not for one project, so View > Bars, View > Time
//! Scale and the Layout toolbar work with no project open and every project opened afterwards starts from them. SAM
//! keeps one revisioned record in the workspace: the layouts the user edits with no project open (their Gantt chart
//! bars and time scale, columns, grouping and the rest). A project that holds no layout of its own shows the global
//! layout; a project that saved its own keeps it.
use crate::layouts::{ActivityLayout, ActivityLayouts, NamedFilter};
use std::collections::BTreeMap;
use serde::{Deserialize, Serialize};

/// The name the global layout is saved under inside the store's layout set.
pub const NAME: &str = "Workspace layout";

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct GlobalLayouts {
    pub revision: i64,
    pub layouts: ActivityLayouts,
    /// The standard Global filters: every project's layouts can apply them. Older
    /// workspaces have none.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub filters: BTreeMap<String, NamedFilter>,
    /// The standard User Defined filters (View > Filters, User Defined node): the user's own, kept in the workspace, which
    /// SAM keeps for its one user.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub user_filters: BTreeMap<String, NamedFilter>,
}

impl GlobalLayouts {
    pub fn validate(&self) -> Result<(), String> {
        if self.revision < 0 {
            return Err("The global layouts' revision is negative.".into());
        }
        for (name, filter) in self.filters.iter().chain(&self.user_filters) {
            if name.trim().is_empty() || name.trim() != name || name.len() > 64 || name.chars().any(char::is_control) {
                return Err("Filter names require 1-64 bytes without outer whitespace or control characters.".into());
            }
            filter.validate().map_err(|e| format!("Filter \"{name}\": {e}"))?;
        }
        self.layouts.validate()
    }

    /// The layout a project without its own shows: the workspace layout, or None when none was saved.
    pub fn layout(&self) -> Option<ActivityLayout> {
        self.layouts.saved.contains_key(NAME).then(|| self.layouts.current())
    }

    /// The set after saving `layout` as the workspace layout (and making it the active one).
    pub fn with_layout(&self, layout: ActivityLayout) -> ActivityLayouts {
        let mut layouts = self.layouts.clone();
        layouts.saved.insert(NAME.to_owned(), layout);
        layouts.active = Some(NAME.to_owned());
        layouts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_workspace_layout_is_the_active_one_and_an_empty_store_has_none() {
        let empty = GlobalLayouts::default();
        assert!(empty.layout().is_none());
        let mut layout = ActivityLayout::default();
        layout.filter = "pour".into();
        let set = empty.with_layout(layout.clone());
        assert_eq!(set.active.as_deref(), Some(NAME));
        let saved = GlobalLayouts { revision: 1, layouts: set, ..GlobalLayouts::default() };
        saved.validate().unwrap();
        assert_eq!(saved.layout().unwrap().filter, "pour");
    }
}
