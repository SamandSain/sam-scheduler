//! r11 dbproj: projects, EPS nodes, project notebook topics, baselines and the standard project check-out, written into a
//! database through the same reviewed writer (core route, `CoreGate`).
//!
//! How the standard behaviour stores them (read from the 22.12 release and 25.12 SQLite databases, evidence h2-dynver-db-20261122, and the 25.12 release's own
//! - an EPS node is a PROJECT row with `project_flag` N and one root PROJWBS row (`proj_node_flag` Y); a project is a PROJECT
//!   row with `project_flag` Y and its own root PROJWBS row. A project's place in the EPS is only its root WBS element's
//!   `parent_wbs_id`, which names the root WBS element of an EPS node. The root's `wbs_short_name` equals the PROJECT's
//!   `proj_short_name`.
//! - a baseline is a PROJECT row (same EPS parent, `orig_proj_id` = the project it copies, `base_type_id`) plus copies of the
//!   project's WBS, activities, relationships, assignments, steps, notes and expenses under new keys (activities keep their
//!   guid; WBS elements, assignments and the project get new guids). The summary and spread tables are not copied. A
//!   project's assigned baseline is `PROJECT.sum_base_proj_id`.
//! - a project's notebook is WBSMEMO rows on its root WBS element (eligible topics have `proj_flag` Y; for an EPS node
//!   `eps_flag` Y). Neither the 22.12 Professional schema nor the 26.4 PMDB list a PROJMEMO table, so none is written.
//! - The standard project check-out is `checkout_flag` Y with `checkout_date` and `checkout_user_id` on the PROJECT row.
//!
//! Unverified until the standard behaviour makes the same rows beside SAM (run11-dbmatrix PROOF-STEPS, section P).

use super::*;

/// The PROJECT columns a check-out writes.
const CHECKOUT_COLUMNS: [&str; 3] = ["checkout_flag", "checkout_date", "checkout_user_id"];

/// Child tables a project's delete removes with it, and a baseline copy duplicates (the core ones; others are reported).
const COPIED: &[&str] = &["PROJWBS", "TASK", "TASKPRED", "TASKRSRC", "TASKMEMO", "WBSMEMO", "WBSSTEP", "TASKPROC", "TASKACTV", "PROJCOST", "DOCUMENT", "TASKDOC"];

/// Tables with a `proj_id` column that a project delete also removes when SAM can write them.
const DELETED: &[&str] = &[
    "TASKPRED", "TASKRSRC", "TASKMEMO", "TASKACTV", "TASKPROC", "PROJCOST", "TASKFDBK", "TASKNOTE", "TASKDOC", "TASK", "WBSMEMO", "WBSSTEP",
    "PROJPROP", "TASKRISK", "ISSUHIST", "PROJISSU", "PROJRISK", "PROJTHRS", "PROJFUND", "WBSBUDG", "BUDGCHNG", "TASKDOC", "DOCUMENT", "PROJPCAT", "UDFVALUE", "CALENDAR", "PROJWBS",
];

fn text<'a>(row: &'a Row, name: &str) -> Option<&'a str> {
    row.get(name).and_then(Option::as_deref).filter(|v| !v.is_empty())
}

fn is_new(change: &Change, name: &str) -> bool {
    change.values.get(name).or_else(|| change.key.get(name)).and_then(Option::as_deref).is_some_and(|v| v.starts_with(NEW_KEY))
}

/// Rules of one PROJECT row that need the stored rows around it (called from `check_core`; the notebook-topic flags of WBS and
/// activity notes are `check_dbdocs`).
pub(super) fn check_row(schema: &mut Schema<'_>, change: &Change, values: &Row) -> Result<(), String> {
    match change.table.as_str() {
        "PROJECT" => check_project(schema, change, values),
        _ => Ok(()),
    }
}

