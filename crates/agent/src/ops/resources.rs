//! reviewed command layer already have: every change stages through the same family `stage` function the CLI's
//! `preview-X` / `commit-X` routes call (resource_network, cost_network, finance_network) and, on the shared server,
//! through the same reviewed route (`client.preview_X`, `client.commit_X`).
//!
//! This file also holds the small helpers the other agentops2 areas (codes, controls, calendars, layouts) share: the
//! family request builder and the `family_ops!` macro that writes a family's stage and shared commit functions.
use super::edit::{commit_commands, stage_commands};
use super::util::{self, paging_properties, parse};
use crate::error::AgentError;
use crate::registry::{Area, Builder, Effect, Read, ReadRun};
use crate::review::{Ask, Reviewed, Staged};
use crate::schema::{boolean, bounded_array, object, one_of, open_object, string};
use crate::takes;
use crate::target::{Opened, Project, Targets};
use sam_commands::Command;
use serde::Deserialize;
use serde_json::{Map, Value, json};

/// The most changes one family request may carry.
pub(crate) const MAX_CHANGES: usize = 500;

/// The schema of a family request's `changes` list: each one names its command, and the description says what every command of the
/// family takes (`takes`), as its own reader has it.
pub(crate) fn changes_schema<T: serde::de::DeserializeOwned>(what: &str) -> Value {
    changes_said(&format!("{what} Each one is: {}", takes::commands::<T>()))
}

/// The same list for an operation whose description already says what its one command takes.
fn changes_said(what: &str) -> Value {
    bounded_array(
        open_object(json!({"command": string("The change's command name (snake_case), for example add_resource.")}), &["command"],
            "One change; its other fields are the command's own (checked strictly)."),
        1, MAX_CHANGES, what,
)
}

/// The family's request: the operation's own fields plus the revision the agent read the project at.
pub(crate) fn family_request<T: serde::de::DeserializeOwned>(ask: &Ask<'_>) -> Result<T, AgentError> {
    let mut object = ask.request.as_object().cloned().ok_or_else(|| AgentError::invalid("The request is a JSON object."))?;
    object.insert("expected_revision".into(), json!(ask.expected_revision));
    let request = Value::Object(object);
    serde_json::from_value(request.clone()).map_err(|e| AgentError::invalid(takes::instead_in::<T>(&request).unwrap_or_else(|| e.to_string())))
}

/// The project as stored now, in the form the families' `stage` functions take.
pub(crate) fn base_revision(ask: &Ask<'_>) -> sam_commands::lan::ProjectRevision {
    sam_commands::lan::ProjectRevision { revision: ask.project.session.revision(), state: ask.project.session.state().clone() }
}

/// Writes `$stage` (the reviewed operation's stage) and `$commit` (its shared-server Commit) for one reviewed
/// family. Locally the family's own `stage` (`$local`, a closure over the Ask, the stored project and the request)
/// stages a copy that the core saves exactly as `commit-X` does; on the shared server `client.$preview` is the
/// server's Preview and `client.$send` sends the server's own Commit with the Preview's identity.
macro_rules! family_ops {
    ($stage:ident, $commit:ident, $req:ty, $local:expr, $preview:ident, $send:ident) => {
        fn $stage(ask: &$crate::review::Ask<'_>) -> Result<$crate::review::Staged, $crate::error::AgentError> {
            use $crate::error::AgentError;
            let request: $req = $crate::ops::resources::family_request(ask)?;
            match &ask.project.opened {
                $crate::target::Opened::Local { .. } => {
                    let staged = ($local)(ask, $crate::ops::resources::base_revision(ask), &request).map_err(AgentError::from_command)?;
                    $crate::review::Staged::copy(&ask.project.session, staged, vec![], serde_json::json!({}))
                }
                $crate::target::Opened::Shared { client, .. } => {
                    let preview = client.$preview(&ask.project.id, &request).map_err(|e| AgentError::from_server(&e))?;
                    let staged = sam_commands::Session::from_persisted_state(preview.project.state, preview.project.revision)
.map_err(AgentError::from_command)?;
                    $crate::review::Staged::server(&ask.project.session, &staged, vec![], preview.preview_sha256, $commit, serde_json::json!({}))
                }
            }
        }

        fn $commit(ask: &$crate::review::Ask<'_>, identity: &str) -> Result<serde_json::Value, $crate::error::AgentError> {
            use $crate::error::AgentError;
            let request: $req = $crate::ops::resources::family_request(ask)?;
            let client = ask.project.opened.client()
.ok_or_else(|| AgentError::new($crate::error::Code::Internal, "No shared server client."))?;
            let saved = client.$send(&ask.project.id, &sam_commands::lan::PreviewCommit { request, preview_sha256: identity.to_owned() })
.map_err(|e| AgentError::from_server(&e))?;
            Ok(serde_json::json!({"saved_revision": saved.revision}))
        }
    };
}
pub(crate) use family_ops;

