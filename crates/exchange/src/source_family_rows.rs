//! The XER rows of the adoptB families (costs and expenses, cost accounts, risks, issues, thresholds) on an imported
//! project. The families are typed from the file (`sam_commands::adopt`), so the export projects them all while
//! the original projects none. A row the file has stays exactly as the file has it; a row the edit changed is written as the
//! cells that differ (compared with the file's own typing, the baseline), a row the edit added is appended, a row the edit
//! removed goes from the file. Identity is the row's key columns after the ID remap, so the file's own numbering is kept.
use crate::cells::Cells;
use crate::xer_calculated::{get, set};
use std::collections::BTreeMap;

pub(crate) struct Spec {
    pub table: &'static str,
    /// The table's own ID column (new rows get the next number above the file's).
    pub id_column: &'static str,
    /// The columns that identify a row, as the baseline, the document and the file all spell them.
    pub key: &'static [&'static str],
    /// A removed row and an added row of one group (the value of this column) are one edited row whose key changed
    /// (a renamed expense). None: the whole table is one group.
    pub pair_by: Option<&'static str>,
}

/// One line per family table.
pub(crate) const SPECS: &[Spec] = &[
    Spec { table: "ACCOUNT", id_column: "acct_id", key: &["acct_id"], pair_by: None },
    Spec { table: "COSTTYPE", id_column: "cost_type_id", key: &["cost_type_id"], pair_by: None },
    Spec { table: "PROJCOST", id_column: "cost_item_id", key: &["task_id", "cost_name"], pair_by: Some("task_id") },
    Spec { table: "PROJISSU", id_column: "issue_id", key: &["issue_id"], pair_by: None },
    Spec { table: "PROJTHRS", id_column: "thresh_id", key: &["thresh_id"], pair_by: None },
    Spec { table: "PRORISK", id_column: "risk_id", key: &["risk_id"], pair_by: None },
    Spec { table: "PROJRISK", id_column: "risk_id", key: &["risk_id"], pair_by: None },
    Spec { table: "RISKTYPE", id_column: "risk_type_id", key: &["risk_type_id"], pair_by: None },
];

pub(crate) fn spec(table: &str) -> Option<&'static Spec> {
    SPECS.iter().find(|s| s.table == table)
}

/// The tables of the families, for the typed baseline.
pub fn tables() -> impl Iterator<Item = &'static str> {
    SPECS.iter().map(|s| s.table)
}

fn max_number(rows: &[Cells], column: &str) -> u64 {
    rows.iter().filter_map(|r| get(r, column).trim().parse::<u64>().ok()).max().unwrap_or(0)
}

/// Writes the edit of one family table into the file's rows. Returns the new number of each row it added, by the number
/// the document's projection gave it (a row that points at an added row must follow it: a risk's category).
pub(crate) fn merge(spec: &Spec, source: &mut Vec<Cells>, baseline: &[Cells], after: &[Cells]) -> BTreeMap<String, String> {
    let identity = |row: &Cells| -> Vec<String> { spec.key.iter().map(|c| get(row, c).to_owned()).collect() };
    let mut occupied: BTreeMap<Vec<String>, Option<usize>> = BTreeMap::new();
    for (i, row) in source.iter().enumerate() {
        occupied.entry(identity(row)).and_modify(|slot| *slot = None).or_insert(Some(i));
    }
    let before_map: BTreeMap<Vec<String>, &Cells> = baseline.iter().map(|r| (identity(r), r)).collect();
    let after_map: BTreeMap<Vec<String>, &Cells> = after.iter().map(|r| (identity(r), r)).collect();
    // The cells an edit changed: not the row's own numbering or its project.
    let differing = |old: &Cells, new: &Cells| -> Vec<(String, String)> {
        new.iter()
.filter(|(column, value)| column.as_str() != spec.id_column && column.as_str() != "proj_id" && get(old, column) != value.as_str())
.map(|(column, value)| (column.clone(), value.clone()))
.collect()
    };
    let group = |row: &Cells| spec.pair_by.map(|c| get(row, c).to_owned()).unwrap_or_default();
    let mut patches: Vec<(usize, Vec<(String, String)>)> = Vec::new();
    for (key, new) in &after_map {
        if let (Some(old), Some(Some(index))) = (before_map.get(key), occupied.get(key)) {
            let cells = differing(old, new);
            if !cells.is_empty() {
                patches.push((*index, cells));
            }
        }
    }
    let removed: Vec<&Vec<String>> = before_map.keys().filter(|k| !after_map.contains_key(*k)).collect();
    let added: Vec<&Vec<String>> = after_map.keys().filter(|k| !before_map.contains_key(*k)).collect();
    let mut dropped: Vec<usize> = Vec::new();
    let mut paired: Vec<&Vec<String>> = Vec::new();
    for key in &removed {
        let Some(Some(index)) = occupied.get(*key) else { continue };
        let old = before_map[*key];
        let partners: Vec<&&Vec<String>> = added.iter().filter(|a| group(after_map[**a]) == group(old)).collect();
        let same_group_removed = removed.iter().filter(|r| group(before_map[**r]) == group(old)).count();
        if partners.len() == 1 && same_group_removed == 1 {
            let partner: &Vec<String> = partners[0];
            patches.push((*index, differing(old, after_map[partner])));
            paired.push(partner);
        } else {
            dropped.push(*index);
        }
    }
    for (index, cells) in patches {
        for (column, value) in cells {
            set(&mut source[index], &column, &value);
        }
    }
    let mut next = max_number(source, spec.id_column);
    let mut renumbered = BTreeMap::new();
    for key in added {
        if paired.contains(&key) {
            continue;
        }
        let mut row = after_map[key].clone();
        next += 1;
        renumbered.insert(get(&row, spec.id_column).to_owned(), next.to_string());
        set(&mut row, spec.id_column, &next.to_string());
        source.push(row);
    }
    if !dropped.is_empty() {
        let mut position = 0;
        source.retain(|_| {
            position += 1;
            !dropped.contains(&(position - 1))
        });
    }
    renumbered
}
