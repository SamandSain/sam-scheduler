//! Reading activity notes back from an XER's MEMOTYPE and TASKMEMO tables.
//!
//! A pure mapping with no side effects: every memo value goes through the rich-text
//! sanitizer (`<HTML><BODY>` wrappers, scripts, styles and unsafe links are removed;
//! a value with no markup is plain text), so a note read from any XER, SAM's or the standard,
//! is stored and shown in the same safe form. The project importer still keeps
//! TASKMEMO in the retained source only; wiring this reader into the importer is the
//! next increment (see BUILT.md NOT DONE).
use crate::Table;
use sam_domain::{activity_notebook::ActivityNote, rich_text};
use std::collections::{BTreeMap, BTreeSet};

/// The inverse of the XER memo writer's quote doubling (`project_export::accounts::xer_memo`, which the standard behaviour does too): when
/// every run of quotes in the cell is even the cell is a doubled one and each pair becomes one quote; a cell with an odd
/// run was not written with doubling and is kept as it is. Every memo SAM writes has even runs only, so a SAM memo reads
/// back exactly (F16-4).
pub fn halve_doubled_quotes(text: &str) -> String {
    let mut run = 0usize;
    let mut doubled = true;
    for c in text.chars().chain(std::iter::once(' ')) {
        if c == '"' {
            run += 1;
        } else {
            if run % 2 == 1 {
                doubled = false;
            }
            run = 0;
        }
    }
    if doubled { text.replace("\"\"", "\"") } else { text.to_owned() }
}

/// The notes in TASKMEMO, in file order. `activity_of_task` maps an XER task_id to the
/// SAM Activity ID. An empty memo is skipped. Refusals: a memo type that MEMOTYPE does
/// not define, a task that is not in the project, a repeated activity and topic, a
/// value the sanitizer refuses, or an invalid topic name.
pub fn notes_from_tables(
    memotype: Option<&Table>,
    taskmemo: &Table,
    activity_of_task: &BTreeMap<String, String>,
) -> Result<Vec<ActivityNote>, String> {
    let mut topics = BTreeMap::new();
    if let Some(t) = memotype {
        let (id, name) = (t.field("memo_type_id")?, t.field("memo_type")?);
        for row in &t.rows {
            topics.insert(row[id].clone(), row[name].clone());
        }
    }
    let (task, kind, value) = (taskmemo.field("task_id")?, taskmemo.field("memo_type_id")?, taskmemo.field("task_memo")?);
    let mut seen = BTreeSet::new();
    let mut notes = Vec::new();
    for row in &taskmemo.rows {
        let activity = activity_of_task
.get(&row[task])
.ok_or_else(|| format!("TASKMEMO names task {} which is not in the project", row[task]))?;
        let topic = topics
.get(&row[kind])
.ok_or_else(|| format!("TASKMEMO uses memo type {} which MEMOTYPE does not define", row[kind]))?;
        let html = rich_text::from_compat_memo(&row[value])?;
        if html.is_empty() {
            continue;
        }
        let topic_id = format!("topic-{}", row[kind]);
        if !seen.insert((activity.clone(), topic_id.clone())) {
            return Err(format!("TASKMEMO repeats memo type {} for activity {activity}", row[kind]));
        }
        notes.push(ActivityNote::rich(activity, &topic_id, topic.trim(), &html)?);
    }
    Ok(notes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(name: &str, fields: &[&str], rows: &[&[&str]]) -> Table {
        Table {
            name: name.into(),
            fields: fields.iter().map(|f| f.to_string()).collect(),
            rows: rows.iter().map(|r| r.iter().map(|c| c.to_string()).collect()).collect(),
        }
    }

    #[test]
    fn memos_become_clean_notes_and_unsafe_content_is_removed() {
        let types = table("MEMOTYPE", &["memo_type_id", "memo_type"], &[&["7", "Current Status"], &["9", "Note"]]);
        let memos = table(
            "TASKMEMO",
            &["task_id", "memo_type_id", "task_memo"],
            &[
                &["10", "7", "<HTML><BODY><P ALIGN=\"left\"><B>On</B> track<SCRIPT>x()</SCRIPT></P></BODY></HTML>"],
                &["10", "9", "plain & simple"],
                &["11", "9", "<HTML><BODY></BODY></HTML>"],
            ],
);
        let map = BTreeMap::from([("10".to_string(), "A1000".to_string()), ("11".to_string(), "A1010".to_string())]);
        let notes = notes_from_tables(Some(&types), &memos, &map).unwrap();
        assert_eq!(notes.len(), 2, "the empty memo is skipped");
        assert_eq!(notes[0].html.as_deref(), Some("<p><strong>On</strong> track</p>"));
        assert_eq!(notes[0].text, "On track");
        assert_eq!(notes[0].topic, "Current Status");
        assert_eq!(notes[1].text, "plain & simple");
    }

    #[test]
    fn unknown_types_tasks_and_repeats_refuse() {
        let types = table("MEMOTYPE", &["memo_type_id", "memo_type"], &[&["9", "Note"]]);
        let map = BTreeMap::from([("10".to_string(), "A".to_string())]);
        let f = ["task_id", "memo_type_id", "task_memo"];
        let bad_type = table("TASKMEMO", &f, &[&["10", "5", "x"]]);
        assert!(notes_from_tables(Some(&types), &bad_type, &map).unwrap_err().contains("MEMOTYPE does not define"));
        let bad_task = table("TASKMEMO", &f, &[&["99", "9", "x"]]);
        assert!(notes_from_tables(Some(&types), &bad_task, &map).unwrap_err().contains("not in the project"));
        let repeat = table("TASKMEMO", &f, &[&["10", "9", "x"], &["10", "9", "y"]]);
        assert!(notes_from_tables(Some(&types), &repeat, &map).unwrap_err().contains("repeats"));
    }
}
