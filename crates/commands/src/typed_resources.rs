//! The Resources cell of the activity table as people write it in Microsoft Project: "Carpenter, Crew[50%], Concrete[20 m3]". A person
//! or a machine works the whole duration unless brackets say how much of it; a material has its amount in them. `written` is what
//! the cell's editor opens with, `changes` is what a typed cell asks for: assignments to add, to change and to take away, the rest
//! left alone. A name nobody has is a new resource, as there; the review shows it before anything is saved.
use crate::{Command, Result};
use sam_domain::{assignments::ResourceAssignment, resource_details::{self, Edit, Record}, schedule::Activity, workspace::{LocalResource, ProjectDocument, ResourceType}};
use std::collections::{BTreeSet, HashMap};

/// How much of a resource: hundredths of a percent of the duration, or an amount of a material and its unit.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Much { Share(i64), Amount { amount: String, unit: String } }

const WHOLE: i64 = 100_00;

/// "0.5", "12", "33.33" in hundredths; a comma may be the decimal sign. More places are rounded.
fn hundredths(text: &str) -> Option<i64> {
    let text = text.trim().replace(',', ".");
    let (whole, part) = text.split_once('.').unwrap_or((&text, ""));
    if whole.is_empty() && part.is_empty() || !(whole.bytes().chain(part.bytes())).all(|b| b.is_ascii_digit()) || whole.len() > 9 { return None; }
    let digit = |n: usize| part.as_bytes().get(n).map_or(0, |b| i64::from(b - b'0'));
    Some(whole.parse::<i64>().unwrap_or(0) * 100 + digit(0) * 10 + digit(1) + i64::from(digit(2) >= 5))
}

fn plain(hundredths: i64) -> String {
    let (whole, part) = (hundredths / 100, hundredths % 100);
    if part == 0 { whole.to_string() } else { format!("{whole}.{part:02}").trim_end_matches('0').to_owned() }
}

/// Hours of work of `share` over `minutes`, to four places.
fn hours(minutes: i64, share: i64) -> String {
    let tens = (i128::from(minutes) * i128::from(share) * 10_000 + 300_000) / 600_000;
    let (whole, part) = (tens / 10_000, tens % 10_000);
    if part == 0 { whole.to_string() } else { format!("{whole}.{part:04}").trim_end_matches('0').to_owned() }
}

/// The share of the duration that `planned` hours are.
fn share(planned: &str, minutes: i64) -> Option<i64> {
    let planned: f64 = planned.parse().ok()?;
    (minutes > 0).then(|| (planned * 60. / minutes as f64 * WHOLE as f64).round() as i64)
}

/// The project's resources, read once for all cells of a table. `doc` is the project as its resources are shown
/// (`resource_copy::view_document`).
pub struct Resources<'a> {
    by_id: HashMap<&'a str, &'a LocalResource>,
    /// The unit a material is counted in.
    units: HashMap<String, String>,
    /// The materials of each activity: resource, amount, unit.
    materials: HashMap<String, Vec<(String, String, String)>>,
}

impl<'a> Resources<'a> {
    pub fn of(doc: &'a ProjectDocument) -> Self {
        let (mut units, mut materials) = (HashMap::new(), HashMap::<String, Vec<_>>::new());
        for record in resource_details::read(doc).unwrap_or_default() {
            match record {
                Record::Material { resource_id, base_unit, .. } => { units.insert(resource_id, base_unit); }
                Record::MaterialAssignment { activity_id, resource_id, unit, planned, .. } => materials.entry(activity_id).or_default().push((resource_id, planned, unit)),
                _ => {}
            }
        }
        Self { by_id: doc.resource_directory.iter().map(|r| (r.id.as_str(), r)).collect(), units, materials }
    }

