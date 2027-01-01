//! Area Codes: a project's structure codes (project, resource, role and assignment code types), activity codes and
//! reviewed changes the command line already has; each change stages through the family's own `stage` (the one
//! `workspace preview-codes` / `preview-activity-codes` / `preview-udfs` / `preview-activity-udfs` call) and on the
//! shared server through its reviewed route.
//!
//! Workspace-level changes (the enterprise code dictionary and the global dictionary lists, including the shifts)
//! are project-less reviewed changes (`ReviewedTarget`): `enterprise_codes.change` and `dictionaries.change`, local
//! workspaces only (the shared server's dictionaries are administration, which agents never get). Cost accounts
//! change through `costs.change`.
use super::resources::{changes_schema, family_ops};
use super::util::{self, parse};
use crate::error::{AgentError, Code};
use crate::registry::{Area, Builder, Effect, Read, ReadRun};
use crate::review::{Ask, Line, Reviewed, ReviewedTarget, Staged, TargetAsk};
use crate::schema::{array, integer, object, open_object};
use crate::target::{Opened, Project, Targets};
use serde::Deserialize;
use serde_json::{Value, json};

pub(crate) fn register(builder: &mut Builder) {
    builder.read(Read {
        name: "codes.list",
        area: Area::Codes,
        targets: Targets::Both,
        summary: "A project's project, resource, role and assignment code types and values, with each assignment and the enterprise dictionary comparison (the codes report).",
        schema: || object(json!({}), &[]),
        example: || json!({}),
        run: ReadRun::Project(codes),
    });
    builder.read(Read {
        name: "activity_codes.list",
        area: Area::Codes,
        targets: Targets::Both,
        summary: "A project's activity code definitions and their values (or, for a project opened from a source file, the retained definitions).",
        schema: || object(json!({}), &[]),
        example: || json!({}),
        run: ReadRun::Project(activity_codes),
    });
    builder.read(Read {
        name: "activity_codes.assignments",
        area: Area::Codes,
        targets: Targets::Both,
        summary: "The activity code values assigned to each activity, with the code and value names.",
        schema: || object(json!({}), &[]),
        example: || json!({}),
        run: ReadRun::Project(activity_code_assignments),
    });
    builder.read(Read {
        name: "udfs.list",
        area: Area::Codes,
        targets: Targets::Both,
        summary: "A project's user defined fields of every subject except activities (project, WBS, resource, assignment, step) and their values (the UDF report).",
        schema: || object(json!({}), &[]),
        example: || json!({}),
        run: ReadRun::Project(udfs),
    });
    builder.read(Read {
        name: "activity_udfs.list",
        area: Area::Codes,
        targets: Targets::Both,
        summary: "A project's activity user defined field definitions (text, indicator, integer, number, exact) and every activity's values.",
        schema: || object(json!({}), &[]),
        example: || json!({}),
        run: ReadRun::Project(activity_udfs),
    });
    builder.read(Read {
        name: "enterprise_codes.list",
        area: Area::Codes,
        targets: Targets::Both,
        summary: "The enterprise code dictionary: project, resource, role and assignment code types and values every project can copy from.",
        schema: || object(json!({}), &[]),
        example: || json!({}),
        run: ReadRun::Target(enterprise_codes),
    });
    builder.read(Read {
        name: "dictionaries.global",
        area: Area::Codes,
        targets: Targets::Local,
        summary: "The workspace's global dictionary lists: curves, shifts, step templates, roles, global and EPS activity codes, cost accounts and user defined field definitions.",
        schema: || object(json!({}), &[]),
        example: || json!({}),
        run: ReadRun::Target(global_dictionaries),
    });
    builder.reviewed_target(&ENTERPRISE_CODES_CHANGE);
    builder.reviewed_target(&DICTIONARIES_CHANGE);
    builder.reviewed(&CODES_CHANGE);
    builder.reviewed(&ACTIVITY_CODES_CHANGE);
    builder.reviewed(&UDFS_CHANGE);
    builder.reviewed(&ACTIVITY_UDFS_CHANGE);
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NoFields {}

fn enterprise_of(project: &Project) -> Result<sam_domain::enterprise_codes::Saved, AgentError> {
    match &project.opened {
        Opened::Local { store, .. } => store.enterprise_codes().map_err(AgentError::from_storage),
        Opened::Shared { client, .. } => client.enterprise_codes().map_err(|e| AgentError::from_server(&e)),
    }
}

fn codes(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let _: NoFields = parse(request)?;
    let dictionary = enterprise_of(project)?;
    let report = sam_commands::structure_codes::report_with_enterprise(&project.session, &dictionary).map_err(AgentError::from_command)?;
    Ok(json!({"project": project.id, "revision": project.revision(), "codes": report}))
}

fn activity_codes(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let _: NoFields = parse(request)?;
    let document = project.session.document();
    if let Some(source) = &document.source_xer {
        let retained = sam_exchange::source_activity_code_definitions::read(source, &project.id).map_err(AgentError::from_command)?;
        return Ok(json!({
            "project": project.id, "revision": project.revision(),
            "scope": "retained source project activity code definitions",
            "retained_project_activity_codes": util::to_json(&retained)?,
        }));
    }
    let definitions = sam_commands::activity_code_directory(document).map_err(AgentError::from_command)?;
    Ok(json!({
        "project": project.id, "revision": project.revision(),
        "scope": sam_domain::activity_codes::SCOPE,
        "definitions": util::to_json(&definitions)?,
    }))
}

fn activity_code_assignments(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let _: NoFields = parse(request)?;
    let document = project.session.document();
    let codes = sam_commands::activity_code_directory(document).map_err(AgentError::from_command)?;
    let assignments = sam_commands::activity_code_assignments(document).map_err(AgentError::from_command)?;
    let rows: Vec<Value> = assignments.iter().filter_map(|row| {
        let code = codes.iter().find(|code| code.id == row.code_id)?;
        let value = code.values.iter().find(|value| value.id == row.value_id)?;
        Some(json!({
            "activity_id": row.activity_id, "code_id": row.code_id, "value_id": row.value_id,
            "code_name": code.name, "value_name": value.name, "description": value.description,
        }))
    }).collect();
    Ok(json!({"project": project.id, "revision": project.revision(), "scope": sam_domain::activity_codes::SCOPE, "assignments": rows}))
}

fn udfs(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let _: NoFields = parse(request)?;
    let report = sam_commands::subject_udf::report(&project.session).map_err(AgentError::from_command)?;
    Ok(json!({"project": project.id, "revision": project.revision(), "udfs": report}))
}

fn activity_udfs(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let _: NoFields = parse(request)?;
    let document = project.session.document();
    if let Some(source) = &document.source_xer {
        let retained = sam_exchange::source_activity_fields::read(source).map_err(AgentError::from_command)?;
        return Ok(json!({
            "project": project.id, "revision": project.revision(),
            "scope": "retained Activity Text fields",
            "retained_activity_text": util::to_json(&retained)?,
        }));
    }
    let (definitions, values) = sam_commands::activity_custom_fields(document).map_err(AgentError::from_command)?;
    let rows: Vec<Value> = values.iter().filter_map(|value| {
        let field = definitions.iter().find(|definition| definition.id == value.field_id())?;
        let mut row = json!({"activity_id": value.activity_id(), "field_id": value.field_id(), "field_name": field.name, "data_type": field.data_type});
        match value {
            sam_domain::activity_udf::FieldValue::Text(v) => row["text"] = json!(v.text),
            sam_domain::activity_udf::FieldValue::Indicator(v) => row["color"] = json!(v.color),
            sam_domain::activity_udf::FieldValue::Integer(v) => row["integer"] = json!(v.integer),
            sam_domain::activity_udf::FieldValue::Number(v) => row["number"] = json!(v.number),
            sam_domain::activity_udf::FieldValue::Exact(v) => row["value"] = json!(v.value),
        }
        Some(row)
    }).collect();
    Ok(json!({
        "project": project.id, "revision": project.revision(), "scope": sam_domain::activity_udf::SCOPE,
        "definitions": util::to_json(&definitions)?, "values": rows,
    }))
}

fn enterprise_codes(opened: &Opened, request: &Value) -> Result<Value, AgentError> {
    let _: NoFields = parse(request)?;
    let saved = match opened {
        Opened::Local { store, .. } => store.enterprise_codes().map_err(AgentError::from_storage)?,
        Opened::Shared { client, .. } => client.enterprise_codes().map_err(|e| AgentError::from_server(&e))?,
    };
    Ok(json!({"enterprise_codes": util::to_json(&saved)?}))
}

fn global_dictionaries(opened: &Opened, request: &Value) -> Result<Value, AgentError> {
    let _: NoFields = parse(request)?;
    let Opened::Local { store, .. } = opened else {
        return Err(AgentError::new(Code::NotSupported, "The global dictionary lists are read from a local workspace."));
    };
    let lists = store.global_dictionaries().map_err(AgentError::from_storage)?;
    Ok(json!({"dictionaries": util::to_json(&lists)?}))
}

// ---- codes.change: project, resource, role and assignment code types, values and assignments ----

pub(crate) static CODES_CHANGE: Reviewed = Reviewed {
    name: "codes.change",
    area: Area::Codes,
    targets: Targets::Both,
    effect: Effect::Project,
    summary: "Change a project's project, resource, role and assignment codes through the reviewed codes route: save or remove code types and values, move them, assign or clear codes, set defaults, copy an enterprise code type (the changes `workspace preview-codes` takes).",
    schema: || object(json!({
        "changes": changes_schema::<sam_commands::structure_codes::Request>("The code changes, for example save_code_type, save_code_value, assign_code, use_enterprise_code_type."),
    }), &["changes"]),
    example: || json!({"changes": [{"command": "save_code_type", "subject": "resource", "id": "TRADE", "name": "Trade", "max_length": 20, "replace": false}]}),
    stage: stage_codes,
};

family_ops!(stage_codes, commit_codes, sam_commands::structure_codes::Request,
    |ask: &Ask<'_>, base: sam_commands::lan::ProjectRevision, request: &sam_commands::structure_codes::Request| {
        let dictionary = ask.project.opened.store().map(|store| store.enterprise_codes()).transpose()?;
        sam_commands::structure_codes::stage_with(base, request, dictionary.as_ref())
    },
    preview_codes, commit_codes);

