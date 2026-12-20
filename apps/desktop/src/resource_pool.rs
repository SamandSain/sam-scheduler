//! The workspace's resource and role pool for File > Export > Resource Only / Role Only with no project open (r8 look).
//! The standard behaviour exports its enterprise resource and role lists; SAM keeps resources with each project and roles with each project
//! plus the workspace's enterprise Roles list (`global_dictionaries`). The pool is one document made on the spot, never
//! saved: the resources of every project in the workspace (the first project to name an ID wins) and the roles of
//! every project and of the enterprise list, written by the ordinary dictionary export. A resource keeps its ID, name,
//! type, hierarchy, contact, notes, prices and limits; its project calendar and shift are left out (they name records
//! of its own project, which the pool does not hold).
#[cfg(target_arch = "wasm32")]
use sam_commands::SessionLocal as _;
use sam_commands::Session;
use sam_domain::resource_details::Record;
use sam_domain::workspace::ProjectDocument;
use sam_storage::Workspace;
use std::collections::BTreeSet;

/// The pool document of the workspace's projects (`ids`, in the Projects window's order).
pub(crate) fn document(store: &Workspace, ids: &[String]) -> Result<ProjectDocument, String> {
    let mut pool = sam_commands::new_document("POOL", "Workspace resources", "2000-01-01 08:00")?;
    let mut resource_ids = BTreeSet::new();
    let mut roles: Vec<(String, String, Option<String>)> = Vec::new();
    for id in ids {
        let session = Session::open(store, id)?;
        let doc = session.document();
        for resource in &doc.resource_directory {
            if resource_ids.insert(resource.id.clone()) {
                let mut r = resource.clone();
                r.calendar_id = None;
                r.shift = None;
                pool.resource_directory.push(r);
            }
        }
        // A project whose own role records the exporter cannot read is left out of the roles, not the whole pool.
        for record in sam_domain::resource_details::read(doc).unwrap_or_default() {
            if let Record::Role { id, name, parent_id } = record {
                if !roles.iter().any(|(known, _, _)| *known == id) {
                    roles.push((id, name, parent_id));
                }
            }
        }
    }
    for role in store.global_dictionaries()?.roles {
        if !roles.iter().any(|(known, _, _)| *known == role.id) {
            roles.push((role.id, role.name, role.parent_id));
        }
    }
    // A parent that no list holds is dropped; the roles go parents first, as the exporter's order check needs.
    let known: BTreeSet<String> = roles.iter().map(|(id, _, _)| id.clone()).collect();
    for role in &mut roles {
        if role.2.as_ref().is_some_and(|p| !known.contains(p) || *p == role.0) {
            role.2 = None;
        }
    }
    let mut placed: BTreeSet<String> = BTreeSet::new();
    while placed.len() < roles.len() {
        let before = placed.len();
        for (id, name, parent) in &roles {
            if placed.contains(id) || parent.as_ref().is_some_and(|p| !placed.contains(p)) {
                continue;
            }
            placed.insert(id.clone());
            let record = Record::Role { id: id.clone(), name: name.clone(), parent_id: parent.clone() };
            pool.resource_details.push(serde_json::to_value(&record).map_err(|e| e.to_string())?);
        }
        if placed.len() == before {
            // A cycle across lists: the rest are written without their parent.
            for (id, name, _) in roles.iter().filter(|(id, _, _)| !placed.contains(id)) {
                let record = Record::Role { id: id.clone(), name: name.clone(), parent_id: None };
                pool.resource_details.push(serde_json::to_value(&record).map_err(|e| e.to_string())?);
            }
            break;
        }
    }
    Ok(pool)
}