fn check_project(schema: &mut Schema<'_>, change: &Change, values: &Row) -> Result<(), String> {
    let insert = change.operation == Operation::Insert;
    if change.operation == Operation::Delete {
        return Ok(());
    }
    let stored = if insert { None } else { Some(schema.one("PROJECT", &change.key, "Project")?) };
    // A column the change sets (even to empty) is what it sets; any other is as stored.
    let after = |name: &str| if values.contains_key(name) { text(values, name) } else { stored.as_ref().and_then(|row| text(row, name)) };
    let flag = after("project_flag").unwrap_or("Y");
    if let Some(row) = &stored {
        // A project stays a project, an EPS node an EPS node, and a baseline stays the copy of the same project.
        for name in ["project_flag", "orig_proj_id", "source_proj_id"] {
            if let Some(new) = text(values, name)
                && text(row, name) != Some(new)
            {
                return Err(format!("PROJECT.{name} cannot change once the row exists. Nothing was written."));
            }
        }
    }
    let baseline = after("orig_proj_id").is_some();
    if baseline {
        if flag != "Y" {
            return Err("PROJECT: a baseline is a project copy, not an EPS node. Nothing was written.".into());
        }
        if insert && !is_new(change, "orig_proj_id") {
            let source = schema.one("PROJECT", &key([("proj_id", after("orig_proj_id").unwrap_or_default())]), "Baseline source")?;
            if text(&source, "orig_proj_id").is_some() || text(&source, "project_flag") == Some("N") {
                return Err("PROJECT: a baseline copies a project, not another baseline or an EPS node. Nothing was written.".into());
            }
        }
        if (insert || values.contains_key("base_type_id")) && after("base_type_id").is_none() {
            return Err("PROJECT: a baseline needs its baseline type (base_type_id). Nothing was written.".into());
        }
    } else if (insert || values.contains_key("base_type_id")) && after("base_type_id").is_some() {
        return Err("PROJECT.base_type_id belongs to a baseline (a project row with orig_proj_id). Nothing was written.".into());
    }
    // The project's assigned baseline must be a baseline of that very project.
    if let Some(chosen) = text(values, "sum_base_proj_id") {
        let own = if insert { None } else { change.key.get("proj_id").and_then(Option::as_deref) };
        if insert || flag != "Y" {
            return Err("PROJECT.sum_base_proj_id: a baseline is assigned to an existing project. Nothing was written.".into());
        }
        if !chosen.starts_with(NEW_KEY) {
            let row = schema.one("PROJECT", &key([("proj_id", chosen)]), "Assigned baseline")?;
            if text(&row, "orig_proj_id") != own || !live(&row) {
                return Err(format!("PROJECT.sum_base_proj_id {chosen} is not a baseline of project {}. Nothing was written.", own.unwrap_or("?")));
            }
        }
    }
    // A project ID is unique among projects (and an EPS node ID among EPS nodes); a baseline carries its own name.
    if insert && !baseline && let Some(name) = text(values, "proj_short_name") {
        let same = schema.select("PROJECT", &key([("proj_short_name", name)]))?;
        let clash = same.iter().filter(|row| live(row) && text(row, "orig_proj_id").is_none() && text(row, "project_flag").unwrap_or("Y") == flag).count();
        if clash > 0 {
            return Err(format!("PROJECT: there is already a {} with the ID {name}. Nothing was written.", if flag == "Y" { "project" } else { "EPS node" }));
        }
    }
    // A check-out changes only its own three columns, and they agree with each other.
    let touched: Vec<&str> = CHECKOUT_COLUMNS.iter().copied().filter(|name| values.contains_key(*name)).collect();
    if !touched.is_empty() {
        // r19: The standard default for a new project is checkout_flag N (the defaults fill it in before this check); only a new project that is
        // checked out (Y, or a date or user) is refused.
        if insert && (text(values, "checkout_flag").is_some_and(|f| f != "N") || text(values, "checkout_date").is_some() || text(values, "checkout_user_id").is_some()) {
            return Err("PROJECT: a new project is not checked out. Nothing was written.".into());
        }
        if insert {
            return Ok(());
        }
        if let Some(other) = values.keys().find(|name| !CHECKOUT_COLUMNS.contains(&name.as_str())) {
            return Err(format!("PROJECT.{other}: a check-out or release changes only {} and nothing else. Nothing was written.", CHECKOUT_COLUMNS.join(", ")));
        }
        let state = after("checkout_flag").unwrap_or("N");
        let (date, user) = (after("checkout_date"), after("checkout_user_id"));
        match state {
            "Y" if date.is_none() || user.is_none() => {
                return Err("PROJECT: a check-out sets checkout_flag Y with checkout_date and checkout_user_id. Nothing was written.".into());
            }
            "N" if date.is_some() || user.is_some() => {
                return Err("PROJECT: a release sets checkout_flag N and clears checkout_date and checkout_user_id. Nothing was written.".into());
            }
            "Y" | "N" => {}
            _ => return Err("PROJECT.checkout_flag takes Y or N. Nothing was written.".into()),
        }
    }
    Ok(())
}

