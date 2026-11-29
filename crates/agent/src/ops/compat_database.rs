//! Area CompatDatabase: reads of a database (SQLite file, or SQL Server with Windows sign-in), the
//! 2026): no `write-preview` or `write-commit`, and the registry refuses a reviewed operation in this area anyway.
//! Lane agentops3.
//!
//! The database is named in the request: `kind` (`sqlite` with `file`, or `sql_server` with `server` and
//! `database`). SQL Server uses the Windows sign-in of the running person; SQL logins and the database need a password,
//! which never goes into a request, so they are not offered to agents. The workspace the request names supplies the
//! read timeouts and connection settings, as `--connection-settings-from` does.
use super::util::parse;
use crate::context::Context;
use crate::error::{AgentError, Code};
use crate::registry::{Area, Builder, Read, ReadRun};
use crate::schema::{integer, object, one_of, string};
use crate::target::{Opened, Targets};
use sam_commands::compat_database::{self as db, Authentication, Provider, SqlServer, Sqlite};
use sam_storage::connection_settings::Settings;
use serde::Deserialize;
use serde_json::{Map, Value, json};

/// The database a request names.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Connection {
    kind: String,
    #[serde(default)]
    file: Option<String>,
    #[serde(default)]
    server: Option<String>,
    #[serde(default)]
    database: Option<String>,
}

const CONNECTION_FIELDS: [&str; 4] = ["kind", "file", "server", "database"];

/// The schema properties every database read carries.
pub(crate) fn connection_properties() -> Map<String, Value> {
    let mut properties = Map::new();
    properties.insert("kind".into(), one_of(&["sqlite", "sql_server"], "sqlite: an enterprise SQLite database file; sql_server: SQL Server with the running person's Windows sign-in."));
    properties.insert("file".into(), string("For sqlite: the database file."));
    properties.insert("server".into(), string("For sql_server: HOST or HOST:PORT (use the instance's TCP port)."));
    properties.insert("database".into(), string("For sql_server: the database name."));
    properties
}

pub(crate) fn connection_example() -> Value {
    json!({"kind": "sqlite", "file": "D:\\Plans\\enterprise.db"})
}

/// Takes the connection fields out of a request; the rest is the operation's own request.
pub(crate) fn split(request: &Value) -> Result<(Connection, Value), AgentError> {
    let Some(object) = request.as_object() else { return Err(AgentError::invalid("The request is a JSON object.")) };
    let (mine, rest): (Map<String, Value>, Map<String, Value>) =
        object.clone().into_iter().partition(|(name, _)| CONNECTION_FIELDS.contains(&name.as_str()));
    Ok((parse(&Value::Object(mine))?, Value::Object(rest)))
}

/// Runs `f` with the provider the connection names. The settings come from the target workspace when there is one.
pub(crate) fn with_provider<T>(
    context: &Context, opened: &Opened, connection: &Connection, f: impl FnOnce(&dyn Provider) -> Result<T, String>,
) -> Result<T, AgentError> {
    let settings: Settings = match opened {
        Opened::Local { store, .. } => store.connection_settings().map_err(AgentError::from_storage)?,
        Opened::Shared { .. } => Settings::default(),
    };
    let missing = |name: &str| AgentError::invalid(format!("{name} is required for kind {}.", connection.kind));
    let result = match connection.kind.as_str() {
        "sqlite" => {
            let file = connection.file.as_deref().ok_or_else(|| missing("file"))?;
            // A restricted agent reads only database files inside its read folders (--in-dir).
            let path = context.input_path(file)?;
            f(&Sqlite { path: &path, settings })
        }
        "sql_server" => {
            let server = connection.server.as_deref().ok_or_else(|| missing("server"))?;
            let database = connection.database.as_deref().ok_or_else(|| missing("database"))?;
            // A restricted agent reaches only its registered database hosts (--host).
            context.check_host(server)?;
            f(&SqlServer { server, database, authentication: Authentication::Windows, settings })
        }
        other => return Err(AgentError::invalid(format!("kind is sqlite or sql_server, not {other}."))),
    };
    result.map_err(|message| AgentError::new(Code::IoError, message))
}

