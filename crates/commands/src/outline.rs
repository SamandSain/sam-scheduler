//! Indent and Outdent in the activity table, as somebody from Microsoft Project makes summary tasks: the activity above the
//! chosen ones becomes the summary they stand under. In SAM a summary is a WBS element, and links tie activities: what the new
//! summary was tied to is tied to the activities under it, so that the dates mean the same. Work that is done, resources, notes
//! and the like are never thrown away: an activity that has them does not turn into a summary, and SAM says why.
use crate::{Command, Result};
use sam_domain::{schedule::{Activity, Relationship, SignedHours}, workspace::ProjectDocument};
use std::collections::BTreeSet;

fn activity<'a>(doc: &'a ProjectDocument, id: &str) -> Result<&'a Activity> {
    doc.input.activities.iter().find(|a| a.id == id).ok_or_else(|| format!("Unknown activity {id}"))
}

/// Puts an activity under another WBS element; everything else of it stays.
fn under(doc: &ProjectDocument, a: &Activity, wbs: &str) -> Command {
    Command::UpsertActivityPrecise {
        previous_id: Some(a.id.clone()), id: a.id.clone(), name: doc.activity_names.get(&a.id).cloned().unwrap_or_default(),
        wbs: wbs.to_owned(), duration_hours: a.duration_hours, activity_type: None,
    }
}

/// A free code for a new element under `parent`: "P.1", "P.2",..., which shows and exports as 1, 2,...
fn free_code(doc: &ProjectDocument, parent: &str) -> String {
    let taken = |code: &str| doc.input.wbs.iter().any(|w| w.id == code) || doc.wbs_source_codes.values().any(|kept| kept == code);
    let first = doc.input.wbs.iter().filter(|w| w.parent.as_deref() == Some(parent)).count() + 1;
    (first..).map(|n| format!("{parent}.{n}")).find(|code| !taken(code)).expect("numbers do not end")
}

/// The WBS element all of `ids` stand under.
fn together<'a>(doc: &'a ProjectDocument, ids: &[String]) -> Result<&'a str> {
    let wbs = &activity(doc, ids.first().ok_or("Select one or more activities first.")?)?.wbs;
    for id in ids {
        if &activity(doc, id)?.wbs != wbs { return Err("Select activities that stand under one WBS element.".into()); }
    }
    Ok(wbs)
}

/// The links of `summary` as links of the activities `under` it. What has to be done before the summary comes before those that
/// begin it (nothing under the summary comes before them); what waits for the summary waits for those that end it.
fn passed_on(doc: &ProjectDocument, summary: &str, under: &[String]) -> Result<Vec<Command>> {
    let links = &doc.input.relationships;
    let inside = |id: &str| under.iter().any(|one| one == id);
    let edge = |first: bool| -> Vec<&str> {
        under.iter().map(String::as_str).filter(|id| !links.iter().any(|r| {
            let (own, other) = if first { (&r.successor, &r.predecessor) } else { (&r.predecessor, &r.successor) };
            own == id && inside(other)
        })).collect()
    };
    let (begins, ends) = (edge(true), edge(false));
    let (mut commands, mut new): (Vec<Command>, Vec<(String, String, String, SignedHours)>) = (Vec::new(), Vec::new());
    let mut pairs: BTreeSet<(&str, &str)> = links.iter().map(|r| (r.predecessor.as_str(), r.successor.as_str())).collect();
    for r in links.iter().filter(|r| r.predecessor == summary || r.successor == summary) {
        let Relationship { predecessor, successor, relationship_type: kind, lag_hours: lag } = r;
        commands.push(Command::Unlink { predecessor: predecessor.clone(), successor: successor.clone() });
        let before = predecessor == summary;
        let other = if before { successor } else { predecessor };
        // A summary is not tied to what stands under it.
        if inside(other) { continue; }
        let mine = if before { &ends } else { &begins };
        // Its start is the start of those that begin it, its finish that of those that end it. A link to the other end says the
        // same only while one activity is both.
        let fits = matches!((before, kind.as_str()), (true, "FS" | "FF") | (false, "FS" | "SS"));
        if !fits && !(begins.len() == 1 && begins == ends) {
            return Err(format!("The {kind} link between {predecessor} and {successor} cannot stand on a summary of several activities. Change it first, then indent."));
        }
        for one in mine {
            let pair = if before { (*one, other.as_str()) } else { (other.as_str(), *one) };
            // Tied to it already: that link stays as the planner made it.
            if pairs.insert(pair) { new.push((pair.0.to_owned(), pair.1.to_owned(), kind.clone(), *lag)); }
        }
    }
    commands.extend(new.into_iter().map(|(predecessor, successor, relationship_type, lag_hours)| Command::AddRelationshipPrecise { predecessor, successor, relationship_type, lag_hours }));
    Ok(commands)
}