/// The structure and check-out rules that look at the whole plan. Returns the projects this plan releases from check-out
/// (their `checkout_flag` Y is not a refusal; `check_projects` still refuses an open session).
pub(super) fn check_plan(schema: &mut Schema<'_>, rows: &[RowPlan], actor: &str) -> Result<BTreeSet<i64>, String> {
    let after_of = |row: &RowPlan, name: &str| row.after.as_ref().and_then(|after| text(after, name).map(str::to_owned));
    let planned_projects: Vec<&RowPlan> = rows.iter().filter(|row| row.table == "PROJECT" && row.operation == Operation::Insert).collect();
    let planned_wbs: Vec<&RowPlan> = rows.iter().filter(|row| row.table == "PROJWBS" && row.operation == Operation::Insert).collect();
    let root_flag = |row: &RowPlan| after_of(row, "proj_node_flag").as_deref() == Some("Y");
    // Every new project or EPS node comes with exactly one root WBS element carrying the same ID.
    for project in &planned_projects {
        let id = project.key.get("proj_id").and_then(Option::as_deref).unwrap_or_default();
        let name = after_of(project, "proj_short_name").unwrap_or_default();
        let roots: Vec<&&RowPlan> = planned_wbs.iter().filter(|wbs| root_flag(wbs) && after_of(wbs, "proj_id").as_deref() == Some(id)).collect();
        let kind = if after_of(project, "project_flag").as_deref() == Some("N") { "EPS node" } else { "project" };
        let [root] = roots.as_slice() else {
            return Err(format!("PROJECT {name}: a new {kind} comes with exactly one root WBS element (PROJWBS with proj_node_flag Y and proj_id naming it); the plan has {}. Nothing was written.", roots.len()));
        };
        if after_of(root, "wbs_short_name").as_deref() != Some(name.as_str()) {
            return Err(format!("PROJECT {name}: the root WBS element's wbs_short_name is the {kind} ID. Nothing was written."));
        }
    }
    // A root WBS element of an existing project is never added a second time.
    for wbs in planned_wbs.iter().filter(|wbs| root_flag(wbs)) {
        let proj = after_of(wbs, "proj_id").unwrap_or_default();
        if !planned_projects.iter().any(|p| p.key.get("proj_id").and_then(Option::as_deref) == Some(proj.as_str())) {
            return Err(format!("PROJWBS: project {proj} already has its root WBS element. Nothing was written."));
        }
    }
    // The place in the EPS: a root WBS element hangs under the root WBS element of an EPS node (no parent: a top-level node).
    for row in rows.iter().filter(|row| row.table == "PROJWBS" && row.operation != Operation::Delete) {
        let Some(after) = &row.after else { continue };
        if text(after, "proj_node_flag") != Some("Y") {
            continue;
        }
        let parent = text(after, "parent_wbs_id").map(str::to_owned);
        let moved = row.operation == Operation::Insert || row.before.as_ref().is_none_or(|before| text(before, "parent_wbs_id").map(str::to_owned) != parent);
        if !moved {
            continue;
        }
        let proj = text(after, "proj_id").unwrap_or_default();
        let own_eps = planned_projects
.iter()
.find(|p| p.key.get("proj_id").and_then(Option::as_deref) == Some(proj))
.map(|p| after_of(p, "project_flag").as_deref() == Some("N"))
.or_else(|| {
                let found = schema.select("PROJECT", &key([("proj_id", proj)])).ok()?;
                found.first().map(|p| text(p, "project_flag") == Some("N"))
            })
.unwrap_or(false);
        let Some(parent) = parent else {
            if own_eps {
                continue;
            }
            return Err("PROJWBS: a project's root WBS element hangs under an EPS node (parent_wbs_id names the EPS node's root WBS element). Nothing was written.".into());
        };
        let planned = planned_wbs.iter().find(|wbs| after_of(wbs, "wbs_id").as_deref() == Some(parent.as_str()));
        let parent_is_eps = match planned {
            Some(wbs) => {
                root_flag(wbs)
                    && planned_projects
.iter()
.any(|p| p.key.get("proj_id").and_then(Option::as_deref) == after_of(wbs, "proj_id").as_deref() && after_of(p, "project_flag").as_deref() == Some("N"))
            }
            None => {
                let found = schema.select("PROJWBS", &key([("wbs_id", parent.as_str())]))?;
                match found.first() {
                    Some(wbs) if text(wbs, "proj_node_flag") == Some("Y") => {
                        let owner = schema.select("PROJECT", &key([("proj_id", text(wbs, "proj_id").unwrap_or_default())]))?;
                        owner.first().is_some_and(|p| text(p, "project_flag") == Some("N"))
                    }
                    _ => false,
                }
            }
        };
        if !parent_is_eps {
            return Err(format!("PROJWBS.parent_wbs_id {parent}: a project or EPS node can only sit under an EPS node's root WBS element. Nothing was written."));
        }
        // An EPS node never moves under itself or one of its own descendants.
        if row.operation == Operation::Update && own_eps {
            let own = row.key.get("wbs_id").and_then(Option::as_deref).unwrap_or_default().to_owned();
            let mut at = Some(parent);
            for _ in 0..1000 {
                let Some(current) = at else { break };
                if current == own {
                    return Err("PROJWBS: an EPS node cannot move under itself or one of its own nodes. Nothing was written.".into());
                }
                at = schema.select("PROJWBS", &key([("wbs_id", current.as_str())]))?.first().and_then(|wbs| text(wbs, "parent_wbs_id").map(str::to_owned));
            }
        }
    }
    // The ID of a project and of its root WBS element change together.
    for project in rows.iter().filter(|row| row.table == "PROJECT" && row.operation == Operation::Update) {
        let (Some(before), Some(after)) = (&project.before, &project.after) else { continue };
        if text(before, "proj_short_name") == text(after, "proj_short_name") {
            continue;
        }
        let id = project.key.get("proj_id").and_then(Option::as_deref).unwrap_or_default();
        let new_name = text(after, "proj_short_name").unwrap_or_default();
        let root = schema.select("PROJWBS", &key([("proj_id", id)]))?.into_iter().find(|wbs| live(wbs) && text(wbs, "proj_node_flag") == Some("Y"));
        let with_root = root.as_ref().is_some_and(|root| {
            rows.iter().any(|row| {
                row.table == "PROJWBS" && row.operation == Operation::Update && row.key.get("wbs_id").and_then(Option::as_deref) == text(root, "wbs_id")
                    && row.after.as_ref().and_then(|a| text(a, "wbs_short_name")) == Some(new_name)
            })
        });
        if !with_root {
            return Err(format!("PROJECT {id}: the new ID {new_name} also goes on the root WBS element (a PROJWBS update of wbs_short_name in the same plan), since the two are kept equal. Nothing was written."));
        }
    }
    for wbs in rows.iter().filter(|row| row.table == "PROJWBS" && row.operation == Operation::Update) {
        let (Some(before), Some(after)) = (&wbs.before, &wbs.after) else { continue };
        if text(before, "proj_node_flag") != Some("Y") || text(before, "wbs_short_name") == text(after, "wbs_short_name") {
            continue;
        }
        let proj = text(before, "proj_id").unwrap_or_default();
        let new_name = text(after, "wbs_short_name").unwrap_or_default();
        let with_project = rows.iter().any(|row| {
            row.table == "PROJECT" && row.operation == Operation::Update && row.key.get("proj_id").and_then(Option::as_deref) == Some(proj)
                && row.after.as_ref().and_then(|a| text(a, "proj_short_name")) == Some(new_name)
        });
        if !with_project {
            return Err(format!("PROJWBS: the root WBS element of project {proj} carries the project ID; change PROJECT.proj_short_name to {new_name} in the same plan. Nothing was written."));
        }
    }
    check_checkouts(schema, rows, actor)
}

