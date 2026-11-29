//! Copy supported activity records while allocating new record identities.
use crate::{TextEncoding, XerDocument};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Default)]
pub struct Options {
    pub relationships: bool,
    pub only_between: bool,
    pub resources: bool,
    pub assignment_codes: bool,
    pub activity_codes: bool,
    pub notes: bool,
    pub steps: bool,
    pub expenses: bool,
    pub attributes: bool,
    pub documents: bool,
    pub risks: bool,
}

#[derive(Clone, Debug)]
pub struct NewWbs {
    pub code: String,
    pub name: String,
}

/// Add a chain of locally created WBS bands below an existing source band.
pub fn add_wbs_chain(
    bytes: &[u8],
    encoding: TextEncoding,
    parent: &str,
    chain: &[NewWbs],
) -> Result<(Vec<u8>, Vec<String>), String> {
    let (mut xer, _) = XerDocument::parse_as_compat_loads(bytes.to_vec(), encoding)?;
    let project = xer.table("PROJECT")?;
    if project.rows.len() != 1 {
        return Err("Expected one source project".into());
    }
    let project_id = project.rows[0][project.field("proj_id")?].clone();
    let table = xer
.tables
.iter_mut()
.find(|t| t.name == "PROJWBS")
.ok_or("Missing PROJWBS")?;
    // supplies these columns when absent in third-party XERs such as N11.
    for field in ["wbs_short_name", "wbs_name", "parent_wbs_id"] {
        if !table.fields.iter().any(|f| f == field) {
            table.fields.push(field.into());
            for row in &mut table.rows {
                row.push(String::new());
            }
        }
    }
    let id = table.field("wbs_id")?;
    let parent_field = table.field("parent_wbs_id")?;
    let code_field = table.field("wbs_short_name")?;
    let name_field = table.field("wbs_name")?;
    let project_field = table.field("proj_id")?;
    if !table.rows.iter().any(|row| row[id] == parent) {
        return Err("Source WBS parent is missing".into());
    }
    let mut used: BTreeSet<_> = table
.rows
.iter()
.map(|row| row[code_field].to_ascii_uppercase())
.collect();
    let mut next = next_id(table, id)?;
    let mut parent = parent.to_owned();
    let mut added = Vec::new();
    let hash = sam_domain::sha256(bytes);
    for node in chain {
        if node.code.is_empty()
            || node.code.len() > 20
            || node.code.chars().any(char::is_control)
            || node.name.is_empty()
            || node.name.chars().count() > crate::MAX_WBS_NAME
            || node.name.chars().any(char::is_control)
            || !used.insert(node.code.to_ascii_uppercase())
        {
            return Err(
                "The new WBS code or name cannot be represented uniquely in source schedule".into(),
);
        }
        let mut row = vec![String::new(); table.fields.len()];
        row[id] = allocate(&mut next)?;
        row[parent_field] = parent;
        row[project_field] = project_id.clone();
        row[code_field] = node.code.clone();
        row[name_field] = node.name.clone();
        for (field, value) in [
            ("est_wt", "1"),
            ("proj_node_flag", "N"),
            ("sum_data_flag", "N"),
            ("status_code", "WS_Open"),
        ] {
            if let Some(index) = table.fields.iter().position(|f| f == field) {
                row[index] = value.into();
            }
        }
        if let Some(index) = table.fields.iter().position(|f| f == "seq_num") {
            let largest = table
.rows
.iter()
.filter_map(|r| r[index].parse::<u64>().ok())
.max()
.unwrap_or(0);
            row[index] = largest
.checked_add(1)
.ok_or("WBS sequence is out of range")?
.to_string();
        }
        if let Some(index) = table.fields.iter().position(|f| f == "guid") {
            if let Some(value) = table.rows.iter().map(|r| &r[index]).find(|v| !v.is_empty()) {
                row[index] = value.clone();
                renew_guid(&hash, &table.name, &table.fields, &mut row);
            }
        }
        parent = row[id].clone();
        added.push(parent.clone());
        table.rows.push(row);
    }
    Ok((encode(&xer, encoding)?, added))
}

