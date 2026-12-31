//! Read-only SQL Server snapshots using one TDS connection per request.

use crate::{
    connection_settings::Settings,
    compat_source::{
        CellEncoding, MAX_VALUE_BYTES, Mapping, ReadScope, SIGNATURE, Scope, Snapshot, Table,
        COUNTED, count_cell, count_hex_cell, counted_sql, mappings_for, project_file, project_of,
    },
};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    future::poll_fn,
    net::Ipv6Addr,
    time::Duration,
};
use tiberius::{AuthMethod, Client, Config, EncryptionLevel, ToSql};
use tokio::{net::TcpStream, runtime::Builder, time::timeout};
use tokio_util::compat::{Compat, TokioAsyncWriteCompatExt};

const PROFILE: &str = "compat-professional-22.12-sql-server-columns";
pub(crate) const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
pub const DEFAULT_READ_TIMEOUT_SECONDS: u32 = 30;
const SNAPSHOT_NOTE: &str = "SQL Server read isolation: Snapshot.";
const READ_COMMITTED_NOTE: &str = "SQL Server read isolation: Read Committed. Snapshot isolation is unavailable, so successive queries can see different committed versions.";

pub(crate) type Session = Client<Compat<TcpStream>>;

pub enum Authentication<'a> {
    Windows,
    SqlLogin {
        username: &'a str,
        password: &'a str,
    },
}

pub struct Connection<'a> {
    pub server: &'a str,
    pub database: &'a str,
    pub authentication: Authentication<'a>,
    pub settings: Settings,
}

/// Synchronous entry point for the CLI and the desktop's database worker.
pub fn read(connection: &Connection<'_>, scope: ReadScope) -> Result<Snapshot, String> {
    let (config, address) = config(connection)?;
    let read_timeout = Duration::from_secs(u64::from(
        connection
.settings
.read_timeout_seconds
.map_or(DEFAULT_READ_TIMEOUT_SECONDS, std::num::NonZeroU32::get),
));
    let runtime = Builder::new_current_thread()
.enable_all()
.build()
.map_err(|_| "Could not start the SQL Server reader")?;
    runtime.block_on(async {
        let mut client = connect(config, address).await?;
        // Dropping the entire connection on timeout or an error ends the transaction.
        // The connection is private to this request and is never returned to a pool.
        timeout(read_timeout, transaction(&mut client, scope))
.await
.map_err(|_| "Enterprise SQL Server read timed out")?
    })
}

/// One private TDS connection with the shared connect bound.
pub(crate) async fn connect(config: Config, address: (String, u16)) -> Result<Session, String> {
    timeout(CONNECT_TIMEOUT, async {
        let stream = TcpStream::connect(address).await.map_err(|_| "Could not connect to SQL Server over TCP")?;
        Client::connect(config, stream.compat_write())
.await
.map_err(|_| "SQL Server login or TLS validation failed. Check the database, credentials and server certificate.")
    })
.await
.map_err(|_| "SQL Server connection timed out")?
.map_err(str::to_owned)
}

fn endpoint(server: &str) -> Result<(&str, u16), String> {
    let invalid = || {
        "Enter the SQL Server host and optional TCP port, for example sql.example.com:1433"
.to_owned()
    };
    let server = server.trim();
    let (host, port) = if let Some(bracketed) = server.strip_prefix('[') {
        let (host, suffix) = bracketed.split_once(']').ok_or_else(invalid)?;
        host.parse::<Ipv6Addr>().map_err(|_| invalid())?;
        let port = if suffix.is_empty() {
            "1433"
        } else {
            suffix.strip_prefix(':').ok_or_else(invalid)?
        };
        (host, port)
    } else {
        let (host, port) = server.split_once(':').unwrap_or((server, "1433"));
        if !host
.bytes()
.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-'))
        {
            return Err(invalid());
        }
        (host, port)
    };
    let port = port
.parse::<u16>()
.ok()
.filter(|port| *port != 0)
.ok_or_else(invalid)?;
    if host.is_empty() || host == "." {
        return Err(invalid());
    }
    Ok((host, port))
}

