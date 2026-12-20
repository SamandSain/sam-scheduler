//! SAM's Admin Categories in and out of an XER (ADMINISTRATION-014 part 2).
//!
//! Out: `export_with_categories` is the ordinary input-only export with the dictionary's lists written as the standard
//! category tables, placed ahead of PROJECT. Nothing else in the file changes. In: `change_from_xer` reads those
//! tables into a whole-dictionary Change that the reviewed Admin Categories Preview names item by item; nothing is
//! saved here and a list the file does not carry keeps its current values.
//!
//! The table and column names below are the 22.12 release's as recalled, NOT captured: no retained XER holds these tables
//!. They are all in `TABLES`, so one capture
//! corrects them in one place. Baseline types and WBS categories have no table here: their XER form is not known.
use crate::XerDocument;
use sam_domain::categories::{Change, Dictionary, NotebookTopic, Saved};

/// How one list maps to a table: the table, its ID column, the name column and the optional order column.
struct Spec {
    table: &'static str,
    id: &'static str,
    name: &'static str,
    order: &'static str,
}

const EXPENSE: Spec = Spec { table: "COSTTYPE", id: "cost_type_id", name: "cost_type", order: "seq_num" };
const RISK: Spec = Spec { table: "RISKTYPE", id: "risk_type_id", name: "risk_type", order: "seq_num" };
const DOCUMENT_CATEGORY: Spec = Spec { table: "DOCCATG", id: "doc_catg_id", name: "doc_catg_name", order: "" };
const DOCUMENT_STATUS: Spec = Spec { table: "DOCSTAT", id: "doc_status_id", name: "doc_status", order: "" };
/// Notebook topics carry the four level flags beside the name.
const NOTEBOOK: Spec = Spec { table: "MEMOTYPE", id: "memo_type_id", name: "memo_type", order: "seq_num" };
const NOTEBOOK_FLAGS: [&str; 4] = ["eps_flag", "proj_flag", "wbs_flag", "task_flag"];

