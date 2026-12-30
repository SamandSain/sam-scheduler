//! The Predecessors and Successors cells of the activity table as people write them in a planning program: "A1010, A1020SS+2d, 7".
//! `written` is what a cell shows and what its editor opens with, `changes` is what a typed cell asks for: links to add, to
//! change and to take away, the rest left alone. Who comes before is an Activity ID, or the number of a line of the table when
//! no activity is called that (somebody from Microsoft Project types line numbers). The words for the four kinds and for the
//! lengths of time are those of a pasted table (pasted_rows.rs), in every language SAM speaks.
use crate::{Command, Result, pasted_rows::{Found, Tie, Unit, tie}};
use sam_domain::{schedule::{Calendar, Relationship, SignedHours}, workspace::ProjectDocument};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Which of the two cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side { Predecessors, Successors }

impl Side {
    fn own(self, r: &Relationship) -> &str { match self { Self::Predecessors => &r.successor, Self::Successors => &r.predecessor } }
    fn other(self, r: &Relationship) -> &str { match self { Self::Predecessors => &r.predecessor, Self::Successors => &r.successor } }
    /// The activity before and the one after.
    fn pair(self, own: &str, other: &str) -> (String, String) {
        match self { Self::Predecessors => (other.to_owned(), own.to_owned()), Self::Successors => (own.to_owned(), other.to_owned()) }
    }
}

/// "+2d", "-4h", "+1.5d"; nothing for no lag. Days are the project calendar's, as a typed lag is read.
fn lag_text(lag: SignedHours, calendar: &Calendar) -> String {
    let (minutes, day) = (i64::from(lag.minutes()), i64::from(calendar.hours_per_day.minutes()));
    if minutes == 0 { return String::new(); }
    let (sign, minutes) = (if minutes < 0 { '-' } else { '+' }, minutes.abs());
    if day > 0 && minutes % day == 0 { return format!("{sign}{}d", minutes / day); }
    if day > 0 && minutes * 10 % day == 0 { return format!("{sign}{}.{}d", minutes / day, minutes * 10 / day % 10); }
    if minutes % 60 == 0 { format!("{sign}{}h", minutes / 60) } else { format!("{sign}{minutes}min") }
}

/// One neighbour: its ID, and how it is tied where that is not simply finish to start.
pub(crate) fn part(doc: &ProjectDocument, other: &str, kind: &str, lag: SignedHours) -> String {
    let lag = lag_text(lag, &doc.input.calendar);
    if kind == "FS" && lag.is_empty() { return other.to_owned(); }
    // "PIER SS" and not "PIERSS"; and where another activity is called A1SS, "A1 SS".
    let apart = other.ends_with(char::is_alphabetic) || doc.activity_names.contains_key(&format!("{other}{kind}"));
    format!("{other}{}{kind}{lag}", if apart { " " } else { "" })
}

/// What the cell of activity `id` holds, by the neighbours' IDs.
pub fn written(doc: &ProjectDocument, id: &str, side: Side) -> String {
    let mut parts: Vec<(&str, String)> = doc.input.relationships.iter().filter(|r| side.own(r) == id)
.map(|r| (side.other(r), part(doc, side.other(r), &r.relationship_type, r.lag_hours))).collect::<BTreeSet<_>>().into_iter().collect();
    // In the order the table shows them.
    parts.sort_by(|a, b| sam_domain::layouts::compare_ids(a.0, b.0));
    parts.into_iter().map(|(_, text)| text).collect::<Vec<_>>().join(", ")
}

