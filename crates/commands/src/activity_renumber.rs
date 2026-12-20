//! Activity ID proposals are independent of mutations; duplicates remain editable.
use crate::{Result, project_identity};
use std::collections::BTreeSet;

/// Older saved imports predate the projected fields; read their retained XER.
pub fn activity_numbering_defaults(
    doc: &sam_domain::workspace::ProjectDocument,
) -> Result<sam_domain::workspace::ActivityNumbering> {
    if let Some(numbering) = &doc.activity_numbering {
        return Ok(numbering.clone());
    }
    if let Some(source) = &doc.source_xer {
        if sam_domain::sha256(&source.bytes) != source.sha256 {
            return Err("Attached source schedule checksum mismatch".into());
        }
        let (xer, _) = sam_exchange::XerDocument::parse_as_compat_loads(
            source.bytes.clone(),
            sam_exchange::TextEncoding::parse(&source.encoding)?,
)?;
        let table = xer.table("PROJECT")?;
        if table.rows.len() != 1 {
            return Err("Expected one source PROJECT record".into());
        }
        let row = &table.rows[0];
        let read = |field: &str, default: &str| {
            table
.field(field)
.ok()
.map(|i| row[i].clone())
.unwrap_or_else(|| default.to_owned())
        };
        return Ok(sam_domain::workspace::ActivityNumbering {
            prefix: read("task_code_prefix", "A"),
            base: read("task_code_base", "1000"),
            step: read("task_code_step", "10"),
        });
    }
    Ok(sam_domain::workspace::ActivityNumbering {
        prefix: "A".into(),
        base: "1000".into(),
        step: "10".into(),
    })
}

/// First unused ID in the project's configured sequence.
pub fn next_activity_id(doc: &sam_domain::workspace::ProjectDocument) -> Result<String> {
    let numbering = activity_numbering_defaults(doc)?;
    next_free_activity_id(&numbering, doc.activity_names.keys().map(String::as_str))
}