/// `above` is the activity on the line above the first of `ids` in the table, if there is one.
pub fn indent(doc: &ProjectDocument, above: Option<&str>, ids: &[String]) -> Result<Vec<Command>> {
    let wbs = together(doc, ids)?;
    let above = above.map(|id| activity(doc, id)).transpose()?.filter(|a| a.wbs == wbs)
.ok_or("Indent puts activities under the one above them, and there is none here. Select the ones below it.")?;
    let name = doc.activity_names.get(&above.id).cloned().unwrap_or_default();
    if above.status != "not_started" {
        return Err(format!("{} {name} has progress, which a summary takes from the activities under it. Clear it first, then indent.", above.id));
    }
    let code = free_code(doc, wbs);
    let mut commands = vec![Command::AddWbs { id: code.clone(), name, parent: wbs.to_owned() }];
    for id in ids { commands.push(under(doc, activity(doc, id)?, &code)); }
    commands.extend(passed_on(doc, &above.id, ids)?);
    // Resources, notes, codes, steps, expenses and the like stop it here, in the words of a delete.
    commands.push(Command::DeleteActivity { id: above.id.clone() });
    Ok(commands)
}

pub fn outdent(doc: &ProjectDocument, ids: &[String]) -> Result<Vec<Command>> {
    let wbs = together(doc, ids)?;
    let parent = doc.input.wbs.iter().find(|w| w.id == wbs).and_then(|w| w.parent.clone())
.ok_or("These activities stand at the top of the project already.")?;
    ids.iter().map(|id| Ok(under(doc, activity(doc, id)?, &parent))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Session, new_document};
    use serde_json::json;

    fn run(s: &mut Session, v: serde_json::Value) { s.execute(serde_json::from_value(v).unwrap()).unwrap(); }
    fn ids(list: &[&str]) -> Vec<String> { list.iter().map(|id| (*id).to_owned()).collect() }
    fn all(s: &mut Session, commands: Vec<Command>) { for command in commands { s.execute(command).unwrap(); } }
    fn places(s: &Session) -> Vec<(String, String)> { s.document().input.activities.iter().map(|a| (a.id.clone(), a.wbs.clone())).collect() }

    #[test]
    fn the_activity_above_becomes_the_summary() {
        let mut s = Session::new(new_document("P", "House", "2027-01-04 08:00").unwrap()).unwrap();
        let root = s.document().input.wbs[0].id.clone();
        for (id, name) in [("A10", "Foundations"), ("A20", "Excavate"), ("A30", "Pour"), ("A40", "Walls"), ("A50", "Frame")] {
            run(&mut s, json!({"command": "upsert_activity", "previous_id": null, "id": id, "name": name, "wbs": root, "duration_hours": 16}));
        }
        run(&mut s, json!({"command": "link", "predecessor": "A20", "successor": "A30"}));
        let commands = indent(s.document(), Some("A10"), &ids(&["A20", "A30"])).unwrap();
        all(&mut s, commands);
        let made = format!("{root}.1");
        assert_eq!(s.document().wbs_names[&made], "Foundations");
        let at = |id: &str, wbs: &str| (id.to_owned(), wbs.to_owned());
        assert_eq!(places(&s), [at("A20", &made), at("A30", &made), at("A40", &root), at("A50", &root)]);
        assert_eq!(s.document().input.relationships.len(), 1, "links of the indented ones stay");
        // The next one gets the next code, and one more level goes under it.
        let commands = indent(s.document(), Some("A40"), &ids(&["A50"])).unwrap();
        all(&mut s, commands);
        assert_eq!(s.document().wbs_names[&format!("{root}.2")], "Walls");
        run(&mut s, json!({"command": "upsert_activity", "previous_id": null, "id": "A60", "name": "Rebar", "wbs": made, "duration_hours": 8}));
        // Out again, to the element above.
        let commands = outdent(s.document(), &ids(&["A60"])).unwrap();
        all(&mut s, commands);
        assert_eq!(places(&s).last(), Some(&at("A60", &root)));
        assert!(outdent(s.document(), &ids(&["A60"])).unwrap_err().contains("top of the project"));
    }

    /// Dates before and after: what was tied to the task that became a summary is tied to what stands under it.
    #[test]
    fn links_of_the_summary_go_to_those_under_it() {
        let mut s = Session::new(new_document("P", "House", "2027-01-04 08:00").unwrap()).unwrap();
        let root = s.document().input.wbs[0].id.clone();
        for (id, hours) in [("PERMIT", 40), ("BASE", 8), ("DIG", 16), ("POUR", 24), ("DRAIN", 8), ("WALLS", 40)] {
            run(&mut s, json!({"command": "upsert_activity", "previous_id": null, "id": id, "name": id, "wbs": root, "duration_hours": hours}));
        }
        for (a, b, kind, lag) in [("PERMIT", "BASE", "FS", 8), ("BASE", "WALLS", "FS", 0), ("BASE", "DIG", "FS", 0), ("DIG", "POUR", "FS", 0)] {
            run(&mut s, json!({"command": "add_relationship", "predecessor": a, "successor": b, "relationship_type": kind, "lag_hours": lag}));
        }
        let commands = indent(s.document(), Some("BASE"), &ids(&["DIG", "POUR", "DRAIN"])).unwrap();
        all(&mut s, commands);
        let mut links: Vec<_> = s.document().input.relationships.iter().map(|r| format!("{} {}{} {}", r.predecessor, r.relationship_type, r.lag_hours.minutes() / 60, r.successor)).collect();
        links.sort();
        // DIG and DRAIN begin it, POUR and DRAIN end it.
        assert_eq!(links, ["DIG FS0 POUR", "DRAIN FS0 WALLS", "PERMIT FS8 DIG", "PERMIT FS8 DRAIN", "POUR FS0 WALLS"]);
        s.schedule().unwrap();
        let day = |id: &str| s.state().calculation.as_ref().unwrap().activities.iter().find(|a| a.key.activity == id).unwrap().values["early_start_date"][..10].to_owned();
        // The permit is done on Friday 8 January, a day of lag, DIG 2 days, POUR 3 days.
        assert_eq!([day("DIG"), day("DRAIN"), day("WALLS")], ["2027-01-12", "2027-01-12", "2027-01-19"]);
        // A link to the start of a summary of several says something else than one to each: it is not guessed.
        run(&mut s, json!({"command": "upsert_activity", "previous_id": null, "id": "TOP", "name": "Roof", "wbs": root, "duration_hours": 8}));
        for id in ["R1", "R2"] { run(&mut s, json!({"command": "upsert_activity", "previous_id": null, "id": id, "name": id, "wbs": root, "duration_hours": 8})); }
        run(&mut s, json!({"command": "add_relationship", "predecessor": "WALLS", "successor": "TOP", "relationship_type": "FF", "lag_hours": 0}));
        assert!(indent(s.document(), Some("TOP"), &ids(&["R1", "R2"])).unwrap_err().contains("The FF link between WALLS and TOP"));
        let commands = indent(s.document(), Some("TOP"), &ids(&["R1"])).unwrap();
        all(&mut s, commands);
        assert!(s.document().input.relationships.iter().any(|r| r.predecessor == "WALLS" && r.successor == "R1" && r.relationship_type == "FF"));
    }

    #[test]
    fn nothing_is_lost_and_the_reason_is_said() {
        let mut s = Session::new(new_document("P", "House", "2027-01-04 08:00").unwrap()).unwrap();
        let root = s.document().input.wbs[0].id.clone();
        run(&mut s, json!({"command": "add_wbs", "id": "W", "name": "Roof", "parent": root}));
        for (id, wbs) in [("A10", root.as_str()), ("A20", &root), ("B10", "W")] {
            run(&mut s, json!({"command": "upsert_activity", "previous_id": null, "id": id, "name": id, "wbs": wbs, "duration_hours": 16}));
        }
        assert!(indent(s.document(), None, &ids(&["A10"])).unwrap_err().contains("there is none here"));
        assert!(indent(s.document(), Some("B10"), &ids(&["A20"])).unwrap_err().contains("there is none here"), "one under another element is not above it");
        assert!(indent(s.document(), Some("A10"), &ids(&["A20", "B10"])).unwrap_err().contains("under one WBS element"));
        assert!(outdent(s.document(), &[]).unwrap_err().contains("Select one or more"));
    }
}