/// Normalize only the XER record framing for source writers that require strict framing.
/// Callers retain the original bytes separately.
pub fn canonicalize(bytes: &[u8], encoding: TextEncoding) -> Result<Vec<u8>, String> {
    let (xer, _) = XerDocument::parse_as_compat_loads(bytes.to_vec(), encoding)?;
    encode(&xer, encoding)
}

/// `selected` maps source TASK numeric IDs to (new activity code, destination WBS ID).
pub fn copy_records(
    bytes: &[u8],
    encoding: TextEncoding,
    selected: &BTreeMap<String, (String, String)>,
    options: &Options,
    cut: bool,
) -> Result<Vec<u8>, String> {
    if selected.is_empty() {
        return Err("No activities selected".into());
    }
    let (mut xer, _) = XerDocument::parse_as_compat_loads(bytes.to_vec(), encoding)?;
    let task = xer
.tables
.iter()
.find(|t| t.name == "TASK")
.ok_or("Missing TASK")?;
    let task_id = task.field("task_id")?;
    let task_code = task.field("task_code")?;
    let mut next = next_id(task, task_id)?;
    let mut ids = BTreeMap::new();
    let available_tasks: BTreeSet<_> = task.rows.iter().map(|row| row[task_id].as_str()).collect();
    for old in selected.keys() {
        if !available_tasks.contains(old.as_str()) {
            return Err(format!("Missing source TASK {old}"));
        }
        ids.insert(old.clone(), allocate(&mut next)?);
    }
    let codes: BTreeSet<_> = selected
.values()
.map(|(code, _)| code.to_ascii_uppercase())
.collect();
    if codes.len() != selected.len() || codes.contains("") {
        return Err("Duplicate or empty Activity ID".into());
    }
    if task.rows.iter().any(|row| {
        (!cut || !selected.contains_key(&row[task_id]))
            && codes.contains(&row[task_code].to_ascii_uppercase())
    }) {
        return Err("Duplicate Activity ID".into());
    }
    let wbs = xer
.tables
.iter()
.find(|t| t.name == "PROJWBS")
.ok_or("Missing PROJWBS")?;
    let wbs_id = wbs.field("wbs_id")?;
    let available_wbs: BTreeSet<_> = wbs.rows.iter().map(|row| row[wbs_id].as_str()).collect();
    if selected
.values()
.any(|(_, destination)| !available_wbs.contains(destination.as_str()))
    {
        return Err("Destination WBS is missing".into());
    }
    let source_hash = sam_domain::sha256(bytes);
    let mut resource_ids = BTreeMap::new();
    if let Some(resources) = xer.tables.iter().find(|t| t.name == "TASKRSRC") {
        if !resources.rows.is_empty() {
            let owner = resources.field("task_id")?;
            if resources
.rows
.iter()
.any(|row| ids.contains_key(&row[owner]))
            {
                let key = resources.field("taskrsrc_id")?;
                let mut next = next_id(resources, key)?;
                for row in &resources.rows {
                    if ids.contains_key(&row[owner]) {
                        resource_ids.insert(row[key].clone(), allocate(&mut next)?);
                    }
                }
            }
        }
    }
    let mut task_udf_types = BTreeSet::new();
    let mut known_udf_types = BTreeSet::new();
    if let Some(types) = xer.tables.iter().find(|t| t.name == "UDFTYPE") {
        if !types.rows.is_empty() {
            let id = types.field("udf_type_id")?;
            let owner = types.field("table_name")?;
            for row in &types.rows {
                known_udf_types.insert(row[id].clone());
                if row[owner].eq_ignore_ascii_case("TASK") {
                    task_udf_types.insert(row[id].clone());
                }
            }
        }
    }
    for table in &mut xer.tables {
        if table.name == "TASK" {
            let id = table.field("task_id")?;
            let code = table.field("task_code")?;
            let wbs = table.field("wbs_id")?;
            let mut copies = Vec::new();
            for row in &table.rows {
                if let Some((new_code, destination)) = selected.get(&row[id]) {
                    let mut copy = row.clone();
                    copy[id] = ids[&row[id]].clone();
                    copy[code] = new_code.clone();
                    copy[wbs] = destination.clone();
                    renew_guid(&source_hash, &table.name, &table.fields, &mut copy);
                    copies.push(copy);
                }
            }
            if cut {
                table.rows.retain(|row| !ids.contains_key(&row[id]));
            }
            table.rows.extend(copies);
        } else if table.name == "TASKPRED" {
            if table.rows.is_empty() {
                continue;
            }
            let id = table.field("task_pred_id")?;
            let successor = table.field("task_id")?;
            let predecessor = table.field("pred_task_id")?;
            let mut next = next_id(table, id)?;
            let mut copies = Vec::new();
            if options.relationships {
                for row in &table.rows {
                    let a = ids.get(&row[predecessor]);
                    let b = ids.get(&row[successor]);
                    if (a.is_some() && b.is_some())
                        || (!options.only_between && (a.is_some() || b.is_some()))
                    {
                        let mut copy = row.clone();
                        copy[id] = allocate(&mut next)?;
                        if let Some(v) = a {
                            copy[predecessor] = v.clone();
                        }
                        if let Some(v) = b {
                            copy[successor] = v.clone();
                        }
                        renew_guid(&source_hash, &table.name, &table.fields, &mut copy);
                        copies.push(copy);
                    }
                }
            }
            if cut {
                table.rows.retain(|row| {
                    !ids.contains_key(&row[predecessor]) && !ids.contains_key(&row[successor])
                });
            }
            table.rows.extend(copies);
        } else if table.name == "UDFVALUE" {
            if table.rows.is_empty() {
                continue;
            }
            let owner = table.field("fk_id")?;
            let kind = table.field("udf_type_id")?;
            if table
.rows
.iter()
.any(|row| ids.contains_key(&row[owner]) && !known_udf_types.contains(&row[kind]))
            {
                return Err("Cannot identify the owner of a retained user-defined value".into());
            }
            let mut copies = Vec::new();
            for row in &table.rows {
                if task_udf_types.contains(&row[kind]) {
                    if let Some(new) = ids.get(&row[owner]) {
                        let mut copy = row.clone();
                        copy[owner] = new.clone();
                        renew_guid(&source_hash, &table.name, &table.fields, &mut copy);
                        copies.push(copy);
                    }
                }
            }
            if cut {
                table.rows.retain(|row| {
                    !task_udf_types.contains(&row[kind]) || !ids.contains_key(&row[owner])
                });
            }
            table.rows.extend(copies);
        } else if matches!(
            table.name.as_str(),
            "ASGNMNTACAT" | "TRSRCFIN" | "TASKRSRCFIN"
) {
            if table.rows.is_empty() {
                continue;
            }
            let owner = table.field("taskrsrc_id")?;
            let enabled = options.resources
                && if table.name == "ASGNMNTACAT" {
                    options.assignment_codes
                } else {
                    options.attributes
                };
            let key = [
                "asgnmntacat_id",
                "asgnmnt_acat_id",
                "trsrcfin_id",
                "taskrsrcfin_id",
            ]
.iter()
.find_map(|name| table.fields.iter().position(|f| f == name));
            let mut next = if enabled {
                key.map(|key| next_id(table, key)).transpose()?.unwrap_or(0)
            } else {
                0
            };
            let mut copies = Vec::new();
            if enabled {
                for row in &table.rows {
                    if let Some(new) = resource_ids.get(&row[owner]) {
                        let mut copy = row.clone();
                        copy[owner] = new.clone();
                        if let Some(key) = key {
                            copy[key] = allocate(&mut next)?;
                        }
                        renew_guid(&source_hash, &table.name, &table.fields, &mut copy);
                        copies.push(copy);
                    }
                }
            }
            if cut {
                table
.rows
.retain(|row| !resource_ids.contains_key(&row[owner]));
            }
            table.rows.extend(copies);
        } else {
            let (key, enabled) = match table.name.as_str() {
                "TASKRSRC" => (Some("taskrsrc_id"), options.resources),
                "TASKACTV" => (
                    table
.fields
.iter()
.any(|f| f == "taskactv_id")
.then_some("taskactv_id"),
                    options.activity_codes,
),
                "TASKMEMO" => (
                    table
.fields
.iter()
.any(|f| f == "taskmemo_id")
.then_some("taskmemo_id"),
                    options.notes,
),
                "TASKPROC" => (Some("proc_id"), options.steps),
                "PROJCOST" => (Some("cost_item_id"), options.expenses),
                "TASKDOC" => (
                    table
.fields
.iter()
.any(|f| f == "taskdoc_id")
.then_some("taskdoc_id"),
                    options.documents,
),
                "TASKRISK" => (
                    table
.fields
.iter()
.any(|f| f == "taskrisk_id")
.then_some("taskrisk_id"),
                    options.risks,
),
                "TASKFIN" => (
                    table
.fields
.iter()
.any(|f| f == "taskfin_id")
.then_some("taskfin_id"),
                    options.attributes,
),
                _ => {
                    if cut {
                        if let Some(owner) = table.fields.iter().position(|f| f == "task_id") {
                            if table.rows.iter().any(|row| ids.contains_key(&row[owner])) {
                                return Err(format!(
                                    "Cut cannot safely remove retained {} activity records",
                                    table.name
));
                            }
                        }
                    }
                    continue;
                }
            };
            if table.rows.is_empty() {
                continue;
            }
            let owner = table.field("task_id")?;
            if !table.rows.iter().any(|row| ids.contains_key(&row[owner])) {
                continue;
            }
            let key = if enabled {
                key.map(|name| table.field(name)).transpose()?
            } else {
                None
            };
            let mut next = key.map(|key| next_id(table, key)).transpose()?.unwrap_or(0);
            let mut copies = Vec::new();
            if enabled {
                for row in &table.rows {
                    if let Some(new) = ids.get(&row[owner]) {
                        let mut copy = row.clone();
                        if let Some(key) = key {
                            copy[key] = if table.name == "TASKRSRC" {
                                resource_ids[&row[key]].clone()
                            } else {
                                allocate(&mut next)?
                            };
                        }
                        if table.name == "TASKRSRC" {
                            if let Some(parent) =
                                table.fields.iter().position(|f| f == "taskrsrc_sum_id")
                            {
                                if let Some(replacement) = resource_ids.get(&copy[parent]) {
                                    copy[parent] = replacement.clone();
                                }
                            }
                        }
                        copy[owner] = new.clone();
                        renew_guid(&source_hash, &table.name, &table.fields, &mut copy);
                        copies.push(copy);
                    }
                }
            }
            if cut && table.name == "TASKRSRC" {
                if let Some(parent) = table.fields.iter().position(|f| f == "taskrsrc_sum_id") {
                    for row in &mut table.rows {
                        if !ids.contains_key(&row[owner]) {
                            if let Some(replacement) = resource_ids.get(&row[parent]) {
                                if options.resources {
                                    row[parent] = replacement.clone();
                                } else {
                                    row[parent].clear();
                                }
                            }
                        }
                    }
                }
            }
            if cut {
                table.rows.retain(|row| !ids.contains_key(&row[owner]));
            }
            table.rows.extend(copies);
        }
    }
    encode(&xer, encoding)
}