fn json_of(value: &impl serde::Serialize) -> Result<Value, String> {
    serde_json::to_value(value).map_err(|e| e.to_string())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Open {
    source_id: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Security {
    user: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    table: String,
    key: Value,
}

fn schema_with(own: Value, required: &[&str]) -> Value {
    let mut properties = connection_properties();
    if let Value::Object(own) = own {
        properties.extend(own);
    }
    let mut required: Vec<&str> = required.to_vec();
    required.push("kind");
    object(Value::Object(properties), &required)
}

fn example_with(own: Value) -> Value {
    let mut example = connection_example();
    if let (Value::Object(base), Value::Object(own)) = (&mut example, own) {
        base.extend(own);
    }
    example
}

pub(crate) fn register(builder: &mut Builder) {
    builder.read(Read {
        name: "enterprise_db.inspect",
        area: Area::CompatDatabase,
        targets: Targets::Both,
        summary: "Read-only: inspect an enterprise database: its schema, release and the tables SAM reads.",
        schema: || schema_with(json!({}), &[]),
        example: || example_with(json!({})),
        run: ReadRun::ScopedTarget(|context, opened, request| {
            let (connection, rest) = split(request)?;
            let _: Empty = parse(&rest)?;
            with_provider(context, opened, &connection, |p| json_of(&db::inspect_with_release(p)?))
        }),
    });
    builder.read(Read {
        name: "enterprise_db.list",
        area: Area::CompatDatabase,
        targets: Targets::Both,
        summary: "Read-only: list the projects an enterprise database holds (source_id, name, status).",
        schema: || schema_with(json!({}), &[]),
        example: || example_with(json!({})),
        run: ReadRun::ScopedTarget(|context, opened, request| {
            let (connection, rest) = split(request)?;
            let _: Empty = parse(&rest)?;
            with_provider(context, opened, &connection, |p| json_of(&db::list(p)?))
        }),
    });
    builder.read(Read {
        name: "enterprise_db.open",
        area: Area::CompatDatabase,
        targets: Targets::Both,
        summary: "Read-only: read one enterprise database project as a model and its import Preview (no SAM workspace is changed).",
        schema: || schema_with(json!({"source_id": integer("The integer source_id from enterprise_db.list.")}), &["source_id"]),
        example: || example_with(json!({"source_id": 1001})),
        run: ReadRun::ScopedTarget(|context, opened, request| {
            let (connection, rest) = split(request)?;
            let open: Open = parse(&rest)?;
            with_provider(context, opened, &connection, |p| json_of(&db::open(p, open.source_id)?))
        }),
    });
    builder.read(Read {
        name: "enterprise_db.security",
        area: Area::CompatDatabase,
        targets: Targets::Both,
        summary: "Read-only: one enterprise user's identity, profiles and the projects they can see. Stored passwords are never read.",
        schema: || schema_with(json!({"user": string("The enterprise user name.")}), &["user"]),
        example: || example_with(json!({"user": "admin"})),
        run: ReadRun::ScopedTarget(|context, opened, request| {
            let (connection, rest) = split(request)?;
            let security: Security = parse(&rest)?;
            with_provider(context, opened, &connection, |p| json_of(&db::security_diagnostics(p, &security.user)?))
        }),
    });
    builder.read(Read {
        name: "enterprise_db.settings",
        area: Area::CompatDatabase,
        targets: Targets::Both,
        summary: "Read-only: the enterprise database's settings diagnostics (the desktop's Settings Diagnostics).",
        schema: || schema_with(json!({}), &[]),
        example: || example_with(json!({})),
        run: ReadRun::ScopedTarget(|context, opened, request| {
            let (connection, rest) = split(request)?;
            let _: Empty = parse(&rest)?;
            with_provider(context, opened, &connection, |p| json_of(&db::settings_diagnostics(p)?))
        }),
    });
    builder.read(Read {
        name: "enterprise_db.row",
        area: Area::CompatDatabase,
        targets: Targets::Both,
        summary: "Read-only: one row of a source table, found by its key (for example {\"TASK_ID\": \"5\"}; values are written as text).",
        schema: || schema_with(json!({
            "table": string("The source table name, for example TASK."),
            "key": crate::schema::open_object(json!({}), &[], "The row's key columns and values."),
        }), &["table", "key"]),
        example: || example_with(json!({"table": "TASK", "key": {"task_id": "5"}})),
        run: ReadRun::ScopedTarget(|context, opened, request| {
            let (connection, rest) = split(request)?;
            let row: Row = parse(&rest)?;
            let key: db::WriteRow = serde_json::from_value(row.key).map_err(|e| AgentError::invalid(format!("key: {e}")))?;
            with_provider(context, opened, &connection, |p| json_of(&db::read_row(p, &row.table, &key)?))
        }),
    });
    builder.read(Read {
        name: "enterprise_db.fingerprint",
        area: Area::CompatDatabase,
        targets: Targets::Both,
        summary: "Read-only: the database's identity fingerprint (what a test-database mark names).",
        schema: || schema_with(json!({}), &[]),
        example: || example_with(json!({})),
        run: ReadRun::ScopedTarget(|context, opened, request| {
            let (connection, rest) = split(request)?;
            let _: Empty = parse(&rest)?;
            with_provider(context, opened, &connection, |p| Ok(json!({"fingerprint": db::database_fingerprint(p)?})))
        }),
    });
}