/// A check-out or release is the only change of its project in the plan; only the holder releases it.
fn check_checkouts(schema: &mut Schema<'_>, rows: &[RowPlan], actor: &str) -> Result<BTreeSet<i64>, String> {
    let mut released = BTreeSet::new();
    let mut user_id: Option<Option<String>> = None;
    for row in rows.iter().filter(|row| row.table == "PROJECT" && row.operation == Operation::Update) {
        let (Some(before), Some(after)) = (&row.before, &row.after) else { continue };
        let changed: Vec<&str> = after
.iter()
.filter(|(name, value)| before.get(*name) != Some(*value) && !matches!(name.as_str(), "update_date" | "update_user"))
.map(|(name, _)| name.as_str())
.collect();
        if !changed.iter().any(|name| CHECKOUT_COLUMNS.contains(name)) {
            continue;
        }
        let id = row.key.get("proj_id").and_then(Option::as_deref).unwrap_or_default();
        if rows.iter().any(|other| other.role == Role::Authored && !std::ptr::eq(other, row) && other.before.as_ref().or(other.after.as_ref()).and_then(|r| text(r, "proj_id")) == Some(id)) {
            return Err(format!("Project {id}: a check-out or release is written alone, not together with other changes to the project. Nothing was written."));
        }
        let me = match &user_id {
            Some(known) => known.clone(),
            None => {
                let users = schema.select("USERS", &key([("user_name", actor)]))?;
                let found = users.first().and_then(|user| text(user, "user_id").map(str::to_owned));
                user_id = Some(found.clone());
                found
            }
        };
        let me = me.ok_or("The signed-in enterprise user has no USERS row, so a check-out cannot name them. Nothing was written.")?;
        match (text(before, "checkout_flag"), text(after, "checkout_flag")) {
            (Some("N") | None, Some("Y")) => {
                if text(after, "checkout_user_id") != Some(me.as_str()) {
                    return Err(format!("Project {id}: a check-out names the signed-in enterprise user (user id {me}) as the holder. Nothing was written."));
                }
            }
            (Some("Y"), Some("N")) => {
                if text(before, "checkout_user_id") != Some(me.as_str()) {
                    return Err(format!("Project {id} is checked out by enterprise user id {}; only the holder releases it. Nothing was written.", text(before, "checkout_user_id").unwrap_or("?")));
                }
                released.insert(id.parse::<i64>().map_err(|_| "PROJECT.proj_id is not a whole number".to_owned())?);
            }
            _ => return Err(format!("Project {id}: the check-out state does not change (checkout_flag N to Y checks out, Y to N releases). Nothing was written.")),
        }
    }
    Ok(released)
}

// ---- builders: the rows the standard behaviour writes together --------------------------------------------------------------------------

/// A new project or EPS node.
#[derive(Clone, Debug, Default)]
pub struct ProjectSpec {
    /// The project (or EPS node) ID; also its root WBS element's ID.
    pub short_name: String,
    /// The root WBS element's name (the standard behaviour: the project's or EPS node's name).
    pub name: Option<String>,
    /// The root WBS element of the EPS node it goes under: a stored `wbs_id`, or `@new:N` for an EPS node this plan adds.
    /// None only for a top-level EPS node.
    pub parent_wbs_id: Option<String>,
    /// The OBS node of the root WBS element; none takes the parent's.
    pub obs_id: Option<String>,
    /// Other PROJECT columns to set (project defaults), over the standard.
    pub values: Row,
}

fn some(value: &str) -> Option<String> {
    Some(value.to_owned())
}