/// What `typed` in the cell of activity `id` changes; nothing when it says what is there. `line` gives the activity on a
/// numbered line of the table.
pub fn changes(doc: &ProjectDocument, id: &str, side: Side, typed: &str, line: impl Fn(usize) -> Option<String>) -> Result<Vec<Command>> {
    let mut had: BTreeMap<&str, Vec<(&str, SignedHours)>> = BTreeMap::new();
    for r in doc.input.relationships.iter().filter(|r| side.own(r) == id) { had.entry(side.other(r)).or_default().push((&r.relationship_type, r.lag_hours)); }
    if let Some(odd) = had.keys().find(|other| other.contains([',', ';'])) {
        return Err(format!("The ID {odd} has a comma, which parts the IDs here. Change this in Activity Details > Relationships."));
    }
    let there: HashMap<String, &String> = doc.activity_names.keys().map(|id| (id.to_uppercase(), id)).collect();
    let find = |name: &str| there.get(&name.to_uppercase()).map(|id| (*id).clone()).or_else(|| line(name.parse().ok()?)).map(Found::Here);
    let mut wanted: BTreeMap<String, Vec<(&str, SignedHours)>> = BTreeMap::new();
    // Where a comma is the decimal sign, the list is parted by semicolons: "3FS+2,5d; 4".
    let by = if typed.contains(';') { ';' } else { ',' };
    for one in typed.split(by).map(str::trim).filter(|one| !one.is_empty()) {
        match tie(one, &find, |lag| Unit::Days.lag(lag, &doc.input.calendar)) {
            Tie::Is(Found::Here(other), _, _) if other == id => return Err(format!("{one} is this activity itself.")),
            Tie::Is(Found::Here(other), kind, lag) => wanted.entry(other).or_default().push((kind, lag)),
            Tie::Lag => return Err(format!("The lag in {one} could not be read. Write it like FS+2d or SS-4h.")),
            Tie::Is(Found::Row(_), _, _) | Tie::Nobody => return Err(format!("{one} is no Activity ID and no line of the table. Write it like A1010, A1020SS+2d.")),
        }
    }
    let (mut gone, mut changed, mut new) = (Vec::new(), Vec::new(), Vec::new());
    let everybody: BTreeSet<&str> = had.keys().copied().chain(wanted.keys().map(String::as_str)).collect();
    for other in everybody {
        let (mut before, mut after) = (had.get(other).cloned().unwrap_or_default(), wanted.get(other).cloned().unwrap_or_default());
        before.sort_unstable();
        after.sort_unstable();
        if before == after { continue; }
        let (predecessor, successor) = side.pair(id, other);
        match (before.len(), after.as_slice()) {
            (1, []) => gone.push(Command::Unlink { predecessor, successor }),
            (1, [(kind, lag)]) => changed.push(Command::SetRelationshipPrecise { predecessor, successor, relationship_type: (*kind).to_owned(), lag_hours: *lag }),
            (0, [(kind, lag)]) => new.push(Command::AddRelationshipPrecise { predecessor, successor, relationship_type: (*kind).to_owned(), lag_hours: *lag }),
            _ => return Err(format!("More than one relationship between {predecessor} and {successor}: change that in Activity Details > Relationships.")),
        }
    }
    gone.extend(changed);
    gone.extend(new);
    Ok(gone)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Session, new_document};
    use serde_json::json;

    fn session(ids: &[&str]) -> Session {
        let mut s = Session::new(new_document("P", "Links", "2027-01-04 08:00").unwrap()).unwrap();
        for id in ids { s.execute(serde_json::from_value(json!({"command": "upsert_activity", "previous_id": null, "id": id, "name": id, "wbs": "ROOT", "duration_hours": 40})).unwrap()).unwrap(); }
        s
    }
    fn typed(s: &mut Session, id: &str, side: Side, text: &str) -> Result<usize> {
        let lines: Vec<String> = s.document().input.activities.iter().map(|a| a.id.clone()).collect();
        // Line 1 is the project's own band.
        let commands = changes(s.document(), id, side, text, |n| lines.get(n.checked_sub(2)?).cloned())?;
        let many = commands.len();
        for command in commands { s.execute(command).unwrap(); }
        Ok(many)
    }

    #[test]
    fn a_cell_is_read_as_it_is_written() {
        let mut s = session(&["A1000", "A1010", "A1020", "A1030"]);
        let before = Side::Predecessors;
        assert_eq!(typed(&mut s, "A1030", before, "A1000, a1010ss+2d, A1020 FF - 4h"), Ok(3));
        assert_eq!(written(s.document(), "A1030", before), "A1000, A1010SS+2d, A1020FF-0.5d");
        assert_eq!(written(s.document(), "A1010", Side::Successors), "A1030SS+2d");
        // What the cell shows, typed again, changes nothing.
        let shown = written(s.document(), "A1030", before);
        assert_eq!(typed(&mut s, "A1030", before, &shown), Ok(0));
        // One is gone, one has another lag, one is new; A1000 is left alone.
        assert_eq!(typed(&mut s, "A1030", before, "A1000; A1010SS+1,5d"), Ok(2));
        assert_eq!(written(s.document(), "A1030", before), "A1000, A1010SS+1.5d");
        assert_eq!(typed(&mut s, "A1000", Side::Successors, "A1010, A1030"), Ok(1));
        assert_eq!(written(s.document(), "A1010", before), "A1000");
        assert_eq!(typed(&mut s, "A1030", before, "  "), Ok(2));
        assert_eq!(written(s.document(), "A1030", before), "");
    }

    #[test]
    fn line_numbers_and_ids_that_look_like_them() {
        let mut s = session(&["A1000", "A1010", "3"]);
        // Line 2 is A1000. "3" is an activity's own ID, which comes before the line of that number.
        assert_eq!(typed(&mut s, "A1010", Side::Predecessors, "2SS+1w, 3"), Ok(2));
        assert_eq!(written(s.document(), "A1010", Side::Predecessors), "3, A1000SS+5d");
        // An ID that ends like a kind of link, or in a letter, is kept apart from it.
        let mut s = session(&["A1", "A1SS", "PIER", "DECK"]);
        assert_eq!(typed(&mut s, "DECK", Side::Predecessors, "A1 SS, A1SS, PIER SS+90min"), Ok(3));
        assert_eq!(written(s.document(), "DECK", Side::Predecessors), "A1 SS, A1SS, PIER SS+90min");
        let shown = written(s.document(), "DECK", Side::Predecessors);
        assert_eq!(typed(&mut s, "DECK", Side::Predecessors, &shown), Ok(0));
    }

    #[test]
    fn what_cannot_be_read_changes_nothing_and_says_why() {
        let mut s = session(&["A1000", "A1010"]);
        for (text, says) in [("A1010", "is this activity itself"), ("A1000FS+soon", "The lag in A1000FS+soon could not be read"), ("B7", "B7 is no Activity ID and no line of the table"),
            ("99", "99 is no Activity ID"), ("A1000, A1000SS", "More than one relationship between A1000 and A1010")] {
            let said = typed(&mut s, "A1010", Side::Predecessors, text).unwrap_err();
            assert!(said.contains(says), "{text}: {said}");
        }
        assert!(s.document().input.relationships.is_empty());
    }
}
