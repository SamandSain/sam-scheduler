//! The OBS table and obs_id columns of a SAM-native XER export. The 22.12 release keeps
//! the OBS in its OBS table (obs_id, parent_obs_id, guid, seq_num, obs_name, obs_descr) and names a responsible
//! manager by obs_id on PROJWBS (project node and WBS), PROJISSU and THRSPARM. When the export is given the
//! enterprise OBS, the elements the project names (and their ancestors) are written with numbers from 1 in
//! tree order, and each manager's number fills its row's obs_id. Without the OBS, obs_id stays blank as before.
use super::{Ctx, Record};
use sam_domain::obs::Directory;
use std::collections::{BTreeMap, BTreeSet};

/// Numbers for the elements the project names and their ancestors; refuses a manager that is not in the OBS.
pub(super) fn ids(doc: &sam_domain::workspace::ProjectDocument, obs: Option<&Directory>) -> Result<BTreeMap<String, usize>, String> {
    let Some(obs) = obs else { return Ok(BTreeMap::new()) };
    let used = sam_domain::obs::used_by(doc);
    let mut keep = BTreeSet::new();
    for id in &used {
        if !obs.nodes.contains_key(id) {
            return Err(format!("A responsible manager names OBS element {id}, which the OBS does not hold. Choose another manager in Project Details. Nothing was written."));
        }
        let mut at = Some(id.clone());
        while let Some(x) = at {
            if !keep.insert(x.clone()) {
                break;
            }
            at = obs.nodes.get(&x).and_then(|n| n.parent.clone());
        }
    }
    Ok(obs.tree().into_iter().map(|(_, id)| id).filter(|id| keep.contains(id)).enumerate().map(|(n, id)| (id, n + 1)).collect())
}

/// obs_id text for a subject key (`project`, `wbs:ID`, `issue:ID`, `threshold:ID`); blank when none.
pub(super) fn of(ctx: &Ctx, key: &str) -> String {
    ctx.doc
.project_record
.as_ref()
.and_then(|r| r.responsible_managers.get(key))
.and_then(|m| ctx.obs_ids.get(m))
.map(|n| n.to_string())
.unwrap_or_default()
}

/// obs_id of an issue or threshold row: its own responsible manager, else the project's (the standard behaviour fills the project's OBS id
/// on a PROJISSU or PROJTHRS row that names none; gapsF2b, the 25.12 release export).
pub(super) fn of_or_project(ctx: &Ctx, key: &str) -> String {
    let own = of(ctx, key);
    if own.is_empty() { of(ctx, "project") } else { own }
}

pub(super) fn obs(ctx: &Ctx) -> Result<Vec<Record>, String> {
    let Some(dir) = ctx.obs else { return Ok(vec![]) };
    let mut rows = vec![];
    let mut order: Vec<(usize, &String)> = ctx.obs_ids.iter().map(|(k, v)| (*v, k)).collect();
    order.sort();
    for (n, id) in order {
        let node = &dir.nodes[id];
        let parent = node.parent.as_ref().and_then(|p| ctx.obs_ids.get(p)).map(|p| p.to_string()).unwrap_or_default();
        rows.push(row![
            "obs_id"=>n,"parent_obs_id"=>parent,"guid"=>"","seq_num"=>node.seq.max(0),"obs_name"=>node.name.clone(),"obs_descr"=>node.description.clone()
        ]);
    }
    Ok(rows)
}
