//! Exercises for a class, on SAM's own server: a teacher puts up a project, everybody who starts it gets a copy of their own and
//! hands a version of it in, and `compare` says how that version differs from the teacher's answer. The server's side is
//! apps/server/src/exercises.rs, the window apps/desktop/src/exercises_ui.rs.
use crate::{Result, schedule_comparison::{self as comparison, Request, Side, SideRef}, version_changes::Row};
use sam_domain::{schedule::Relationship, workspace::{ProjectDocument, ProjectState}};
use sam_lang::{tr, trs};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The rows kept of one comparison; the counts are of all of them.
pub const MOST_ROWS: usize = 200;
/// Goes up when `compare` answers differently, so what a server kept of it is worked out again.
pub const FORMAT: i32 = 1;

/// How the class works on an exercise.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Way {
    /// Everybody has a copy of their own.
    #[default]
    Alone,
    /// The people of a group have one copy together; who is in no group works alone.
    Groups,
    /// The whole class has one copy together.
    Everybody,
}

impl Way {
    pub const ALL: [Way; 3] = [Way::Alone, Way::Groups, Way::Everybody];
    pub fn label(self) -> &'static str { match self { Self::Alone => "Alone", Self::Groups => "In groups", Self::Everybody => "Everybody" } }
    pub fn id(self) -> &'static str { match self { Self::Alone => "alone", Self::Groups => "groups", Self::Everybody => "everybody" } }
    pub fn parse(id: &str) -> Option<Self> { Self::ALL.into_iter().find(|way| way.id() == id) }
    fn is_alone(&self) -> bool { *self == Self::Alone }
}

/// The class this server is for, as the person who asks may see it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Class {
    pub school: String,
    /// Empty when it was not said.
    pub course: String,
    /// Whoever asks may share what they made: by link, by email, by phone.
    pub links: bool,
    /// The students may make projects of their own.
    pub own_projects: bool,
}

impl Class {
    /// What stands on every print and in every file that leaves the class.
    pub fn mark(&self) -> String {
        if self.course.is_empty() { trs(format!("Made in class at {}", self.school)) } else { trs(format!("Made in class at {}: {}", self.school, self.course)) }
    }
}

/// The topic of the project's notebook that says where a project was made. It goes along in every file, whichever program opens it.
pub const MARK_TOPIC: &str = "Made in class";

/// Where a project was made, when that was in a class.
pub fn mark_of(doc: &ProjectDocument) -> Option<String> {
    let notes = &doc.project_record.as_ref()?.options.notebook;
    notes.iter().find(|note| note.topic == MARK_TOPIC).map(|note| sam_domain::rich_text::to_plain(&note.html)).map(|text| text.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|text| !text.is_empty())
}

/// Writes it into the project's notebook. A mark and no lock: whoever may change the project may take it out.
pub fn put_mark(doc: &mut ProjectDocument, mark: &str) -> Result<()> {
    let mut details = crate::project_record::Details::of(doc);
    let html = sam_domain::rich_text::from_plain(mark);
    let notes = &mut details.record.options.notebook;
    match notes.iter_mut().find(|note| note.topic.eq_ignore_ascii_case(MARK_TOPIC)) {
        Some(note) => note.html = html,
        None => notes.push(sam_domain::project_options::NotebookTopic { topic: MARK_TOPIC.into(), html }),
    }
    crate::project_record::apply(doc, details)
}

/// An exercise as the person who asks may see it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Exercise {
    pub id: i64,
    pub name: String,
    /// Who put it up.
    pub by: String,
    /// It can be started and handed in.
    pub open: bool,
    #[serde(default, skip_serializing_if = "Way::is_alone")]
    pub way: Way,
    /// The others whoever asks works on it with, by name. Empty: alone, or with the whole class.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub with: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub yours: Option<Yours>,
    /// Only for teachers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub teaching: Option<Teaching>,
}

/// The copy of whoever asks.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Yours {
    pub project: String,
    /// UTC.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handed_in: Option<String>,
    /// Saved again since it was handed in.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub changed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Teaching {
    /// The project everybody gets a copy of; none when it was deleted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
    pub started: i64,
    pub handed_in: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Exercises {
    /// Whoever asks can put exercises up and see what was handed in.
    pub teacher: bool,
    pub exercises: Vec<Exercise>,
    /// None on a company's server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<Class>,
}