/// First ID of the sequence prefix + suffix, suffix + increment,... (the standard Project Details > Defaults, Activity ID prefix,
/// suffix and increment) that none of `used` holds, letter case ignored. Shared by a new activity in SAM and a new activity
/// written into a database.
pub fn next_free_activity_id<'a>(numbering: &sam_domain::workspace::ActivityNumbering, used: impl IntoIterator<Item = &'a str>) -> Result<String> {
    let (suffix, mut value, step) = numbering.validated_parts()?;
    let used: BTreeSet<_> = used.into_iter().map(str::to_ascii_uppercase).collect();
    for _ in 0..=used.len() {
        let id = format!("{}{value:0width$}", numbering.prefix, width = suffix.len());
        project_identity(&id)?;
        if !used.contains(&id.to_ascii_uppercase()) { return Ok(id); }
        value = value.checked_add(step).ok_or("Activity ID suffix is out of range")?;
    }
    Err("No unused Activity ID in the configured sequence".into())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RenumberMode {
    Increment {
        value: u64,
    },
    AutoNumber {
        prefix: String,
        suffix: String,
        increment: u64,
    },
    ReplaceBeginning {
        characters: usize,
        replacement: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RenumberRow {
    pub original: String,
    pub proposed: String,
}

fn split_suffix(id: &str) -> Result<(&str, &str, u64)> {
    let offset = id.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    let (prefix, suffix) = id.split_at(offset);
    if suffix.is_empty() {
        return Err(format!("Activity ID {id:?} has no numeric suffix"));
    }
    let number = suffix
.parse()
.map_err(|_| format!("Activity ID {id:?} has an out-of-range suffix"))?;
    Ok((prefix, suffix, number))
}

/// The input sequence is the table order. Increment processes the largest
/// suffix first; Auto-number retains input order; replacement counts characters.
pub fn renumber_proposal(ids: &[String], mode: &RenumberMode) -> Result<Vec<RenumberRow>> {
    let mut seen = BTreeSet::new();
    for id in ids {
        crate::saved_project_identity(id)?;
        if !seen.insert(id.to_ascii_uppercase()) {
            return Err("Selected Activity IDs must be unique".into());
        }
    }
    let mut ordered = ids.to_vec();
    if matches!(mode, RenumberMode::Increment { .. }) {
        let mut keyed = ordered
.into_iter()
.map(|id| {
                let (_, _, number) = split_suffix(&id)?;
                Ok((number, id))
            })
.collect::<Result<Vec<_>>>()?;
        keyed.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
        ordered = keyed.into_iter().map(|(_, id)| id).collect();
    }
    let mut rows = Vec::new();
    for (position, id) in ordered.iter().enumerate() {
        let proposed = match mode {
            RenumberMode::Increment { value } => {
                let (prefix, suffix, number) = split_suffix(id)?;
                let next = number
.checked_add(*value)
.ok_or("Activity ID number exceeds the supported range")?;
                format!("{prefix}{next:0width$}", width = suffix.len())
            }
            RenumberMode::AutoNumber {
                prefix,
                suffix,
                increment,
            } => {
                if suffix.is_empty() || !suffix.bytes().all(|b| b.is_ascii_digit()) {
                    return Err("Activity ID suffix must be a non-negative integer".into());
                }
                let start: u64 = suffix
.parse()
.map_err(|_| "Activity ID suffix is out of range")?;
                let offset = increment
.checked_mul(position as u64)
.ok_or("Activity ID increment is out of range")?;
                let next = start
.checked_add(offset)
.ok_or("Activity ID number exceeds the supported range")?;
                format!("{prefix}{next:0width$}", width = suffix.len())
            }
            RenumberMode::ReplaceBeginning {
                characters,
                replacement,
            } => {
                let rest = id.chars().skip(*characters).collect::<String>();
                format!("{replacement}{rest}")
            }
        };
        project_identity(&proposed)?;
        rows.push(RenumberRow {
            original: id.clone(),
            proposed,
        });
    }
    Ok(rows)
}

/// Occupied IDs must exclude the selected rows when renumbering existing
/// activities, and include originals when pasting copies.
pub fn renumber_duplicates(rows: &[RenumberRow], occupied: &[String]) -> Vec<usize> {
    let mut used: BTreeSet<_> = occupied.iter().map(|v| v.to_ascii_uppercase()).collect();
    rows.iter()
.enumerate()
.filter_map(|(i, row)| (!used.insert(row.proposed.to_ascii_uppercase())).then_some(i))
.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn modes_order_and_duplicates() {
        let ids = ["AB100", "AB130", "AB150", "AB160", "AB180"].map(str::to_owned);
        let inc = renumber_proposal(&ids, &RenumberMode::Increment { value: 100 }).unwrap();
        assert_eq!(
            inc.iter().map(|r| r.proposed.as_str()).collect::<Vec<_>>(),
            ["AB280", "AB260", "AB250", "AB230", "AB200"]
);
        let auto = renumber_proposal(
            &ids,
            &RenumberMode::AutoNumber {
                prefix: "AB".into(),
                suffix: "100".into(),
                increment: 10,
            },
)
.unwrap();
        assert_eq!(
            auto.iter().map(|r| r.proposed.as_str()).collect::<Vec<_>>(),
            ["AB100", "AB110", "AB120", "AB130", "AB140"]
);
        let replacement = renumber_proposal(
            &ids,
            &RenumberMode::ReplaceBeginning {
                characters: 3,
                replacement: "CD5".into(),
            },
)
.unwrap();
        assert_eq!(
            replacement
.iter()
.map(|r| r.proposed.as_str())
.collect::<Vec<_>>(),
            ["CD500", "CD530", "CD550", "CD560", "CD580"]
);
        assert_eq!(renumber_duplicates(&replacement, &["cd530".into()]), [1]);
    }
}
