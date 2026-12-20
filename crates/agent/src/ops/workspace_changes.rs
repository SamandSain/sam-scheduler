//! Changes to a workspace as a whole, and the reports and files the command line has that agents lacked (r19-cli):
//! EPS, portfolio and OBS editing, project copy and delete, restoring a project (an earlier revision, or from a backup
//! file), backing the workspace up, resource copy between projects, scheduling and leveling a group of projects, and the
//! Project Checker, Schedule Comparison and built-in reports.
//!
//! Every change is a Preview that writes nothing and a Commit of exactly that Preview, like every other agent change.
//! Where the command layer has no preview of its own, the Preview rehearses the change on a scratch copy of the
//! workspace and lists what differs (the scratch copy is removed); the Commit stages it again and saves only if the
//! fingerprint still matches.
use super::util::{self, parse};
use crate::error::{AgentError, Code};
use crate::registry::{Area, Builder, Effect, Read, ReadRun};
use crate::review::{Ask, Line, Reviewed, ReviewedTarget, Staged, TargetAsk, TargetRunFn};
use crate::schema::{array, boolean, integer, object, one_of, open_object, string};
use crate::target::{Opened, Targets};
use sam_storage::Workspace;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::path::Path;

pub(crate) fn register(builder: &mut Builder) {
    for spec in [
        &EPS_CHANGE, &PORTFOLIOS_CHANGE, &OBS_CHANGE, &PROJECTS_COPY, &PROJECTS_DELETE, &PROJECTS_RESTORE, &PROJECTS_RESTORE_FROM_BACKUP,
        &WORKSPACE_BACKUP, &RESOURCES_COPY, &GROUP_SCHEDULE, &GROUP_OPTIONS, &GROUP_LEVEL_OPTIONS, &GROUP_LEVEL,
    ] {
        builder.reviewed_target(spec);
    }
    builder.reviewed(&REPORT_BUILTIN_EXPORT);
    builder.read(Read {
        name: "projects.obs",
        area: Area::Projects,
        targets: Targets::Local,
        summary: "The workspace's OBS (organizational breakdown structure): its elements and the people each names.",
        schema: || object(json!({}), &[]),
        example: || json!({}),
        run: ReadRun::Target(obs),
    });
    builder.read(Read {
        name: "report.project_checker",
        area: Area::Reports,
        targets: Targets::Local,
        summary: "Project Checker: runs the project quality checks on one or more projects of the workspace and returns each check with the activities it finds. Reads only.",
        schema: || object(json!({
            "projects": array(string("A Project ID."), "The projects to check (1 to 32)."),
            "options": open_object(json!({}), &[], "The checker's options (grouping and the like); left out: the defaults."),
            "html": boolean("True also returns the report as an HTML page in the result (default false)."),
        }), &["projects"]),
        example: || json!({"projects": ["P1000"]}),
        run: ReadRun::Target(project_checker),
    });
    builder.read(Read {
        name: "report.schedule_comparison",
        area: Area::Reports,
        targets: Targets::Local,
        summary: "Schedule Comparison: compares two saved projects of the workspace (or a project and its baseline) and returns what changed, activity by activity. Reads only.",
        schema: || object(json!({
            "comparison": open_object(json!({}), &["original", "revised"], "The comparison request: original and revised (each {\"kind\": \"project\", \"project_id\": ID} or {\"kind\": \"baseline\", \"project_id\": ID, \"baseline_id\": ID}), group_by_activity, project_fields and activity_fields (the data types to compare, at least one in all, for example \"Project Name\", \"Finish\", \"Activity Name\", \"WBS\") and output ({\"type\": \"json\" | \"html\" | \"csv\"})."),
        }), &["comparison"]),
        example: || json!({"comparison": {"original": {"kind": "project", "project_id": "P1000"}, "revised": {"kind": "project", "project_id": "P1001"}, "group_by_activity": true, "project_fields": ["Project Name", "Finish"], "activity_fields": ["Activity Name", "WBS"], "output": {"type": "json"}}}),
        run: ReadRun::Target(schedule_comparison),
    });
    builder.read(Read {
        name: "report.builtin_list",
        area: Area::Reports,
        targets: Targets::Local,
        summary: "The built-in reports SAM can run on a project (ID, name, group, scope), for report.builtin_export.",
        schema: || object(json!({}), &[]),
        example: || json!({}),
        run: ReadRun::Target(builtin_list),
    });
}

// ---------------------------------------------------------------------------------------------------------------
// The rehearsal: a change without a preview of its own is tried on a scratch copy of the workspace.
// ---------------------------------------------------------------------------------------------------------------

type Observe = fn(&Workspace, &Value) -> Result<Value, AgentError>;
type Mutate = fn(&mut Workspace, &TargetAsk<'_>) -> Result<Value, AgentError>;

fn local<'a>(ask: &'a TargetAsk<'_>, what: &str) -> Result<(&'a Path, &'a Workspace), AgentError> {
    match ask.opened {
        Opened::Local { path, store } => Ok((path.as_path(), store)),
        Opened::Shared { .. } => Err(AgentError::new(Code::NotSupported, format!("{what} works on a local workspace; the shared server has its own administration."))),
    }
}

fn storage<T>(result: Result<T, String>) -> Result<T, AgentError> {
    result.map_err(AgentError::from_storage)
}

fn command<T>(result: Result<T, String>) -> Result<T, AgentError> {
    result.map_err(AgentError::from_command)
}