/// Somebody of the class, for the teacher who makes the groups.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    pub account: String,
    pub name: String,
    /// The group in this exercise; none: alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<u32>,
    /// May share by link, by email and by phone. For the whole class, not for one exercise.
    #[serde(default)]
    pub links: bool,
    /// Has started this exercise, alone or with the group.
    #[serde(default)]
    pub started: bool,
}

/// Who works with whom on one exercise.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Groups {
    pub exercise: i64,
    pub way: Way,
    /// Somebody has started, so the way stays.
    pub begun: bool,
    pub members: Vec<Member>,
}

/// One thing somebody did in a copy: the versions they saved one after the other, before somebody else saved.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Did {
    pub account: String,
    pub name: String,
    /// UTC, of the last of these versions.
    pub at: String,
    /// How many versions.
    pub saves: usize,
    /// How many things they changed, and the first of them.
    pub changes: usize,
    pub rows: Vec<Row>,
}

/// Who did what in one copy, the newest first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Work {
    pub project: String,
    pub did: Vec<Did>,
    /// Not worked out yet: ask again.
    pub waiting: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    /// Puts one up, or changes the one with this number.
    Save { id: Option<i64>, name: String, start: String, answer: Option<String> },
    Open { id: i64, open: bool },
    Remove { id: i64 },
    /// Makes the copy of whoever asks.
    Start { id: i64 },
    /// Hands in the project as it is saved now.
    HandIn { project: String },
    /// How the class works on it. Only until somebody has started.
    Way { id: i64, way: Way },
    /// Puts somebody into a group of an exercise, or into none.
    Group { id: i64, account: String, group: Option<u32> },
    /// Groups of about this many, made by chance from everybody who has not started.
    Mix { id: i64, size: u32 },
    /// Whether a student may send links; everybody when no account is named.
    Links { account: Option<String>, on: bool },
    /// Whether the students may make projects of their own.
    OwnProjects { on: bool },
}

/// The largest number of a group, and the most people `Mix` puts into one.
pub const MOST_GROUPS: u32 = 500;
pub const MOST_TOGETHER: u32 = 50;