pub(crate) fn config(connection: &Connection<'_>) -> Result<(Config, (String, u16)), String> {
    let (host, port) = endpoint(connection.server)?;
    let database = connection.database.trim();
    if database.is_empty() {
        return Err("Enter the enterprise SQL Server database name".into());
    }
    let auth = match connection.authentication {
        Authentication::Windows => {
            #[cfg(windows)]
            {
                AuthMethod::Integrated
            }
            #[cfg(not(windows))]
            {
                return Err("Windows authentication requires SAM on Windows".into());
            }
        }
        Authentication::SqlLogin { username, password } => {
            if username.trim().is_empty() || password.is_empty() {
                return Err("Enter the SQL Server login and password".into());
            }
            AuthMethod::sql_server(username.trim(), password)
        }
    };
    let mut config = Config::new();
    config.host(host);
    config.port(port);
    config.database(database);
    config.application_name("Sam Scheduler Preview");
    config.authentication(auth);
    config.encryption(EncryptionLevel::Required);
    if let Some(pin) = connection.settings.trusted_certificate {
        // Certificate pinning (vendor/tiberius): only the pinned end-entity certificate, still encrypted.
        config.trust_cert_pinned(move |der| pin.matches(der));
    }
    config.readonly(true);
    Ok((config, (host.into(), port)))
}

async fn transaction(client: &mut Session, scope: ReadScope) -> Result<Snapshot, String> {
    crate::sql_log::record("SELECT snapshot_isolation_state FROM sys.databases WHERE database_id = DB_ID()");
    let state = client
.simple_query(
            "SELECT snapshot_isolation_state FROM sys.databases WHERE database_id = DB_ID()",
)
.await
.map_err(|_| "Could not determine SQL Server snapshot isolation")?
.into_row()
.await
.map_err(|_| "Could not determine SQL Server snapshot isolation")?
.and_then(|row| row.get::<u8, _>(0))
.ok_or("Could not determine SQL Server snapshot isolation")?;
    let (begin, note) = isolation(state);
    transaction_control(client, begin).await?;
    let snapshot = read_snapshot(client, scope, note).await?;
    transaction_control(client, "ROLLBACK TRANSACTION").await?;
    Ok(snapshot)
}

fn isolation(state: u8) -> (&'static str, &'static str) {
    if state == 1 {
        (
            "SET TRANSACTION ISOLATION LEVEL SNAPSHOT; BEGIN TRANSACTION",
            SNAPSHOT_NOTE,
)
    } else {
        (
            "SET TRANSACTION ISOLATION LEVEL READ COMMITTED; BEGIN TRANSACTION",
            READ_COMMITTED_NOTE,
)
    }
}

async fn transaction_control(client: &mut Session, sql: &str) -> Result<(), String> {
    crate::sql_log::record(sql);
    client
.simple_query(sql)
.await
.map_err(|_| "Could not control the enterprise SQL Server read transaction")?
.into_results()
.await
.map_err(|_| "Could not control the enterprise SQL Server read transaction")?;
    Ok(())
}

#[derive(Clone, Serialize)]
pub(crate) struct Column {
    pub(crate) type_id: u8,
    max_length: i16,
    precision: u8,
    scale: u8,
    pub(crate) computed: bool,
    pub(crate) nullable: bool,
    /// A default constraint exists (sys.columns.default_object_id).
    // Not serialized: a marked test database's schema fingerprint must not change.
    #[serde(skip)]
    pub(crate) has_default: bool,
}

pub(crate) type Columns = BTreeMap<String, Column>;
pub(crate) type Tables = BTreeMap<String, Columns>;
pub(crate) type Inventory = BTreeMap<String, Tables>;

