//! Validate a workbook and replay its changes through the reviewed WBS commands.
use crate::{
    Result, Session,
    lan::{PreviewCommit, ProjectRevision},
    wbs,
};
use sam_domain::{wbs::Move, workspace::ProjectDocument};
use sam_exchange::xlsx_wbs::{self, Node};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, VecDeque},
    path::Path,
};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub expected_revision: i64,
    pub workbook: Vec<u8>,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowChange {
    pub workbook_row: Option<usize>,
    pub before: Option<Node>,
    pub after: Node,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Preview {
    pub project_id: String,
    pub revision: i64,
    pub workbook_sha256: String,
    pub changes: Vec<RowChange>,
    pub preview_sha256: String,
}

impl Session {
    pub fn export_wbs_xlsx(&self, path: &Path) -> Result<()> {
        crate::write_new(path, &self.export_wbs_xlsx_bytes()?)
    }

    /// The WBS workbook as bytes; nothing is written (the browser downloads them).
    pub fn export_wbs_xlsx_bytes(&self) -> Result<Vec<u8>> {
        xlsx_wbs::export(self.document())
    }
}

pub fn stage(current: ProjectRevision, request: &Request) -> Result<(Session, Preview)> {
    if current.revision != request.expected_revision {
        return Err(format!("Revision conflict: currently {}. Nothing was saved. Preview the change again on the current revision.", current.revision));
    }
    let doc = &current.state.document;
    let id = doc.input.project.id.clone();
    let imported = xlsx_wbs::read(&request.workbook, &id)?;
    let (changes, original, input_rows) = plan(doc, imported)?;
    let session = wbs::stage_batch(
        current,
        &wbs::Request {
            expected_revision: request.expected_revision,
            changes,
            schedule: false,
        },
        true,
)
.map_err(|e| format!("WBS worksheet changes could not be staged: {e}"))?;
    let mut review = Vec::new();
    for after in xlsx_wbs::nodes(session.document()) {
        let before = original.get(&after.code);
        if before != Some(&after) {
            review.push(RowChange {
                workbook_row: input_rows.get(&after.code).copied(),
                before: before.cloned(),
                after,
            });
        }
    }
    let workbook_sha256 = sam_domain::sha256(&request.workbook);
    let preview_sha256 = sam_domain::sha256(
        &serde_json::to_vec(&(
            "sam-wbs-xlsx-v1",
            &id,
            session.revision(),
            &workbook_sha256,
            &review,
            session.state(),
))
.map_err(|error| error.to_string())?,
);
    Ok((
        session,
        Preview {
            project_id: id,
            revision: request.expected_revision,
            workbook_sha256,
            changes: review,
            preview_sha256,
        },
))
}

type Plan = (
    Vec<wbs::Change>,
    BTreeMap<String, Node>,
    BTreeMap<String, usize>,
);

fn plan(doc: &ProjectDocument, imported: Vec<(usize, Node)>) -> Result<Plan> {
    use wbs::Change::*;
    let original_nodes = xlsx_wbs::nodes(doc);
    if original_nodes.len().saturating_add(imported.len()) > 2 * xlsx_wbs::MAX_ROWS {
        return Err("The destination WBS is too large for this workbook workflow.".into());
    }
    let original: BTreeMap<_, _> = original_nodes
.iter()
.map(|n| (n.code.clone(), n.clone()))
.collect();
    let mut intended = original.clone();
    let mut input_rows = BTreeMap::new();
    let mut new_codes = Vec::new();
    let mut folded: BTreeMap<_, _> = original
.keys()
.map(|k| (k.to_ascii_uppercase(), k.clone()))
.collect();
    for (row, incoming) in imported {
        let code = incoming.code.clone();
        let key = code.to_ascii_uppercase();
        if input_rows.insert(code.clone(), row).is_some()
            || folded.get(&key).is_some_and(|existing| existing != &code)
        {
            return Err(format!(
                "SAM WBS!B{row} repeats or changes the case of code {code}."
));
        }
        if !original.contains_key(&code) {
            if incoming.parent.is_none() {
                return Err(format!(
                    "SAM WBS!D{row} requires a parent for a new WBS code."
));
            }
            new_codes.push(code.clone());
        } else if original[&code].parent.is_none() && original[&code] != incoming {
            return Err(format!(
                "SAM WBS row {row} represents the project root and cannot be changed."
));
        } else if original[&code].parent.is_some() && incoming.parent.is_none() {
            return Err(format!("SAM WBS!D{row} requires a parent for {code}."));
        }
        folded.insert(key, code.clone());
        intended.insert(code, incoming);
    }
    if intended.len() > xlsx_wbs::MAX_ROWS {
        return Err("The resulting WBS exceeds the workbook row limit.".into());
    }
    let mut children: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut roots = VecDeque::new();
    for code in original_nodes.iter().map(|n| &n.code).chain(&new_codes) {
        match &intended[code].parent {
            Some(parent) if intended.contains_key(parent) => children
.entry(parent.clone())
.or_default()
.push(code.clone()),
            Some(parent) => {
                let row = input_rows.get(code).copied().unwrap_or_default();
                return Err(format!("SAM WBS!D{row} refers to unknown parent {parent}."));
            }
            None => roots.push_back(code.clone()),
        }
    }
    let mut changes = Vec::new();
    let mut visited = 0;
    // Apply parents before children so a valid move cannot create a transient cycle.
    while let Some(code) = roots.pop_front() {
        visited += 1;
        let node = &intended[&code];
        if let Some(before) = original.get(&code) {
            if before.name != node.name || before.parent != node.parent {
                changes.push(EditWbs {
                    id: code.clone(),
                    name: node.name.clone(),
                    parent: node.parent.clone(),
                });
            }
        } else {
            let parent = node.parent.clone().ok_or("New WBS needs a parent.")?;
            changes.push(AddWbs {
                id: code.clone(),
                name: node.name.clone(),
                parent,
            });
        }
        roots.extend(children.get(&code).into_iter().flatten().cloned());
    }
    if visited != intended.len() {
        let members: Vec<_> = input_rows
.iter()
.filter(|(code, _)| {
                let mut at = Some(code.as_str());
                let mut left = intended.len();
                while let Some(next) = at {
                    if left == 0 {
                        return true;
                    }
                    left -= 1;
                    at = intended[next].parent.as_deref();
                }
                false
            })
.map(|(_, row)| row.to_string())
.collect();
        return Err(format!(
            "SAM WBS column D contains a parent cycle affecting workbook rows {}.",
            members.join(", ")
));
    }
    for siblings in children.values() {
        let mut target = vec![None; siblings.len()];
        let mut omitted = Vec::new();
        for code in siblings {
            if let Some(row) = input_rows.get(code) {
                let slot = target
.get_mut(intended[code].position)
.ok_or_else(|| format!("SAM WBS!E{row} is outside its sibling list."))?;
                if slot.replace(code).is_some() {
                    return Err(format!("SAM WBS!E{row} duplicates a sibling position."));
                }
            } else {
                omitted.push(code);
            }
        }
        let mut omitted = omitted.into_iter();
        let target: Vec<_> = target
.into_iter()
.map(|slot| slot.or_else(|| omitted.next()).unwrap())
.collect();
        let mut tail = target.len();
        for code in siblings.iter().rev() {
            if tail > 0 && code == target[tail - 1] {
                tail -= 1;
            }
        }
        for code in target[..tail].iter().rev() {
            changes.push(MoveWbs {
                id: (*code).clone(),
                direction: Move::First,
            });
        }
    }
    Ok((changes, original, input_rows))
}

#[cfg(feature = "local-store")]
pub fn local(
    store: &mut sam_storage::Workspace,
    id: &str,
    request: &Request,
    approved: Option<&str>,
) -> Result<Preview> {
    let current = Session::open(store, id)?;
    if current.dirty() {
        return Err("Save the project before importing WBS.".into());
    }
    let (mut staged, review) = stage(
        ProjectRevision {
            revision: current.revision(),
            state: current.state().clone(),
        },
        request,
)?;
    if let Some(hash) = approved {
        if hash != review.preview_sha256 {
            return Err(
                "The WBS workbook or its result changed since Preview. Nothing was saved.".into(),
);
        }
        staged.save(store)?;
    }
    Ok(review)
}

pub fn approval(request: Request, hash: &str) -> PreviewCommit<Request> {
    PreviewCommit {
        request,
        preview_sha256: hash.into(),
    }
}