fn rehearse(ask: &TargetAsk<'_>, name: &str, observe: Observe, mutate: Mutate) -> Result<(Value, Value, Value), AgentError> {
    let (path, store) = local(ask, name)?;
    let scratch = ask.context.scratch(path)?;
    let copy = scratch.path().join("rehearsal.db");
    storage(store.backup(&copy))?;
    let mut tried = storage(Workspace::open(&copy))?;
    let before = observe(&tried, ask.request)?;
    let result = mutate(&mut tried, ask)?;
    let after = observe(&tried, ask.request)?;
    Ok((before, after, result))
}

fn stage_rehearsed(ask: &TargetAsk<'_>, name: &str, observe: Observe, mutate: Mutate, run: TargetRunFn) -> Result<Staged, AgentError> {
    let (before, after, result) = rehearse(ask, name, observe, mutate)?;
    let lines = diff_lines(&before, &after);
    let identity = fingerprint(&json!([name, ask.request, before, after]))?;
    Ok(Staged::target(identity, lines, vec![], json!({"result": result}), run))
}

fn run_real(ask: &TargetAsk<'_>, name: &str, mutate: Mutate) -> Result<Value, AgentError> {
    let (path, _) = local(ask, name)?;
    let mut store = storage(Workspace::open(path))?;
    mutate(&mut store, ask)
}

fn fingerprint(value: &Value) -> Result<String, AgentError> {
    Ok(sam_domain::sha256(&serde_json::to_vec(value).map_err(|e| AgentError::new(Code::Internal, e.to_string()))?))
}

macro_rules! rehearsed {
    ($stage:ident, $run:ident, $name:literal, $observe:path, $mutate:path) => {
        fn $stage(ask: &TargetAsk<'_>) -> Result<Staged, AgentError> {
            stage_rehearsed(ask, $name, $observe, $mutate, $run)
        }
        fn $run(ask: &TargetAsk<'_>, _identity: &str) -> Result<Value, AgentError> {
            run_real(ask, $name, $mutate)
        }
    };
}

/// Every leaf that differs between two JSON values, one line each. Arrays of objects with an "id" are keyed by it.
fn diff_lines(before: &Value, after: &Value) -> Vec<Line> {
    let (mut old, mut new) = (BTreeMap::new(), BTreeMap::new());
    flatten(before, String::new(), &mut old);
    flatten(after, String::new(), &mut new);
    let mut keys: Vec<&String> = old.keys().chain(new.keys()).collect();
    keys.sort();
    keys.dedup();
    keys.into_iter().filter(|key| old.get(*key) != new.get(*key)).map(|key| {
        let (subject, field) = match key.rsplit_once('/') {
            Some((head, tail)) => (head.trim_start_matches('/').to_owned(), tail.to_owned()),
            None => ("Workspace".to_owned(), key.clone()),
        };
        Line {
            subject: if subject.is_empty() { "Workspace".into() } else { subject },
            field,
            before: old.get(key).cloned().unwrap_or_else(|| "(none)".into()),
            after: new.get(key).cloned().unwrap_or_else(|| "(removed)".into()),
        }
    }).collect()
}

fn flatten(value: &Value, path: String, out: &mut BTreeMap<String, String>) {
    match value {
        Value::Object(map) => {
            for (key, inner) in map {
                flatten(inner, format!("{path}/{key}"), out);
            }
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                let key = item.get("id").and_then(Value::as_str).map(str::to_owned).unwrap_or_else(|| index.to_string());
                flatten(item, format!("{path}/{key}"), out);
            }
        }
        Value::String(text) => {
            out.insert(path, text.clone());
        }
        other => {
            out.insert(path, other.to_string());
        }
    }
}

fn observe_projects(store: &Workspace, _request: &Value) -> Result<Value, AgentError> {
    let rows = storage(store.list())?;
    Ok(Value::Object(rows.into_iter().map(|row| (row.id, json!({"name": row.name, "revision": row.revision}))).collect::<Map<_, _>>()))
}

fn observe_project(store: &Workspace, request: &Value) -> Result<Value, AgentError> {
    let id = request.get("project_id").and_then(Value::as_str).unwrap_or_default();
    let record = storage(store.load(id))?;
    let document = &record.state.document;
    let name = storage(store.list())?.into_iter().find(|row| row.id == id).map(|row| row.name).unwrap_or_default();
    Ok(json!({id: {
        "revision": record.revision,
        "name": name,
        "activities": document.input.activities.len(),
        "relationships": document.input.relationships.len(),
        "scheduled": record.state.calculation.is_some(),
    }}))
}

// ---------------------------------------------------------------------------------------------------------------
// EPS, portfolios, OBS
// ---------------------------------------------------------------------------------------------------------------

fn change_of<T: serde::de::DeserializeOwned>(ask: &TargetAsk<'_>) -> Result<T, AgentError> {
    let change = ask.request.get("change").cloned().unwrap_or(Value::Null);
    serde_json::from_value(change).map_err(|e| AgentError::invalid(format!("change: {e}")))
}

fn observe_eps(store: &Workspace, _: &Value) -> Result<Value, AgentError> {
    util::to_json(&storage(store.eps_directory())?)
}
fn mutate_eps(store: &mut Workspace, ask: &TargetAsk<'_>) -> Result<Value, AgentError> {
    util::to_json(&storage(store.apply_eps(change_of(ask)?))?)
}
rehearsed!(stage_eps, run_eps, "eps.change", observe_eps, mutate_eps);

