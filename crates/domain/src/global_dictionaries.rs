//! The workspace's global dictionaries: The standard enterprise lists, which open with
//! no project. Resource Curves, Resource Shifts, Activity Step Templates and Roles (featwin), and Activity Codes of the
//! Global and EPS scopes, Cost Accounts and User Defined Field definitions (globaldict). SAM keeps a project's own
//! lists in its document and a project keeps its own copy of every entry it uses, so import, export and scheduling
//! never read this record. One revisioned row in the workspace, changed only through the reviewed Preview and Commit
//! (`sam_commands::global_dictionaries`). Activity Step Templates are the exception: as in they are one
//! enterprise list, kept only here. A project opened from the workspace moves its own into it
//! (`adopt_step_templates`), and Apply Template reads it through the session.
//!
//! Code types of projects, resources, roles and assignments live in the enterprise code dictionary
//! (`enterprise_codes`) and Global and Resource calendars in the global calendar catalog; this record does not copy
//! them (one store per dictionary). `resource_codes` is featwin's earlier list, kept so saved rows load; the no-project
//! Resource Codes window offers its entries into the enterprise code dictionary.
use crate::{
    activity_codes::{self, ActivityCode},
    activity_details::TemplateStep,
    activity_udf,
    cost_accounts::CostAccount,
    shifts::Shift,
    subject_udf,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GlobalCurve {
    pub id: String,
    pub name: String,
    /// The standard 21 point weights (pct_usage_0..20), as in the project dictionary.
    pub weights: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GlobalTemplate {
    pub id: String,
    pub name: String,
    pub steps: Vec<TemplateStep>,
}

/// A role of the enterprise's role list (the standard Enterprise > Roles with no project open): ID, name and parent role.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GlobalRole {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    /// The standard Responsibilities note on the role's General tab. Older files omit it; a SAM
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub responsibilities: Option<String>,
}

/// One value of a resource code type.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GlobalCodeValue {
    pub id: String,
    pub name: String,
}

/// A resource code type with its values (featwin's no-project Resource Codes list; legacy, see the module notes).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GlobalCodeType {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub values: Vec<GlobalCodeValue>,
}

/// The scope of a workspace activity code type: The standard Global, or EPS with the EPS node that owns it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum CodeScope {
    Global,
    Eps { eps_id: String },
}

impl CodeScope {
    pub fn label(&self) -> String {
        match self {
            CodeScope::Global => "Global".into(),
            CodeScope::Eps { eps_id } => format!("EPS {eps_id}"),
        }
    }

    /// An EPS scope names its node: 1 to 255 bytes, not blank, no control characters.
    pub fn validate(&self, code_id: &str) -> Result<(), String> {
        match self {
            CodeScope::Eps { eps_id } if eps_id.trim().is_empty() || eps_id.len() > 255 || eps_id.chars().any(char::is_control) => {
                Err(format!("Activity code {code_id}: name the EPS node that owns it"))
            }
            _ => Ok(()),
        }
    }

    /// Whether a project whose EPS path (its node and every node above it, `eps_path`) is `path` sees a code type of
    /// this scope: The standard behaviour shows a project every Global type and the EPS types of the nodes it sits under.
    pub fn visible_on(&self, path: &[String]) -> bool {
        match self {
            CodeScope::Global => true,
            CodeScope::Eps { eps_id } => path.iter().any(|node| node == eps_id),
        }
    }
}

/// The copy a project keeps of a workspace Global or EPS activity code type whose values its activities carry
///: the workspace definition with its scope, so the project's own files say which scope it has.
pub fn project_copy(entry: &GlobalActivityCode) -> ActivityCode {
    ActivityCode { scope: Some(entry.scope.clone()), ..entry.definition.clone() }
}

/// One activity code type of the workspace: its scope and the definition a project copies when it uses it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GlobalActivityCode {
    pub scope: CodeScope,
    pub definition: ActivityCode,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GlobalDictionaries {
    pub revision: i64,
    #[serde(default)]
    pub curves: Vec<GlobalCurve>,
    #[serde(default)]
    pub shifts: Vec<Shift>,
    #[serde(default)]
    pub step_templates: Vec<GlobalTemplate>,
    #[serde(default)]
    pub roles: Vec<GlobalRole>,
    /// featwin's resource code types (legacy: the enterprise code dictionary is their store).
    #[serde(default)]
    pub resource_codes: Vec<GlobalCodeType>,
    /// Activity code types of the standard Global and EPS scopes (the Project scope stays in each project). The new lists are
    /// written only when they hold entries, so a row that never uses them keeps the earlier payload exactly.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub activity_codes: Vec<GlobalActivityCode>,
    /// The enterprise cost account tree (the standard Enterprise > Cost Accounts).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cost_accounts: Vec<CostAccount>,
    /// User defined field definitions of every subject area except Activities (the standard Enterprise > User Defined Fields).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub udf_definitions: Vec<subject_udf::Definition>,
    /// Activity user defined field definitions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub activity_udf_definitions: Vec<activity_udf::Definition>,
}

