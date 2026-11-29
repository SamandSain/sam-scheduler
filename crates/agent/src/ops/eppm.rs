//! Area Eppm: reads of the EPPM catalogues and of an EPPM (PMDB) database, the command line's `eppm rest-matrix`,
//! `soap-services`, `workflows`, `aliases... list` and `eppm db inspect | access | read | views | web-fields |
//! status-updates | delegates`. READS ONLY: no `preview`, `commit`, `*-preview` or `*-commit`, no
//! direct-write flag, and the registry refuses a reviewed operation in this area anyway. Lane agentops3.
//!
//! The database is named as for the database reads (kind sqlite or sql_server with Windows sign-in; see
//! compat_database.rs). A REST or SOAP alias needs a password or token typed at a console, which never goes into a
//! request, so the live REST and SOAP reads (`eppm read`, `eppm compare`, `timesheet-preview`) are not offered.
use super::compat_database::{Connection, connection_example, connection_properties, split, with_provider};
use super::util::parse;
use crate::error::{AgentError, Code};
use crate::registry::{Area, Builder, Read, ReadRun};
use crate::schema::{array, object, open_object, string};
use crate::target::Targets;
use sam_commands::eppm::{
    ReadRequest, Remote,
    alias::AliasBook,
    pmdb::{self, PmdbRemote},
    rest_catalog, status_review, views, web_fields, workflows,
};
use serde::Deserialize;
use serde_json::{Map, Value, json};

fn json_of(value: &impl serde::Serialize) -> Result<Value, AgentError> {
    serde_json::to_value(value).map_err(|e| AgentError::new(Code::Internal, e.to_string()))
}