/// Shares `people` out into groups of about `size`, none with only one person where that can be helped: nine people in groups of four are a
/// four and a five, not a group of one. `order` is the people by chance; the answer has a group number, from 1, for each.
pub fn mixed(people: usize, size: u32) -> Vec<u32> {
    let size = (size.clamp(2, MOST_TOGETHER)) as usize;
    let mut groups = ((people + size / 2) / size).clamp(1, MOST_GROUPS as usize);
    while groups > 1 && people / groups < 2 { groups -= 1; }
    (0..people).map(|at| (at % groups) as u32 + 1).collect()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changed {
    pub exercises: Exercises,
    pub message: String,
    /// The project to open, after `Start`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// Who works with whom now, after a change of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub groups: Option<Groups>,
}

/// One person of the class, for the teacher.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Student {
    pub account: String,
    pub name: String,
    /// None: not started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// UTC.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handed_in: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub changed: bool,
    /// None while the server has not come to it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub found: Option<Found>,
    /// The group whose copy it is; 0 for the whole class, none for somebody who works alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<u32>,
    /// The versions this person saved in the copy, and when the last one was (UTC).
    #[serde(default)]
    pub saves: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Results {
    pub exercise: Exercise,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer_finish: Option<String>,
    pub students: Vec<Student>,
    /// Handed in and not compared yet: ask again.
    pub waiting: usize,
}

/// What was handed in, beside the answer.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Found {
    /// The project finish; none when it was not scheduled after its last change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finish: Option<String>,
    /// None without an answer to compare with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub different: Option<Different>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Different {
    /// How many of each kind, in the order of `Kind`.
    pub counts: Vec<(Kind, usize)>,
    /// Before is the answer, after what was handed in.
    pub rows: Vec<Row>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind { Activity, Relationship, Duration, Constraint, Calendar, Type, Resource, Progress, Wbs, Name, ProjectDate }

impl Kind {
    fn said(self, n: usize) -> String {
        let one = match self {
            Self::Activity => "1 activity", Self::Relationship => "1 relationship", Self::Duration => "1 duration", Self::Constraint => "1 constraint",
            Self::Calendar => "1 calendar", Self::Type => "1 activity type", Self::Resource => "1 resource assignment", Self::Progress => "1 progress update",
            Self::Wbs => "1 WBS place", Self::Name => "1 name", Self::ProjectDate => "1 project date",
        };
        if n == 1 { return tr(one).to_owned(); }
        trs(match self {
            Self::Activity => format!("{n} activities"), Self::Relationship => format!("{n} relationships"), Self::Duration => format!("{n} durations"),
            Self::Constraint => format!("{n} constraints"), Self::Calendar => format!("{n} calendars"), Self::Type => format!("{n} activity types"),
            Self::Resource => format!("{n} resource assignments"), Self::Progress => format!("{n} progress updates"), Self::Wbs => format!("{n} WBS places"),
            Self::Name => format!("{n} names"), Self::ProjectDate => format!("{n} project dates"),
        })
    }
}

impl Different {
    /// "2 relationships, 1 name", or "nothing".
    pub fn words(&self) -> String {
        if self.counts.is_empty() { return tr("nothing").to_owned(); }
        self.counts.iter().map(|(kind, n)| kind.said(*n)).collect::<Vec<_>>().join(", ")
    }
}

/// The fields of an activity that are compared, each with what it counts as.
const FIELDS: [(&str, Kind); 11] = [
    ("Activity Name", Kind::Name), ("Original Duration", Kind::Duration), ("Remaining Duration", Kind::Duration), ("Constraints", Kind::Constraint),
    ("Calendar", Kind::Calendar), ("Activity Type", Kind::Type), ("Resource Assignments", Kind::Resource), ("Actual Start", Kind::Progress),
    ("Actual Finish", Kind::Progress), ("Physical % Complete", Kind::Progress), ("Expected Finish", Kind::Progress),
];
const PROJECT: [&str; 3] = ["Planned Start", "Data Date", "Must Finish By"];
const RELATIONSHIP: &str = "Relationship";
const WBS: &str = "WBS";

/// A name without what does not make it another one: capital letters and spaces.
fn plain(name: &str) -> String { name.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase() }

/// For each activity handed in, the activity of the answer it stands for: the one with the same name where that name is there
/// once on both sides, else the one with the same ID. A class numbers its activities in its own order.
fn matched(answer: &ProjectDocument, handed: &ProjectDocument) -> BTreeMap<String, String> {
    fn named(doc: &ProjectDocument) -> BTreeMap<String, Option<&str>> {
        let mut names = BTreeMap::new();
        for a in &doc.input.activities {
            let Some(name) = doc.activity_names.get(&a.id).map(|name| plain(name)).filter(|name| !name.is_empty()) else { continue };
            names.entry(name).and_modify(|once| *once = None).or_insert(Some(a.id.as_str()));
        }
        names
    }
    let theirs = named(handed);
    let mut same: BTreeMap<String, String> = named(answer).into_iter().filter_map(|(name, id)| Some((theirs.get(&name).copied()??.to_owned(), id?.to_owned()))).collect();
    let taken: BTreeSet<String> = same.values().cloned().collect();
    let ids: BTreeSet<&str> = answer.input.activities.iter().map(|a| a.id.as_str()).filter(|id| !taken.contains(*id)).collect();
    for a in &handed.input.activities {
        if !same.contains_key(&a.id) && ids.contains(a.id.as_str()) { same.insert(a.id.clone(), a.id.clone()); }
    }
    same
}

/// The WBS elements an activity stands under, by name and without the project itself.
fn place(doc: &ProjectDocument, wbs: &str) -> String {
    let parents: BTreeMap<&str, Option<&str>> = doc.input.wbs.iter().map(|w| (w.id.as_str(), w.parent.as_deref())).collect();
    let (mut at, mut names) = (Some(wbs), Vec::new());
    while let Some(id) = at && names.len() <= parents.len() {
        let parent = parents.get(id).copied().flatten();
        if parent.is_some() { names.push(doc.wbs_names.get(id).map_or(id, String::as_str)); }
        at = parent;
    }
    names.reverse();
    names.join(" / ")
}

/// "Pour footings FS +8 h": the predecessor by name, because the numbers may differ.
fn relation(doc: &ProjectDocument, r: &Relationship) -> String {
    let name = doc.activity_names.get(&r.predecessor).filter(|name| !name.trim().is_empty()).unwrap_or(&r.predecessor);
    let lag = format!("{:+}", r.lag_hours);
    if matches!(lag.as_str(), "+0" | "-0") { format!("{name} {}", r.relationship_type) } else { format!("{name} {} {lag} h", r.relationship_type) }
}

/// How `handed` differs from `answer`: what is planned, not the dates that follow from it.
fn different(answer: &ProjectDocument, handed: &ProjectDocument) -> Result<Different> {
    let same = matched(answer, handed);
    // An activity that is not in the answer keeps an ID of its own there.
    let known: BTreeSet<&str> = answer.input.activities.iter().map(|a| a.id.as_str()).collect();
    let id_there = |id: &str| match same.get(id) { Some(there) => there.clone(), None if known.contains(id) => format!("{id}\u{1}"), None => id.to_owned() };
    let mut renumbered = handed.clone();
    let mut own: BTreeMap<String, String> = BTreeMap::new();
    for a in &mut renumbered.input.activities { let there = id_there(&a.id); own.insert(there.clone(), std::mem::replace(&mut a.id, there)); }
    for r in &mut renumbered.input.relationships { (r.predecessor, r.successor) = (id_there(&r.predecessor), id_there(&r.successor)); }
    renumbered.activity_names = std::mem::take(&mut renumbered.activity_names).into_iter().map(|(id, name)| (id_there(&id), name)).collect();

    let request = Request {
        project_fields: PROJECT.map(str::to_owned).to_vec(),
        activity_fields: FIELDS.iter().map(|(field, _)| (*field).to_owned()).collect(),
..Request::all(SideRef::Project { project_id: "answer".into() }, SideRef::Project { project_id: "handed in".into() })
    };
    let side = |document: ProjectDocument| Side { label: String::new(), document, calculation: None };
    let (there, here) = (side(answer.clone()), side(renumbered));
    let report = comparison::compare(&there, &here, &request)?;
    let (there, here) = (&there.document, &here.document);
    let shown = |id: &str| own.get(id).cloned().unwrap_or_else(|| id.to_owned());
    let name = |id: &str| here.activity_names.get(id).or_else(|| there.activity_names.get(id)).cloned().unwrap_or_default();
    let mut rows: Vec<(Kind, String, Row)> = Vec::new();
    let mut add = |kind: Kind, id: &str, what: &str, before: &str, after: &str| rows.push((kind, id.to_owned(), Row {
        activity: if id.is_empty() { String::new() } else { shown(id) }, name: if id.is_empty() { String::new() } else { name(id) }, what: what.into(), before: before.into(), after: after.into(), about: None,
    }));
    for change in &report.project_changes { add(Kind::ProjectDate, "", &change.data_type, &change.original, &change.revised); }
    let was: BTreeMap<&str, &str> = there.input.activities.iter().map(|a| (a.id.as_str(), a.wbs.as_str())).collect();
    for a in &here.input.activities {
        let Some(wbs) = was.get(a.id.as_str()) else { continue };
        let (before, after) = (place(there, wbs), place(here, &a.wbs));
        if plain(&before) != plain(&after) { add(Kind::Wbs, &a.id, WBS, &before, &after); }
    }
    for a in &report.activities {
        match a.kind {
            "added" => add(Kind::Activity, &a.activity_id, "Added", "", ""),
            "deleted" => add(Kind::Activity, &a.activity_id, "Missing", "", ""),
            _ => {
                let of = |field: &str| a.changes.iter().find(|c| c.data_type == field).map(|c| (&c.original, &c.revised));
                let once = of("Original Duration") == of("Remaining Duration");
                for c in &a.changes {
                    if (c.data_type == "Activity Name" && plain(&c.original) == plain(&c.revised)) || (once && c.data_type == "Remaining Duration") { continue; }
                    let Some((_, kind)) = FIELDS.iter().find(|(field, _)| *field == c.data_type) else { continue };
                    add(*kind, &a.activity_id, &c.data_type, &c.original, &c.revised);
                }
            }
        }
    }
    // Relationships are told apart by what they connect; of one pair, what is new stands beside what is gone.
    type Pair<'a> = (&'a str, &'a str);
    fn pairs(doc: &ProjectDocument) -> BTreeMap<Pair<'_>, Vec<&Relationship>> {
        let mut pairs: BTreeMap<Pair<'_>, Vec<&Relationship>> = BTreeMap::new();
        for r in &doc.input.relationships { pairs.entry((r.successor.as_str(), r.predecessor.as_str())).or_default().push(r); }
        pairs
    }
    let (mut gone, mut new) = (pairs(there), pairs(here));
    let alike = |a: &Relationship, b: &Relationship| a.relationship_type == b.relationship_type && a.lag_hours == b.lag_hours;
    for (pair, left) in &mut gone {
        if let Some(right) = new.get_mut(pair) {
            left.retain(|a| right.iter().position(|b| alike(a, b)).map(|at| right.remove(at)).is_none());
        }
    }
    for pair in gone.keys().chain(new.keys()).copied().collect::<BTreeSet<_>>() {
        let (left, right) = (gone.get(&pair).map_or(&[][..], Vec::as_slice), new.get(&pair).map_or(&[][..], Vec::as_slice));
        for n in 0..left.len().max(right.len()) {
            let words = |doc: &ProjectDocument, r: Option<&&Relationship>| r.map_or(String::new(), |r| relation(doc, r));
            add(Kind::Relationship, pair.0, RELATIONSHIP, &words(there, left.get(n)), &words(here, right.get(n)));
        }
    }
    let mut seen: BTreeMap<Kind, (usize, BTreeSet<String>)> = BTreeMap::new();
    for (kind, id, _) in &rows {
        let (n, ids) = seen.entry(*kind).or_default();
        // Two fields of one activity that say the same thing count once: its duration, or its progress.
        if matches!(kind, Kind::Relationship | Kind::ProjectDate) || ids.insert(id.clone()) { *n += 1; }
    }
    rows.sort_by(|a, b| a.2.activity.cmp(&b.2.activity).then(a.0.cmp(&b.0)));
    Ok(Different { counts: seen.into_iter().map(|(kind, (n, _))| (kind, n)).collect(), rows: rows.into_iter().take(MOST_ROWS).map(|(_, _, row)| row).collect() })
}