pub(crate) static EPS_CHANGE: ReviewedTarget = ReviewedTarget {
    name: "eps.change",
    area: Area::Projects,
    targets: Targets::Local,
    effect: Effect::Project,
    summary: "Change the enterprise project structure (EPS): add, rename, move, copy or delete nodes and place projects in them. The change is the same JSON the desktop's EPS window saves (read projects.eps for the shape). The lines list every node and placement that changes.",
    schema: || object(json!({"change": open_object(json!({}), &[], "The EPS change (the same JSON `workspace apply-eps` reads).")}), &["change"]),
    example: || json!({"change": {"expected_revision": 1}}),
    stage: stage_eps,
};

fn observe_portfolios(store: &Workspace, _: &Value) -> Result<Value, AgentError> {
    util::to_json(&storage(store.portfolio_listing())?)
}
fn mutate_portfolios(store: &mut Workspace, ask: &TargetAsk<'_>) -> Result<Value, AgentError> {
    let change: sam_domain::portfolios::Change = change_of(ask)?;
    util::to_json(&storage(store.apply_portfolios(&change))?)
}
rehearsed!(stage_portfolios, run_portfolios, "portfolios.change", observe_portfolios, mutate_portfolios);

pub(crate) static PORTFOLIOS_CHANGE: ReviewedTarget = ReviewedTarget {
    name: "portfolios.change",
    area: Area::Projects,
    targets: Targets::Local,
    effect: Effect::Project,
    summary: "Change the portfolios: create, rename or delete a portfolio and choose which projects it holds. The change is the same JSON the desktop's Portfolios window saves (read projects.portfolios for the shape).",
    schema: || object(json!({"change": open_object(json!({}), &[], "The portfolio change (the same JSON `workspace apply-portfolios` reads).")}), &["change"]),
    example: || json!({"change": {"expected_revision": 1}}),
    stage: stage_portfolios,
};

fn observe_obs(store: &Workspace, _: &Value) -> Result<Value, AgentError> {
    util::to_json(&storage(store.obs())?)
}
fn obs(opened: &Opened, request: &Value) -> Result<Value, AgentError> {
    let _: Empty = parse(request)?;
    let Opened::Local { store, .. } = opened else { return Err(AgentError::new(Code::NotSupported, "The OBS is read from a local workspace.")) };
    Ok(json!({"obs": observe_obs(store, request)?}))
}
fn mutate_obs(store: &mut Workspace, ask: &TargetAsk<'_>) -> Result<Value, AgentError> {
    let change: sam_domain::obs::Change = change_of(ask)?;
    util::to_json(&storage(store.apply_obs(&change))?)
}
rehearsed!(stage_obs, run_obs, "obs.change", observe_obs, mutate_obs);