fn new_node(spec: &ProjectSpec, first_index: usize, project: bool) -> Vec<Change> {
    let mut values = spec.values.clone();
    values.insert("proj_short_name".into(), some(&spec.short_name));
    values.insert("project_flag".into(), some(if project { "Y" } else { "N" }));
    let mut root = Row::new();
    root.insert("proj_id".into(), Some(format!("{NEW_KEY}{first_index}")));
    root.insert("proj_node_flag".into(), some("Y"));
    root.insert("wbs_short_name".into(), some(&spec.short_name));
    root.insert("wbs_name".into(), some(spec.name.as_deref().unwrap_or(if project { "(New Project)" } else { "(New EPS)" })));
    if let Some(parent) = &spec.parent_wbs_id {
        root.insert("parent_wbs_id".into(), some(parent));
    }
    if let Some(obs) = &spec.obs_id {
        root.insert("obs_id".into(), some(obs));
    }
    vec![
        Change { table: "PROJECT".into(), operation: Operation::Insert, key: Row::new(), values, base: None },
        Change { table: "PROJWBS".into(), operation: Operation::Insert, key: Row::new(), values: root, base: None },
    ]
}

/// The changes the standard behaviour makes for a new project: the PROJECT row and its root WBS element. `first_index` is the position of the
/// first change in the plan (the root WBS element refers to the project by `@new:first_index`).
pub fn new_project_changes(spec: &ProjectSpec, first_index: usize) -> Vec<Change> {
    new_node(spec, first_index, true)
}

/// The changes for a new EPS node (PROJECT with project_flag N and its root WBS element).
pub fn new_eps_node_changes(spec: &ProjectSpec, first_index: usize) -> Vec<Change> {
    new_node(spec, first_index, false)
}

/// Project check-out as records it: the holder, the time, the flag. `base` is the PROJECT row as read.
pub fn check_out_change(base: Row, user_id: &str, stamp: &str) -> Change {
    let proj = base.get("proj_id").cloned().flatten().unwrap_or_default();
    let mut values = Row::new();
    values.insert("checkout_flag".into(), some("Y"));
    values.insert("checkout_date".into(), some(stamp.get(..16).unwrap_or(stamp)));
    values.insert("checkout_user_id".into(), some(user_id));
    Change { table: "PROJECT".into(), operation: Operation::Update, key: key([("proj_id", proj.as_str())]), values, base: Some(base) }
}

/// Releasing a check-out (the holder only).
pub fn release_change(base: Row) -> Change {
    let proj = base.get("proj_id").cloned().flatten().unwrap_or_default();
    let mut values = Row::new();
    values.insert("checkout_flag".into(), some("N"));
    values.insert("checkout_date".into(), None);
    values.insert("checkout_user_id".into(), None);
    Change { table: "PROJECT".into(), operation: Operation::Update, key: key([("proj_id", proj.as_str())]), values, base: Some(base) }
}

/// Assigns a baseline to a project (the standard Project > Assign Baselines): PROJECT.sum_base_proj_id. None clears it.
pub fn assign_baseline_change(base: Row, baseline_proj_id: Option<&str>) -> Change {
    let proj = base.get("proj_id").cloned().flatten().unwrap_or_default();
    let mut values = Row::new();
    values.insert("sum_base_proj_id".into(), baseline_proj_id.map(str::to_owned));
    Change { table: "PROJECT".into(), operation: Operation::Update, key: key([("proj_id", proj.as_str())]), values, base: Some(base) }
}

/// Rows read in one Preview transaction (rolled back): `(table, column, value)` per read, live rows only, in the order read.
fn read_rows(writer: &dyn Writer, reads: &[(&str, &str, String)]) -> Result<Vec<(String, Row)>, String> {
    let mut found: Vec<(String, Row)> = Vec::new();
    writer.transact(Mode::Preview, &mut |tx| {
        found.clear();
        let mut schema = Schema { tx, tables: BTreeMap::new() };
        for (table, column, value) in reads {
            if !schema.visible(table) || !schema.columns(table)?.iter().any(|c| c.name == *column) {
                continue;
            }
            for row in schema.select(table, &key([(*column, value.as_str())]))? {
                if live(&row) {
                    found.push(((*table).to_owned(), row));
                }
            }
        }
        Ok(Evaluation { actor: String::new(), projects: Vec::new(), access_sha256: String::new(), schema_sha256: String::new(), rows: Vec::new(), sha256: String::new() })
    })?;
    Ok(found)
}

fn key_of(table: &str, row: &Row) -> Result<Row, String> {
    let target = target(table, false)?;
    let mut out = Row::new();
    for column in target.key.split_whitespace() {
        let value = row.get(column).cloned().flatten().ok_or_else(|| format!("{table}: the row has no {column}"))?;
        out.insert(column.to_owned(), Some(value));
    }
    Ok(out)
}

/// Rows ordered so every row follows its parent (a parent outside the set counts as placed). Err when they form a cycle.
fn parent_first<'a>(rows: &[&'a Row], id_column: &str, parent_column: &str) -> Result<Vec<&'a Row>, ()> {
    let ids: BTreeSet<String> = rows.iter().filter_map(|row| text(row, id_column).map(str::to_owned)).collect();
    let mut placed: BTreeSet<String> = BTreeSet::new();
    let mut ordered: Vec<&'a Row> = Vec::new();
    while ordered.len() < rows.len() {
        let before = ordered.len();
        for row in rows {
            let own = text(row, id_column).unwrap_or_default().to_owned();
            let parent = text(row, parent_column).map(str::to_owned);
            if !placed.contains(&own) && parent.as_ref().is_none_or(|p| !ids.contains(p) || placed.contains(p)) {
                placed.insert(own);
                ordered.push(*row);
            }
        }
        if ordered.len() == before {
            return Err(());
        }
    }
    Ok(ordered)
}