// ---- activity_codes.change: activity code definitions, values, colors and assignments ----

pub(crate) static ACTIVITY_CODES_CHANGE: Reviewed = Reviewed {
    name: "activity_codes.change",
    area: Area::Codes,
    targets: Targets::Both,
    effect: Effect::Project,
    summary: "Change a project's activity codes through the reviewed activity-code route: save or remove code definitions and values, set parents and colors, move values, assign or clear an activity's value.",
    schema: || object(json!({
        "changes": changes_schema::<sam_commands::activity_code_definitions::Request>("The activity code changes, for example save_activity_code_definition, save_activity_code_value, assign_activity_code."),
    }), &["changes"]),
    example: || json!({"changes": [{"command": "save_activity_code_definition", "id": "PHASE", "name": "Phase", "max_length": 10, "replace": false}]}),
    stage: stage_activity_codes,
};

family_ops!(stage_activity_codes, commit_activity_codes, sam_commands::activity_code_definitions::Request,
    |_: &Ask<'_>, base: sam_commands::lan::ProjectRevision, request: &sam_commands::activity_code_definitions::Request|
        sam_commands::activity_code_definitions::stage(base, request).map(|staged| staged.session),
    preview_activity_codes, commit_activity_codes);

// ---- udfs.change: user defined fields of the non-activity subjects ----