    /// Each resource of the activity: its ID, its name, how much of it.
    fn there(&self, a: &Activity) -> Vec<(String, String, Much)> {
        let minutes = i64::from(a.duration_hours.minutes());
        let name = |id: &str| self.by_id.get(id).map_or_else(|| id.to_owned(), |r| r.name.clone());
        let mut out: Vec<(String, String, Much)> = Vec::new();
        for row in a.resources.iter().filter(|v| ResourceAssignment::recognized(v)).filter_map(|v| ResourceAssignment::read(v).ok()) {
            if out.iter().any(|(id, ..)| *id == row.resource_id) { continue; }
            let share = share(&row.planned_units_hours, minutes).unwrap_or(WHOLE);
            out.push((row.resource_id.clone(), name(&row.resource_id), Much::Share(share)));
        }
        for (id, amount, unit) in self.materials.get(&a.id).into_iter().flatten() {
            out.push((id.clone(), name(id), Much::Amount { amount: amount.clone(), unit: unit.clone() }));
        }
        out
    }

    /// "Carpenter, Crew[50%], Concrete[20 m3]".
    pub fn written(&self, a: &Activity) -> String {
        let parts: Vec<String> = self.there(a).into_iter().map(|(_, name, much)| match much {
            Much::Share(WHOLE) => name,
            Much::Share(share) => format!("{name}[{}%]", plain(share)),
            Much::Amount { amount, unit } => format!("{name}[{amount} {unit}]"),
        }).collect();
        // A name with a comma of its own keeps whole when the list is parted by semicolons.
        parts.join(if parts.iter().any(|part| part.contains(',')) { "; " } else { ", " })
    }
}

/// The list's parts; what stands in brackets is not parted.
fn parts(typed: &str) -> Vec<&str> {
    let by = if typed.contains(';') { ';' } else { ',' };
    let (mut out, mut from, mut deep) = (Vec::new(), 0, 0usize);
    for (at, c) in typed.char_indices() {
        match c { '[' => deep += 1, ']' => deep = deep.saturating_sub(1), _ => {} }
        if c == by && deep == 0 { out.push(&typed[from..at]); from = at + c.len_utf8(); }
    }
    out.push(&typed[from..]);
    out.into_iter().map(str::trim).filter(|part| !part.is_empty()).collect()
}

/// An ID for a new resource: its name in capitals, as short as an ID is, and a number where that is taken.
fn new_id(name: &str, taken: &BTreeSet<String>) -> String {
    let plain: String = name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_uppercase).take(12).collect();
    let plain = if plain.is_empty() { "RESOURCE".to_owned() } else { plain };
    if !taken.contains(&plain) { return plain; }
    (2..).map(|n| format!("{plain}{n}")).find(|id| !taken.contains(id)).unwrap_or(plain)
}

