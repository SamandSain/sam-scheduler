//! Reading activity steps back from an XER's TASKPROC table and an XML file's ActivityStep elements.
//!
//! XER: a pure mapping with no side effects, the counterpart of `project_export/steps.rs` and the step twin of
//! `xer_memo::notes_from_tables`: each row's name, weight, completion and description (`proc_descr`, a memo: the
//! `<HTML><BODY>` wrapper, scripts, styles and unsafe links go through the rich-text sanitizer, a value with no markup
//! is plain text), so a description read from any XER, SAM's or the standard, is kept and shown in the same safe form SAM
//! stores (`sam_domain::activity_steps::description`). The project importer keeps TASKPROC in the retained source, so a
//! file's steps go back to byte for byte; this reader serves the round trip of SAM's own export and the next
//! importer increment. Every TASKPROC column is in all XER versions SAM writes (8.2 to 26.1); a file that lacks an
//! optional one (weight, completion, percent, description) reads the standard default for it.
//!
//! XML: `steps_from_xml` reads the ActivityStep elements of a Project (compat_xml.rs writes them from TASKPROC; the XML
//! importer keeps them in the retained file) with the same rules, the Description element being the same memo.
use crate::Table;
use crate::xml::CompatXmlDocument;
use sam_domain::rich_text;
use std::collections::BTreeMap;

/// One TASKPROC row as SAM reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct XerStep {
    /// The SAM Activity ID of the row's task_id.
    pub activity_id: String,
    pub sequence: i64,
    pub name: String,
    /// proc_wt as written (the standard default weight 1 when the column is absent or empty).
    pub weight: String,
    pub completed: bool,
    /// complete_pct as written ("0" when absent or empty).
    pub percent_complete: String,
    /// The description in SAM's canonical HTML, empty when the row has none.
    pub description: String,
}

/// The steps in TASKPROC: each activity's steps in seq_num order, activities in the order the file first names them.
/// `activity_of_task` maps an XER task_id to the SAM Activity ID. Refusals: a task that is not in the project, a
/// sequence number that is not a whole number, or a description the sanitizer refuses.
pub fn steps_from_tables(taskproc: &Table, activity_of_task: &BTreeMap<String, String>) -> Result<Vec<XerStep>, String> {
    let column = |name: &str| taskproc.fields.iter().position(|f| f == name);
    let (task, name) = (taskproc.field("task_id")?, taskproc.field("proc_name")?);
    let (seq, weight, flag, pct, descr) =
        (column("seq_num"), column("proc_wt"), column("complete_flag"), column("complete_pct"), column("proc_descr"));
    fn cell(row: &[String], at: Option<usize>) -> &str {
        at.and_then(|i| row.get(i)).map(String::as_str).unwrap_or("")
    }
    let mut first_seen: BTreeMap<String, usize> = BTreeMap::new();
    let mut steps = Vec::with_capacity(taskproc.rows.len());
    for (index, row) in taskproc.rows.iter().enumerate() {
        let task_id = cell(row, Some(task));
        let activity = activity_of_task
.get(task_id)
.ok_or_else(|| format!("TASKPROC names task {task_id} which is not in the project"))?;
        let sequence = match cell(row, seq).trim() {
            "" => index as i64,
            text => text.parse::<i64>().map_err(|_| format!("TASKPROC seq_num {text:?} of activity {activity} is not a whole number"))?,
        };
        let raw = cell(row, descr);
        let description = if raw.trim().is_empty() {
            String::new()
        } else {
            rich_text::from_compat_memo(raw).map_err(|e| format!("TASKPROC description of activity {activity}: {e}"))?
        };
        let or = |value: &str, default: &str| if value.trim().is_empty() { default.to_owned() } else { value.trim().to_owned() };
        let next = first_seen.len();
        first_seen.entry(activity.clone()).or_insert(next);
        steps.push(XerStep {
            activity_id: activity.clone(),
            sequence,
            name: cell(row, Some(name)).to_owned(),
            weight: or(cell(row, weight), "1"),
            completed: cell(row, flag) == "Y",
            percent_complete: or(cell(row, pct), "0"),
            description,
        });
    }
    steps.sort_by_key(|s| (first_seen[&s.activity_id], s.sequence));
    Ok(steps)
}

