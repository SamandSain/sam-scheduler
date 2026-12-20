//! Shared layouts: Activities layouts a user keeps for themselves
//! and layouts shared with the users of a project, held in the server's own layout store, apart
//! from the project's saved state. A layout never changes project data.
//!
//! One pure planner serves the server's PostgreSQL store and the desktop's in-process stand-in:
//! `plan` decides every write from the records the actor may see, the actor's standing on the
//! project and the project's document (for the references a layout makes). Nothing is written
//! here; the caller applies the writes in one transaction after `preview` (a layout shared with
//! the project) or directly (a user's own layout, which keeps the expected-revision save).
use crate::reviewed_families::SHARED_LAYOUTS_FAMILY;
use sam_domain::{layouts::ActivityLayout, sha256, workspace::ProjectDocument};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// At most this many layouts per scope (a user's own, or the project's shared ones).
pub const MAX_PER_SCOPE: usize = 100;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// Kept for the one account that saved it.
    User,
    /// Shared with every user of the project: Editors change it, Viewers read it.
    Project,
}

impl Scope {
    pub fn words(self) -> &'static str {
        match self {
            Scope::User => "your own layouts",
            Scope::Project => "layouts shared with the project",
        }
    }
}

/// What the account is on the project.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    Outsider,
    Viewer,
    Editor,
}