/// The most entries each list may hold.
pub const MAX_ENTRIES: usize = 2000;

fn unique<'a>(ids: impl Iterator<Item = &'a str>, what: &str) -> Result<(), String> {
    let mut seen = std::collections::BTreeSet::new();
    for id in ids {
        if !seen.insert(id.to_ascii_lowercase()) {
            return Err(format!("Two {what} share the ID {id}."));
        }
    }
    Ok(())
}

impl GlobalDictionaries {
    pub fn validate(&self) -> Result<(), String> {
        if self.revision < 0 {
            return Err("The global dictionaries' revision is negative.".into());
        }
        if self.curves.len() > MAX_ENTRIES || self.shifts.len() > MAX_ENTRIES || self.step_templates.len() > MAX_ENTRIES {
            return Err("A global dictionary holds too many entries.".into());
        }
        for c in &self.curves {
            crate::expenses::identity_named(&c.id, "Curve")?;
            crate::resource_distribution::validate_curve(&c.name, &c.weights)?;
        }
        unique(self.curves.iter().map(|c| c.id.as_str()), "resource curves")?;
        for s in &self.shifts {
            crate::shifts::validate_shift(s)?;
        }
        unique(self.shifts.iter().map(|s| s.id.as_str()), "resource shifts")?;
        for t in &self.step_templates {
            crate::expenses::identity_named(&t.id, "Step template")?;
            if t.name.trim().is_empty() || t.name.len() > 256 || t.name.chars().any(char::is_control) {
                return Err("A step template name takes 1 to 256 bytes without control characters".into());
            }
            if t.steps.is_empty() {
                return Err(format!("Step template {}: add at least one step", t.id));
            }
            unique(t.steps.iter().map(|s| s.id.as_str()), "template steps")?;
            for s in &t.steps {
                if s.id.trim().is_empty() || s.name.trim().is_empty() || s.weight == 0 {
                    return Err(format!("Step template {}: every step needs an ID, a name and a weight above 0", t.id));
                }
            }
        }
        unique(self.step_templates.iter().map(|t| t.id.as_str()), "step templates")?;
        if self.roles.len() > MAX_ENTRIES || self.resource_codes.len() > MAX_ENTRIES {
            return Err("A global dictionary holds too many entries.".into());
        }
        for r in &self.roles {
            crate::expenses::identity_named(&r.id, "Role")?;
            if r.name.trim().is_empty() || r.name.len() > 256 || r.name.chars().any(char::is_control) {
                return Err("A role name takes 1 to 256 bytes without control characters".into());
            }
            if let Some(parent) = &r.parent_id && (parent == &r.id || !self.roles.iter().any(|p| &p.id == parent)) {
                return Err(format!("Role {}: the parent role {parent} must be another role in the list", r.id));
            }
        }
        unique(self.roles.iter().map(|r| r.id.as_str()), "roles")?;
        for t in &self.resource_codes {
            crate::expenses::identity_named(&t.id, "Resource code type")?;
            if t.name.trim().is_empty() || t.name.len() > 256 || t.name.chars().any(char::is_control) {
                return Err("A resource code type name takes 1 to 256 bytes without control characters".into());
            }
            for v in &t.values {
                crate::expenses::identity_named(&v.id, "Resource code value")?;
            }
            unique(t.values.iter().map(|v| v.id.as_str()), "resource code values")?;
        }
        unique(self.resource_codes.iter().map(|t| t.id.as_str()), "resource code types")?;
        self.validate_globaldict()
    }