pub(crate) static OBS_CHANGE: ReviewedTarget = ReviewedTarget {
    name: "obs.change",
    area: Area::Projects,
    targets: Targets::Local,
    effect: Effect::Project,
    summary: "Change the OBS (organizational breakdown structure): add, edit, move or delete elements. The change is the same JSON the desktop's OBS window saves (read projects.obs for the shape).",
    schema: || object(json!({"change": open_object(json!({}), &[], "The OBS change (the same JSON `workspace apply-obs` reads).")}), &["change"]),
    example: || json!({"change": {"expected_revision": 1}}),
    stage: stage_obs,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

// ---------------------------------------------------------------------------------------------------------------
// Project copy and delete (the command layer's own Preview)
// ---------------------------------------------------------------------------------------------------------------

fn text_lines(subject: &str, lines: &[String]) -> Vec<Line> {
    lines.iter().enumerate().map(|(index, text)| Line {
        subject: subject.into(), field: format!("Line {}", index + 1), before: "(none)".into(), after: text.clone(),
    }).collect()
}

fn copy_request(ask: &TargetAsk<'_>) -> Result<sam_commands::project_copy::CopyRequest, AgentError> {
    parse(ask.request)
}

fn stage_copy(ask: &TargetAsk<'_>) -> Result<Staged, AgentError> {
    let (_, store) = local(ask, "projects.copy")?;
    let request = copy_request(ask)?;
    let preview = command(sam_commands::project_copy::copy_preview(store, &request))?;
    Ok(Staged::target(preview.preview_sha256.clone(), text_lines("Project copy", &preview.lines), vec![], util::to_json(&preview)?, run_copy))
}
fn run_copy(ask: &TargetAsk<'_>, identity: &str) -> Result<Value, AgentError> {
    let (path, _) = local(ask, "projects.copy")?;
    let mut store = storage(Workspace::open(path))?;
    let approval = sam_commands::lan::PreviewCommit { request: copy_request(ask)?, preview_sha256: identity.to_owned() };
    util::to_json(&command(sam_commands::project_copy::copy_commit(&mut store, approval))?)
}

pub(crate) static PROJECTS_COPY: ReviewedTarget = ReviewedTarget {
    name: "projects.copy",
    area: Area::Projects,
    targets: Targets::Local,
    effect: Effect::Project,
    summary: "Copy a project into a new project (new ID and name) in the same EPS node. The copy carries the schedule data and, for each option you name, baselines, resources, finance, codes and fields, notes and details, or issues. The lines say what the copy carries and what stays with the source; the source is not changed.",
    schema: || object(json!({
        "source": string("The Project ID to copy."),
        "new_id": string("The new Project ID (must not exist yet)."),
        "new_name": string("The new project's name."),
        "options": open_object(json!({
            "baselines": boolean("Copy the baselines."), "resources": boolean("Copy the resources and assignments."), "finance": boolean("Copy the finance data."),
            "codes_and_fields": boolean("Copy codes and user defined fields."), "notes_and_details": boolean("Copy notes and activity details."), "issues": boolean("Copy issues."),
        }), &[], "What the copy carries besides the schedule; all false when left out."),
    }), &["source", "new_id", "new_name"]),
    example: || json!({"source": "P1000", "new_id": "P1000-COPY", "new_name": "P1000 copy", "options": {"baselines": true, "resources": true}}),
    stage: stage_copy,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeleteAsk {
    project_id: String,
}

fn delete_request(ask: &TargetAsk<'_>) -> Result<sam_commands::project_copy::DeleteRequest, AgentError> {
    let asked: DeleteAsk = parse(ask.request)?;
    Ok(sam_commands::project_copy::DeleteRequest { project: asked.project_id })
}
fn stage_delete(ask: &TargetAsk<'_>) -> Result<Staged, AgentError> {
    let (_, store) = local(ask, "projects.delete")?;
    let preview = command(sam_commands::project_copy::delete_preview(store, &delete_request(ask)?))?;
    if !preview.refusals.is_empty() {
        return Err(AgentError::new(Code::InvalidEdit, format!("The project cannot be deleted: {}", preview.refusals.join(" "))));
    }
    Ok(Staged::target(preview.preview_sha256.clone(), text_lines("Project delete", &preview.lines), vec![], util::to_json(&preview)?, run_delete))
}
fn run_delete(ask: &TargetAsk<'_>, identity: &str) -> Result<Value, AgentError> {
    let (path, _) = local(ask, "projects.delete")?;
    let mut store = storage(Workspace::open(path))?;
    let approval = sam_commands::lan::PreviewCommit { request: delete_request(ask)?, preview_sha256: identity.to_owned() };
    util::to_json(&command(sam_commands::project_copy::delete_commit(&mut store, approval))?)
}

pub(crate) static PROJECTS_DELETE: ReviewedTarget = ReviewedTarget {
    name: "projects.delete",
    area: Area::Projects,
    targets: Targets::Local,
    effect: Effect::Project,
    summary: "Delete a project: removes the project, every stored revision of it, its EPS placement and its calendar bindings from the workspace, and cannot be undone (back the workspace up first). It is refused while the project is locked or other projects have relationships with its activities. The lines say exactly what is removed.",
    schema: || object(json!({"project_id": string("The Project ID to delete.")}), &["project_id"]),
    example: || json!({"project_id": "P1000-COPY"}),
    stage: stage_delete,
};

// ---------------------------------------------------------------------------------------------------------------
// Restore: an earlier revision of a project, or a project from a backup file
// ---------------------------------------------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RestoreRequest {
    project_id: String,
    current_revision: i64,
    restore_revision: i64,
}

fn mutate_restore(store: &mut Workspace, ask: &TargetAsk<'_>) -> Result<Value, AgentError> {
    let request: RestoreRequest = parse(ask.request)?;
    let head = storage(store.load(&request.project_id))?.revision;
    if head != request.current_revision {
        return Err(AgentError::new(Code::RevisionConflict, format!(
            "Project {} is at revision {head}, not {}. Read it again and preview again.", request.project_id, request.current_revision
)).with_revision(head));
    }
    let mut session = command(sam_commands::Session::recover(store, &request.project_id, request.restore_revision))?;
    let revision = command(session.save(store))?;
    Ok(json!({"project": request.project_id, "restored_from_revision": request.restore_revision, "saved_revision": revision}))
}
rehearsed!(stage_restore, run_restore, "projects.restore", observe_project, mutate_restore);

pub(crate) static PROJECTS_RESTORE: ReviewedTarget = ReviewedTarget {
    name: "projects.restore",
    area: Area::Projects,
    targets: Targets::Local,
    effect: Effect::Project,
    summary: "Restore a project to what it was at an earlier revision (projects.history lists them). It saves the old state as a new revision on top, so nothing is lost: the current state stays in the history. The lines show what the project holds now and what it will hold.",
    schema: || object(json!({
        "project_id": string("The Project ID."),
        "current_revision": integer("The project's current revision (from projects.list)."),
        "restore_revision": integer("The earlier revision to restore."),
    }), &["project_id", "current_revision", "restore_revision"]),
    example: || json!({"project_id": "P1000", "current_revision": 7, "restore_revision": 4}),
    stage: stage_restore,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RestoreBackupRequest {
    backup_file: String,
    project_id: String,
    #[serde(default)]
    current_revision: Option<i64>,
}

fn backup_path(ask: &TargetAsk<'_>, request: &RestoreBackupRequest) -> Result<std::path::PathBuf, AgentError> {
    ask.context.input_path(&request.backup_file)
}

fn mutate_restore_backup(store: &mut Workspace, ask: &TargetAsk<'_>) -> Result<Value, AgentError> {
    let request: RestoreBackupRequest = parse(ask.request)?;
    let path = backup_path(ask, &request)?;
    let revision = storage(store.restore_project_from(&path, &request.project_id, request.current_revision))?;
    Ok(json!({"project": request.project_id, "saved_revision": revision}))
}
fn observe_restore_backup(store: &Workspace, _: &Value) -> Result<Value, AgentError> {
    observe_projects(store, &Value::Null)
}
rehearsed!(stage_restore_backup, run_restore_backup, "projects.restore_from_backup", observe_restore_backup, mutate_restore_backup);

pub(crate) static PROJECTS_RESTORE_FROM_BACKUP: ReviewedTarget = ReviewedTarget {
    name: "projects.restore_from_backup",
    area: Area::Projects,
    targets: Targets::Local,
    effect: Effect::Project,
    summary: "Restore one project from a backup file of a workspace. With current_revision (the project's revision now) it replaces that project's state with the backup's as a new revision on top; without it the project must not exist yet and is added as a new project. The lines show the project before and after. The backup file is read from an --in-dir folder.",
    schema: || object(json!({
        "backup_file": string("The backup file (a workspace file made by workspace.backup); read from an --in-dir folder."),
        "project_id": string("The Project ID in the backup."),
        "current_revision": integer("The project's current revision, to replace it; left out to add it as a new project."),
    }), &["backup_file", "project_id"]),
    example: || json!({"backup_file": "D:\\Plans\\backups\\plans-backup.db", "project_id": "P1000", "current_revision": 7}),
    stage: stage_restore_backup,
};

// ---------------------------------------------------------------------------------------------------------------
// Backup of the whole workspace (a new file)
// ---------------------------------------------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BackupRequest {
    file: String,
}

fn stage_backup(ask: &TargetAsk<'_>) -> Result<Staged, AgentError> {
    let (path, store) = local(ask, "workspace.backup")?;
    let request: BackupRequest = parse(ask.request)?;
    let target = ask.context.output_path_ext(&request.file, &["db", "sam"])?;
    if target.exists() {
        return Err(AgentError::new(Code::FileExists, format!("{} already exists; choose a new file name.", target.display())));
    }
    let projects = observe_projects(store, &Value::Null)?;
    let count = projects.as_object().map_or(0, Map::len);
    let identity = fingerprint(&json!(["workspace.backup", path.display().to_string(), target.display().to_string(), projects]))?;
    let lines = vec![
        Line { subject: "Backup".into(), field: "File".into(), before: "(none)".into(), after: target.display().to_string() },
        Line { subject: "Backup".into(), field: "Projects".into(), before: "(none)".into(), after: count.to_string() },
    ];
    Ok(Staged::target(identity, lines, vec![], json!({"projects": projects}), run_backup))
}
fn run_backup(ask: &TargetAsk<'_>, _identity: &str) -> Result<Value, AgentError> {
    let (_, store) = local(ask, "workspace.backup")?;
    let request: BackupRequest = parse(ask.request)?;
    let target = ask.context.output_path_ext(&request.file, &["db", "sam"])?;
    if target.exists() {
        return Err(AgentError::new(Code::FileExists, format!("{} already exists; choose a new file name.", target.display())));
    }
    storage(store.backup(&target))?;
    Ok(json!({"file": target.display().to_string()}))
}

pub(crate) static WORKSPACE_BACKUP: ReviewedTarget = ReviewedTarget {
    name: "workspace.backup",
    area: Area::Projects,
    targets: Targets::Local,
    effect: Effect::File,
    summary: "Back the whole workspace up to a new, verified file (every project and its history, and every saved submission, Time Impact and Window Analysis, deliberate mark and pack setting). Nothing in the workspace changes. The file goes into an --out-dir folder and must not exist yet.",
    schema: || object(json!({"file": string("The new backup file. A restricted agent writes only inside its export folders; outputs are create-only.")}), &["file"]),
    example: || json!({"file": "D:\\Plans\\backups\\plans-backup.db"}),
    stage: stage_backup,
};

// ---------------------------------------------------------------------------------------------------------------
// Resource copy between projects
// ---------------------------------------------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ResourceCopyRequest {
    project_id: String,
    mapping: Value,
}