#[derive(Clone, Debug)]
pub struct Actor {
    pub account: String,
    pub standing: Standing,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub scope: Scope,
    /// The account of a user layout; empty for a project layout.
    pub owner: String,
    pub name: String,
    /// 1 when created, +1 at each replacement.
    pub revision: i64,
    pub updated_by: String,
    pub layout: ActivityLayout,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Request {
    /// The scope of the layout this request creates, replaces, deletes or renames.
    pub scope: Scope,
    pub name: String,
    /// 0 to create (the name must be free); otherwise the revision this request was written against.
    pub expected_revision: i64,
    pub action: Action,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "command", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Save { layout: ActivityLayout },
    Delete,
    /// Give the layout a new name in the same scope.
    Rename { to: String },
    /// Make `scope`/`name` a copy of another layout the account can see.
    Copy { from_scope: Scope, from_name: String, from_revision: i64 },
}

/// A refusal in plain words. Nothing was written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    NotAllowed(String),
    /// The layout changed (or does not exist). `current` is its revision now, 0 when absent.
    Stale { current: i64, message: String },
    Invalid(String),
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refusal::NotAllowed(m) | Refusal::Invalid(m) | Refusal::Stale { message: m, .. } => f.write_str(m),
        }
    }
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(tag = "write", rename_all = "snake_case")]
pub enum Write {
    Put { record: Record },
    Delete { scope: Scope, owner: String, name: String, revision: i64 },
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub writes: Vec<Write>,
    pub scope: Scope,
    pub name: String,
    /// The revision of the layout the request leaves behind; None when it is deleted or renamed away.
    pub result_revision: Option<i64>,
    /// Records the plan read (the target and a copy's source), as they were.
    pub read: Vec<Record>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Receipt {
    pub scope: Scope,
    pub name: String,
    pub revision: Option<i64>,
    pub writes: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Listing {
    pub project_id: String,
    pub account: String,
    /// "viewer" or "editor".
    pub role: String,
    pub records: Vec<Record>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Preview {
    pub family: String,
    pub project_id: String,
    pub actor: String,
    pub scope: Scope,
    pub name: String,
    pub action: String,
    pub who_sees: String,
    pub expected_revision: i64,
    pub result_revision: Option<i64>,
    /// The layout that would be written, in words.
    pub settings: Vec<String>,
    /// The layout this replaces or removes, in words.
    pub replaces: Vec<String>,
    pub preview_sha256: String,
}

fn owner_of(scope: Scope, actor: &Actor) -> String {
    match scope {
        Scope::User => actor.account.clone(),
        Scope::Project => String::new(),
    }
}

pub fn check_name(name: &str) -> Result<(), Refusal> {
    if name.is_empty() || name.trim() != name || name.len() > 256 || name.chars().any(sam_domain::safe_files::is_disguising) {
        return Err(Refusal::Invalid("Layout names require 1-256 bytes without outer whitespace, control characters or hidden text-direction characters".into()));
    }
    Ok(())
}

/// May the actor change layouts of this scope? Reading needs only a place on the project.
pub fn may_write(scope: Scope, standing: Standing) -> Result<(), Refusal> {
    match (scope, standing) {
        (_, Standing::Outsider) => Err(Refusal::NotAllowed("The project does not exist or is inaccessible.".into())),
        (Scope::Project, Standing::Viewer) => Err(Refusal::NotAllowed(
            "This account is a Viewer on the project and can read the layouts shared with it but not change them. Ask a project Editor.".into(),
)),
        _ => Ok(()),
    }
}

fn find<'a>(book: &'a [Record], scope: Scope, owner: &str, name: &str) -> Option<&'a Record> {
    book.iter().find(|r| r.scope == scope && r.owner == owner && r.name == name)
}

fn stale(existing: Option<&Record>, expected: i64, name: &str) -> Refusal {
    match existing {
        Some(r) => Refusal::Stale {
            current: r.revision,
            message: if expected == 0 {
                format!("A layout named \"{name}\" already exists here (revision {}). Open it, or choose another name.", r.revision)
            } else {
                format!("The layout \"{name}\" is now at revision {}, not {expected}. Reopen it before saving again. Nothing was written.", r.revision)
            },
        },
        None => Refusal::Stale { current: 0, message: format!("The layout \"{name}\" no longer exists. Reload the layouts. Nothing was written.") },
    }
}

fn checked_layout(layout: &ActivityLayout, doc: &ProjectDocument) -> Result<ActivityLayout, Refusal> {
    layout.validate().map_err(Refusal::Invalid)?;
    crate::layouts::check_references(layout, doc).map_err(Refusal::Invalid)?;
    Ok(layout.migrated())
}

/// Decide every write of a request. `book` holds the project's shared layouts and the actor's own.
pub fn plan(book: &[Record], actor: &Actor, doc: &ProjectDocument, request: &Request) -> Result<Plan, Refusal> {
    may_write(request.scope, actor.standing)?;
    if request.expected_revision < 0 {
        return Err(Refusal::Invalid("The expected revision cannot be negative.".into()));
    }
    check_name(&request.name)?;
    let owner = owner_of(request.scope, actor);
    let existing = find(book, request.scope, &owner, &request.name);
    let mut read: Vec<Record> = existing.cloned().into_iter().collect();
    let current = existing.map_or(0, |r| r.revision);
    let mut writes = Vec::new();
    let result_revision;
    let put = |layout: ActivityLayout, revision: i64| Write::Put {
        record: Record { scope: request.scope, owner: owner.clone(), name: request.name.clone(), revision, updated_by: actor.account.clone(), layout },
    };
    match &request.action {
        Action::Save { layout } => {
            if request.expected_revision != current {
                return Err(stale(existing, request.expected_revision, &request.name));
            }
            let layout = checked_layout(layout, doc)?;
            if existing.is_none() {
                check_room(book, request.scope, &owner)?;
            }
            result_revision = Some(current + 1);
            writes.push(put(layout, current + 1));
        }
        Action::Delete => {
            let Some(record) = existing else { return Err(stale(None, request.expected_revision, &request.name)) };
            if request.expected_revision != current {
                return Err(stale(existing, request.expected_revision, &request.name));
            }
            result_revision = None;
            writes.push(Write::Delete { scope: record.scope, owner: record.owner.clone(), name: record.name.clone(), revision: record.revision });
        }
        Action::Rename { to } => {
            let Some(record) = existing else { return Err(stale(None, request.expected_revision, &request.name)) };
            if request.expected_revision != current {
                return Err(stale(existing, request.expected_revision, &request.name));
            }
            check_name(to)?;
            if to == &request.name {
                return Err(Refusal::Invalid("Choose a different name to rename the layout.".into()));
            }
            if let Some(clash) = find(book, request.scope, &owner, to) {
                read.push(clash.clone());
                return Err(Refusal::Invalid(format!("A layout named \"{to}\" already exists here. Choose another name.")));
            }
            let layout = checked_layout(&record.layout, doc)?;
            writes.push(Write::Delete { scope: record.scope, owner: record.owner.clone(), name: record.name.clone(), revision: record.revision });
            writes.push(Write::Put { record: Record { scope: request.scope, owner: owner.clone(), name: to.clone(), revision: 1, updated_by: actor.account.clone(), layout } });
            result_revision = None;
        }
        Action::Copy { from_scope, from_name, from_revision } => {
            let from_owner = owner_of(*from_scope, actor);
            let Some(source) = find(book, *from_scope, &from_owner, from_name) else {
                return Err(stale(None, *from_revision, from_name));
            };
            read.push(source.clone());
            if source.revision != *from_revision {
                return Err(stale(Some(source), *from_revision, from_name));
            }
            if request.expected_revision != current {
                return Err(stale(existing, request.expected_revision, &request.name));
            }
            if *from_scope == request.scope && *from_name == request.name {
                return Err(Refusal::Invalid("Copy a layout to another scope or give the copy another name.".into()));
            }
            let layout = checked_layout(&source.layout, doc)?;
            if existing.is_none() {
                check_room(book, request.scope, &owner)?;
            }
            result_revision = Some(current + 1);
            writes.push(put(layout, current + 1));
        }
    }
    Ok(Plan { writes, scope: request.scope, name: request.name.clone(), result_revision, read })
}

fn check_room(book: &[Record], scope: Scope, owner: &str) -> Result<(), Refusal> {
    if book.iter().filter(|r| r.scope == scope && r.owner == owner).count() >= MAX_PER_SCOPE {
        return Err(Refusal::Invalid(format!("{} can hold at most {MAX_PER_SCOPE} layouts. Delete one first.", capital(scope.words()))));
    }
    Ok(())
}

fn capital(text: &str) -> String {
    let mut c = text.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// A layout's settings in words, for Preview.
pub fn describe(layout: &ActivityLayout) -> Vec<String> {
    use sam_domain::layouts::{ActivityGrouping, FilterCombine};
    let sort = |k: &sam_domain::layouts::ActivitySort| {
        let name = k.custom.as_ref().map_or_else(|| k.field.label().to_string(), |f| f.describe());
        format!("{name} {}", if k.descending { "descending" } else { "ascending" })
    };
    let mut out = vec![format!("Columns: {}", layout.columns.iter().map(|c| c.label()).collect::<Vec<_>>().join(", "))];
    if layout.group_by.is_empty() {
        out.push(format!("Grouping: {}", if layout.grouping == ActivityGrouping::Wbs { "WBS" } else { "none (flat list)" }));
    } else {
        let levels: Vec<String> = layout.group_by.iter().map(|l| {
            let base = match &l.code {
                Some(code) => format!("{} {code}", l.by.label()),
                None => l.by.label().to_owned(),
            };
            let mut extras = Vec::new();
            if l.descending { extras.push("descending".to_owned()); }
            if let Some(t) = &l.title { extras.push(format!("titled {t}")); }
            if l.band_color.is_some() { extras.push("banded".to_owned()); }
            if l.no_totals { extras.push("no totals".to_owned()); }
            if extras.is_empty() { base } else { format!("{base} ({})", extras.join(", ")) }
        }).collect();
        out.push(format!("Group levels: {}", levels.join(" > ")));
    }
    if !layout.filter.is_empty() {
        out.push(format!("Literal filter: {}", layout.filter));
    }
    for (name, filter) in &layout.filters {
        let word = if filter.combine == FilterCombine::Or { "or" } else { "and" };
        let nested = if filter.groups.is_empty() { String::new() } else { format!(" and {} nested group(s)", filter.groups.len()) };
        let shown = if filter.highlight { ", highlighting the matches" } else { "" };
        out.push(format!("Named filter {name}: {} rules{nested} joined by {word}{shown}", filter.rules.len()));
    }
    if let Some(active) = layout.applied_filter_name() {
        out.push(format!("Applied filter: {active}"));
    }
    if let Some(first) = &layout.sort {
        let mut keys = vec![sort(first)];
        keys.extend(layout.sort_then.iter().map(sort));
        out.push(format!("Sort: {}", keys.join(", then ")));
    }
    if layout.frozen_columns > 0 {
        out.push(format!("Frozen columns: {}", layout.frozen_columns));
    }
    if !layout.summary_rules.is_empty() {
        out.push(format!("Summary rules: {}", layout.summary_rules.iter().map(|(c, r)| format!("{} {}", c.label(), r.label())).collect::<Vec<_>>().join(", ")));
    }
    if !layout.network.is_default() {
        out.push(format!("Activity Network: {} box fields, {} spacing{}", layout.network.shown_fields().len(), layout.network.spacing.label(), if layout.network.link_labels { ", link labels" } else { "" }));
    }
    if let Some(subject) = layout.tracking.subject {
        out.push(format!("Tracking layout: {} rows, {} columns", subject.label(), layout.tracking.shown_fields().len()));
    }
    if !layout.visualizer.is_default() {
        out.push(format!("Visualizer: {}", serde_json::to_string(&layout.visualizer).unwrap_or_default()));
    }
    if !layout.widths.is_empty() {
        out.push(format!("Custom widths: {} column(s)", layout.widths.len()));
    }
    if !layout.gantt.is_default() {
        out.push(format!("Gantt settings: {}", serde_json::to_string(&layout.gantt).unwrap_or_default()));
    }
    if !layout.table.titles.is_empty() {
        out.push(format!(
            "Column titles: {}",
            layout.table.titles.iter().map(|(c, t)| format!("{} as \"{t}\"", c.label())).collect::<Vec<_>>().join(", ")
));
    }
    if !layout.table.align.is_empty() {
        out.push(format!(
            "Column alignment: {}",
            layout.table.align.iter().map(|(c, a)| format!("{} {}", c.label(), a.label().to_lowercase())).collect::<Vec<_>>().join(", ")
));
    }
    if let Some(h) = layout.table.row_height {
        out.push(format!("Row height: {h} points"));
    }
    if let Some(f) = layout.table.font_size {
        out.push(format!("Table font size: {f} points"));
    }
    // Table Font and Row's face, style and colours.
    if layout.table.has_font_look() {
        let t = &layout.table;
        let style = match (t.font_bold, t.font_italic) {
            (false, false) => "Regular",
            (true, false) => "Bold",
            (false, true) => "Italic",
            (true, true) => "Bold Italic",
        };
        let mut words = format!("Table font: {} {style}", t.font_face.as_deref().unwrap_or("SAM's own face"));
        if let Some(c) = &t.font_color {
            words.push_str(&format!(", text {c}"));
        }
        if let Some(c) = &t.back_color {
            words.push_str(&format!(", rows {c}"));
        }
        out.push(words);
    }
    out
}

fn action_words(request: &Request, plan: &Plan) -> String {
    let scope = request.scope.words();
    match &request.action {
        Action::Save { .. } if request.expected_revision == 0 => format!("Create the layout \"{}\" in {scope}", request.name),
        Action::Save { .. } => format!("Replace the layout \"{}\" in {scope} (revision {} to {})", request.name, request.expected_revision, plan.result_revision.unwrap_or_default()),
        Action::Delete => format!("Delete the layout \"{}\" from {scope}", request.name),
        Action::Rename { to } => format!("Rename the layout \"{}\" to \"{to}\" in {scope}", request.name),
        Action::Copy { from_scope, from_name, .. } => format!("Copy \"{from_name}\" from {} to \"{}\" in {scope}", from_scope.words(), request.name),
    }
}

/// The Preview of a planned request: what it writes, who sees it and the identity Commit must repeat.
pub fn preview(project_id: &str, actor: &Actor, request: &Request, plan: &Plan) -> Result<Preview, String> {
    let settings = plan.writes.iter().rev().find_map(|w| match w {
        Write::Put { record } => Some(describe(&record.layout)),
        Write::Delete { .. } => None,
    }).unwrap_or_default();
    let replaces = plan.read.iter().find(|r| r.scope == request.scope && r.name == request.name)
.map(|r| describe(&r.layout)).unwrap_or_default();
    let who_sees = match request.scope {
        Scope::Project => format!("Every user of project {project_id}: Editors can change it, Viewers can only read it."),
        Scope::User => format!("Only {}.", actor.account),
    };
    let mut identity = json!([SHARED_LAYOUTS_FAMILY, "sam-shared-layouts-preview-v1", project_id, actor.account, request, plan.writes, plan.read]);
    identity.sort_all_objects();
    let bytes = serde_json::to_vec(&identity).map_err(|e| e.to_string())?;
    Ok(Preview {
        family: SHARED_LAYOUTS_FAMILY.into(),
        project_id: project_id.into(),
        actor: actor.account.clone(),
        scope: request.scope,
        name: request.name.clone(),
        action: action_words(request, plan),
        who_sees,
        expected_revision: request.expected_revision,
        result_revision: plan.result_revision,
        settings,
        replaces,
        preview_sha256: sha256(&bytes),
    })
}

pub fn receipt(plan: &Plan) -> Receipt {
    Receipt { scope: plan.scope, name: plan.name.clone(), revision: plan.result_revision, writes: plan.writes.len() }
}

/// Which route a request belongs to: a user's own layout is saved directly with its expected
/// revision; a layout shared with the project, and a copy into it, go through Preview and Commit.
pub fn needs_review(request: &Request) -> bool {
    request.scope == Scope::Project
        || matches!(&request.action, Action::Save { layout }
            if layout.uses_external_relationships() || layout.uses_visualizer_curtains() || layout.uses_estimates())
}

/// Replacing, removing or copying a layout can touch settings that require review
/// even when the request does not carry them.
pub fn touches_reviewed_layout(request: &Request, records: &[Record]) -> bool {
    records.iter().any(|record| {
        let target = record.scope == request.scope && record.name == request.name;
        let source = matches!(&request.action, Action::Copy { from_scope, from_name, .. }
            if record.scope == *from_scope && record.name == *from_name);
        (target || source) && (record.layout.uses_external_relationships() || record.layout.uses_visualizer_curtains()
            || record.layout.uses_estimates())
    })
}

/// Apply writes to an in-memory book (the desktop stand-in and tests use this; the server
/// does the same in one PostgreSQL transaction).
pub fn apply(book: &mut Vec<Record>, writes: &[Write]) {
    for write in writes {
        match write {
            Write::Put { record } => {
                book.retain(|r| !(r.scope == record.scope && r.owner == record.owner && r.name == record.name));
                book.push(record.clone());
            }
            Write::Delete { scope, owner, name, .. } => {
                book.retain(|r| !(r.scope == *scope && r.owner == *owner && r.name == *name));
            }
        }
    }
    book.sort_by(|a, b| (a.scope, &a.owner, &a.name).cmp(&(b.scope, &b.owner, &b.name)));
}
