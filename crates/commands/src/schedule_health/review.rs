//! Review items: not counted in the 14, but a reviewer will ask about them. Dangling ends, start-to-finish relationships,
//! level of effort activities with a side open, and out-of-sequence progress. Each lists its activities (or relationships).
use super::report::*;
use super::texts::relationship_word;
use super::{Ctx, activity_item_plain, relationship_item};
use sam_domain::schedule::Activity;
use std::collections::BTreeMap;

fn count_text(count: usize, unit: &str) -> String {
    let word = match (unit, count) {
        ("relationships", 1) => "relationship",
        ("activities", 1) => "activity",
        (u, _) => u,
    };
    format!("{count} {word}")
}

fn item(kind: &str, title: &str, unit: &str, activities: Vec<ActivityItem>, relationships: Vec<RelationshipItem>) -> ReviewItem {
    let count = if unit == "relationships" { relationships.len() } else { activities.len() };
    ReviewItem {
        kind: kind.into(),
        title: title.into(),
        count,
        unit: unit.into(),
        count_text: count_text(count, unit),
        activities,
        relationships,
        reason: None,
    }
}

fn ordinary(a: &Activity) -> bool {
    !matches!(a.activity_type.as_str(), "wbs_summary" | "level_of_effort")
}

fn kinds_text(kinds: &[&str]) -> String {
    let mut words: Vec<&str> = kinds.iter().map(|k| relationship_word(k)).collect();
    words.sort_unstable();
    words.dedup();
    words.join(" and ")
}

pub(super) fn items(ctx: &Ctx) -> Vec<ReviewItem> {
    let doc = ctx.doc;
    let acts = &doc.input.activities;
    let mut into: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut out_of: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for r in &doc.input.relationships {
        into.entry(r.successor.as_str()).or_default().push(r.relationship_type.as_str());
        out_of.entry(r.predecessor.as_str()).or_default().push(r.relationship_type.as_str());
    }

    // Dangling ends: an unfinished activity that is started only by finish-to-finish (or start-to-finish) links, or finished
    // only by start-to-start (or start-to-finish) links, so its own start or finish is not held by anything before or after it.
    let mut dangling: Vec<ActivityItem> = Vec::new();
    for a in acts.iter().filter(|a| ordinary(a) && a.status != "completed") {
        let mut parts = Vec::new();
        if let Some(kinds) = into.get(a.id.as_str())
            && !kinds.iter().any(|k| matches!(*k, "FS" | "SS"))
        {
            parts.push(format!("Started only by {} links", kinds_text(kinds)));
        }
        if let Some(kinds) = out_of.get(a.id.as_str())
            && !kinds.iter().any(|k| matches!(*k, "FS" | "FF"))
        {
            parts.push(format!("Finished only by {} links", kinds_text(kinds)));
        }
        if !parts.is_empty() {
            dangling.push(activity_item_plain(ctx, &a.id, parts.join("; ")));
        }
    }
    dangling.sort_by(|a, b| a.id.cmp(&b.id));

    let done = |id: &str| ctx.activity(id).is_some_and(|a| a.status == "completed");
    let mut start_to_finish: Vec<RelationshipItem> = doc
.input
.relationships
.iter()
.filter(|r| r.relationship_type == "SF" && (!done(&r.predecessor) || !done(&r.successor)))
.map(|r| relationship_item(ctx, r))
.collect();
    start_to_finish.sort_by(|a, b| a.predecessor.cmp(&b.predecessor).then_with(|| a.successor.cmp(&b.successor)));

    let mut effort: Vec<ActivityItem> = Vec::new();
    for a in acts.iter().filter(|a| a.activity_type == "level_of_effort" && a.status != "completed") {
        let pred = into.contains_key(a.id.as_str());
        let succ = out_of.contains_key(a.id.as_str());
        let text = match (pred, succ) {
            (false, false) => "No predecessor or successor",
            (false, true) => "No predecessor",
            (true, false) => "No successor",
            (true, true) => continue,
        };
        effort.push(activity_item_plain(ctx, &a.id, text.into()));
    }
    effort.sort_by(|a, b| a.id.cmp(&b.id));

    let mut sequence: Vec<ActivityItem> = crate::check_schedule::out_of_sequence_activities(doc)
.into_iter()
.map(|id| activity_item_plain(ctx, &id, "Progressed before a predecessor allowed it".into()))
.collect();
    sequence.sort_by(|a, b| a.id.cmp(&b.id));

    vec![
        item("dangling_ends", "Dangling ends: started only by a finish-to-finish, or finished only by a start-to-start", "activities", dangling, vec![]),
        item("start_to_finish", "Start-to-finish relationships", "relationships", vec![], start_to_finish),
        item("level_of_effort_open", "Level of effort with one side open", "activities", effort, vec![]),
        item("out_of_sequence", "Out-of-sequence progress: started before a predecessor finished", "activities", sequence, vec![]),
    ]
}