/// The result of `baseline_changes`.
#[derive(Debug)]
pub struct BaselineCopy {
    pub changes: Vec<Change>,
    /// Child tables of the source project SAM does not copy, with their live row counts (project and calendar codes, user
    /// fields, documents, project calendars). A baseline built here lacks these rows.
    pub not_copied: Vec<(String, usize)>,
}

/// Tables with a `proj_id` the baseline copy leaves out, reported when the source has rows in them.
/// (itself copies none of the project codes or user-field values: 0 rows on its baselines in the 22.12 sample.)
const NOT_COPIED: &[&str] = &["PROJPCAT", "UDFVALUE", "ASGNMNTACAT", "TASKUSER", "TASKFDBK", "TASKNOTE", "PROJPROP", "PROJISSU", "PROJRISK", "PROJTHRS", "PROJFUND", "CALENDAR", "ACTVTYPE", "WBSRSRC", "WBSBUDG", "PROJEST"];

/// Columns the copy never carries: the key, the standard stamps, and what makes the copy the copy.
fn copied_values(row: &Row, drop: &[&str]) -> Row {
    row.iter()
.filter(|(name, value)| value.as_deref().is_some_and(|v| !v.is_empty()) && !MANAGED.contains(&name.as_str()) && !drop.contains(&name.as_str()))
.map(|(name, value)| (name.clone(), value.clone()))
.collect()
}