fn encode(xer: &XerDocument, encoding: TextEncoding) -> Result<Vec<u8>, String> {
    XerDocument::encode_tables(
        &xer.header,
        xer.tables.iter().map(|table| (table, table.rows.iter().collect())),
        encoding,
)
}

fn next_id(table: &crate::Table, field: usize) -> Result<u64, String> {
    let mut largest = 0u64;
    for row in &table.rows {
        let id: u64 = row[field].parse().map_err(|_| {
            format!(
                "{}.{} has an invalid numeric ID",
                table.name, table.fields[field]
)
        })?;
        largest = largest.max(id);
    }
    largest
.checked_add(1)
.ok_or_else(|| format!("No {} IDs remain", table.name))
}

fn allocate(next: &mut u64) -> Result<String, String> {
    let value = *next;
    *next = next.checked_add(1).ok_or("No record IDs remain")?;
    Ok(value.to_string())
}

fn renew_guid(source_hash: &str, table: &str, fields: &[String], row: &mut [String]) {
    if let Some(index) = fields.iter().position(|field| field == "guid") {
        if !row[index].is_empty() {
            let hash =
                sam_domain::sha256(format!("{source_hash}:{table}:{}", row.join("\t")).as_bytes());
            let before = &row[index];
            let mut guid = format!(
                "{}{}4{}a{}{}",
                &hash[0..8],
                &hash[8..12],
                &hash[13..16],
                &hash[17..20],
                &hash[20..32]
);
            if before.chars().any(|c| c.is_ascii_uppercase())
                && !before.chars().any(|c| c.is_ascii_lowercase())
            {
                guid.make_ascii_uppercase();
            }
            if before.contains('-') && before.trim_matches(['{', '}']).len() == 36 {
                guid = format!(
                    "{}-{}-{}-{}-{}",
                    &guid[..8],
                    &guid[8..12],
                    &guid[12..16],
                    &guid[16..20],
                    &guid[20..32]
);
            }
            if before.starts_with('{') && before.ends_with('}') {
                guid = format!("{{{guid}}}");
            }
            row[index] = guid;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Vec<u8> {
        concat!("ERMHDR\t22.12\r\n",
            "%T\tPROJWBS\r\n%F\twbs_id\r\n%R\t5\r\n%R\t6\r\n",
            "%T\tTASK\r\n%F\ttask_id\ttask_code\twbs_id\tguid\r\n%R\t1\tA\t5\told-guid\r\n%R\t2\tB\t5\t\r\n%R\t3\tC\t5\t\r\n",
            "%T\tTASKPRED\r\n%F\ttask_pred_id\ttask_id\tpred_task_id\r\n%R\t10\t2\t1\r\n%R\t11\t3\t2\r\n",
            "%T\tTASKRSRC\r\n%F\ttaskrsrc_id\ttask_id\trsrc_id\tguid\r\n%R\t20\t1\t7\told-resource-guid\r\n",
            "%T\tASGNMNTACAT\r\n%F\ttaskrsrc_id\tacat_id\r\n%R\t20\t9\r\n",
            "%T\tTRSRCFIN\r\n%F\ttaskrsrc_id\tfin_dates_id\tactual_qty\r\n%R\t20\t11\t4\r\n",
            // r19: The standard behaviour loads no activity-code assignment whose code the file does not define, so the file defines code 8.
            "%T\tACTVCODE\r\n%F\tactv_code_id\r\n%R\t8\r\n",
            "%T\tTASKACTV\r\n%F\ttask_id\tactv_code_id\r\n%R\t1\t8\r\n",
            "%T\tTASKMEMO\r\n%F\ttask_id\tmemo_type_id\tmemo\r\n%R\t1\t9\tNote\r\n",
            "%T\tTASKPROC\r\n%F\tproc_id\ttask_id\tname\r\n%R\t23\t1\tStep\r\n",
            "%T\tPROJCOST\r\n%F\tcost_item_id\ttask_id\tname\r\n%R\t24\t1\tCost\r\n",
            "%T\tTASKDOC\r\n%F\ttask_id\tdoc_id\r\n%R\t1\t55\r\n",
            "%T\tTASKRISK\r\n%F\ttask_id\trisk_id\r\n%R\t1\t66\r\n",
            "%T\tTASKFIN\r\n%F\ttask_id\tfin_dates_id\tactual_cost\r\n%R\t1\t11\t20\r\n",
            "%T\tUDFTYPE\r\n%F\tudf_type_id\ttable_name\r\n%R\t77\tTASK\r\n%R\t78\tPROJWBS\r\n",
            "%T\tUDFVALUE\r\n%F\tudf_type_id\tfk_id\tudf_text\r\n%R\t77\t1\tTask value\r\n%R\t78\t1\tWBS value\r\n%E\r\n").as_bytes().to_vec()
    }
    #[test]
    fn records_get_new_ids_and_relationships_follow_scope() {
        let selected = BTreeMap::from([
            ("1".into(), ("X".into(), "6".into())),
            ("2".into(), ("Y".into(), "6".into())),
        ]);
        let opts = Options {
            relationships: true,
            only_between: true,
            resources: true,
            assignment_codes: true,
            activity_codes: true,
            notes: true,
            steps: true,
            expenses: true,
            documents: true,
            risks: true,
            attributes: true,
..Default::default()
        };
        let raw = copy_records(&fixture(), TextEncoding::Utf8, &selected, &opts, false).unwrap();
        let x = XerDocument::parse(raw, TextEncoding::Utf8).unwrap();
        let tasks = x.table("TASK").unwrap();
        assert_eq!(tasks.rows.len(), 5);
        assert_eq!(&tasks.rows[3][..3], &["4", "X", "6"]);
        assert_ne!(tasks.rows[3][3], "old-guid");
        let links = x.table("TASKPRED").unwrap();
        assert_eq!(links.rows.len(), 3);
        assert_eq!(links.rows[2], ["12", "5", "4"]);
        for (name, id) in [("TASKRSRC", "21"), ("TASKPROC", "24"), ("PROJCOST", "25")] {
            let table = x.table(name).unwrap();
            assert_eq!(table.rows.len(), 2, "{name}");
            assert_eq!(table.rows[1][0], id);
            assert_eq!(table.rows[1][1], "4");
        }
        assert_ne!(x.table("TASKRSRC").unwrap().rows[1][3], "old-resource-guid");
        assert_eq!(x.table("TASKRSRC").unwrap().rows[1][3].len(), 32);
        assert_eq!(x.table("TASKACTV").unwrap().rows[1], ["4", "8"]);
        assert_eq!(x.table("TASKMEMO").unwrap().rows[1], ["4", "9", "Note"]);
        assert_eq!(x.table("ASGNMNTACAT").unwrap().rows[1], ["21", "9"]);
        assert_eq!(x.table("TRSRCFIN").unwrap().rows[1], ["21", "11", "4"]);
        assert_eq!(x.table("TASKDOC").unwrap().rows[1], ["4", "55"]);
        assert_eq!(x.table("TASKRISK").unwrap().rows[1], ["4", "66"]);
        assert_eq!(x.table("TASKFIN").unwrap().rows[1], ["4", "11", "20"]);
        assert_eq!(x.table("UDFVALUE").unwrap().rows.len(), 3);
        assert_eq!(
            x.table("UDFVALUE").unwrap().rows[2],
            ["77", "4", "Task value"]
);
        let bare = copy_records(&fixture(), TextEncoding::Utf8, &selected, &Options::default(), false).unwrap();
        let bare = XerDocument::parse(bare, TextEncoding::Utf8).unwrap();
        for name in ["TASKRSRC", "ASGNMNTACAT", "TRSRCFIN", "TASKACTV", "TASKMEMO", "TASKPROC", "PROJCOST", "TASKDOC", "TASKRISK", "TASKFIN"] {
            assert_eq!(bare.table(name).unwrap().rows.len(), 1, "{name}");
        }
        let mut external = opts.clone();
        external.only_between = false;
        let raw = copy_records(&fixture(), TextEncoding::Utf8, &selected, &external, true).unwrap();
        let x = XerDocument::parse(raw, TextEncoding::Utf8).unwrap();
        assert_eq!(x.table("TASK").unwrap().rows.len(), 3);
        assert_eq!(x.table("TASKPRED").unwrap().rows.len(), 2);
        assert!(
            x.table("TASKPRED")
.unwrap()
.rows
.iter()
.any(|r| r[1] == "3" && r[2] == "5")
);
        assert_eq!(x.table("TASKRSRC").unwrap().rows.len(), 1);
        assert!(
            copy_records(
                &fixture(),
                TextEncoding::Utf8,
                &BTreeMap::from([("1".into(), ("C".into(), "6".into()))]),
                &opts,
                false
)
.is_err()
);
    }

    #[test]
    fn assignment_summary_references_follow_copied_or_retained_assignments() {
        let source = concat!("ERMHDR\t22.12\r\n",
            "%T\tPROJWBS\r\n%F\twbs_id\r\n%R\t5\r\n",
            "%T\tTASK\r\n%F\ttask_id\ttask_code\twbs_id\r\n%R\t1\tA\t5\r\n%R\t2\tB\t5\r\n",
            "%T\tTASKRSRC\r\n%F\ttaskrsrc_id\ttask_id\ttaskrsrc_sum_id\r\n%R\t20\t1\t30\r\n%R\t30\t2\t\r\n%E\r\n").as_bytes();
        let one = BTreeMap::from([("1".into(), ("X".into(), "5".into()))]);
        let options = Options {
            resources: true,
..Default::default()
        };
        let raw = copy_records(source, TextEncoding::Utf8, &one, &options, false).unwrap();
        let xer = XerDocument::parse(raw, TextEncoding::Utf8).unwrap();
        assert_eq!(xer.table("TASKRSRC").unwrap().rows[2], ["31", "3", "30"]);
        let both = BTreeMap::from([
            ("1".into(), ("X".into(), "5".into())),
            ("2".into(), ("Y".into(), "5".into())),
        ]);
        let raw = copy_records(source, TextEncoding::Utf8, &both, &options, false).unwrap();
        let xer = XerDocument::parse(raw, TextEncoding::Utf8).unwrap();
        assert_eq!(xer.table("TASKRSRC").unwrap().rows[2], ["31", "3", "32"]);
    }

    #[test]
    fn cut_updates_surviving_assignment_summary_references() {
        let source = concat!("ERMHDR\t22.12\r\n",
            "%T\tPROJWBS\r\n%F\twbs_id\r\n%R\t5\r\n",
            "%T\tTASK\r\n%F\ttask_id\ttask_code\twbs_id\r\n%R\t1\tA\t5\r\n%R\t2\tB\t5\r\n",
            "%T\tTASKRSRC\r\n%F\ttaskrsrc_id\ttask_id\ttaskrsrc_sum_id\r\n%R\t20\t1\t\r\n%R\t30\t2\t20\r\n%E\r\n").as_bytes();
        let selected = BTreeMap::from([("1".into(), ("X".into(), "5".into()))]);
        let without_resources = copy_records(
            source,
            TextEncoding::Utf8,
            &selected,
            &Options::default(),
            true,
)
.unwrap();
        let xer = XerDocument::parse(without_resources, TextEncoding::Utf8).unwrap();
        assert_eq!(xer.table("TASKRSRC").unwrap().rows[0], ["30", "2", ""]);
        let options = Options {
            resources: true,
..Default::default()
        };
        let raw = copy_records(source, TextEncoding::Utf8, &selected, &options, true).unwrap();
        let xer = XerDocument::parse(raw, TextEncoding::Utf8).unwrap();
        assert_eq!(xer.table("TASKRSRC").unwrap().rows[0], ["30", "2", "31"]);
        assert_eq!(xer.table("TASKRSRC").unwrap().rows[1], ["31", "3", ""]);
    }
}