fn resource_copy_plan(ask: &TargetAsk<'_>) -> Result<(Vec<u8>, Value), AgentError> {
    let request: ResourceCopyRequest = parse(ask.request)?;
    let (_, store) = local(ask, "resources.copy")?;
    let mapping = serde_json::from_value(request.mapping).map_err(|e| AgentError::invalid(format!("mapping: {e}")))?;
    let plan = command(sam_commands::resource_copy::prepare(store, &request.project_id, mapping))?;
    let mut bytes = serde_json::to_vec_pretty(&plan).map_err(|e| AgentError::new(Code::Internal, e.to_string()))?;
    bytes.push(b'\n');
    Ok((bytes, util::to_json(&plan)?))
}

fn stage_resource_copy(ask: &TargetAsk<'_>) -> Result<Staged, AgentError> {
    let (bytes, plan) = resource_copy_plan(ask)?;
    let mut lines = Vec::new();
    for key in ["resources", "assignments", "roles"] {
        if let Some(rows) = plan.get(key).and_then(Value::as_array) {
            lines.push(Line { subject: "Resource copy".into(), field: key.into(), before: "(none)".into(), after: format!("{} to copy", rows.len()) });
        }
    }
    lines.push(Line { subject: "Resource copy".into(), field: "Review SHA-256".into(), before: "(none)".into(), after: sam_domain::sha256(&bytes) });
    Ok(Staged::target(sam_domain::sha256(&bytes), lines, vec![], json!({"plan": plan}), run_resource_copy))
}
fn run_resource_copy(ask: &TargetAsk<'_>, identity: &str) -> Result<Value, AgentError> {
    let request: ResourceCopyRequest = parse(ask.request)?;
    let (bytes, _) = resource_copy_plan(ask)?;
    let (path, _) = local(ask, "resources.copy")?;
    let mut store = storage(Workspace::open(path))?;
    util::to_json(&command(sam_commands::resource_copy::apply(&mut store, &request.project_id, &bytes, identity))?)
}