/// The ActivityStep elements of the Project `project_id` (the Project's `Id`; any Project when `None`) in an XML
/// file, in the same order and form as `steps_from_tables`. ActivityObjectId is matched to the Project's Activity
/// ObjectId for the Activity ID; PercentComplete (XML's 0..1 fraction) is given back as XER's 0..100.
pub fn steps_from_xml(doc: &CompatXmlDocument, project_id: Option<&str>) -> Result<Vec<XerStep>, String> {
    let records: Vec<_> = doc
.records()
.into_iter()
.filter(|r| r.project.is_some() && (project_id.is_none() || r.project.as_deref() == project_id))
.collect();
    let leaf = |r: &crate::xml::XmlRecord, name: &str| r.leaves.get(name).cloned().flatten().unwrap_or_default();
    let activity_of_object: BTreeMap<String, String> = records
.iter()
.filter(|r| r.element == "Activity")
.map(|r| (leaf(r, "ObjectId"), leaf(r, "Id")))
.collect();
    let fields = ["task_id", "seq_num", "proc_name", "complete_flag", "complete_pct", "proc_descr", "proc_wt"];
    let mut table = Table { name: "TASKPROC".into(), fields: fields.iter().map(|f| f.to_string()).collect(), rows: vec![] };
    for r in records.iter().filter(|r| r.element == "ActivityStep") {
        let percent = leaf(r, "PercentComplete");
        let percent = match percent.parse::<f64>() {
            Ok(fraction) if fraction.is_finite() => crate::xer_calculated::compat_number(fraction * 100.0),
            _ => percent,
        };
        let completed = if matches!(leaf(r, "IsCompleted").as_str(), "1" | "true") { "Y" } else { "N" };
        table.rows.push(vec![
            leaf(r, "ActivityObjectId"), leaf(r, "SequenceNumber"), leaf(r, "Name"), completed.into(), percent,
            leaf(r, "Description"), leaf(r, "Weight"),
        ]);
    }
    steps_from_tables(&table, &activity_of_object)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(fields: &[&str], rows: &[&[&str]]) -> Table {
        Table {
            name: "TASKPROC".into(),
            fields: fields.iter().map(|f| f.to_string()).collect(),
            rows: rows.iter().map(|r| r.iter().map(|c| c.to_string()).collect()).collect(),
        }
    }

    #[test]
    fn descriptions_come_back_clean_in_sequence_order() {
        let rows = table(
            &["proc_id", "task_id", "proj_id", "seq_num", "proc_name", "complete_flag", "proc_descr", "proc_wt", "complete_pct"],
            &[
                &["5002", "10", "1000", "1", "Torque", "N", "<HTML><BODY><P>Check <B>all</B> bolts<SCRIPT>x()</SCRIPT></P></BODY></HTML>", "3", "0"],
                &["5001", "10", "1000", "0", "Inspect", "Y", "", "1", "100"],
                &["5003", "11", "1000", "0", "Sign off", "N", "plain & simple", "", ""],
            ],
);
        let map = BTreeMap::from([("10".to_string(), "A1000".to_string()), ("11".to_string(), "A1010".to_string())]);
        let steps = steps_from_tables(&rows, &map).unwrap();
        assert_eq!(steps.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Inspect", "Torque", "Sign off"]);
        assert_eq!(steps[0].description, "");
        assert!(steps[0].completed);
        assert_eq!(steps[1].description, "<p>Check <strong>all</strong> bolts</p>");
        assert_eq!(steps[1].weight, "3");
        assert_eq!(steps[2].description, "<p>plain &amp; simple</p>");
        assert_eq!((steps[2].weight.as_str(), steps[2].percent_complete.as_str()), ("1", "0"));
        for s in &steps {
            assert!(sam_domain::activity_steps::check_description(&s.description).is_ok());
        }
    }

    #[test]
    fn an_older_file_without_the_optional_columns_reads_reference_defaults() {
        let rows = table(&["proc_id", "task_id", "proc_name"], &[&["901", "10", "Step"]]);
        let map = BTreeMap::from([("10".to_string(), "A1000".to_string())]);
        let steps = steps_from_tables(&rows, &map).unwrap();
        assert_eq!(steps, vec![XerStep {
            activity_id: "A1000".into(), sequence: 0, name: "Step".into(), weight: "1".into(), completed: false,
            percent_complete: "0".into(), description: String::new(),
        }]);
        let unknown = table(&["proc_id", "task_id", "proc_name"], &[&["901", "99", "Step"]]);
        assert!(steps_from_tables(&unknown, &map).is_err());
    }
}
