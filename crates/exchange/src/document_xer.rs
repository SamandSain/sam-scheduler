use crate::{Table, TextEncoding, XerDocument, project_export::Record as Row};
use sam_domain::{activity_details::{self, Record}, workspace::ProjectDocument};
use std::collections::{BTreeMap, BTreeSet};

/// Newer Professional targets start with 23.12. EPPM widened its database in 23.4.
pub(crate) fn target_limit(version: &str) -> usize {
    let mut parts = version.split('.').filter_map(|part| part.parse::<u32>().ok());
    if (parts.next().unwrap_or(0), parts.next().unwrap_or(0)) >= (23, 12) { 4000 } else { 255 }
}

fn cell<'a>(table: &Table, row: &'a [String], column: &str) -> Option<&'a str> {
    table.field(column).ok().map(|i| row[i].as_str())
}

pub(crate) fn read(
    xer: &XerDocument, project: &str, tasks: &BTreeMap<String, String>, wbs: &BTreeMap<String, String>,
) -> Result<Vec<serde_json::Value>, String> {
    let mut records = Vec::new();
    let mut owned = BTreeSet::new();
    if let Ok(documents) = xer.table("DOCUMENT") {
        for row in &documents.rows {
            let field = |name| cell(documents, row, name);
            if field("proj_id") != Some(project) { continue; }
            let id = field("doc_id").filter(|id| !id.is_empty()).ok_or("DOCUMENT lacks doc_id")?;
            owned.insert(id);
            records.push(Record::Document {
                id: id.into(),
                name: field("doc_name").unwrap_or_default().into(),
                description: field("doc_content").unwrap_or_default().into(),
                location: String::new(),
                media_type: String::new(),
                // DD-12 author/reference are SAM values; DOCUMENT.author_name is not projected yet (retained in the XER).
                author: None,
                reference_number: None,
                public_location: field("public_loc").map(str::to_owned),
                private_location: field("private_loc").map(str::to_owned),
                parent_document_id: field("parent_doc_id").filter(|v| !v.is_empty()).map(str::to_owned),
                details: Default::default(),
            });
        }
    }
    if let Ok(assignments) = xer.table("TASKDOC") {
        for row in &assignments.rows {
            let field = |name| cell(assignments, row, name).filter(|v| !v.is_empty());
            let task = field("task_id");
            let wbs_id = field("wbs_id");
            if field("proj_id").is_some_and(|id| id != project)
                || field("proj_id").is_none() && !task.is_some_and(|id| tasks.contains_key(id))
                    && !wbs_id.is_some_and(|id| wbs.contains_key(id)) {
                continue;
            }
            let document_id = field("doc_id").ok_or("TASKDOC lacks doc_id")?;
            if !owned.contains(document_id) {
                // A foreign/unscoped document link stays in the immutable source archive.
                continue;
            }
            let mapped = |value: Option<&str>, ids: &BTreeMap<String, String>, column| {
                value.map(|id| ids.get(id).cloned().ok_or_else(|| format!("TASKDOC {column} references an unknown row"))).transpose()
            };
            let Some(link_id) = field("taskdoc_id") else {
                // Rows without stable identities remain archive-only.
                continue;
            };
            records.push(Record::Link {
                activity_id: mapped(task, tasks, "task_id")?.unwrap_or_default(),
                document_id: document_id.into(),
                wbs_id: mapped(wbs_id, wbs, "wbs_id")?,
                source_id: Some(link_id.into()),
                work_product: match field("wp_flag") {
                    None => None,
                    Some("Y") => Some(true),
                    Some("N") => Some(false),
                    Some(_) => return Err("Unrecognized TASKDOC work product flag".into()),
                },
            });
        }
    }
    records.into_iter().map(|record| serde_json::to_value(record).map_err(|err| err.to_string())).collect()
}

