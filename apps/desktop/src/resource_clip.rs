//! Cut, Copy and Paste of a resource in the Resources window. Copy then
//! Paste adds a copy of the resource (its name, type and calendar) under the selected resource; Cut then Paste moves
//! the resource under the selected one in the resource hierarchy. Delete is the window's existing Delete.
use crate::app::{App, View};
use sam_commands::Command;

impl App {
    fn resource_row(&self, id: &str) -> Option<sam_domain::workspace::LocalResource> {
        self.session.as_ref()?.document().resource_directory.iter().find(|r| r.id == id).cloned()
    }

    /// Cut or Copy: remember the selected resource.
    pub fn copy_selected_resources(&mut self, cut: bool) {
        let result = if self.resource_row(&self.selected_resource).is_none() {
            Err("Select a resource first".to_string())
        } else {
            self.resource_clip = Some((self.selected_resource.clone(), cut));
            Ok(if cut { "Resource cut; select the resource to move it under and Paste" } else { "Resource copied; select the resource to paste under and Paste" }.to_string())
        };
        self.report(result);
    }

    /// Paste under the selected resource (or at the top level when none is selected).
    pub fn paste_selected_resources(&mut self) {
        let Some((source, cut)) = self.resource_clip.clone() else {
            return self.report(Err("Copy or cut a resource first".into()));
        };
        let Some(row) = self.resource_row(&source) else {
            self.resource_clip = None;
            return self.report(Err("The copied resource no longer exists".into()));
        };
        let parent = Some(self.selected_resource.clone()).filter(|p| !p.is_empty() && self.resource_row(p).is_some());
        let result = if cut {
            if parent.as_deref() == Some(source.as_str()) {
                Err("A resource cannot be pasted under itself".to_string())
            } else {
                self.apply(Command::SetResourceParent { resource_id: source.clone(), parent_id: parent })
.map(|()| { self.resource_clip = None; format!("Resource {source} moved") })
            }
        } else {
            let taken: Vec<String> = self.session.as_ref().map(|s| s.document().resource_directory.iter().map(|r| r.id.clone()).collect()).unwrap_or_default();
            let id = (2..10_000).map(|n| format!("{source}{n}")).find(|c| !taken.contains(c)).unwrap_or_else(|| format!("{source}-COPY"));
            // The copy, its calendar and its parent are one Paste: one Review Changes and one Undo step (edit_rules.rs
            // rule 2). Before, the add was ready to review and the calendar and parent were then refused on the
            // working copy that did not hold the new resource yet.
            let mut commands = vec![Command::AddResource { id: id.clone(), name: row.name.clone(), resource_type: row.resource_type.clone() }];
            if let Some(c) = &row.calendar_id {
                commands.push(Command::AssignResourceCalendar { resource_id: id.clone(), calendar_id: Some(c.clone()) });
            }
            if let Some(p) = parent {
                commands.push(Command::SetResourceParent { resource_id: id.clone(), parent_id: Some(p) });
            }
            self.apply_all(commands)
.map(|()| { self.selected_resource = id.clone(); format!("Resource {id} added") })
        };
        self.report(result);
    }

    /// Resources window with a pasteable copy.
    pub(crate) fn resource_paste_ready(&self) -> bool {
        self.view == View::Resources && self.session.is_some() && self.resource_clip.as_ref().is_some_and(|(id, _)| self.resource_row(id).is_some())
    }
}