type Record = Vec<(&'static str, String)>;

fn simple(spec: &Spec, names: &[String]) -> Vec<Record> {
    names
.iter()
.enumerate()
.map(|(index, name)| {
            let mut row: Record = vec![(spec.id, (index + 1).to_string())];
            if !spec.order.is_empty() {
                row.push((spec.order, (index + 1).to_string()));
            }
            row.push((spec.name, name.clone()));
            row
        })
.collect()
}

fn flag(on: bool) -> String {
    if on { "Y" } else { "N" }.into()
}

/// The category tables for a dictionary, in file order. A list with no values writes no table.
pub fn tables(dictionary: &Dictionary) -> Vec<(&'static str, Vec<Record>)> {
    let notebook = dictionary
.notebook_topics
.iter()
.enumerate()
.map(|(index, t)| {
            vec![
                (NOTEBOOK.id, (index + 1).to_string()),
                (NOTEBOOK.order, (index + 1).to_string()),
                (NOTEBOOK.name, t.name.clone()),
                (NOTEBOOK_FLAGS[0], flag(t.eps)),
                (NOTEBOOK_FLAGS[1], flag(t.project)),
                (NOTEBOOK_FLAGS[2], flag(t.wbs)),
                (NOTEBOOK_FLAGS[3], flag(t.activity)),
            ]
        })
.collect();
    vec![
        (EXPENSE.table, simple(&EXPENSE, &dictionary.expense_categories)),
        (DOCUMENT_CATEGORY.table, simple(&DOCUMENT_CATEGORY, &dictionary.document_categories)),
        (DOCUMENT_STATUS.table, simple(&DOCUMENT_STATUS, &dictionary.document_status)),
        (RISK.table, simple(&RISK, &dictionary.risk_categories)),
        (NOTEBOOK.table, notebook),
    ]
.into_iter()
.filter(|(_, rows)| !rows.is_empty())
.collect()
}

/// The category tables as XER lines (%T, %F, %R), each line ending CR LF.
pub fn table_text(dictionary: &Dictionary) -> String {
    let mut text = String::new();
    for (name, rows) in tables(dictionary) {
        text.push_str(&format!("%T\t{name}\r\n"));
        if let Some(first) = rows.first() {
            text.push_str(&format!("%F\t{}\r\n", first.iter().map(|(k, _)| *k).collect::<Vec<_>>().join("\t")));
        }
        for row in rows {
            text.push_str(&format!("%R\t{}\r\n", row.into_iter().map(|(_, v)| v).collect::<Vec<_>>().join("\t")));
        }
    }
    text
}

/// Put `extra` ahead of the PROJECT table (after the currency, unit and UDF tables). The file must have one.
pub(crate) fn splice(text: &str, extra: &str) -> Result<String, String> {
    let marker = "%T\tPROJECT\r\n";
    let at = text.find(marker).ok_or("The exported XER has no PROJECT table to place the Admin Categories ahead of.")?;
    Ok(format!("{}{extra}{}", &text[..at], &text[at..]))
}

/// The input-only export of `doc` with the Admin Categories dictionary written as category tables.
/// Refuses what `project_export::export` refuses; an invalid dictionary is refused before anything is written.
pub fn export_with_categories(
    doc: &sam_domain::workspace::ProjectDocument, exported_on: &str, currency: &str, saved: &Saved,
) -> Result<crate::project_export::Export, String> {
    saved.validate()?;
    let mut export = crate::project_export::export(doc, exported_on, currency)?;
    let extra = table_text(&saved.dictionary);
    if extra.is_empty() {
        return Ok(export);
    }
    let (text, _) = crate::TextEncoding::decode_written(&export.bytes);
    let text = splice(&text, &extra)?;
    let (bytes, written_as) = crate::TextEncoding::encode_written(&text);
    if matches!(written_as, crate::TextEncoding::Utf8) {
        export.report.encoding = "utf8";
    }
    export.bytes = bytes;
    export.report.sha256 = sam_domain::sha256(&export.bytes);
    export.report.bytes = export.bytes.len();
    export.report.warnings.push(
        "Admin Categories are written as COSTTYPE, DOCCATG, DOCSTAT, RISKTYPE and MEMOTYPE; their table and column names are source as recalled and not yet confirmed by a captured XER. Baseline types and WBS categories are not written.".into(),
);
    Ok(export)
}

/// One list read from the file: the names in the file's order (the order column when it has one), or `None`
/// when the file has no such table.
fn names(xer: &XerDocument, spec: &Spec) -> Result<Option<Vec<(String, Vec<String>)>>, String> {
    let Ok(table) = xer.table(spec.table) else { return Ok(None) };
    let name = table.field(spec.name)?;
    let order = if spec.order.is_empty() { None } else { table.field(spec.order).ok() };
    let mut rows: Vec<(i64, usize)> = table
.rows
.iter()
.enumerate()
.map(|(index, row)| (order.and_then(|o| row[o].trim().parse().ok()).unwrap_or(index as i64), index))
.collect();
    rows.sort();
    Ok(Some(rows.into_iter().map(|(_, index)| (table.rows[index][name].clone(), table.rows[index].clone())).collect()))
}

/// What a file's categories mean for `saved`: the whole-dictionary Change (review it with the Admin Categories
/// Preview), and plain-words notes on what the file did not carry.
pub fn change_from_xer(xer: &XerDocument, saved: &Saved) -> Result<(Change, Vec<String>), String> {
    let mut dictionary = saved.dictionary.clone();
    let mut notes = Vec::new();
    let mut found = 0;
    for (spec, target) in [
        (&EXPENSE, &mut dictionary.expense_categories),
        (&DOCUMENT_CATEGORY, &mut dictionary.document_categories),
        (&DOCUMENT_STATUS, &mut dictionary.document_status),
        (&RISK, &mut dictionary.risk_categories),
    ] {
        match names(xer, spec)? {
            Some(rows) => {
                *target = rows.into_iter().map(|(name, _)| name).collect();
                found += 1;
            }
            None => notes.push(format!("The file has no {} table; SAM keeps its current list.", spec.table)),
        }
    }
    match names(xer, &NOTEBOOK)? {
        Some(rows) => {
            let table = xer.table(NOTEBOOK.table)?;
            let flags = NOTEBOOK_FLAGS.iter().map(|f| table.field(f)).collect::<Result<Vec<_>, _>>()?;
            dictionary.notebook_topics = rows
.into_iter()
.map(|(name, row)| NotebookTopic {
                    name,
                    eps: row[flags[0]] == "Y",
                    project: row[flags[1]] == "Y",
                    wbs: row[flags[2]] == "Y",
                    activity: row[flags[3]] == "Y",
                })
.collect();
            found += 1;
        }
        None => notes.push(format!("The file has no {} table; SAM keeps its current notebook topics.", NOTEBOOK.table)),
    }
    if found == 0 {
        return Err("The XER file holds no Admin Categories tables (COSTTYPE, DOCCATG, DOCSTAT, RISKTYPE or MEMOTYPE).".into());
    }
    notes.push("Baseline types and WBS categories are not read from an XER; SAM keeps its current lists.".into());
    dictionary.validate()?;
    Ok((Change { expected_revision: saved.revision, dictionary }, notes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TextEncoding;

    fn xer_of(extra: &str) -> XerDocument {
        let text = format!("ERMHDR\t22.12\t2026-11-19\tProject\tx\tx\tdb\tx\tUSD\r\n{extra}%E\r\n");
        XerDocument::parse(text.into_bytes(), TextEncoding::Utf8).unwrap()
    }

    fn custom() -> Saved {
        let mut saved = Saved::default();
        saved.dictionary.expense_categories = vec!["Travel".into(), "Labor".into()];
        saved.dictionary.risk_categories = vec!["Technical".into()];
        saved.dictionary.document_status = vec!["Draft".into(), "Final".into()];
        saved.dictionary.notebook_topics = vec![
            NotebookTopic { name: "Scope".into(), eps: false, project: true, wbs: false, activity: true },
            NotebookTopic { name: "Notes".into(), eps: true, project: false, wbs: true, activity: false },
        ];
        saved
    }

    #[test]
    fn tables_write_each_list_in_order_and_skip_an_empty_list() {
        let mut saved = custom();
        saved.dictionary.document_categories.clear();
        let text = table_text(&saved.dictionary);
        assert!(text.contains("%T\tCOSTTYPE\r\n%F\tcost_type_id\tseq_num\tcost_type\r\n%R\t1\t1\tTravel\r\n%R\t2\t2\tLabor\r\n"));
        assert!(text.contains("%R\t1\t1\tScope\tN\tY\tN\tY\r\n"));
        assert!(!text.contains("DOCCATG"), "an empty list writes no table");
    }

    #[test]
    fn the_tables_go_ahead_of_project_and_nothing_else_moves() {
        let before = "ERMHDR\tx\r\n%T\tCURRTYPE\r\n%T\tPROJECT\r\n%R\t1\r\n%E\r\n";
        let after = splice(before, "%T\tCOSTTYPE\r\n").unwrap();
        assert_eq!(after, "ERMHDR\tx\r\n%T\tCURRTYPE\r\n%T\tCOSTTYPE\r\n%T\tPROJECT\r\n%R\t1\r\n%E\r\n");
        assert!(splice("ERMHDR\tx\r\n%E\r\n", "x").is_err());
    }

    #[test]
    fn what_the_export_writes_reads_back_as_the_same_lists() {
        let mut saved = custom();
        // No document categories: the file then has no DOCCATG table (an empty list writes none).
        saved.dictionary.document_categories.clear();
        let xer = xer_of(&table_text(&saved.dictionary));
        let mut other = Saved::default();
        other.revision = 4;
        let (change, notes) = change_from_xer(&xer, &other).unwrap();
        assert_eq!(change.expected_revision, 4);
        assert_eq!(change.dictionary.expense_categories, saved.dictionary.expense_categories);
        assert_eq!(change.dictionary.risk_categories, saved.dictionary.risk_categories);
        assert_eq!(change.dictionary.document_status, saved.dictionary.document_status);
        assert_eq!(change.dictionary.notebook_topics, saved.dictionary.notebook_topics);
        // The file had no document categories table: SAM keeps its own, and says so.
        assert_eq!(change.dictionary.document_categories, other.dictionary.document_categories);
        assert!(notes.iter().any(|n| n.contains("DOCCATG")));
    }

    #[test]
    fn the_order_column_decides_the_order_and_a_file_without_categories_is_refused() {
        let xer = xer_of("%T\tCOSTTYPE\r\n%F\tcost_type_id\tseq_num\tcost_type\r\n%R\t1\t2\tSecond\r\n%R\t2\t1\tFirst\r\n");
        let (change, _) = change_from_xer(&xer, &Saved::default()).unwrap();
        assert_eq!(change.dictionary.expense_categories, vec!["First".to_string(), "Second".to_string()]);
        assert!(change_from_xer(&xer_of("%T\tCURRTYPE\r\n%F\tcurr_id\r\n%R\t1\r\n"), &Saved::default()).is_err());
    }

    #[test]
    fn a_duplicate_name_in_the_file_is_refused_by_the_dictionary_rules() {
        let xer = xer_of("%T\tCOSTTYPE\r\n%F\tcost_type_id\tcost_type\r\n%R\t1\tTravel\r\n%R\t2\ttravel\r\n");
        assert!(change_from_xer(&xer, &Saved::default()).is_err());
    }
}