pub fn require_shareable(doc: &ProjectDocument) -> Result<(), String> {
    let refused = || "Shared project storage requires a document-location access policy. Remove private paths from the publish input or keep the project in the local workspace.".to_owned();
    if doc.activity_details.iter().any(|r| r.get("private_location").and_then(|p| p.as_str()).is_some_and(|p| !p.is_empty())) {
        return Err(refused());
    }
    for source in [&doc.original_source_xer, &doc.source_xer].into_iter().flatten() {
        if !source.bytes.windows(b"private_loc".len()).any(|w| w == b"private_loc") {
            continue;
        }
        let xer = crate::retained_packet(source)?;
        if let Ok(documents) = xer.table("DOCUMENT")
            && let Ok(column) = documents.field("private_loc")
            && documents.rows.iter().any(|row| !row[column].is_empty())
        {
            return Err(refused());
        }
    }
    Ok(())
}

pub(crate) fn require_target(paths: &[&str], version: &str, encoding: TextEncoding) -> Result<(), String> {
    for path in paths {
        activity_details::validate_location(path, target_limit(version))?;
        if path.contains(['\t', '\r', '\n']) {
            return Err("XER document location contains a record delimiter".into());
        }
        if matches!(encoding, TextEncoding::Windows1252) && encoding_rs::WINDOWS_1252.encode(path).2 {
            return Err("XER document location is not representable in Windows-1252".into());
        }
    }
    Ok(())
}

pub(crate) fn allocate(preferred: Option<&str>, occupied: &mut BTreeSet<String>) -> Result<String, String> {
    if let Some(id) = preferred
        && id.parse::<u32>().is_ok_and(|n| n > 0 && n.to_string() == id)
        && occupied.insert(id.into())
    {
        return Ok(id.into());
    }
    let next = occupied.iter().filter_map(|id| id.parse::<u32>().ok()).max().unwrap_or(0)
.checked_add(1).ok_or("No XER document identities remain")?.to_string();
    occupied.insert(next.clone());
    Ok(next)
}

pub(crate) struct WriteContext<'a> {
    pub project: &'a str,
    pub version: &'a str,
    pub encoding: TextEncoding,
    pub tasks: &'a BTreeMap<String, String>,
    pub wbs: &'a BTreeMap<String, String>,
}

impl WriteContext<'_> {
    pub fn document(&self, doc: &Record, ids: &BTreeMap<String, String>) -> Result<Row, String> {
        let Record::Document { id, name, description, location, public_location, private_location, parent_document_id, .. } = doc else {
            return Err("Expected document metadata".into());
        };
        let public = public_location.as_deref().unwrap_or(location);
        let private = private_location.as_deref().unwrap_or_default();
        require_target(&[public, private], self.version, self.encoding).map_err(|err| format!("DOCUMENT {id}: {err}"))?;
        if [name, description].iter().any(|s| s.contains(['\t', '\r', '\n', '\0'])) {
            return Err(format!("DOCUMENT {id} contains an XER record delimiter"));
        }
        Ok(vec![
            ("doc_id", ids[id].clone()), ("proj_id", self.project.into()),
            ("doc_name", name.clone()), ("doc_content", description.clone()),
            ("parent_doc_id", parent_document_id.as_ref().map(|id| ids[id].clone()).unwrap_or_default()),
            ("private_loc", private.into()), ("public_loc", public.into()),
        ])
    }

    pub fn assignment(&self, link: &Record, ids: &BTreeMap<String, String>, xer_id: String) -> Result<Row, String> {
        let Record::Link { activity_id, document_id, wbs_id, work_product, .. } = link else {
            return Err("Expected document assignment".into());
        };
        let task = if activity_id.is_empty() { String::new() } else {
            self.tasks.get(activity_id).cloned().ok_or("Unknown document activity")?
        };
        let wbs = wbs_id.as_ref().map(|w| self.wbs.get(w).cloned().ok_or("Unknown document WBS")).transpose()?.unwrap_or_default();
        Ok(vec![
            ("taskdoc_id", xer_id), ("proj_id", self.project.into()), ("doc_id", ids[document_id].clone()),
            ("task_id", task), ("wbs_id", wbs),
            ("wp_flag", work_product.map(|v| if v { "Y" } else { "N" }).unwrap_or_default().into()),
        ])
    }
}