/// A baseline of `source` as the standard Project > Maintain Baselines > Add writes it: a new project row (`orig_proj_id`, `base_type_id`,
/// the source's settings), and a copy of the project's WBS, activities, relationships, assignments, steps, notes, expenses and
/// activity code assignments under new keys. Review it like any plan.
pub fn baseline_changes(writer: &dyn Writer, source: i64, base_type_id: i64, name: Option<&str>, stamp: &str, actor: &str) -> Result<BaselineCopy, String> {
    let id = source.to_string();
    let mut reads: Vec<(&str, &str, String)> = vec![("PROJECT", "proj_id", id.clone()), ("PROJECT", "orig_proj_id", id.clone())];
    for table in COPIED.iter().chain(NOT_COPIED) {
        reads.push((*table, "proj_id", id.clone()));
    }
    let found = read_rows(writer, &reads)?;
    let project = found.iter().find(|(t, row)| t == "PROJECT" && text(row, "proj_id") == Some(id.as_str())).map(|(_, r)| r.clone()).ok_or_else(|| format!("Project {source} was not found. Nothing was written."))?;
    if text(&project, "project_flag") == Some("N") || text(&project, "orig_proj_id").is_some() {
        return Err(format!("Project {source} is an EPS node or a baseline; a baseline copies a project. Nothing was written."));
    }
    let existing = found.iter().filter(|(t, row)| t == "PROJECT" && text(row, "orig_proj_id") == Some(id.as_str())).count();
    let short = text(&project, "proj_short_name").unwrap_or("PROJ").to_owned();
    let label = name.map(str::to_owned).unwrap_or_else(|| format!("{short} - B{}", existing + 1));
    let rows_of = |table: &str| -> Vec<&Row> { found.iter().filter(|(t, r)| t == table && text(r, "proj_id") == Some(id.as_str())).map(|(_, r)| r).collect() };

    let mut changes: Vec<Change> = Vec::new();
    let mut project_values = copied_values(
        &project,
        &["proj_id", "sum_base_proj_id", "orig_proj_id", "base_type_id", "guid", "checkout_flag", "checkout_date", "checkout_user_id", "proj_short_name", "add_date", "add_by_name", "last_baseline_update_date", "last_checksum"],
);
    project_values.insert("proj_short_name".into(), Some(label.clone()));
    project_values.insert("orig_proj_id".into(), Some(id.clone()));
    project_values.insert("base_type_id".into(), Some(base_type_id.to_string()));
    project_values.insert("project_flag".into(), some("Y"));
    project_values.insert("add_date".into(), some(stamp));
    project_values.insert("add_by_name".into(), some(actor));
    project_values.insert("last_baseline_update_date".into(), some(stamp));
    changes.push(Change { table: "PROJECT".into(), operation: Operation::Insert, key: Row::new(), values: project_values, base: None });
    let new_project = format!("{NEW_KEY}0");

    // WBS elements, parents first, so each refers to an earlier insert.
    let ordered = parent_first(&rows_of("PROJWBS"), "wbs_id", "parent_wbs_id").map_err(|()| format!("Project {source}: the WBS elements do not form a tree. Nothing was written."))?;
    let mut wbs_at: BTreeMap<String, usize> = BTreeMap::new();
    for row in ordered {
        let mut values = copied_values(row, &["wbs_id", "guid"]);
        values.insert("proj_id".into(), Some(new_project.clone()));
        // The baseline's root WBS element carries the baseline's name, as the standard does (PD1-1 - B1 in the 22.12 sample database).
        if text(row, "proj_node_flag") == Some("Y") {
            values.insert("wbs_short_name".into(), Some(label.clone()));
        }
        if let Some(parent) = text(row, "parent_wbs_id")
            && let Some(at) = wbs_at.get(parent)
        {
            values.insert("parent_wbs_id".into(), Some(format!("{NEW_KEY}{at}")));
        }
        wbs_at.insert(text(row, "wbs_id").unwrap_or_default().to_owned(), changes.len());
        changes.push(Change { table: "PROJWBS".into(), operation: Operation::Insert, key: Row::new(), values, base: None });
    }
    let wbs_ref = |old: &str| wbs_at.get(old).map(|at| format!("{NEW_KEY}{at}"));
    // Activities.
    let mut task_at: BTreeMap<String, usize> = BTreeMap::new();
    for row in rows_of("TASK") {
        let mut values = copied_values(row, &["task_id"]);
        values.insert("proj_id".into(), Some(new_project.clone()));
        if let Some(new) = text(row, "wbs_id").and_then(wbs_ref) {
            values.insert("wbs_id".into(), Some(new));
        }
        task_at.insert(text(row, "task_id").unwrap_or_default().to_owned(), changes.len());
        changes.push(Change { table: "TASK".into(), operation: Operation::Insert, key: Row::new(), values, base: None });
    }
    let task_ref = |old: &str| task_at.get(old).map(|at| format!("{NEW_KEY}{at}"));
    for row in rows_of("TASKPRED") {
        let mut values = copied_values(row, &["task_pred_id"]);
        values.insert("proj_id".into(), Some(new_project.clone()));
        if let Some(new) = text(row, "task_id").and_then(task_ref) {
            values.insert("task_id".into(), Some(new));
        }
        // A relationship to an activity of the source project follows to the baseline; one to another project stays.
        if text(row, "pred_proj_id") == Some(id.as_str()) {
            values.insert("pred_proj_id".into(), Some(new_project.clone()));
            if let Some(new) = text(row, "pred_task_id").and_then(task_ref) {
                values.insert("pred_task_id".into(), Some(new));
            }
        }
        changes.push(Change { table: "TASKPRED".into(), operation: Operation::Insert, key: Row::new(), values, base: None });
    }
    for (table, drop) in [
        ("TASKRSRC", &["taskrsrc_id", "guid"][..]),
        ("TASKMEMO", &["memo_id"][..]),
        ("TASKPROC", &["proc_id"][..]),
        ("PROJCOST", &["cost_item_id"][..]),
    ] {
        for row in rows_of(table) {
            let mut values = copied_values(row, drop);
            values.insert("proj_id".into(), Some(new_project.clone()));
            if let Some(new) = text(row, "task_id").and_then(task_ref) {
                values.insert("task_id".into(), Some(new));
            }
            if let Some(new) = text(row, "wbs_id").and_then(wbs_ref) {
                values.insert("wbs_id".into(), Some(new));
            }
            changes.push(Change { table: table.into(), operation: Operation::Insert, key: Row::new(), values, base: None });
        }
    }
    for (table, drop) in [("WBSMEMO", "wbs_memo_id"), ("WBSSTEP", "wbs_step_id")] {
        for row in rows_of(table) {
            let mut values = copied_values(row, &[drop]);
            values.insert("proj_id".into(), Some(new_project.clone()));
            if let Some(new) = text(row, "wbs_id").and_then(wbs_ref) {
                values.insert("wbs_id".into(), Some(new));
            }
            changes.push(Change { table: table.into(), operation: Operation::Insert, key: Row::new(), values, base: None });
        }
    }
    // Documents (parents first) and their assignments. The stored file content is binary and stays behind.
    let mut doc_at: BTreeMap<String, usize> = BTreeMap::new();
    let documents = parent_first(&rows_of("DOCUMENT"), "doc_id", "parent_doc_id").map_err(|()| format!("Project {source}: the documents do not form a tree. Nothing was written."))?;
    for row in documents {
        let mut values = copied_values(row, &["doc_id", "guid", "doc_content", "parent_doc_id"]);
        values.insert("proj_id".into(), Some(new_project.clone()));
        if let Some(at) = text(row, "parent_doc_id").and_then(|parent| doc_at.get(parent)) {
            values.insert("parent_doc_id".into(), Some(format!("{NEW_KEY}{at}")));
        }
        doc_at.insert(text(row, "doc_id").unwrap_or_default().to_owned(), changes.len());
        changes.push(Change { table: "DOCUMENT".into(), operation: Operation::Insert, key: Row::new(), values, base: None });
    }
    for row in rows_of("TASKDOC") {
        let Some(doc) = text(row, "doc_id").and_then(|doc| doc_at.get(doc)) else { continue };
        let mut values = copied_values(row, &["taskdoc_id", "doc_id"]);
        values.insert("proj_id".into(), Some(new_project.clone()));
        values.insert("doc_id".into(), Some(format!("{NEW_KEY}{doc}")));
        if let Some(new) = text(row, "task_id").and_then(task_ref) {
            values.insert("task_id".into(), Some(new));
        }
        if let Some(new) = text(row, "wbs_id").and_then(wbs_ref) {
            values.insert("wbs_id".into(), Some(new));
        }
        changes.push(Change { table: "TASKDOC".into(), operation: Operation::Insert, key: Row::new(), values, base: None });
    }
    // Activity code assignments: the composite key names the new activity and keeps the code type.
    for row in rows_of("TASKACTV") {
        let (Some(task), Some(kind)) = (text(row, "task_id").and_then(task_ref), text(row, "actv_code_type_id")) else { continue };
        let mut values = copied_values(row, &["task_id", "actv_code_type_id"]);
        values.insert("proj_id".into(), Some(new_project.clone()));
        let key = [("task_id", task.as_str()), ("actv_code_type_id", kind)].into_iter().map(|(k, v)| (k.to_owned(), Some(v.to_owned()))).collect();
        changes.push(Change { table: "TASKACTV".into(), operation: Operation::Insert, key, values, base: None });
    }
    let not_copied: Vec<(String, usize)> = NOT_COPIED
.iter()
.map(|table| ((*table).to_owned(), found.iter().filter(|(t, r)| t == *table && text(r, "proj_id") == Some(id.as_str())).count()))
.filter(|(_, n)| *n > 0)
.collect();
    if changes.len() > MAX_CHANGES {
        return Err(format!("The baseline copy is {} rows; one plan holds at most {MAX_CHANGES}. Nothing was written.", changes.len()));
    }
    Ok(BaselineCopy { changes, not_copied })
}