/// The finish a calculation gives a project.
pub fn finish(state: &ProjectState) -> Option<String> { state.calculation.as_ref().and_then(|calc| calc.scheduled_finish()).map(str::to_owned) }

/// What was handed in, and how it differs from the answer when there is one.
pub fn compare(answer: Option<&ProjectState>, handed: &ProjectState) -> Result<Found> {
    let shown = |state: &ProjectState| crate::resource_copy::view_document(&state.document).into_owned();
    let different = answer.map(|answer| different(&shown(answer), &shown(handed))).transpose()?;
    Ok(Found { finish: finish(handed), different })
}

/// The project an exercise starts from, as somebody's own: the same project under another ID and name, so that nothing in it, not
/// even the file it was imported from, belongs to a project its new owner cannot open. `mark` says where it was made, in a class.
pub fn own_copy(start: &ProjectState, id: &str, name: &str, mark: Option<&str>) -> Result<ProjectState> {
    let (mut state, _) = crate::project_rename::rename_state(start, id)?;
    state.document.name = name.to_owned();
    let root = state.document.input.wbs.iter().find(|w| w.parent.is_none()).map(|w| w.id.clone());
    if let Some(root) = root { state.document.wbs_names.insert(root, name.to_owned()); }
    if let Some(mark) = mark { put_mark(&mut state.document, mark)?; }
    // It must open as a saved project does, with this name.
    crate::Session::from_persisted_state(state.clone(), 1)?;
    Ok(state)
}

/// The ID of somebody's copy: the exercise and who it is, "EX4-BILAL", as long as the server lets an ID be; `n` tells apart two
/// that would be the same.
pub fn copy_id(exercise: i64, person: &str, longest: usize, n: usize) -> String {
    let start = format!("EX{exercise}-");
    let end = if n == 0 { String::new() } else { format!("-{}", n + 1) };
    let person: String = person.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_uppercase()).take(longest.saturating_sub(start.len() + end.len())).collect();
    let id = format!("{start}{person}{end}");
    if person.is_empty() { format!("EX{exercise}{}", if n == 0 { "-1".to_owned() } else { end }) } else { id }
}

#[cfg(test)]
#[path = "exercises/tests.rs"]
mod tests;