pub(crate) fn overlay(
    overlay: &mut crate::xer_overlay::Overlay<'_>,
    context: &WriteContext<'_>,
    before: &ProjectDocument,
    after: &ProjectDocument,
) -> Result<(), String> {
    let is_document = |r: &serde_json::Value| matches!(r["kind"].as_str(),
        Some("sam_work_product_v1" | "sam_work_product_link_v1"));
    let details = |doc: &ProjectDocument| doc.activity_details.iter().filter(|r| is_document(r))
.cloned().map(serde_json::from_value::<Record>).collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string());
    activity_details::validate(after)?;
    let before = details(before)?;
    let after = details(after)?;
    if before.is_empty() && after.is_empty() { return Ok(()); }
    let numeric = |r: &Record| match r {
        Record::Document { id, .. } => Some(id.clone()),
        Record::Link { source_id, .. } => source_id.clone(),
        _ => None,
    };
    let mut docs = overlay.rows("DOCUMENT");
    let mut links = overlay.rows("TASKDOC");
    use crate::xer_calculated::{Cells, get};
    let existing_ids = |rows: &[Cells], column| rows.iter().map(|row| get(row, column).to_owned()).collect::<BTreeSet<_>>();
    let mut occupied_documents = existing_ids(&docs, "doc_id");
    let mut occupied_links = existing_ids(&links, "taskdoc_id");
    let old_documents: BTreeSet<_> = before.iter().filter(|r| matches!(r, Record::Document { .. })).filter_map(numeric).collect();
    let old_links: BTreeSet<_> = before.iter().filter(|r| matches!(r, Record::Link { .. })).filter_map(numeric).collect();
    let mut ids = BTreeMap::new();
    for r in &after {
        if let Record::Document { id, .. } = r {
            let numeric = if old_documents.contains(id) { id.clone() } else { allocate(Some(id), &mut occupied_documents)? };
            ids.insert(id.clone(), numeric);
        }
    }
    let replace = |source: &mut Vec<Cells>, known: &BTreeSet<String>, key, output: Vec<Row>| {
        let mut planned = BTreeMap::new();
        for cells in crate::xer_overlay::records(output) {
            let id = get(&cells, key).to_owned();
            if planned.insert(id, cells).is_some() {
                return Err(format!("Duplicate XER document association {key}"));
            }
        }
        source.retain_mut(|row| {
            let id = get(row, key).to_owned();
            let owner = get(row, "proj_id");
            if !known.contains(&id) || (owner != context.project && !(key == "taskdoc_id" && owner.is_empty())) {
                return true;
            }
            let Some(cells) = planned.remove(&id) else { return false };
            for (column, value) in cells {
                if get(row, &column) != value {
                    row.insert(column, value);
                }
            }
            true
        });
        source.extend(planned.into_values());
        Ok(())
    };
    let output_docs = after.iter().filter(|r| matches!(r, Record::Document { .. }))
.map(|r| context.document(r, &ids)).collect::<Result<Vec<_>, _>>()?;
    let output_links = after.iter().filter(|r| matches!(r, Record::Link { .. }))
.map(|r| {
            let id = match numeric(r) {
                Some(id) if old_links.contains(&id) => id,
                _ => allocate(None, &mut occupied_links)?,
            };
            context.assignment(r, &ids, id)
        }).collect::<Result<Vec<_>, _>>()?;
    replace(&mut docs, &old_documents, "doc_id", output_docs)?;
    replace(&mut links, &old_links, "taskdoc_id", output_links)?;
    let remaining = existing_ids(&docs, "doc_id");
    if links.iter().any(|r| old_documents.contains(get(r, "doc_id")) && !remaining.contains(get(r, "doc_id"))) {
        return Err("A retained document assignment still references a removed document".into());
    }
    overlay.replace("DOCUMENT", docs);
    overlay.replace("TASKDOC", links);
    Ok(())
}