fn text<T>(result: Result<T, String>) -> Result<T, AgentError> {
    result.map_err(|message| AgentError::new(Code::IoError, message))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Service {
    #[serde(default)]
    service: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Book {
    book: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct User {
    user: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Approver {
    approver: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Projects {
    projects: Vec<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Scope {
    scope: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DbRead {
    request: Value,
}

fn db_schema(own: Value, required: &[&str]) -> Value {
    let mut properties: Map<String, Value> = connection_properties();
    if let Value::Object(own) = own {
        properties.extend(own);
    }
    let mut required: Vec<&str> = required.to_vec();
    required.push("kind");
    object(Value::Object(properties), &required)
}

fn db_example(own: Value) -> Value {
    let mut example = connection_example();
    if let (Value::Object(base), Value::Object(own)) = (&mut example, own) {
        base.extend(own);
    }
    example
}

/// One database read: split the connection from the request, parse the rest as `T`, run `f` on the provider.
macro_rules! database {
    ($builder:expr, $name:literal, $summary:literal, $own:expr, $required:expr, $example:expr, $request:ty, $run:expr) => {
        $builder.read(Read {
            name: $name,
            area: Area::Eppm,
            targets: Targets::Both,
            summary: $summary,
            schema: || db_schema($own, $required),
            example: || db_example($example),
            run: ReadRun::ScopedTarget(|context, opened, request| {
                let (connection, rest): (Connection, Value) = split(request)?;
                let request: $request = parse(&rest)?;
                let run: fn(&dyn sam_commands::compat_database::Provider, $request) -> Result<Value, String> = $run;
                with_provider(context, opened, &connection, |provider| run(provider, request))
            }),
        });
    };
}

fn to_text(value: &impl serde::Serialize) -> Result<Value, String> {
    serde_json::to_value(value).map_err(|e| e.to_string())
}

pub(crate) fn register(builder: &mut Builder) {
    builder.read(Read {
        name: "eppm.rest_matrix",
        area: Area::Eppm,
        targets: Targets::Both,
        summary: "The enterprise REST operation matrix: every service and endpoint with its class, durability, workflow family, SAM support and release gate. With a service, that service's endpoints.",
        schema: || object(json!({"service": string("A REST service name, for example Activity. Left out: the summary of all services.")}), &[]),
        example: || json!({"service": "Activity"}),
        run: ReadRun::Target(|_, request| {
            let request: Service = parse(request)?;
            match request.service {
                None => json_of(&rest_catalog::summary()),
                Some(service) => {
                    let rows: Vec<_> = rest_catalog::matrix().into_iter().filter(|endpoint| endpoint.service.eq_ignore_ascii_case(&service)).collect();
                    if rows.is_empty() {
                        return Err(AgentError::new(Code::NotFound, format!("{service} is not an enterprise REST service.")));
                    }
                    json_of(&rows)
                }
            }
        }),
    });
        builder.read(Read {
        name: "eppm.workflows",
        area: Area::Eppm,
        targets: Targets::Both,
        summary: "The enterprise web workflows and whether SAM supports each (built, held back or not built).",
        schema: || object(json!({}), &[]),
        example: || json!({}),
        run: ReadRun::Target(|_, request| {
            let _: Empty = parse(request)?;
            json_of(&workflows::WORKFLOWS)
        }),
    });
    builder.read(Read {
        name: "eppm.aliases",
        area: Area::Eppm,
        targets: Targets::Both,
        summary: "List the named EPPM connections of an alias book file (database, REST or SOAP; address, login, sign-in mode). The book holds no secrets.",
        schema: || object(json!({"book": string("The alias book JSON file.")}), &["book"]),
        example: || json!({"book": "D:\\Plans\\eppm-aliases.json"}),
        run: ReadRun::ScopedTarget(|context, _, request| {
            let request: Book = parse(request)?;
            let book = context.input_path(&request.book)?;
            json_of(&text(AliasBook::load(&book))?)
        }),
    });

    database!(builder, "eppm.db.inspect", "Read-only: fingerprint the EPPM release from the database schema and classify its PMDB tables.",
        json!({}), &[], json!({}), Empty, |provider, _| to_text(&pmdb::inspect(provider)?));
    database!(builder, "eppm.db.access", "Read-only: one EPPM user's OBS grants, derived and published project access.",
        json!({"user": string("The EPPM user's login.")}), &["user"], json!({"user": "admin"}), User,
        |provider, request| to_text(&pmdb::access(provider, &request.user)?));
    database!(builder, "eppm.db.views", "Read-only: the dashboards, workspaces and views one EPPM user may use (owned, shared, member).",
        json!({"user": string("The EPPM user's login.")}), &["user"], json!({"user": "admin"}), User,
        |provider, request| to_text(&views::user_views(provider, &request.user)?));
    database!(builder, "eppm.db.read", "Read-only: read mapped EPPM objects straight from the database; a filter on a mapped field is required.",
        json!({"request": open_object(json!({
            "object": string("The business object name, for example Activity."),
            "fields": array(string("A field name."), "The fields to read."),
            "filter": open_object(json!({}), &[], "A filter on a mapped field (required), tagged by op (eq, gt, gte, lt, lte, in, like, is_null, and, or), for example {\"op\": \"in\", \"field\": \"ObjectId\", \"values\": [1]}."),
            "order_by": string("A field to order by."),
        }), &["object", "fields"], "The read request.")}),
        &["request"], json!({"request": {"object": "Activity", "fields": ["Id", "Name"], "filter": {"op": "in", "field": "ObjectId", "values": [1]}}}), DbRead,
        |provider, body| {
            let request: ReadRequest = serde_json::from_value(body.request).map_err(|e| format!("request: {e}"))?;
            let mut remote = PmdbRemote { provider, login: String::new() };
            to_text(&remote.read(&request)?)
        });
    database!(builder, "eppm.db.web_fields", "Read-only: the EPPM web and Team Member field values for one scope.",
        json!({"scope": open_object(json!({}), &[], "{\"scope\": \"timesheets\", \"period\": ID}, {\"scope\": \"project\", \"project\": ID} or {\"scope\": \"user\", \"name\": LOGIN}.")}),
        &["scope"], json!({"scope": {"scope": "project", "project": 1001}}), Scope,
        |provider, body| {
            let scope: web_fields::Scope = serde_json::from_value(body.scope).map_err(|e| format!("scope: {e}"))?;
            to_text(&web_fields::read(provider, &scope)?)
        });
    database!(builder, "eppm.db.status_updates", "Read-only: Team Member status updates of the projects with their state, changed fields, reviewers and discussion.",
        json!({"projects": array(crate::schema::integer("A project's proj_id."), "The project IDs.")}), &["projects"], json!({"projects": [1001]}), Projects,
        |provider, request| to_text(&status_review::queue(provider, &request.projects)?));
    database!(builder, "eppm.db.delegates", "Read-only: one approver's timesheet approval delegates.",
        json!({"approver": string("The approver's login.")}), &["approver"], json!({"approver": "admin"}), Approver,
        |provider, request| {
            let approver = status_review::user_id(provider, &request.approver)?;
            to_text(&workflows::delegates(provider, approver)?)
        });
}