pub(crate) static UDFS_CHANGE: Reviewed = Reviewed {
    name: "udfs.change",
    area: Area::Codes,
    targets: Targets::Both,
    effect: Effect::Project,
    summary: "Change a project's user defined fields (project, WBS, resource, assignment, step subjects) through the reviewed UDF route: save or remove field definitions, set or clear values and defaults.",
    schema: || object(json!({
        "changes": changes_schema::<sam_commands::subject_udf::Request>("The UDF changes, for example save_field, set_value, clear_value, set_default."),
    }), &["changes"]),
    example: || json!({"changes": [{"command": "save_field", "subject": "resource", "id": "BADGE", "name": "Badge number", "data_type": "text", "replace": false}]}),
    stage: stage_udfs,
};

family_ops!(stage_udfs, commit_udfs, sam_commands::subject_udf::Request,
    |_: &Ask<'_>, base: sam_commands::lan::ProjectRevision, request: &sam_commands::subject_udf::Request| sam_commands::subject_udf::stage(base, request),
    preview_udfs, commit_udfs);

// ---- activity_udfs.change: activity text, indicator, integer, number and exact fields ----

pub(crate) static ACTIVITY_UDFS_CHANGE: Reviewed = Reviewed {
    name: "activity_udfs.change",
    area: Area::Codes,
    targets: Targets::Both,
    effect: Effect::Project,
    summary: "Change a project's activity user defined fields through the reviewed activity-UDF route: save or remove field definitions and set or clear each activity's text, indicator, integer, number or exact value.",
    schema: || object(json!({
        "changes": changes_schema::<sam_commands::activity_udf_definitions::Request>("The activity field changes, for example save_activity_text_field, set_activity_field_text, clear_activity_field_text."),
    }), &["changes"]),
    example: || json!({"changes": [{"command": "save_activity_text_field", "id": "PERMIT", "name": "Permit number", "replace": false}]}),
    stage: stage_activity_udfs,
};