    /// The globaldict lists: activity codes of the Global and EPS scopes, cost accounts and field definitions.
    fn validate_globaldict(&self) -> Result<(), String> {
        if self.activity_codes.len() > MAX_ENTRIES
            || self.cost_accounts.len() > MAX_ENTRIES
            || self.udf_definitions.len() > MAX_ENTRIES
            || self.activity_udf_definitions.len() > MAX_ENTRIES
        {
            return Err("A global dictionary holds too many entries.".into());
        }
        for code in &self.activity_codes {
            code.scope.validate(&code.definition.id)?;
            // The entry's scope is its own; a definition carries one only as a project's copy.
            if code.definition.scope.is_some() {
                return Err(format!("Activity code {}: the workspace definition takes its scope from the list, not from the definition", code.definition.id));
            }
        }
        // One ID and one name per code type across both scopes, so a project's copy names one workspace entry.
        let definitions: Vec<ActivityCode> = self.activity_codes.iter().map(|c| c.definition.clone()).collect();
        activity_codes::validate_rows(&definitions)?;
        validate_cost_accounts(&self.cost_accounts)?;
        for subject in subject_udf::Subject::ALL {
            let (mut ids, mut names) = (BTreeSet::new(), BTreeSet::new());
            for row in self.udf_definitions.iter().filter(|row| row.subject == subject) {
                field_name(&row.id, &row.name)?;
                if !ids.insert(row.id.to_ascii_lowercase()) || !names.insert(row.name.to_lowercase()) {
                    return Err(format!("Two {} fields share an ID or a name (ignoring case)", subject.label()));
                }
                if let Some(value) = &row.default_value {
                    subject_udf::check_default(row.data_type, value)?;
                }
            }
        }
        let (mut ids, mut names) = (BTreeSet::new(), BTreeSet::new());
        for row in &self.activity_udf_definitions {
            field_name(&row.id, &row.name)?;
            if !ids.insert(row.id.to_ascii_lowercase()) || !names.insert(row.name.to_lowercase()) {
                return Err("Two activity fields share an ID or a name (ignoring case)".into());
            }
        }
        Ok(())
    }

    /// The EPS nodes the activity code types of the EPS scope name.
    pub fn eps_ids(&self) -> BTreeSet<&str> {
        self.activity_codes
.iter()
.filter_map(|c| match &c.scope {
                CodeScope::Eps { eps_id } => Some(eps_id.as_str()),
                CodeScope::Global => None,
            })
.collect()
    }

    /// Plain-words lines for every entry `next` adds, changes, removes or reorders, list by list (the Preview).
    /// Refused when `next` holds exactly these lists.
    pub fn plan(&self, next: &GlobalDictionaries) -> Result<Vec<String>, String> {
        let mut lines = vec![];
        list_lines("resource curve", &self.curves, &next.curves, |c| c.id.clone(), |c| quoted(&c.name), &mut lines);
        let shift = |s: &Shift| {
            format!("{}, periods from {}", quoted(&s.name), s.period_starts.iter().map(u8::to_string).collect::<Vec<_>>().join(", "))
        };
        list_lines("resource shift", &self.shifts, &next.shifts, |s| s.id.clone(), shift, &mut lines);
        let template = |t: &GlobalTemplate| format!("{} with {} steps", quoted(&t.name), t.steps.len());
        list_lines("activity step template", &self.step_templates, &next.step_templates, |t| t.id.clone(), template, &mut lines);
        let role = |r: &GlobalRole| {
            let notes = if r.responsibilities.as_deref().is_some_and(|n| !n.trim().is_empty()) { ", with responsibilities" } else { "" };
            format!("{}, parent {}{notes}", quoted(&r.name), r.parent_id.as_deref().unwrap_or("(none)"))
        };
        list_lines("role", &self.roles, &next.roles, |r| r.id.clone(), role, &mut lines);
        let code_type = |t: &GlobalCodeType| format!("{} with {} values", quoted(&t.name), t.values.len());
        list_lines("resource code type", &self.resource_codes, &next.resource_codes, |t| t.id.clone(), code_type, &mut lines);
        let activity_code = |c: &GlobalActivityCode| {
            format!(
                "{} ({} scope, maximum {} characters, {} values)",
                quoted(&c.definition.name),
                c.scope.label(),
                c.definition.max_length,
                c.definition.values.len()
)
        };
        list_lines("activity code type", &self.activity_codes, &next.activity_codes, |c| c.definition.id.clone(), activity_code, &mut lines);
        let account = |a: &CostAccount| format!("{}, parent {}", quoted(&a.name), a.parent_id.as_deref().unwrap_or("(none)"));
        list_lines("cost account", &self.cost_accounts, &next.cost_accounts, |a| a.id.clone(), account, &mut lines);
        let field = |d: &subject_udf::Definition| {
            let default = d.default_value.as_deref().map(|v| format!(", default {v:?}")).unwrap_or_default();
            format!("{} ({}, {:?}{default})", quoted(&d.name), d.subject.area(), d.data_type)
        };
        let field_key = |d: &subject_udf::Definition| format!("{}/{}", d.subject.area(), d.id);
        list_lines("user defined field", &self.udf_definitions, &next.udf_definitions, field_key, field, &mut lines);
        let activity_field = |d: &activity_udf::Definition| format!("{} ({:?})", quoted(&d.name), d.data_type);
        list_lines(
            "activity user defined field",
            &self.activity_udf_definitions,
            &next.activity_udf_definitions,
            |d| d.id.clone(),
            activity_field,
            &mut lines,
);
        if lines.is_empty() {
            return Err("The workspace dictionaries already hold exactly these entries.".into());
        }
        Ok(lines)
    }
}