pub(crate) async fn inventory(client: &mut Session) -> Result<Inventory, String> {
    const SQL: &str = "SELECT s.name, t.name, c.name, c.system_type_id, c.max_length, c.precision,
        c.scale, c.is_computed, c.is_nullable, c.default_object_id
        FROM sys.tables t JOIN sys.schemas s ON s.schema_id = t.schema_id
        JOIN sys.columns c ON c.object_id = t.object_id WHERE t.is_ms_shipped = 0";
    let error = "Could not read SQL Server table and column metadata";
    crate::sql_log::record(SQL);
    let mut rows = client
.simple_query(SQL)
.await
.map_err(|_| error)?
.into_row_stream();
    let mut inventory = Inventory::new();
    let mut remaining = MAX_VALUE_BYTES;
    while let Some(row) = poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = row.map_err(|_| error)?;
        let schema = row.try_get::<&str, _>(0).map_err(|_| error)?.ok_or(error)?;
        let table = row.try_get::<&str, _>(1).map_err(|_| error)?.ok_or(error)?;
        let name = row.try_get::<&str, _>(2).map_err(|_| error)?.ok_or(error)?;
        remaining = remaining
.checked_sub(128 + schema.len() + table.len() + name.len())
.ok_or("Enterprise SQL Server schema inventory exceeds the 64 MiB budget")?;
        let column = Column {
            type_id: row.try_get(3).map_err(|_| error)?.ok_or(error)?,
            max_length: row.try_get(4).map_err(|_| error)?.ok_or(error)?,
            precision: row.try_get(5).map_err(|_| error)?.ok_or(error)?,
            scale: row.try_get(6).map_err(|_| error)?.ok_or(error)?,
            computed: row.try_get(7).map_err(|_| error)?.ok_or(error)?,
            nullable: row.try_get(8).map_err(|_| error)?.ok_or(error)?,
            has_default: row.try_get::<i32, _>(9).map_err(|_| error)?.ok_or(error)? != 0,
        };
        inventory
.entry(schema.into())
.or_default()
.entry(table.into())
.or_default()
.insert(name.into(), column);
    }
    Ok(inventory)
}

pub(crate) fn owning_schema(inventory: &Inventory) -> Result<(&str, &Tables), String> {
    let mut candidates = inventory
.iter()
.filter(|(_, tables)| tables.contains_key("PROJECT"));
    let (schema, tables) = candidates
.next()
.ok_or("Unsupported enterprise SQL Server schema: missing visible PROJECT table")?;
    if candidates.next().is_some() {
        return Err("Enterprise SQL Server has multiple visible schemas with a PROJECT table".into());
    }
    for &(table, columns) in SIGNATURE {
        validate_columns(tables, table, columns)?;
    }
    Ok((schema, tables))
}

fn validate_columns(tables: &Tables, table: &str, required: &str) -> Result<(), String> {
    let info = tables.get(table).ok_or_else(|| {
        format!("Unsupported enterprise SQL Server schema: missing visible {table} table")
    })?;
    for field in required.split_whitespace() {
        if info.get(field).is_none_or(|column| column.computed) {
            return Err(format!(
                "Unsupported enterprise SQL Server schema: missing stored column {table}.{field}"
));
        }
    }
    Ok(())
}

async fn read_snapshot(
    client: &mut Session,
    scope: ReadScope,
    note: &'static str,
) -> Result<Snapshot, String> {
    let inventory = inventory(client).await?;
    let (schema, tables) = owning_schema(&inventory)?;
    let description =
        serde_json::to_vec(&(&schema, &inventory)).map_err(|error| error.to_string())?;
    let mut snapshot = Snapshot {
        schema_profile: PROFILE,
        schema_sha256: sam_domain::sha256(&description),
        unmapped_tables: vec![],
        unread_columns: BTreeMap::new(),
        tables: vec![],
        read_note: Some(note),
    };
    let mut mapped = BTreeSet::new();
    let mut remaining = MAX_VALUE_BYTES;
    for mapping in mappings_for(scope) {
        if mapping.required.is_empty() {
            if !mapping.scope_columns_available(|table, fields| {
                validate_columns(tables, table, fields).is_ok()
            }) {
                continue;
            }
        } else {
            let required = format!("{} {}", mapping.required, mapping.order);
            validate_columns(tables, mapping.name, &required)?;
        }
        mapped.insert(mapping.name);
        let columns = &tables[mapping.name];
        let available = columns
.iter()
.filter(|(field, column)| {
                !column.computed && (mapping.business().is_none() && project_file(scope).is_none()
                    || expression(mapping.name, field, column.type_id).is_ok())
            })
.map(|(field, _)| field.clone())
.collect();
        let fields = mapping.source_fields(&available, scope);
        let unread: Vec<_> = columns
.keys()
.filter(|field| !fields.contains(field))
.cloned()
.collect();
        if !unread.is_empty() {
            snapshot.unread_columns.insert(mapping.name, unread);
        }
        if mapping.reads(scope) {
            let project = project_of(scope);
            let sql = read_sql(schema, mapping, &fields, columns, project)?;
            let binary_columns: Vec<_> = fields
.iter()
.map(|field| binary_type(columns[field].type_id))
.collect();
            let mut source = Table::new(mapping.name, fields);
            let bound_project = mapping.project_parameter(project);
            let param = bound_project.as_ref().map(|id| id as &dyn ToSql);
            read_rows(client, &sql, param.as_slice(), &binary_columns, &mut remaining, &mut source).await?;
            snapshot.tables.push(source);
        }
    }
    if matches!(scope, ReadScope::Catalog) {
        for (name, fields) in COUNTED {
            let sql = counted_sql(name, |table| format!("{}.{}", quote(schema), quote(table)), |column| format!("CONVERT(nvarchar(max), {column})"), |table| if tables.get(table).is_some_and(|c| c.contains_key("delete_session_id")) { "delete_session_id IS NULL" } else { "1=1" });
            let mut source = Table::new(name, fields.iter().map(|f| (*f).to_owned()).collect());
            read_rows(client, &sql, &[], &[false, false], &mut remaining, &mut source).await?;
            snapshot.tables.push(source);
        }
    }
    for (owner, tables) in &inventory {
        snapshot.unmapped_tables.extend(
            tables
.keys()
.filter(|name| owner != schema || !mapped.contains(name.as_str()))
.map(|name| format!("{}.{}", quote(owner), quote(name))),
);
    }
    Ok(snapshot)
}