pub(crate) static RESOURCES_COPY: ReviewedTarget = ReviewedTarget {
    name: "resources.copy",
    area: Area::Resources,
    targets: Targets::Local,
    effect: Effect::Project,
    summary: "Copy the resources and assignments of a project imported from a file into a new project, with the mapping you give (what each source resource and assignment becomes). The lines count what is copied; the review code is the plan's SHA-256. The source project is not changed.",
    schema: || object(json!({
        "project_id": string("The source Project ID (a project imported from a file)."),
        "mapping": open_object(json!({}), &[], "The copy mapping: source_revision, xer_sha256, source_project_id, destination_id, destination_name, resources and assignments (the same JSON `workspace prepare-resource-copy` reads)."),
    }), &["project_id", "mapping"]),
    example: || json!({"project_id": "P1000", "mapping": {"source_revision": 1}}),
    stage: stage_resource_copy,
};

// ---------------------------------------------------------------------------------------------------------------
// A group of projects scheduled and leveled together
// ---------------------------------------------------------------------------------------------------------------

fn group_lines(subject: &str, lines: &[sam_commands::group_schedule_review::GroupReviewLine]) -> Vec<Line> {
    lines.iter().map(|line| Line {
        subject: format!("{subject}: {} {}", line.project, line.subject), field: line.field.clone(), before: line.before.clone(), after: line.after.clone(),
    }).collect()
}

fn group_request(ask: &TargetAsk<'_>) -> Result<sam_commands::project_group::Request, AgentError> {
    parse(ask.request)
}

fn stage_group_schedule(ask: &TargetAsk<'_>) -> Result<Staged, AgentError> {
    let (_, store) = local(ask, "group.schedule")?;
    let preview = command(sam_commands::group_schedule_review::preview_saved(store, group_request(ask)?))?;
    let details = json!({"projects": preview.projects(), "options_from": preview.source()});
    Ok(Staged::target(preview.preview_sha256().to_owned(), group_lines("Schedule", preview.lines()), vec![], details, run_group_schedule))
}
fn run_group_schedule(ask: &TargetAsk<'_>, identity: &str) -> Result<Value, AgentError> {
    let (path, _) = local(ask, "group.schedule")?;
    let mut store = storage(Workspace::open(path))?;
    let saved = command(sam_commands::group_schedule_review::commit_saved(&mut store, group_request(ask)?, identity))?;
    util::to_json(&saved)
}