fn quoted(name: &str) -> String {
    format!("{name:?}")
}

fn field_name(id: &str, name: &str) -> Result<(), String> {
    crate::expenses::identity_named(id, "Field")?;
    if name.is_empty() || name.len() > 256 || name.trim() != name || name.chars().any(char::is_control) {
        return Err("Field names require 1..256 UTF-8 bytes without outer whitespace or controls".into());
    }
    Ok(())
}

/// The cost account rules of a project (`cost_accounts::validate`) for a list: each row valid, one ID ignoring case,
/// every parent a listed account and no cycle.
fn validate_cost_accounts(rows: &[CostAccount]) -> Result<(), String> {
    let mut parents: BTreeMap<String, Option<String>> = BTreeMap::new();
    for row in rows {
        row.validate()?;
        if parents.insert(row.id.to_ascii_lowercase(), row.parent_id.as_ref().map(|p| p.to_ascii_lowercase())).is_some() {
            return Err(format!("Two cost accounts share the ID {} (ignoring case)", row.id));
        }
    }
    for parent in parents.values().flatten() {
        if !parents.contains_key(parent) {
            return Err(format!("Cost account parent {parent} is not in the list"));
        }
    }
    let mut checked = BTreeSet::new();
    for id in parents.keys() {
        let mut path = BTreeSet::new();
        let mut next = Some(id);
        while let Some(current) = next {
            if checked.contains(current) {
                break;
            }
            if !path.insert(current.clone()) {
                return Err("The cost account tree contains a cycle".into());
            }
            next = parents[current].as_ref();
        }
        checked.extend(path);
    }
    Ok(())
}

/// Add, change and remove lines of one list (by ID), then its new order when the kept entries moved.
fn list_lines<T: PartialEq>(
    what: &str,
    before: &[T],
    after: &[T],
    id: impl Fn(&T) -> String,
    describe: impl Fn(&T) -> String,
    lines: &mut Vec<String>,
) {
    let old: BTreeMap<String, &T> = before.iter().map(|row| (id(row), row)).collect();
    let new: BTreeMap<String, &T> = after.iter().map(|row| (id(row), row)).collect();
    for row in after {
        let key = id(row);
        match old.get(&key) {
            None => lines.push(format!("Add {what} {key}: {}", describe(row))),
            Some(was) if *was != row => lines.push(format!("Change {what} {key}: {}", describe(row))),
            Some(_) => {}
        }
    }
    for row in before {
        let key = id(row);
        if !new.contains_key(&key) {
            lines.push(format!("Remove {what} {key}: {}", describe(row)));
        }
    }
    let kept = |rows: &[T], other: &BTreeMap<String, &T>| rows.iter().map(&id).filter(|k| other.contains_key(k)).collect::<Vec<_>>();
    let order = kept(after, &old);
    if kept(before, &new) != order {
        lines.push(format!("New {what} order: {}", order.join(", ")));
    }
}

/// Where a listed entry comes from when a project is open: the workspace (the standard enterprise list) or the project's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Workspace,
    Project,
}

/// One entry of a merged list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Listed<'a, T> {
    pub origin: Origin,
    pub item: &'a T,
}

/// What a project shows, as the standard behaviour shows its enterprise list: the workspace entries, then the project's own entries whose
/// ID (ignoring ASCII case) no workspace entry has. A project's same-ID entry is its retained copy and is not listed
/// twice. Nothing is copied or written.
pub fn listed<'a, T>(global: &'a [T], own: &'a [T], id: impl Fn(&T) -> &str) -> Vec<Listed<'a, T>> {
    let shared: BTreeSet<String> = global.iter().map(|row| id(row).to_ascii_lowercase()).collect();
    global
.iter()
.map(|item| Listed { origin: Origin::Workspace, item })
.chain(
            own.iter()
.filter(|row| !shared.contains(&id(*row).to_ascii_lowercase()))
.map(|item| Listed { origin: Origin::Project, item }),
)
.collect()
}

/// The standard three activity code scopes as a project sees them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProjectScope {
    Global,
    Eps(String),
    Project,
}