family_ops!(stage_activity_udfs, commit_activity_udfs, sam_commands::activity_udf_definitions::Request,
    |_: &Ask<'_>, base: sam_commands::lan::ProjectRevision, request: &sam_commands::activity_udf_definitions::Request|
        sam_commands::activity_udf_definitions::stage(base, request).map(|staged| staged.session),
    preview_activity_udfs, commit_activity_udfs);

// ---- enterprise_codes.change: the workspace's enterprise code dictionary (project-less) ----

pub(crate) static ENTERPRISE_CODES_CHANGE: ReviewedTarget = ReviewedTarget {
    name: "enterprise_codes.change",
    area: Area::Codes,
    targets: Targets::Local,
    effect: Effect::Project,
    summary: "Replace the workspace's enterprise code dictionary (project, resource, role and assignment code types and values) with the complete new one, saved only if its revision is still the one read (the changes `workspace preview-enterprise-codes` takes).",
    schema: || object(json!({
        "change": open_object(json!({
            "expected_revision": integer("The dictionary revision read now (enterprise_codes.list)."),
            "types": array(open_object(json!({}), &[], "One code type with its values (as enterprise_codes.list shows it)."), "The complete new list of code types."),
        }), &["expected_revision", "types"], "The complete new dictionary."),
    }), &["change"]),
    example: || json!({"change": {"expected_revision": 0, "types": []}}),
    stage: stage_enterprise_codes,
};

fn enterprise_request(ask: &TargetAsk<'_>) -> Result<sam_commands::structure_codes::enterprise::Request, AgentError> {
    parse(ask.request)
}