pub(crate) fn register(builder: &mut Builder) {
    builder.read(Read {
        name: "resources.list",
        area: Area::Resources,
        targets: Targets::Both,
        summary: "A project's resources and their assignments: the resource directory, each resource's details and its assignments (the resources report).",
        schema: || object(json!({}), &[]),
        example: || json!({}),
        run: ReadRun::Project(list),
    });
    builder.read(Read {
        name: "resources.availability",
        area: Area::Resources,
        targets: Targets::Both,
        summary: "A project's resource availability and usage report (capacity, planned and remaining units against it).",
        schema: || object(json!({}), &[]),
        example: || json!({}),
        run: ReadRun::Project(availability),
    });
    builder.read(Read {
        name: "resources.distribution",
        area: Area::Resources,
        targets: Targets::Both,
        summary: "A project's resource distribution plans (curves and per-period units) as the distribution report shows them.",
        schema: || object(json!({}), &[]),
        example: || json!({}),
        run: ReadRun::Project(distribution),
    });
    builder.read(Read {
        name: "resources.usage_grid",
        area: Area::Resources,
        targets: Targets::Both,
        summary: "The resource usage spreadsheet: planned and remaining units per resource and activity in day, week, month, quarter or year buckets.",
        schema: || object(json!({
            "timescale": one_of(&["day", "week", "month", "quarter", "year"], "The bucket size."),
            "from": string("First calendar date, YYYY-MM-DD; earlier hours are left out."),
            "to": string("Last calendar date, YYYY-MM-DD; later hours are left out."),
            "cumulative": boolean("Show running totals across buckets instead of per-bucket values (default false)."),
        }), &["timescale"]),
        example: || json!({"timescale": "month", "cumulative": false}),
        run: ReadRun::Project(usage_grid),
    });
    builder.read(Read {
        name: "resources.role_limits",
        area: Area::Resources,
        targets: Targets::Both,
        summary: "Each role's limit in hours per bucket (the usage spreadsheet's limit lines), by the role limit source of the person's preferences.",
        schema: || object(json!({
            "timescale": one_of(&["day", "week", "month", "quarter", "year"], "The bucket size."),
            "from": string("First calendar date, YYYY-MM-DD; earlier hours are left out."),
            "to": string("Last calendar date, YYYY-MM-DD; later hours are left out."),
            "cumulative": boolean("Show running totals across buckets instead of per-bucket values (default false)."),
        }), &["timescale"]),
        example: || json!({"timescale": "month"}),
        run: ReadRun::Project(role_limits),
    });
    builder.read(Read {
        name: "resources.shifts",
        area: Area::Resources,
        targets: Targets::Both,
        summary: "The resources that have a shift, with the shift ID and the rate rows per shift period (the shifts model).",
        schema: || {
            let mut properties = Map::new();
            for (name, property) in paging_properties() {
                properties.insert(name.into(), property);
            }
            object(Value::Object(properties), &[])
        },
        example: || json!({"limit": 100}),
        run: ReadRun::Project(shifts),
    });
    builder.read(Read {
        name: "costs.report",
        area: Area::Resources,
        targets: Targets::Both,
        summary: "A project's costs report: cost lines, totals by currency and the cost account roll-up.",
        schema: || object(json!({}), &[]),
        example: || json!({}),
        run: ReadRun::Project(costs),
    });
    builder.read(Read {
        name: "finance.report",
        area: Area::Resources,
        targets: Targets::Both,
        summary: "A project's finance report: budget, funding, spending and benefit plans, and the period figures.",
        schema: || object(json!({}), &[]),
        example: || json!({}),
        run: ReadRun::Project(finance),
    });
    builder.read(Read {
        name: "expenses.list",
        area: Area::Resources,
        targets: Targets::Both,
        summary: "A project's activity expenses and expense categories (the expenses report).",
        schema: || object(json!({}), &[]),
        example: || json!({}),
        run: ReadRun::Project(expenses),
    });
    builder.read(Read {
        name: "finance.enterprise_report",
        area: Area::Resources,
        targets: Targets::Local,
        summary: "The workspace's enterprise finance dictionary (funding sources, financial periods and their use by projects).",
        schema: || object(json!({}), &[]),
        example: || json!({}),
        run: ReadRun::Target(enterprise_finance),
    });
    builder.reviewed(&RESOURCES_CHANGE);
    builder.reviewed(&DISTRIBUTION_CHANGE);
    builder.reviewed(&COSTS_CHANGE);
    builder.reviewed(&FINANCE_CHANGE);
    builder.reviewed(&SET_SHIFT);
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NoFields {}

fn list(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let _: NoFields = parse(request)?;
    let report = sam_commands::resource_network::report(&project.session).map_err(AgentError::from_command)?;
    Ok(json!({"project": project.id, "revision": project.revision(), "resources": util::to_json(&report)?}))
}

fn availability(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let _: NoFields = parse(request)?;
    let report = sam_commands::resource_usage(project.session.document()).map_err(AgentError::from_command)?;
    Ok(json!({"project": project.id, "revision": project.revision(), "availability": util::to_json(&report)?}))
}

fn distribution(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let _: NoFields = parse(request)?;
    let report = sam_commands::resource_distribution::report(project.session.document()).map_err(AgentError::from_command)?;
    Ok(json!({"project": project.id, "revision": project.revision(), "distribution": util::to_json(&report)?}))
}

fn usage_grid(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let request: sam_domain::usage_grid::Request = parse(request)?;
    let report = sam_commands::usage_grid::report(project.session.document(), &request).map_err(AgentError::from_command)?;
    Ok(json!({"project": project.id, "revision": project.revision(), "usage_grid": util::to_json(&report)?}))
}

fn role_limits(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let request: sam_domain::usage_grid::Request = parse(request)?;
    let limits = match &project.opened {
        Opened::Local { store, .. } => {
            let preferences = store.user_preferences().map_err(AgentError::from_storage)?;
            sam_commands::usage_profile::role_limits(project.session.document(), &request, preferences.settings.role_limit_source)
.map_err(AgentError::from_command)?
        }
        Opened::Shared { client, .. } => client.role_limits(&project.id, &request).map_err(|e| AgentError::from_server(&e).with_project(project.id.clone()))?,
    };
    Ok(json!({"project": project.id, "revision": project.revision(), "role_limits": util::to_json(&limits)?}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ShiftsRequest {
    #[serde(default)]
    offset: usize,
    #[serde(default)]
    limit: Option<usize>,
}

fn shifts(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let request: ShiftsRequest = parse(request)?;
    let with_shift: Vec<_> = project.session.document().resource_directory.iter().filter(|resource| resource.shift.is_some()).collect();
    let (total, rows) = util::page(with_shift, request.offset, request.limit);
    let rows = rows.into_iter().map(|resource| Ok(json!({
        "resource_id": resource.id,
        "name": resource.name,
        "shift": util::to_json(&resource.shift)?,
    }))).collect::<Result<Vec<_>, AgentError>>()?;
    Ok(json!({"project": project.id, "revision": project.revision(), "total": total, "offset": request.offset, "returned": rows.len(), "resources": rows}))
}

fn costs(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let _: NoFields = parse(request)?;
    let report = sam_commands::cost_network::report(&project.session).map_err(AgentError::from_command)?;
    Ok(json!({"project": project.id, "revision": project.revision(), "costs": util::to_json(&report)?}))
}

fn finance(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let _: NoFields = parse(request)?;
    let report = sam_commands::finance_network::report(&project.session).map_err(AgentError::from_command)?;
    Ok(json!({"project": project.id, "revision": project.revision(), "finance": util::to_json(&report)?}))
}

fn expenses(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let _: NoFields = parse(request)?;
    let report = project.session.expense_report().map_err(AgentError::from_command)?;
    Ok(json!({"project": project.id, "revision": project.revision(), "expenses": util::to_json(&report)?}))
}

fn enterprise_finance(opened: &Opened, request: &Value) -> Result<Value, AgentError> {
    let _: NoFields = parse(request)?;
    let Opened::Local { store, .. } = opened else {
        return Err(AgentError::new(crate::error::Code::NotSupported, "The enterprise finance dictionary is read from a local workspace."));
    };
    let report = sam_commands::finance_dictionary::enterprise_report_in_workspace(store).map_err(AgentError::from_command)?;
    Ok(json!({"enterprise_finance": report}))
}

// ---- resources.change: add, edit, rename, delete resources; capacity; calendars; expenses; replacements ----

pub(crate) static RESOURCES_CHANGE: Reviewed = Reviewed {
    name: "resources.change",
    area: Area::Resources,
    targets: Targets::Both,
    effect: Effect::Project,
    summary: "Change a project's resources through the reviewed resource route: add, edit, rename or delete resources, capacity, calendars, expenses and categories, cost accounts, replacements and merges (the changes `workspace preview-resources` takes).",
    schema: || object(json!({
        "changes": changes_schema::<sam_commands::resource_network::Request>("The resource changes, applied in order as one reviewed step."),
        "schedule": boolean("Schedule the project in the same step (default false)."),
    }), &["changes"]),
    example: || json!({"changes": [{"command": "add_resource", "id": "R-CRANE", "name": "Mobile crane", "resource_type": "nonlabor"}]}),
    stage: stage_resources,
};

family_ops!(stage_resources, commit_resources, sam_commands::resource_network::Request,
    |_: &Ask<'_>, base: sam_commands::lan::ProjectRevision, request: &sam_commands::resource_network::Request| sam_commands::resource_network::stage(base, request),
    preview_resources, commit_resources);

pub(crate) static DISTRIBUTION_CHANGE: Reviewed = Reviewed {
    name: "resources.distribution_change",
    area: Area::Resources,
    targets: Targets::Both,
    effect: Effect::Project,
    summary: "Edit a project's resource distribution plans (curves and per-period units) through the reviewed distribution route.",
    schema: || object(json!({
        "changes": changes_said("Distribution edits, each {\"command\": \"edit_resource_distribution\", \"edit\": {\"operation\": \"set_curve\" (activity_id, resource_id, curve_id, replace) | \"set_manual\" (activity_id, resource_id, buckets, replace) | \"clear\" (activity_id, resource_id)}}."),
        "schedule": boolean("Schedule the project in the same step (default false)."),
    }), &["changes"]),
    example: || json!({"changes": [{"command": "edit_resource_distribution", "edit": {"operation": "clear", "activity_id": "A1010", "resource_id": "R-CRANE"}}]}),
    stage: stage_distribution,
};

family_ops!(stage_distribution, commit_distribution, sam_commands::resource_network::Request,
    |_: &Ask<'_>, base: sam_commands::lan::ProjectRevision, request: &sam_commands::resource_network::Request| sam_commands::resource_network::stage_distribution(base, request),
    preview_distribution, commit_distribution);

// ---- costs.change: cost accounts and the account of each assignment ----

pub(crate) static COSTS_CHANGE: Reviewed = Reviewed {
    name: "costs.change",
    area: Area::Resources,
    targets: Targets::Both,
    effect: Effect::Project,
    summary: "Change a project's costs through the reviewed cost route: save or remove cost accounts, set an assignment's cost account, expenses and expense categories.",
    schema: || object(json!({
        "changes": changes_said(&format!("The cost changes. Each one is: {}", takes::commands_with::<sam_commands::cost_network::Request>("cost_account"))),
        "schedule": boolean("Schedule the project in the same step (default false)."),
    }), &["changes"]),
    example: || json!({"changes": [{"command": "set_resource_cost_account", "activity_id": "A1010", "resource_id": "R-CRANE", "account_id": null}]}),
    stage: stage_costs,
};

family_ops!(stage_costs, commit_costs, sam_commands::cost_network::Request,
    |_: &Ask<'_>, base: sam_commands::lan::ProjectRevision, request: &sam_commands::cost_network::Request| sam_commands::cost_network::stage(base, request),
    preview_costs, commit_costs);

// ---- finance.change: budget, funding, spending plans, period figures, performance ----

pub(crate) static FINANCE_CHANGE: Reviewed = Reviewed {
    name: "finance.change",
    area: Area::Resources,
    targets: Targets::Both,
    effect: Effect::Project,
    summary: "Change a project's finance through the reviewed finance route: budget, funding, spending and benefit plans, period figures, performance, and an optional baseline capture or new data date.",
    schema: || object(json!({
        "changes": changes_said("Finance changes, each {\"command\": \"edit_finance\", \"edit\": {\"operation\": \"save\" (record, replace) | \"remove\" (key) | \"store_period\" (period_id, replace)}}; may be left out when another field is given."),
        "schedule": boolean("Schedule the project in the same step (default false)."),
        "data_date": string("A new data date, YYYY-MM-DD HH:MM."),
        "capture_baseline": string("Capture a baseline with this name in the same step."),
        "performance": open_object(json!({}), &[], "A performance edit (the finance route's own fields, checked strictly)."),
    }), &[]),
    example: || json!({"changes": [{"command": "edit_finance", "edit": {"operation": "remove", "key": "spending:S1"}}]}),
    stage: stage_finance,
};

family_ops!(stage_finance, commit_finance, sam_commands::finance_network::Request,
    |_: &Ask<'_>, base: sam_commands::lan::ProjectRevision, request: &sam_commands::finance_network::Request| sam_commands::finance_network::stage(base, request),
    preview_finance, commit_finance);

// ---- resources.set_shift: the shifts model on one resource ----

pub(crate) static SET_SHIFT: Reviewed = Reviewed {
    name: "resources.set_shift",
    area: Area::Resources,
    targets: Targets::Both,
    effect: Effect::Project,
    summary: "Set or clear one resource's shift and its rate rows per shift period, through the reviewed generic edit (SetResourceShift).",
    schema: || object(json!({
        "resource_id": string("The resource to change (its Resource ID)."),
        "shift": open_object(json!({
            "shift_id": string("The shift's ID."),
            "rates": {"type": "array", "description": "The rate rows, ascending by effective date then period start; every effective date states every period once."},
        }), &["shift_id", "rates"], "The shift and its rates; leave the field out to clear the resource's shift."),
    }), &["resource_id"]),
    example: || json!({"resource_id": "R-CRANE", "shift": {"shift_id": "NIGHT", "rates": []}}),
    stage: stage_shift,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ShiftRequest {
    resource_id: String,
    #[serde(default)]
    shift: Option<sam_domain::shifts::ResourceShift>,
}

fn shift_commands(ask: &Ask<'_>) -> Result<Vec<Command>, AgentError> {
    let request: ShiftRequest = parse(ask.request)?;
    Ok(vec![Command::SetResourceShift { resource_id: request.resource_id, shift: request.shift }])
}

fn stage_shift(ask: &Ask<'_>) -> Result<Staged, AgentError> {
    let commands = shift_commands(ask)?;
    let details = json!({"commands": util::to_json(&commands)?});
    stage_commands(ask, commands, details, commit_shift)
}

fn commit_shift(ask: &Ask<'_>, identity: &str) -> Result<Value, AgentError> {
    commit_commands(ask, shift_commands(ask)?, identity)
}