pub(crate) fn quote(identifier: &str) -> String {
    format!("[{}]", identifier.replace(']', "]]"))
}

fn read_sql(
    schema: &str,
    mapping: &Mapping,
    fields: &[String],
    columns: &Columns,
    project: Option<i64>,
) -> Result<String, String> {
    let table = |name: &str| format!("{}.{}", quote(schema), quote(name));
    let mut prefix = String::new();
    let mut suffix = "";
    if mapping.scope == Scope::Calendars {
        let (calendar, project, task, resource) = (
            table("CALENDAR"),
            table("PROJECT"),
            table("TASK"),
            table("RSRC"),
);
        prefix = format!(
            "WITH seeds(id) AS (
            SELECT clndr_id FROM {calendar} WHERE proj_id IS NULL OR proj_id=@P1
            UNION SELECT clndr_id FROM {project} WHERE proj_id=@P1
            UNION SELECT clndr_id FROM {task} WHERE proj_id=@P1
            UNION SELECT clndr_id FROM {resource} WHERE clndr_id IS NOT NULL
), wanted(id, path) AS (
            SELECT id, CONVERT(varchar(max), '/' + CONVERT(varchar(32), id) + '/')
            FROM seeds WHERE id IS NOT NULL
            UNION ALL SELECT c.base_clndr_id, w.path + CONVERT(varchar(32), c.base_clndr_id) + '/'
            FROM {calendar} c JOIN wanted w ON c.clndr_id=w.id
            WHERE c.base_clndr_id IS NOT NULL
                AND CHARINDEX('/' + CONVERT(varchar(32), c.base_clndr_id) + '/', w.path) = 0
) "
);
        suffix = " OPTION (MAXRECURSION 32767)";
    }
    let filter = mapping.filter(project, "@P1", table, "clndr_id IN (SELECT id FROM wanted)");
    let select = fields
.iter()
.map(|field| expression(mapping.name, field, columns[field].type_id))
.collect::<Result<Vec<_>, _>>()?
.join(",");
    let order = mapping
.order
.split_whitespace()
.map(quote)
.collect::<Vec<_>>()
.join(",");
    Ok(format!(
        "{prefix}SELECT {select} FROM {} AS compat_row WHERE {filter} ORDER BY {order}{suffix}",
        table(mapping.name)
))
}

pub(crate) fn expression(table: &str, field: &str, type_id: u8) -> Result<String, String> {
    let col = quote(field);
    // sys.columns.system_type_id. Explicit conversions avoid lossy client-side number
    // or date coercion. The 22.12 installer uses integers, exact decimals, SQL text and datetime.
    Ok(match type_id {
        35 | 48 | 52 | 56 | 99 | 104 | 106 | 108 | 127 | 167 | 175 | 231 | 239 => {
            format!("CONVERT(nvarchar(max), {col})")
        }
        40 => format!("CONVERT(nvarchar(max), {col}, 23)"),
        42 | 58 | 61 => format!(
            "CASE WHEN DATEPART(nanosecond, {col}) = 0 THEN CONVERT(nvarchar(max), {col}, 120) ELSE CONVERT(nvarchar(max), {col}, 121) END"
),
        59 | 62 => format!("CONVERT(nvarchar(max), {col}, 3)"),
        id if binary_type(id) => format!("CONVERT(varbinary(max), {col})"),
        _ => {
            return Err(format!(
                "Unsupported SQL Server storage type for {table}.{field}"
));
        }
    })
}