/// One activity code type a project shows, with its scope and where it is kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectActivityCode<'a> {
    pub scope: ProjectScope,
    pub origin: Origin,
    pub definition: &'a ActivityCode,
}

/// The EPS node a project is placed under and every node above it, nearest first.
pub fn eps_path(eps: &crate::eps::Directory, project_id: &str) -> Vec<String> {
    let mut path: Vec<String> = vec![];
    let mut next = eps.placements.get(project_id).cloned();
    while let Some(id) = next {
        if path.contains(&id) {
            break;
        }
        next = eps.nodes.get(&id).and_then(|node| node.parent_source_id.clone());
        path.push(id);
    }
    path
}

/// The activity code types a project shows: Global ones, EPS ones whose node is on the project's EPS path, then the
/// project's own that no listed workspace type shares an ID with. A project's own type is Project scope, except the
/// copy it keeps of a workspace Global or EPS type whose entry the workspace no longer
/// lists: that one keeps its Global or EPS scope.
pub fn project_activity_codes<'a>(
    lists: &'a GlobalDictionaries,
    eps: &crate::eps::Directory,
    project_id: &str,
    own: &'a [ActivityCode],
) -> Vec<ProjectActivityCode<'a>> {
    let path = eps_path(eps, project_id);
    let mut rows: Vec<ProjectActivityCode<'a>> = lists
.activity_codes
.iter()
.filter_map(|c| {
            let scope = match &c.scope {
                CodeScope::Global => ProjectScope::Global,
                CodeScope::Eps { eps_id } if path.contains(eps_id) => ProjectScope::Eps(eps_id.clone()),
                CodeScope::Eps { .. } => return None,
            };
            Some(ProjectActivityCode { scope, origin: Origin::Workspace, definition: &c.definition })
        })
.collect();
    let shared: BTreeSet<String> = rows.iter().map(|row| row.definition.id.to_ascii_lowercase()).collect();
    rows.extend(own.iter().filter(|code| !shared.contains(&code.id.to_ascii_lowercase())).map(|definition| {
        let scope = match &definition.scope {
            None => ProjectScope::Project,
            Some(CodeScope::Global) => ProjectScope::Global,
            Some(CodeScope::Eps { eps_id }) => ProjectScope::Eps(eps_id.clone()),
        };
        ProjectActivityCode { scope, origin: Origin::Project, definition }
    }));
    // Global, then EPS, then Project; within a scope the workspace's entries first, each list in its own order.
    rows.sort_by_key(|row| match row.scope {
        ProjectScope::Global => 0,
        ProjectScope::Eps(_) => 1,
        ProjectScope::Project => 2,
    });
    rows
}

/// Whether two templates have the same steps: the same names, weights and descriptions in the same order. Step IDs are
/// SAM's numbering (the standard grid shows Step Name and Step Weight only), so they do not count.
pub fn same_steps(a: &[TemplateStep], b: &[TemplateStep]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.name == y.name && x.weight == y.weight && x.description == y.description)
}

/// The name a project's template takes in the workspace when the workspace already has a different template with its
/// ID or name: the name followed by the project ID in brackets, kept to 256 bytes.
pub fn adopted_name(name: &str, project_id: &str) -> String {
    let suffix = format!(" ({project_id})");
    let mut cut = 256usize.saturating_sub(suffix.len()).min(name.len());
    while !name.is_char_boundary(cut) {
        cut -= 1;
    }
    format!("{}{suffix}", &name[..cut])
}

/// The result of moving a project's own step templates into the workspace's list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Adoption {
    /// The workspace's step templates after the move.
    pub templates: Vec<GlobalTemplate>,
    /// The project's templates that leave the project (their IDs as the project has them).
    pub moved: Vec<String>,
    /// One line for each template that was renamed or stayed with the project, then a summary line.
    pub notes: Vec<String>,
}