pub(crate) static GROUP_SCHEDULE: ReviewedTarget = ReviewedTarget {
    name: "group.schedule",
    area: Area::Scheduling,
    targets: Targets::Local,
    effect: Effect::Project,
    summary: "Schedule several projects of the workspace together (Schedule on an open group), using the schedule options of one of them. The lines list every value that changes in each project; each project is saved as a new revision, only if every project is still at the revision you named.",
    schema: || object(json!({
        "projects": array(object(json!({"id": string("The Project ID."), "revision": integer("Its current revision (from projects.list).")}), &["id", "revision"]), "The projects, each with the revision you read."),
        "options_from": string("The Project ID whose schedule options the group uses."),
        "data_date": string("A new data date for the group, YYYY-MM-DD HH:MM; left out: each project's own."),
    }), &["projects", "options_from"]),
    example: || json!({"projects": [{"id": "P1000", "revision": 3}, {"id": "P1001", "revision": 2}], "options_from": "P1000"}),
    stage: stage_group_schedule,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GroupOptionsRequest {
    request: sam_commands::project_group::OptionsRequest,
    choice: String,
}

fn group_options(ask: &TargetAsk<'_>) -> Result<(sam_commands::project_group::OptionsRequest, sam_commands::project_group::SavedOptions), AgentError> {
    let request: GroupOptionsRequest = parse(ask.request)?;
    let choice = match request.choice.as_str() {
        "selected" => sam_commands::project_group::SavedOptions::Selected,
        "default" => sam_commands::project_group::SavedOptions::Default,
        _ => return Err(AgentError::invalid("choice is selected or default.")),
    };
    Ok((request.request, choice))
}
fn stage_group_options(ask: &TargetAsk<'_>) -> Result<Staged, AgentError> {
    let (_, store) = local(ask, "group.options")?;
    let (request, choice) = group_options(ask)?;
    let preview = command(sam_commands::project_group::preview_saved_options(store, request, choice))?;
    Ok(Staged::target(preview.preview_sha256.clone(), group_lines("Options", &preview.lines), vec![], json!({}), run_group_options))
}
fn run_group_options(ask: &TargetAsk<'_>, identity: &str) -> Result<Value, AgentError> {
    let (path, _) = local(ask, "group.options")?;
    let mut store = storage(Workspace::open(path))?;
    let (request, choice) = group_options(ask)?;
    util::to_json(&command(sam_commands::project_group::persist_saved_options(&mut store, request, choice, identity))?)
}

pub(crate) static GROUP_OPTIONS: ReviewedTarget = ReviewedTarget {
    name: "group.options",
    area: Area::Scheduling,
    targets: Targets::Local,
    effect: Effect::Project,
    summary: "Give every project of a group the same schedule options: those of one chosen project (choice selected) or SAM's defaults (choice default). The lines list every option that changes in each project.",
    schema: || object(json!({
        "request": open_object(json!({}), &["projects", "options_from"], "The group: projects (each {id, revision}) and options_from (the Project ID whose options are used)."),
        "choice": one_of(&["selected", "default"], "selected: the options of options_from; default: SAM's default options."),
    }), &["request", "choice"]),
    example: || json!({"request": {"projects": [{"id": "P1000", "revision": 3}, {"id": "P1001", "revision": 2}], "options_from": "P1000"}, "choice": "selected"}),
    stage: stage_group_options,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LevelOptionsRequest {
    request: sam_commands::leveling_group::OptionsRequest,
}

fn observe_level_options(store: &Workspace, request: &Value) -> Result<Value, AgentError> {
    let ids: Vec<String> = request.pointer("/request/projects").and_then(Value::as_array).into_iter().flatten()
.filter_map(|row| row.get("id").and_then(Value::as_str).map(str::to_owned)).collect();
    let mut seen = Map::new();
    for id in ids {
        let record = storage(store.load(&id))?;
        seen.insert(id, json!({"revision": record.revision, "level_settings": util::to_json(&record.state.leveling_options)?}));
    }
    Ok(Value::Object(seen))
}
fn mutate_level_options(store: &mut Workspace, ask: &TargetAsk<'_>) -> Result<Value, AgentError> {
    let request: LevelOptionsRequest = parse(ask.request)?;
    util::to_json(&command(sam_commands::leveling_group::save_options(store, request.request))?)
}
rehearsed!(stage_level_options, run_level_options, "group.level_options", observe_level_options, mutate_level_options);

pub(crate) static GROUP_LEVEL_OPTIONS: ReviewedTarget = ReviewedTarget {
    name: "group.level_options",
    area: Area::Scheduling,
    targets: Targets::Local,
    effect: Effect::Project,
    summary: "Save the Level settings of one project as the Level settings of every project in a group (needed before group.level can level them together). The lines list each project's setting before and after.",
    schema: || object(json!({
        "request": open_object(json!({}), &["projects", "options_from"], "The group: projects (at least two, each {id, revision}), options_from (the Project ID whose Level settings are used) and optionally minimum_preserved_float_hours."),
    }), &["request"]),
    example: || json!({"request": {"projects": [{"id": "P1000", "revision": 3}, {"id": "P1001", "revision": 2}], "options_from": "P1000"}}),
    stage: stage_level_options,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GroupLevelRequest {
    request: sam_domain::leveling::GroupLevelingRequest,
    backup_file: String,
}

fn group_level_proposal(ask: &TargetAsk<'_>) -> Result<(sam_domain::leveling::GroupLevelingProposal, std::path::PathBuf), AgentError> {
    let request: GroupLevelRequest = parse(ask.request)?;
    let (_, store) = local(ask, "group.level")?;
    let backup = ask.context.output_path_ext(&request.backup_file, &["db", "sam"])?;
    if backup.exists() {
        return Err(AgentError::new(Code::FileExists, format!("{} already exists; choose a new file name for the backup.", backup.display())));
    }
    Ok((command(sam_commands::leveling_group::prepare_leveling(store, request.request))?, backup))
}
fn stage_group_level(ask: &TargetAsk<'_>) -> Result<Staged, AgentError> {
    let (proposal, backup) = group_level_proposal(ask)?;
    let mut lines = Vec::new();
    for (project, report) in &proposal.reports {
        for row in report.activities.iter().filter(|row| row.delay_elapsed_hours > 0) {
            lines.push(Line { subject: format!("Level: {project} activity {}", row.activity_id), field: "Leveled start".into(), before: row.baseline_start.clone(), after: row.proposed_start.clone() });
        }
        for id in &report.unable_to_level {
            lines.push(Line { subject: format!("Level: {project} activity {id}"), field: "Leveling".into(), before: "Not leveled".into(), after: "Could not be leveled".into() });
        }
    }
    lines.push(Line { subject: "Level".into(), field: "Backup before saving".into(), before: "(none)".into(), after: backup.display().to_string() });
    let identity = fingerprint(&util::to_json(&proposal)?)?;
    Ok(Staged::target(identity, lines, vec![], json!({}), run_group_level))
}
fn run_group_level(ask: &TargetAsk<'_>, _identity: &str) -> Result<Value, AgentError> {
    let (proposal, backup) = group_level_proposal(ask)?;
    let (path, _) = local(ask, "group.level")?;
    let mut store = storage(Workspace::open(path))?;
    util::to_json(&command(sam_commands::leveling_group::accept_leveling(&mut store, proposal, &backup))?)
}

pub(crate) static GROUP_LEVEL: ReviewedTarget = ReviewedTarget {
    name: "group.level",
    area: Area::Scheduling,
    targets: Targets::Local,
    effect: Effect::Project,
    summary: "Level Resources across several projects that share resources: delays activities so no shared resource is overallocated, and keeps each project's leveling scenario (the Schedule dates stay as they are). A backup of the whole workspace is written first to a new file. The lines list each activity that starts later.",
    schema: || object(json!({
        "request": open_object(json!({}), &["projects"], "The group: projects, each {project_id, revision, priorities [{activity_id, priority}], shared_resource_ids {local resource ID: shared resource ID}}."),
        "backup_file": string("A new file for the backup made before the scenarios are saved (an --out-dir folder)."),
    }), &["request", "backup_file"]),
    example: || json!({"request": {"projects": [{"project_id": "P1000", "revision": 3, "priorities": [], "shared_resource_ids": {"R1": "CREW"}}]}, "backup_file": "D:\\Plans\\backups\\before-level.db"}),
    stage: stage_group_level,
};

// ---------------------------------------------------------------------------------------------------------------
// Reports
// ---------------------------------------------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CheckerRequest {
    projects: Vec<String>,
    #[serde(default)]
    options: Option<Value>,
    #[serde(default)]
    html: bool,
}

fn project_checker(opened: &Opened, request: &Value) -> Result<Value, AgentError> {
    let request: CheckerRequest = parse(request)?;
    let Opened::Local { store, .. } = opened else { return Err(AgentError::new(Code::NotSupported, "Project Checker reads a local workspace.")) };
    let asked: sam_commands::project_checker::Request = serde_json::from_value(json!({"projects": request.projects, "options": request.options.unwrap_or_else(|| json!({}))}))
.map_err(|e| AgentError::invalid(format!("options: {e}")))?;
    let report = command(sam_commands::project_checker::read_workspace(store, &asked))?;
    let mut data = json!({"report": util::to_json(&report)?});
    if request.html {
        data["html"] = Value::String(sam_commands::project_checker::html(&report));
    }
    Ok(data)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ComparisonRequest {
    comparison: Value,
}

fn schedule_comparison(opened: &Opened, request: &Value) -> Result<Value, AgentError> {
    let request: ComparisonRequest = parse(request)?;
    let Opened::Local { store, .. } = opened else { return Err(AgentError::new(Code::NotSupported, "Schedule Comparison reads a local workspace.")) };
    let asked: sam_commands::schedule_comparison::Request = serde_json::from_value(request.comparison).map_err(|e| AgentError::invalid(format!("comparison: {e}")))?;
    let original = command(sam_commands::Session::open(store, asked.original.project_id()))?;
    let revised = command(sam_commands::Session::open(store, asked.revised.project_id()))?;
    let (report, bytes) = command(sam_commands::schedule_comparison::run(&original, &revised, &asked))?;
    Ok(json!({
        "summary": util::to_json(&report.summary)?,
        "project_changes": report.project_changes.len(),
        "not_compared": util::to_json(&report.not_compared)?,
        "rendered": String::from_utf8_lossy(&bytes),
    }))
}

fn builtin_list(_: &Opened, request: &Value) -> Result<Value, AgentError> {
    let _: Empty = parse(request)?;
    let reports = command(sam_commands::compat_builtin_reports::builtin_reports())?;
    Ok(json!({"reports": reports.iter().map(|r| json!({"id": r.id, "name": r.name, "group": r.group, "scope": r.scope, "runnable": r.runnable})).collect::<Vec<_>>()}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BuiltinExportRequest {
    report: String,
    kind: String,
    file: String,
    #[serde(default)]
    run_date: Option<String>,
}

pub(crate) static REPORT_BUILTIN_EXPORT: Reviewed = Reviewed {
    name: "report.builtin_export",
    area: Area::Reports,
    targets: Targets::Local,
    effect: Effect::File,
    summary: "Run one built-in report (report.builtin_list names them) on the project and write it as an HTML page or a delimited text file into an --out-dir folder. The lines give the file, the report, its record count and the file's SHA-256. The project is not changed.",
    schema: || object(json!({
        "report": string("The built-in report's ID (from report.builtin_list)."),
        "kind": one_of(&["html", "text"], "html: an HTML page; text: a delimited text file."),
        "file": string("The new file (an --out-dir folder); outputs are create-only."),
        "run_date": string("The date printed on the report, YYYY-MM-DD; left out: today."),
    }), &["report", "kind", "file"]),
    example: || json!({"report": "R1", "kind": "html", "file": "D:\\Plans\\exports\\report.html"}),
    stage: stage_builtin_export,
};

fn builtin_run(ask: &Ask<'_>) -> Result<(BuiltinExportRequest, std::path::PathBuf, sam_commands::compat_builtin_reports::BuiltinReportOutput, sam_commands::compat_builtin_reports::BuiltinReportFile), AgentError> {
    let request: BuiltinExportRequest = parse(ask.request)?;
    let file = command(sam_commands::compat_builtin_reports::file_kind(&request.kind))?;
    let allowed: &[&str] = if request.kind == "html" { &["html", "htm"] } else { &["txt", "csv", "tsv"] };
    let path = ask.context.output_path_ext(&request.file, allowed)?;
    let date = command(sam_commands::compat_builtin_reports::run_date(request.run_date.as_deref()))?;
    let output = command(ask.project.session.run_builtin_report(&request.report, date))?;
    Ok((request, path, output, file))
}

fn builtin_bytes<'a>(output: &'a sam_commands::compat_builtin_reports::BuiltinReportOutput, file: &sam_commands::compat_builtin_reports::BuiltinReportFile) -> &'a [u8] {
    match file {
        sam_commands::compat_builtin_reports::BuiltinReportFile::Html => &output.html,
        sam_commands::compat_builtin_reports::BuiltinReportFile::Text => &output.text,
    }
}

fn stage_builtin_export(ask: &Ask<'_>) -> Result<Staged, AgentError> {
    let (request, path, output, file) = builtin_run(ask)?;
    if path.exists() {
        return Err(AgentError::new(Code::FileExists, format!("{} already exists; choose a new file name.", path.display())));
    }
    let bytes = builtin_bytes(&output, &file);
    let sha = sam_domain::sha256(bytes);
    let line = |field: &str, after: String| Line { subject: "Report file".into(), field: field.into(), before: "(none)".into(), after };
    let lines = vec![
        line("File", path.display().to_string()),
        line("Report", output.name.clone()),
        line("Records", output.records.to_string()),
        line("Bytes", bytes.len().to_string()),
        line("SHA-256", sha.clone()),
    ];
    let identity = fingerprint(&json!([ask.project.id, ask.expected_revision, request.report, request.kind, sha]))?;
    Ok(Staged::file(identity, lines, vec![], json!({"file": path.display().to_string()}), write_builtin))
}

fn write_builtin(ask: &Ask<'_>, _identity: &str) -> Result<Value, AgentError> {
    let (_, path, output, file) = builtin_run(ask)?;
    command(sam_commands::write_new(&path, builtin_bytes(&output, &file)))?;
    Ok(json!({"file": path.display().to_string(), "report": output.name, "records": output.records}))
}