pub(crate) fn binary_type(type_id: u8) -> bool {
    matches!(type_id, 34 | 165 | 173 | 189)
}

async fn read_rows(
    client: &mut Session,
    sql: &str,
    params: &[&dyn ToSql],
    binary_columns: &[bool],
    remaining: &mut usize,
    table: &mut Table,
) -> Result<(), String> {
    let name = table.name;
    let failed = || {
        format!("Could not read enterprise SQL Server table {name}. Check SELECT access and the schema.")
    };
    let budget_error = "Enterprise SQL Server snapshot exceeds the 64 MiB value budget";
    crate::sql_log::record(sql);
    let mut rows = client
.query(sql, params)
.await
.map_err(|_| failed())?
.into_row_stream();
    while let Some(row) = poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = row.map_err(|_| failed())?;
        let mut cells = Vec::with_capacity(binary_columns.len());
        for (i, &binary) in binary_columns.iter().enumerate() {
            let value = if binary {
                row.try_get::<&[u8], _>(i).map_err(|_| failed())?.map(|bytes| {
                    let encoded = table.encode(i, bytes, CellEncoding::Binary, *remaining).ok_or(budget_error)?;
                    count_hex_cell(remaining);
                    Ok::<_, String>(encoded)
                }).transpose()?
            } else {
                row.try_get::<&str, _>(i).map_err(|_| failed())?.map(str::to_owned)
            };
            count_cell(&value, remaining).ok_or(budget_error)?;
            cells.push(value);
        }
        table.rows.push(cells);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compat_source::MAPPINGS;

    #[test]
    fn parses_only_direct_tcp_endpoints() {
        assert_eq!(
            endpoint("sql.example.com").unwrap(),
            ("sql.example.com", 1433)
);
        assert_eq!(
            endpoint("[2001:db8::1]:49152").unwrap(),
            ("2001:db8::1", 49152)
);
        for invalid in [
            "",
            "sql:0",
            "sql:65536",
            "sql\\SQLEXPRESS",
            "sql;User ID=other",
            "sql:1433/other",
        ] {
            assert!(endpoint(invalid).is_err());
        }
    }

    #[test]
    fn only_enabled_snapshot_state_selects_snapshot_isolation() {
        assert_eq!(isolation(1).1, SNAPSHOT_NOTE);
        for state in [0, 2, 3] {
            let (sql, note) = isolation(state);
            assert!(sql.contains("READ COMMITTED; BEGIN TRANSACTION"));
            assert_eq!(note, READ_COMMITTED_NOTE);
        }
    }

    #[test]
    fn refuses_ambiguous_schemas_and_escapes_metadata_identifiers() {
        let tables = || Tables::from([("PROJECT".into(), Columns::new())]);
        let inventory = Inventory::from([("dbo".into(), tables()), ("other".into(), tables())]);
        assert!(
            owning_schema(&inventory)
.err()
.unwrap()
.contains("multiple visible schemas")
);
        assert_eq!(quote("owner]suffix"), "[owner]]suffix]");
    }

    #[test]
    fn builds_scoped_project_queries_and_preserves_native_date_and_decimal_precision() {
        let calendar = MAPPINGS
.iter()
.find(|mapping| mapping.name == "CALENDAR")
.unwrap();
        let columns = Columns::from([(
            "clndr_id".into(),
            Column {
                type_id: 56,
                max_length: 4,
                precision: 10,
                scale: 0,
                computed: false,
                nullable: false,
                has_default: false,
            },
)]);
        let sql = read_sql("compat", calendar, &["clndr_id".into()], &columns, Some(93)).unwrap();
        assert!(sql.contains("[compat].[CALENDAR] WHERE proj_id IS NULL OR proj_id=@P1"));
        assert!(sql.contains("c.base_clndr_id"));
        assert!(sql.contains("CHARINDEX("));
        assert!(!sql.contains("93"));
        assert_eq!(
            expression("RSRCRATE", "cost_per_qty", 106).unwrap(),
            "CONVERT(nvarchar(max), [cost_per_qty])"
);
        assert!(
            expression("TASK", "early_start_date", 61)
.unwrap()
.contains("[early_start_date], 121")
);
        assert!(expression("TASK", "task_name", 240).is_err());
    }
}