/// What `typed` in the Resources cell of `a` changes; nothing when it says what is there. `doc` as for `Resources`.
pub fn changes(doc: &ProjectDocument, a: &Activity, typed: &str) -> Result<Vec<Command>> {
    let resources = Resources::of(doc);
    let had = resources.there(a);
    let mut taken: BTreeSet<String> = doc.resource_directory.iter().map(|r| r.id.to_uppercase()).collect();
    let (mut wanted, mut people): (Vec<(String, Much)>, Vec<Command>) = (Vec::new(), Vec::new());
    for one in parts(typed) {
        let (name, inside) = match one.strip_suffix(']').and_then(|open| open.rsplit_once('[')) {
            Some((name, inside)) => (name.trim(), Some(inside.trim())),
            None if one.contains('[') => return Err(format!("{one} has a bracket too few. Write it like Crew[50%].")),
            None => (one, None),
        };
        if name.is_empty() { return Err(format!("{one} names no resource. Write it like Crew[50%].")); }
        let same = |text: &str| text.trim().to_uppercase() == name.to_uppercase();
        let mut found = doc.resource_directory.iter().filter(|r| same(&r.name));
        let known = match (found.next(), found.next()) {
            (Some(_), Some(_)) => doc.resource_directory.iter().find(|r| same(&r.id)).map(Some)
.ok_or_else(|| format!("More than one resource is called {name}. Write the ID of the one you mean."))?,
            (Some(one), None) => Some(one),
            _ => doc.resource_directory.iter().find(|r| same(&r.id)),
        };
        let material = known.is_some_and(|r| r.resource_type == ResourceType::Material);
        let unread = || format!("The brackets in {one} could not be read. Write how much of the time, like Crew[50%], or how much of a material, like Concrete[20].");
        let much = match (inside, known) {
            (inside, Some(r)) if material => {
                // The amount, and its unit where somebody writes it: "20 m3".
                let (amount, unit) = inside.unwrap_or("1").split_once(char::is_whitespace).unwrap_or((inside.unwrap_or("1"), ""));
                let before = had.iter().find_map(|(id, _, much)| match much { Much::Amount { unit, .. } if *id == r.id => Some(unit.clone()), _ => None });
                let unit = Some(unit.trim().to_owned()).filter(|unit| !unit.is_empty()).or(before).or_else(|| resources.units.get(&r.id).cloned())
.ok_or_else(|| format!("{name} has no unit of measure yet. Give it one in the Resources window first."))?;
                Much::Amount { amount: hundredths(amount).filter(|n| *n > 0).map(plain).ok_or_else(unread)?, unit }
            }
            (None, _) => Much::Share(WHOLE),
            (Some(text), _) => Much::Share(match text.strip_suffix('%') {
                Some(percent) => hundredths(percent),
                // "Crew[2]" is two of them.
                None => hundredths(text).map(|n| n * 100),
            }.filter(|share| *share > 0).ok_or_else(unread)?),
        };
        let id = match known {
            Some(r) => r.id.clone(),
            None => {
                let id = new_id(name, &taken);
                taken.insert(id.clone());
                people.push(Command::AddResource { id: id.clone(), name: name.to_owned(), resource_type: ResourceType::Labor });
                id
            }
        };
        if wanted.iter().any(|(there, _)| *there == id) { return Err(format!("{name} is there twice.")); }
        wanted.push((id, much));
    }
    let minutes = i64::from(a.duration_hours.minutes());
    let activity_id = || a.id.clone();
    let mut out: Vec<Command> = had.iter().filter(|(id, ..)| !wanted.iter().any(|(there, _)| there == id)).map(|(id, _, much)| match much {
        Much::Share(_) => Command::RemoveResourceAssignment { activity_id: activity_id(), resource_id: id.clone() },
        Much::Amount { .. } => Command::EditResourceDetails { edit: Edit::Remove { key: format!("quantity:{}:{id}", a.id) } },
    }).collect();
    out.append(&mut people);
    for (id, much) in wanted {
        let before = had.iter().find(|(there, ..)| *there == id).map(|(_, _, much)| much);
        if before == Some(&much) { continue; }
        let replace = before.is_some();
        out.push(match much {
            Much::Share(share) => {
                let (units, activity_id, resource_id) = (hours(minutes, share), activity_id(), id);
                if replace { Command::EditResourceAssignment { activity_id, resource_id, planned_units_hours: units.clone(), remaining_units_hours: units } }
                    else { Command::AddResourceAssignment { activity_id, resource_id, planned_units_hours: units.clone(), remaining_units_hours: units } }
            }
            Much::Amount { amount, unit } => Command::EditResourceDetails { edit: Edit::Save {
                record: Record::MaterialAssignment { activity_id: activity_id(), resource_id: id, unit, planned: amount.clone(), actual: "0".into(), remaining: amount }, replace,
            } },
        });
    }
    if !out.is_empty() && a.status != "not_started" {
        return Err("This activity has started. Change its resources in Activity Details > Resources, with the hours done and left.".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Session, new_document};
    use serde_json::json;

    /// As the window does it: what is reviewed goes through its review.
    fn run(s: &mut Session, commands: Vec<Command>) {
        match s.route_all_for_review(commands.clone(), false).unwrap() {
            crate::ReviewRoute::Review(preview) => s.apply_review_preview(preview).unwrap(),
            crate::ReviewRoute::Direct => s.execute_all(commands).unwrap(),
        }
    }
    fn session() -> Session {
        let mut s = Session::new(new_document("P", "Resources", "2027-01-04 08:00").unwrap()).unwrap();
        for v in [json!({"command": "upsert_activity", "previous_id": null, "id": "A", "name": "Frame", "wbs": "ROOT", "duration_hours": 40}),
            json!({"command": "add_resource", "id": "CREW", "name": "Crew", "resource_type": "labor"}),
            json!({"command": "add_resource", "id": "CONC", "name": "Concrete", "resource_type": "material"}),
            json!({"command": "edit_resource_details", "edit": {"operation": "save", "record": {"kind": "sam_material_units_v1", "resource_id": "CONC", "base_unit": "m3", "units": [], "price_per_base_unit": null}, "replace": false}})] {
            run(&mut s, vec![serde_json::from_value(v).unwrap()]);
        }
        s
    }
    fn typed(s: &mut Session, text: &str) -> Result<usize> {
        let commands = changes(s.document(), &s.document().input.activities[0].clone(), text)?;
        let many = commands.len();
        if many > 0 { run(s, commands); }
        Ok(many)
    }
    fn cell(s: &Session) -> String { Resources::of(s.document()).written(&s.document().input.activities[0]) }
    fn planned(s: &Session, resource: &str) -> String {
        s.document().input.activities[0].resources.iter().filter_map(|v| ResourceAssignment::read(v).ok()).find(|r| r.resource_id == resource).unwrap().planned_units_hours
    }

    #[test]
    fn a_resources_cell_is_read_as_it_is_written() {
        let mut s = session();
        assert_eq!(typed(&mut s, "crew[50%], Concrete[20], Site Carpenter"), Ok(4), "three resources, and somebody new");
        assert_eq!(cell(&s), "Crew[50%], Site Carpenter, Concrete[20 m3]");
        assert_eq!((planned(&s, "CREW").as_str(), planned(&s, "SITECARPENTE").as_str()), ("20", "40"));
        // What the cell shows, typed again, changes nothing.
        let shown = cell(&s);
        assert_eq!(typed(&mut s, &shown), Ok(0));
        assert_eq!((typed(&mut s, "Crew[50%], Site Carpenter, Concrete[25]"), cell(&s).as_str()), (Ok(1), "Crew[50%], Site Carpenter, Concrete[25 m3]"));
        // One more of them, one gone, the third left alone; two of a resource are 200%.
        assert_eq!(typed(&mut s, "CREW[2]; Site Carpenter"), Ok(2));
        assert_eq!((cell(&s).as_str(), planned(&s, "CREW").as_str()), ("Crew[200%], Site Carpenter", "80"));
        assert_eq!(typed(&mut s, "Crew[33.33%], Site Carpenter"), Ok(1));
        assert_eq!((cell(&s).as_str(), planned(&s, "CREW").as_str()), ("Crew[33.33%], Site Carpenter", "13.332"));
        assert_eq!(typed(&mut s, ""), Ok(2));
        assert_eq!(cell(&s), "");
        // One step to undo for a whole cell.
        assert!(s.undo());
        assert_eq!(cell(&s), "Crew[33.33%], Site Carpenter");
    }

    #[test]
    fn what_cannot_be_read_says_why_and_changes_nothing() {
        let mut s = session();
        for (text, why) in [("Crew[lots]", "could not be read"), ("Crew[50%", "bracket too few"), ("[50%]", "names no resource"), ("Crew, crew[50%]", "there twice"), ("Crew[0%]", "could not be read")] {
            let said = typed(&mut s, text).unwrap_err();
            assert!(said.contains(why), "{text}: {said}");
        }
        assert_eq!(cell(&s), "");
        // Two of one name: the ID says which.
        for id in ["RIG1", "RIG2"] {
            run(&mut s, vec![serde_json::from_value(json!({"command": "add_resource", "id": id, "name": "Rig", "resource_type": "nonlabor"})).unwrap()]);
        }
        assert!(typed(&mut s, "Rig").unwrap_err().contains("More than one resource is called Rig"));
        assert_eq!((typed(&mut s, "rig2[25%]"), cell(&s).as_str()), (Ok(1), "Rig[25%]"));
    }
}
