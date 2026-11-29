//! The reviewed plan of File > Import > Resource Only or Role Only: what a dictionary-only XER would add,
//! change or leave alone in the open project's resource directory and roles, and the commands that do it. Nothing is
//! applied here; the desktop shows the plan and stages the commands through the same edit route as any resource edit
//! (the resource directory's own refusals apply: an imported project keeps its retained resource tables).
use crate::Command;
use sam_domain::{
    resource_details::{self, Edit, Record},
    workspace::ProjectDocument,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    Resources,
    Roles,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    New,
    Changed,
    Unchanged,
}

#[derive(Clone, Debug)]
pub struct Item {
    pub id: String,
    pub name: String,
    pub status: Status,
}

#[derive(Debug, Default)]
pub struct Plan {
    pub items: Vec<Item>,
    pub commands: Vec<Command>,
}

impl Plan {
    pub fn count(&self, status: Status) -> usize {
        self.items.iter().filter(|i| i.status == status).count()
    }

    /// One line per row for the preview: status, ID and name.
    pub fn lines(&self) -> Vec<String> {
        let mut lines = vec![format!(
            "{} new, {} changed, {} unchanged. Only ID, name and resource type are read; rates, calendars, shifts, curves and role links in the file are not applied.",
            self.count(Status::New), self.count(Status::Changed), self.count(Status::Unchanged)
)];
        for item in &self.items {
            let word = match item.status {
                Status::New => "New",
                Status::Changed => "Changed",
                Status::Unchanged => "Unchanged",
            };
            lines.push(format!("{word}: {}  {}", item.id, item.name));
        }
        lines
    }
}

/// Compare the file's rows with the document and list the commands for the new and changed ones.
pub fn plan(doc: &ProjectDocument, bytes: &[u8], which: Which) -> Result<Plan, String> {
    let file = sam_exchange::dictionary_import::read(bytes)?;
    let mut plan = Plan::default();
    match which {
        Which::Resources => {
            if file.resources.is_empty() {
                return Err("This file has no RSRC rows; choose Role Only for a file of roles.".into());
            }
            for row in file.resources {
                let existing = doc.resource_directory.iter().find(|r| r.id == row.id);
                let status = match existing {
                    None => Status::New,
                    Some(r) if r.name == row.name && r.resource_type == row.resource_type => Status::Unchanged,
                    Some(_) => Status::Changed,
                };
                match status {
                    Status::New => plan.commands.push(Command::AddResource { id: row.id.clone(), name: row.name.clone(), resource_type: row.resource_type }),
                    Status::Changed => plan.commands.push(Command::EditResource { id: row.id.clone(), name: row.name.clone(), resource_type: row.resource_type }),
                    Status::Unchanged => {}
                }
                plan.items.push(Item { id: row.id, name: row.name, status });
            }
        }
        Which::Roles => {
            if file.roles.is_empty() {
                return Err("This file has no ROLES rows; choose Resource Only for a file of resources.".into());
            }
            let known = resource_details::read(doc)?;
            for row in file.roles {
                let existing = known.iter().find_map(|r| match r {
                    Record::Role { id, name, parent_id } if *id == row.id => Some((name.clone(), parent_id.clone())),
                    _ => None,
                });
                let status = match &existing {
                    None => Status::New,
                    Some((name, _)) if *name == row.name => Status::Unchanged,
                    Some(_) => Status::Changed,
                };
                if status != Status::Unchanged {
                    let parent_id = existing.and_then(|(_, parent)| parent);
                    plan.commands.push(Command::EditResourceDetails {
                        edit: Edit::Save { record: Record::Role { id: row.id.clone(), name: row.name.clone(), parent_id }, replace: status == Status::Changed },
                    });
                }
                plan.items.push(Item { id: row.id, name: row.name, status });
            }
        }
    }
    Ok(plan)
}