fn stage_enterprise_codes(ask: &TargetAsk<'_>) -> Result<Staged, AgentError> {
    let store = ask.opened.store().ok_or_else(|| AgentError::new(Code::NotSupported, "The enterprise code dictionary changes in a local workspace."))?;
    let request = enterprise_request(ask)?;
    let preview = sam_commands::structure_codes::enterprise::preview(store, &request).map_err(AgentError::from_command)?;
    let lines = dictionary_lines("Enterprise codes", &preview.lines);
    Ok(Staged::target(preview.preview_sha256, lines, vec![], json!({"revision_after": preview.after.revision}), commit_enterprise_codes))
}

fn commit_enterprise_codes(ask: &TargetAsk<'_>, identity: &str) -> Result<Value, AgentError> {
    let request = enterprise_request(ask)?;
    let mut store = ask.opened.writable_store()?;
    let saved = sam_commands::structure_codes::enterprise::commit(&mut store, sam_commands::lan::PreviewCommit { request, preview_sha256: identity.to_owned() })
.map_err(AgentError::from_command)?;
    Ok(json!({"enterprise_codes_revision": saved.revision}))
}

/// The Preview's plain-words lines as change lines (the dictionaries name each change in words).
pub(crate) fn dictionary_lines(subject: &str, lines: &[String]) -> Vec<Line> {
    lines.iter().map(|text| Line { subject: subject.to_owned(), field: "change".into(), before: String::new(), after: text.clone() }).collect()
}

// ---- dictionaries.change: the global dictionary lists (curves, shifts, step templates, roles,...) ----

pub(crate) static DICTIONARIES_CHANGE: ReviewedTarget = ReviewedTarget {
    name: "dictionaries.change",
    area: Area::Codes,
    targets: Targets::Local,
    effect: Effect::Project,
    summary: "Replace the workspace's global dictionary lists (curves, shifts, step templates, roles, global and EPS activity codes, cost accounts, user defined field definitions) with the complete new lists, saved only if their revision is still the one read.",
    schema: || object(json!({
        "expected_dictionary_revision": integer("The lists' revision read now (dictionaries.global)."),
        "lists": open_object(json!({}), &[], "The complete new lists, as dictionaries.global shows them (its revision field is set by the save)."),
    }), &["expected_dictionary_revision", "lists"]),
    example: || json!({"expected_dictionary_revision": 0, "lists": {"revision": 0}}),
    stage: stage_dictionaries,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DictionariesRequest {
    expected_dictionary_revision: i64,
    lists: sam_domain::global_dictionaries::GlobalDictionaries,
}

fn dictionaries_request(ask: &TargetAsk<'_>) -> Result<sam_commands::global_dictionaries::Request, AgentError> {
    let request: DictionariesRequest = parse(ask.request)?;
    Ok(sam_commands::global_dictionaries::Request { expected_revision: request.expected_dictionary_revision, lists: request.lists })
}

fn stage_dictionaries(ask: &TargetAsk<'_>) -> Result<Staged, AgentError> {
    let store = ask.opened.store().ok_or_else(|| AgentError::new(Code::NotSupported, "The global dictionary lists change in a local workspace."))?;
    let request = dictionaries_request(ask)?;
    let preview = sam_commands::global_dictionaries::preview(store, &request).map_err(AgentError::from_command)?;
    let lines = dictionary_lines("Global dictionaries", &preview.lines);
    Ok(Staged::target(preview.preview_sha256, lines, vec![], json!({"revision_after": preview.after.revision}), commit_dictionaries))
}

fn commit_dictionaries(ask: &TargetAsk<'_>, identity: &str) -> Result<Value, AgentError> {
    let request = dictionaries_request(ask)?;
    let mut store = ask.opened.writable_store()?;
    let saved = sam_commands::global_dictionaries::commit(&mut store, sam_commands::lan::PreviewCommit { request, preview_sha256: identity.to_owned() })
.map_err(AgentError::from_command)?;
    Ok(json!({"dictionaries_revision": saved.revision}))
}