/// Moves a project's own step templates into the workspace's list: Activity Step Templates are one
/// enterprise list in the standard behaviour, so a project keeps none of its own. A template whose name and steps the workspace already has
/// becomes that one template. One that differs from a workspace template with the same ID or name is kept beside it
/// with a new ID (`<id>-2`, `<id>-3`,...) and its name followed by the project ID, and a note says so. The suffixed
/// name also counts as the same template, so a second run (the project not yet saved) adds nothing. Templates in `kept`
/// (lowercase IDs: their steps hold user-defined field values, which are the project's records) stay with the project,
/// with a note.
pub fn adopt_step_templates(global: &[GlobalTemplate], project_id: &str, own: &[GlobalTemplate], kept: &BTreeSet<String>) -> Adoption {
    let mut out = Adoption { templates: global.to_vec(), ..Adoption::default() };
    let (mut joined, mut added) = (0, 0);
    let taken = |templates: &[GlobalTemplate], id: &str| templates.iter().any(|w| w.id.eq_ignore_ascii_case(id));
    for t in own {
        if kept.contains(&t.id.to_ascii_lowercase()) {
            out.notes.push(format!(
                "Step template {} ({}) stays in project {project_id}: its steps hold user-defined field values. Clear them in User Defined Fields to move it to the workspace's Activity Step Templates.",
                t.id, t.name
));
            continue;
        }
        let renamed = adopted_name(&t.name, project_id);
        if out.templates.iter().any(|w| same_steps(&w.steps, &t.steps) && (w.name == t.name || w.name == renamed)) {
            joined += 1;
            out.moved.push(t.id.clone());
            continue;
        }
        if !taken(&out.templates, &t.id) && !out.templates.iter().any(|w| w.name == t.name) {
            out.templates.push(t.clone());
        } else {
            let id = (2..)
.map(|n| {
                    let suffix = format!("-{n}");
                    let mut stem = t.id.clone();
                    stem.truncate(40usize.saturating_sub(suffix.len()));
                    format!("{stem}{suffix}")
                })
.find(|candidate| !taken(&out.templates, candidate.as_str()))
.unwrap_or_default();
            out.notes.push(format!(
                "Step template {} ({}) of project {project_id} differs from the workspace's template with that ID or name; kept as {id} ({renamed}).",
                t.id, t.name
));
            out.templates.push(GlobalTemplate { id, name: renamed, steps: t.steps.clone() });
        }
        added += 1;
        out.moved.push(t.id.clone());
    }
    if !out.moved.is_empty() {
        out.notes.push(format!(
            "Moved {} step template(s) of project {project_id} to the workspace's Activity Step Templates ({added} added, {joined} already there).",
            out.moved.len()
));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activity_codes::{CodeKind, CodeValue};

    fn code(id: &str, name: &str) -> ActivityCode {
        ActivityCode {
            kind: CodeKind::Local,
            id: id.into(),
            name: name.into(),
            max_length: 20,
            values: vec![CodeValue { id: "V1".into(), name: "One".into(), description: String::new(), parent_id: None, color: None }],
            secure: false,
            scope: None,
        }
    }

    #[test]
    fn a_projects_copy_keeps_the_workspace_scope_and_the_eps_path_decides_what_it_sees() {
        let entry = GlobalActivityCode { scope: CodeScope::Eps { eps_id: "CHILD".into() }, definition: code("AREA", "Area") };
        let copy = project_copy(&entry);
        assert_eq!(copy.scope, Some(CodeScope::Eps { eps_id: "CHILD".into() }));
        assert_eq!(ActivityCode { scope: None, ..copy.clone() }, entry.definition, "only the scope is added");
        // A copy serializes its scope; a project's own type serializes exactly as before (no scope key).
        let json = serde_json::to_value(&copy).unwrap();
        assert_eq!(json["scope"], serde_json::json!({"kind": "eps", "eps_id": "CHILD"}));
        assert!(serde_json::to_value(code("LOCAL", "Local")).unwrap().get("scope").is_none());
        let path = vec!["CHILD".to_string(), "ROOT".to_string()];
        assert!(CodeScope::Global.visible_on(&path));
        assert!(CodeScope::Eps { eps_id: "ROOT".into() }.visible_on(&path));
        assert!(!CodeScope::Eps { eps_id: "OTHER".into() }.visible_on(&path));
        assert!(!CodeScope::Eps { eps_id: "CHILD".into() }.visible_on(&[]));
        // The workspace list takes its scope from the entry: a definition that carries one is refused.
        let mut lists = GlobalDictionaries::default();
        lists.activity_codes.push(entry.clone());
        lists.validate().unwrap();
        lists.activity_codes[0].definition.scope = Some(CodeScope::Global);
        assert!(lists.validate().is_err());
        // A copy whose workspace entry is gone keeps its scope in the project's list.
        let mut eps = crate::eps::Directory::default();
        eps.nodes.insert("CHILD".into(), crate::eps::Node { name: "Child".into(), parent_source_id: None });
        eps.placements.insert("P1".into(), "CHILD".into());
        let own = vec![code("LOCAL", "Local"), copy, ActivityCode { scope: Some(CodeScope::Global), ..code("PHASE", "Phase") }];
        let empty = GlobalDictionaries::default();
        let rows = project_activity_codes(&empty, &eps, "P1", &own);
        let ids: Vec<(&str, ProjectScope)> = rows.iter().map(|r| (r.definition.id.as_str(), r.scope.clone())).collect();
        assert_eq!(ids, vec![("PHASE", ProjectScope::Global), ("AREA", ProjectScope::Eps("CHILD".into())), ("LOCAL", ProjectScope::Project)]);
        assert!(crate::activity_codes::validate_rows(&own).is_ok());
        let blank = vec![ActivityCode { scope: Some(CodeScope::Eps { eps_id: " ".into() }), ..code("ZONE", "Zone") }];
        assert!(crate::activity_codes::validate_rows(&blank).is_err(), "an EPS copy names its node");
    }

    #[test]
    fn valid_lists_pass_and_bad_or_duplicate_entries_are_refused() {
        let mut d = GlobalDictionaries::default();
        d.curves.push(GlobalCurve { id: "C1".into(), name: "Flat".into(), weights: vec![50_000; 21] });
        d.shifts.push(Shift { id: "S1".into(), name: "Day".into(), period_starts: vec![8, 16] });
        d.step_templates.push(GlobalTemplate { id: "T1".into(), name: "Pour".into(), steps: vec![TemplateStep { id: "1".into(), name: "Form".into(), weight: 1, description: String::new() }] });
        d.validate().unwrap();
        let mut dup = d.clone();
        dup.curves.push(GlobalCurve { id: "c1".into(), name: "Again".into(), weights: vec![50_000; 21] });
        assert!(dup.validate().is_err());
        let mut bad = d.clone();
        bad.shifts[0].period_starts = vec![16, 8];
        assert!(bad.validate().is_err());
        let mut empty = d;
        empty.step_templates[0].steps.clear();
        assert!(empty.validate().is_err());
    }

    #[test]
    fn globaldict_lists_follow_the_project_rules_and_one_id_across_scopes() {
        let mut d = GlobalDictionaries::default();
        d.activity_codes.push(GlobalActivityCode { scope: CodeScope::Global, definition: code("PHASE", "Phase") });
        d.activity_codes.push(GlobalActivityCode { scope: CodeScope::Eps { eps_id: "E1".into() }, definition: code("AREA", "Area") });
        let account = |id: &str, name: &str, parent: Option<&str>| CostAccount {
            kind: crate::cost_accounts::AccountKind::Local,
            id: id.into(),
            name: name.into(),
            description: String::new(),
            parent_id: parent.map(Into::into),
        };
        d.cost_accounts.push(account("100", "Labour", None));
        d.cost_accounts.push(account("110", "Site", Some("100")));
        d.udf_definitions.push(subject_udf::Definition {
            subject: subject_udf::Subject::Project,
            id: "OWNER".into(),
            name: "Owner".into(),
            data_type: subject_udf::DataType::Text,
            default_value: None,
        });
        d.validate().unwrap();
        assert_eq!(d.eps_ids(), BTreeSet::from(["E1"]));
        let mut same_id = d.clone();
        same_id.activity_codes.push(GlobalActivityCode { scope: CodeScope::Eps { eps_id: "E2".into() }, definition: code("phase", "Other") });
        assert!(same_id.validate().is_err(), "one code type ID across the Global and EPS scopes");
        let mut orphan = d.clone();
        orphan.cost_accounts[1].parent_id = Some("999".into());
        assert!(orphan.validate().is_err());
        let mut cycle = d.clone();
        cycle.cost_accounts[0].parent_id = Some("110".into());
        assert!(cycle.validate().is_err());
        let mut no_node = d.clone();
        no_node.activity_codes[1].scope = CodeScope::Eps { eps_id: " ".into() };
        assert!(no_node.validate().is_err());
    }

    #[test]
    fn the_plan_names_each_change_and_refuses_no_change() {
        let before = GlobalDictionaries::default();
        assert!(before.plan(&before).is_err());
        let mut after = before.clone();
        after.activity_codes.push(GlobalActivityCode { scope: CodeScope::Global, definition: code("PHASE", "Phase") });
        let lines = before.plan(&after).unwrap();
        assert_eq!(lines.len(), 1);
        assert!(lines[0].starts_with("Add activity code type PHASE"), "{lines:?}");
        assert!(after.plan(&before).unwrap()[0].starts_with("Remove activity code type PHASE"));
    }

    #[test]
    fn a_project_lists_global_its_eps_path_and_its_own_codes_once() {
        let mut lists = GlobalDictionaries::default();
        lists.activity_codes.push(GlobalActivityCode { scope: CodeScope::Eps { eps_id: "CHILD".into() }, definition: code("AREA", "Area") });
        lists.activity_codes.push(GlobalActivityCode { scope: CodeScope::Eps { eps_id: "OTHER".into() }, definition: code("ZONE", "Zone") });
        lists.activity_codes.push(GlobalActivityCode { scope: CodeScope::Global, definition: code("PHASE", "Phase") });
        let mut eps = crate::eps::Directory::default();
        eps.nodes.insert("ROOT".into(), crate::eps::Node { name: "Root".into(), parent_source_id: None });
        eps.nodes.insert("CHILD".into(), crate::eps::Node { name: "Child".into(), parent_source_id: Some("ROOT".into()) });
        eps.nodes.insert("OTHER".into(), crate::eps::Node { name: "Other".into(), parent_source_id: Some("ROOT".into()) });
        eps.placements.insert("P1".into(), "CHILD".into());
        assert_eq!(eps_path(&eps, "P1"), vec!["CHILD".to_string(), "ROOT".to_string()]);
        let own = vec![code("phase", "Phase copy"), code("LOCAL", "Local")];
        let rows = project_activity_codes(&lists, &eps, "P1", &own);
        let ids: Vec<(&str, ProjectScope, Origin)> = rows.iter().map(|r| (r.definition.id.as_str(), r.scope.clone(), r.origin)).collect();
        assert_eq!(
            ids,
            vec![
                ("PHASE", ProjectScope::Global, Origin::Workspace),
                ("AREA", ProjectScope::Eps("CHILD".into()), Origin::Workspace),
                ("LOCAL", ProjectScope::Project, Origin::Project),
            ]
);
        let global = ["A".to_string()];
        let own = ["a".to_string(), "B".to_string()];
        let merged = listed(&global, &own, |s| s.as_str());
        assert_eq!(merged.iter().map(|l| (l.item.as_str(), l.origin)).collect::<Vec<_>>(), vec![("A", Origin::Workspace), ("B", Origin::Project)]);
    }

    fn template(id: &str, name: &str, steps: &[(&str, u32)]) -> GlobalTemplate {
        GlobalTemplate {
            id: id.into(),
            name: name.into(),
            steps: steps.iter().enumerate().map(|(i, (n, w))| TemplateStep { id: format!("S{}", i + 1), name: (*n).into(), weight: *w, description: String::new() }).collect(),
        }
    }

    #[test]
    fn a_projects_templates_join_the_workspace_list_once_and_conflicts_keep_a_suffix() {
        let global = vec![template("INSP", "Inspection", &[("Inspect", 2)]), template("POUR", "Pour", &[("Form", 1)])];
        let mut same = template("insp-copy", "Inspection", &[("Inspect", 2)]);
        same.steps[0].id = "A".into(); // step IDs do not count
        let own = vec![
            same,
            template("POUR", "Pour", &[("Form", 1), ("Cast", 3)]),
            template("CURE", "Cure", &[("Wait", 1)]),
            template("UDF", "Has fields", &[("Check", 1)]),
        ];
        let kept: BTreeSet<String> = ["udf".to_string()].into();
        let out = adopt_step_templates(&global, "P1", &own, &kept);
        let rows: Vec<(&str, &str, usize)> = out.templates.iter().map(|t| (t.id.as_str(), t.name.as_str(), t.steps.len())).collect();
        assert_eq!(rows, vec![("INSP", "Inspection", 1), ("POUR", "Pour", 1), ("POUR-2", "Pour (P1)", 2), ("CURE", "Cure", 1)]);
        assert_eq!(out.moved, vec!["insp-copy", "POUR", "CURE"]);
        assert!(out.notes.iter().any(|n| n.contains("stays in project P1")), "{:?}", out.notes);
        assert!(out.notes.iter().any(|n| n.contains("kept as POUR-2 (Pour (P1))")), "{:?}", out.notes);
        assert_eq!(out.notes.last().unwrap(), "Moved 3 step template(s) of project P1 to the workspace's Activity Step Templates (2 added, 1 already there).");
        // A second run (the project not saved yet) finds every moved template already there and adds nothing.
        let again = adopt_step_templates(&out.templates, "P1", &own, &kept);
        assert_eq!(again.templates, out.templates);
        assert_eq!(again.moved, out.moved);
        let mut lists = GlobalDictionaries { step_templates: out.templates, ..GlobalDictionaries::default() };
        lists.revision = 1;
        lists.validate().unwrap();
        assert_eq!(adopted_name(&"x".repeat(300), "P1").len(), 256);
    }
}