/// Deletes a project, an EPS node (when empty) or a baseline with every row the standard behaviour deletes with it: the project's WBS elements,
/// activities and their relationships, assignments, steps, notes, expenses and code assignments, its baselines (with
/// `with_baselines`), and clears `sum_base_proj_id` of any project that had a deleted baseline assigned. Child rows SAM cannot
/// write (project codes, user fields, documents) stay and the Preview refuses by name.
pub fn delete_project_changes(writer: &dyn Writer, proj_id: i64, with_baselines: bool) -> Result<Vec<Change>, String> {
    let id = proj_id.to_string();
    let first = read_rows(writer, &[("PROJECT", "proj_id", id.clone()), ("PROJECT", "orig_proj_id", id.clone())])?;
    let project = first.iter().find(|(_, row)| text(row, "proj_id") == Some(id.as_str())).map(|(_, r)| r.clone()).ok_or_else(|| format!("Project {proj_id} was not found. Nothing was written."))?;
    let mut doomed: Vec<Row> = vec![project.clone()];
    if with_baselines && text(&project, "orig_proj_id").is_none() {
        doomed.extend(first.iter().filter(|(_, row)| text(row, "orig_proj_id") == Some(id.as_str())).map(|(_, r)| r.clone()));
    }
    let ids: Vec<String> = doomed.iter().filter_map(|row| text(row, "proj_id").map(str::to_owned)).collect();
    let mut reads: Vec<(&str, &str, String)> = Vec::new();
    for one in &ids {
        for table in DELETED {
            reads.push((*table, "proj_id", one.clone()));
        }
        reads.push(("ACTVTYPE", "proj_id", one.clone()));
        reads.push(("PROJECT", "sum_base_proj_id", one.clone()));
    }
    let found = read_rows(writer, &reads)?;
    let mut changes: Vec<Change> = Vec::new();
    // Projects that have a doomed baseline assigned lose the assignment first.
    for (table, row) in found.iter().filter(|(t, _)| t == "PROJECT") {
        if !ids.iter().any(|one| text(row, "proj_id") == Some(one.as_str())) {
            let mut values = Row::new();
            values.insert("sum_base_proj_id".into(), None);
            changes.push(Change { table: table.clone(), operation: Operation::Update, key: key_of("PROJECT", row)?, values, base: Some(row.clone()) });
        }
    }
    let mut seen: BTreeSet<(String, Row)> = BTreeSet::new();
    let mut types: Vec<Row> = Vec::new();
    for (table, row) in found.iter().filter(|(t, _)| t != "PROJECT") {
        if table == "ACTVTYPE" {
            types.push(row.clone());
        }
        if table != "ACTVTYPE" && !writable(table) {
            continue;
        }
        let row_key = key_of(table, row)?;
        if seen.insert((table.clone(), row_key.clone())) {
            changes.push(Change { table: table.clone(), operation: Operation::Delete, key: row_key, values: Row::new(), base: Some(row.clone()) });
        }
    }
    // A project code type's values go with it.
    let codes = read_rows(writer, &types.iter().filter_map(|t| text(t, "actv_code_type_id").map(|v| ("ACTVCODE", "actv_code_type_id", v.to_owned()))).collect::<Vec<_>>())?;
    for (table, row) in codes {
        let row_key = key_of(&table, &row)?;
        if seen.insert((table.clone(), row_key.clone())) {
            changes.push(Change { table, operation: Operation::Delete, key: row_key, values: Row::new(), base: Some(row) });
        }
    }
    for row in doomed {
        changes.push(Change { table: "PROJECT".into(), operation: Operation::Delete, key: key_of("PROJECT", &row)?, values: Row::new(), base: Some(row) });
    }
    if changes.len() > MAX_CHANGES {
        return Err(format!("Deleting project {proj_id} is {} rows; one plan holds at most {MAX_CHANGES}. Nothing was written.", changes.len()));
    }
    Ok(changes)
}
