//! SQLite and SQL Server transactions for the reviewed writer (`compat_write`).

use crate::{
    connection_settings::Settings,
    compat_sql_server::{self, Connection as SqlServer, Tables},
    compat_write::{Body, Column, Evaluation, Kind, Mode, Row, Statement, Tx, Writer, memo_bytes, memo_column, memo_text},
};
use rusqlite::{
    Connection, OpenFlags, Transaction, TransactionBehavior, config::DbConfig,
    types::{Value, ValueRef},
};
use std::{collections::BTreeMap, path::Path, time::Duration};
use tiberius::ToSql;
use tokio::{runtime::{Builder, Runtime}, time::timeout};

fn identifier(name: &str) -> Result<&str, String> {
    if !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        Ok(name)
    } else {
        Err("Unexpected table or column name".into())
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02X}")).collect()
}

/// The key must name only visible columns, and every one of them.
fn check_key(columns: &[Column], table: &str, key: &Row) -> Result<(), String> {
    if columns.is_empty() {
        return Err(format!("{table} is not visible in this enterprise database"));
    }
    if key.is_empty() || key.keys().any(|name| !columns.iter().any(|c| c.name == *name)) {
        return Err(format!("{table}: the key names a column this database does not have"));
    }
    Ok(())
}

pub struct SqliteWriter<'a> {
    pub path: &'a Path,
    pub settings: Settings,
}

impl Writer for SqliteWriter<'_> {
    fn transact(&self, mode: Mode, body: &mut Body<'_>) -> Result<Evaluation, String> {
        if !self.path.is_file() {
            return Err("Choose an existing enterprise SQLite file".into());
        }
        // Neither mode creates a file. A Preview opens read-only and cannot write.
        let flags = if mode == Mode::Commit { OpenFlags::SQLITE_OPEN_READ_WRITE } else { OpenFlags::SQLITE_OPEN_READ_ONLY };
        let mut connection = Connection::open_with_flags(self.path, flags).map_err(failed)?;
        connection.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, mode == Mode::Preview).map_err(failed)?;
        let seconds = self.settings.read_timeout_seconds.map_or(5, std::num::NonZeroU32::get);
        if seconds > i32::MAX as u32 / 1000 {
            return Err("Enterprise SQLite timeout exceeds SQLite's millisecond range".into());
        }
        connection.busy_timeout(Duration::from_secs(u64::from(seconds))).map_err(failed)?;
        connection
.execute_batch(if mode == Mode::Commit {
                "PRAGMA trusted_schema=OFF; PRAGMA temp_store=MEMORY; PRAGMA foreign_keys=ON;"
            } else {
                "PRAGMA trusted_schema=OFF; PRAGMA temp_store=MEMORY; PRAGMA query_only=ON;"
            })
.map_err(failed)?;
        // A write transaction takes SQLite's single writer lock first, so no user can
        // change a row between the checks and the write.
        let behavior = if mode == Mode::Commit { TransactionBehavior::Immediate } else { TransactionBehavior::Deferred };
        let transaction = connection.transaction_with_behavior(behavior).map_err(failed)?;
        let outcome = body(&mut SqliteTx { transaction: &transaction, mode, columns: BTreeMap::new() });
        match outcome {
            Ok(evaluation) if mode == Mode::Commit => {
                transaction.commit().map_err(failed)?;
                Ok(evaluation)
            }
            Ok(evaluation) => {
                transaction.rollback().map_err(failed)?;
                Ok(evaluation)
            }
            Err(error) => {
                let _ = transaction.rollback();
                Err(error)
            }
        }
    }
}

fn failed(error: rusqlite::Error) -> String {
    format!("Enterprise SQLite write failed: {error}")
}

struct SqliteTx<'a> {
    transaction: &'a Transaction<'a>,
    mode: Mode,
    columns: BTreeMap<String, Vec<Column>>,
}

impl SqliteTx<'_> {
    fn known(&mut self, table: &str) -> Result<Vec<Column>, String> {
        identifier(table)?;
        if let Some(columns) = self.columns.get(table) {
            return Ok(columns.clone());
        }
        let mut statement = self
.transaction
.prepare("SELECT lower(name), upper(type), (\"notnull\" = 1 AND dflt_value IS NULL AND pk = 0) FROM pragma_table_xinfo(?1, 'main') WHERE hidden=0")
.map_err(failed)?;
        let columns: Vec<Column> = statement
.query_map([table], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, bool>(2)?)))
.map_err(failed)?
.collect::<Result<Vec<_>, _>>()
.map_err(failed)?
.into_iter()
.map(|(name, kind, required)| Column {
                name,
                required,
                kind: if kind.contains("BLOB") {
                    Kind::Binary
                } else if ["CHAR", "CLOB", "TEXT"].iter().any(|text| kind.contains(text)) {
                    Kind::Text
                } else {
                    Kind::Numeric
                },
            })
.collect();
        self.columns.insert(table.to_owned(), columns.clone());
        Ok(columns)
    }

    /// Text goes to text columns. Anything else stores a canonical number as a number, as the
    /// column's own affinity would, so a value reads back as the text SAM wrote.
    fn value(table: &str, columns: &[Column], name: &str, value: &Option<String>) -> Result<Value, String> {
        let Some(text) = value else { return Ok(Value::Null) };
        if columns.iter().any(|c| c.name == name && c.kind == Kind::Binary) && memo_column(table, name) {
            // A memo: the HTML text goes in as the column's bytes.
            return Ok(Value::Blob(memo_bytes(table, name, text)?));
        }
        Ok(Self::plain(columns, name, text))
    }

    fn plain(columns: &[Column], name: &str, text: &str) -> Value {
        if columns.iter().any(|c| c.name == name && c.kind == Kind::Text) {
            return Value::Text(text.to_owned());
        }
        if let Ok(whole) = text.parse::<i64>()
            && whole.to_string() == text
        {
            return Value::Integer(whole);
        }
        match text.parse::<f64>() {
            Ok(real) if real.is_finite() && real.to_string() == text && text.contains('.') => Value::Real(real),
            _ => Value::Text(text.to_owned()),
        }
    }

    fn matching(table: &str, columns: &[Column], key: &Row, first: usize, params: &mut Vec<Value>) -> Result<String, String> {
        let mut parts = Vec::new();
        for (name, value) in key {
            identifier(name)?;
            params.push(Self::value(table, columns, name, value)?);
            parts.push(format!("\"{name}\" IS ?{}", first + parts.len()));
        }
        Ok(parts.join(" AND "))
    }
}

impl Tx for SqliteTx<'_> {
    fn columns(&mut self, table: &str) -> Result<Vec<Column>, String> {
        self.known(table)
    }

    fn select(&mut self, table: &str, key: &Row) -> Result<Vec<Row>, String> {
        let columns = self.known(table)?;
        check_key(&columns, table, key)?;
        let mut params = Vec::new();
        let filter = Self::matching(table, &columns, key, 1, &mut params)?;
        let list = columns.iter().map(|c| format!("\"{}\"", c.name)).collect::<Vec<_>>().join(",");
        let mut statement = self.transaction.prepare(&format!("SELECT {list} FROM main.{table} WHERE {filter}")).map_err(failed)?;
        let mut rows = statement.query(rusqlite::params_from_iter(params)).map_err(failed)?;
        let mut found = Vec::new();
        while let Some(row) = rows.next().map_err(failed)? {
            let mut cells = Row::new();
            for (index, column) in columns.iter().enumerate() {
                let value = match row.get_ref(index).map_err(failed)? {
                    ValueRef::Null => None,
                    ValueRef::Integer(v) => Some(v.to_string()),
                    ValueRef::Real(v) => Some(v.to_string()),
                    ValueRef::Text(bytes) => Some(
                        std::str::from_utf8(bytes).map_err(|_| format!("{table}.{}: unsupported SQLite text encoding", column.name))?.to_owned(),
),
                    ValueRef::Blob(bytes) if memo_column(table, &column.name) => Some(memo_text(table, &column.name, bytes)?),
                    ValueRef::Blob(bytes) => Some(hex(bytes)),
                };
                cells.insert(column.name.clone(), value);
            }
            found.push(cells);
        }
        Ok(found)
    }

    fn execute(&mut self, statement: &Statement<'_>) -> Result<u64, String> {
        if self.mode != Mode::Commit {
            return Err("A Preview never writes".into());
        }
        let mut params = Vec::new();
        let sql = match statement {
            Statement::Insert { table, row } => {
                let columns = self.known(table)?;
                let mut names = Vec::new();
                for (name, value) in *row {
                    identifier(name)?;
                    params.push(Self::value(table, &columns, name, value)?);
                    names.push(format!("\"{name}\""));
                }
                let marks = (1..=names.len()).map(|n| format!("?{n}")).collect::<Vec<_>>().join(",");
                format!("INSERT INTO main.{table} ({}) VALUES ({marks})", names.join(","))
            }
            Statement::Update { table, key, set } => {
                let columns = self.known(table)?;
                let mut assignments = Vec::new();
                for (name, value) in *set {
                    identifier(name)?;
                    params.push(Self::value(table, &columns, name, value)?);
                    assignments.push(format!("\"{name}\"=?{}", params.len()));
                }
                let filter = Self::matching(table, &columns, key, params.len() + 1, &mut params)?;
                format!("UPDATE main.{table} SET {} WHERE {filter}", assignments.join(","))
            }
            Statement::Delete { table, key } => {
                let columns = self.known(table)?;
                let filter = Self::matching(table, &columns, key, 1, &mut params)?;
                format!("DELETE FROM main.{table} WHERE {filter}")
            }
        };
        self.transaction.execute(&sql, rusqlite::params_from_iter(params)).map(|n| n as u64).map_err(failed)
    }
}

/// SQL Server writer. The connection is private to the request. Commit reads take update
/// locks, so a concurrent writer waits or fails instead of changing a checked row.
impl Writer for SqlServer<'_> {
    fn transact(&self, mode: Mode, body: &mut Body<'_>) -> Result<Evaluation, String> {
        let (config, address) = compat_sql_server::config(self)?;
        let limit = Duration::from_secs(u64::from(
            self.settings.read_timeout_seconds.map_or(compat_sql_server::DEFAULT_READ_TIMEOUT_SECONDS, std::num::NonZeroU32::get),
));
        let runtime = Builder::new_current_thread().enable_all().build().map_err(|_| "Could not start the SQL Server writer")?;
        let mut client = runtime.block_on(compat_sql_server::connect(config, address))?;
        let (schema, tables) = runtime.block_on(async {
            let inventory = timeout(limit, compat_sql_server::inventory(&mut client)).await.map_err(|_| "Enterprise SQL Server timed out")??;
            let (schema, tables) = compat_sql_server::owning_schema(&inventory)?;
            Ok::<_, String>((schema.to_owned(), tables.clone()))
        })?;
        let mut tx = SqlServerTx { runtime: &runtime, client: &mut client, schema, tables, mode, limit };
        tx.control("SET XACT_ABORT ON; SET TRANSACTION ISOLATION LEVEL READ COMMITTED; BEGIN TRANSACTION")?;
        match body(&mut tx) {
            Ok(evaluation) => {
                tx.control(if mode == Mode::Commit { "COMMIT TRANSACTION" } else { "ROLLBACK TRANSACTION" })?;
                Ok(evaluation)
            }
            Err(error) => {
                let _ = tx.control("IF @@TRANCOUNT > 0 ROLLBACK TRANSACTION");
                Err(error)
            }
        }
    }
}

struct SqlServerTx<'a> {
    runtime: &'a Runtime,
    client: &'a mut compat_sql_server::Session,
    schema: String,
    tables: Tables,
    mode: Mode,
    limit: Duration,
}

impl SqlServerTx<'_> {
    fn control(&mut self, sql: &str) -> Result<(), String> {
        let (client, limit) = (&mut *self.client, self.limit);
        crate::sql_log::record(sql);
        self.runtime.block_on(async {
            timeout(limit, async { client.simple_query(sql).await?.into_results().await }).await
.map_err(|_| "Enterprise SQL Server timed out")?
.map_err(|_| "Could not control the enterprise SQL Server write transaction")?;
            Ok(())
        })
    }

    fn name(&self, table: &str) -> String {
        format!("{}.{}", compat_sql_server::quote(&self.schema), compat_sql_server::quote(table))
    }

    fn filter(key: &Row, first: usize, params: &mut Vec<Param>) -> String {
        let mut parts = Vec::new();
        for (name, value) in key {
            params.push(Param::Text(value.clone()));
            let (column, mark) = (compat_sql_server::quote(name), first + parts.len());
            parts.push(format!("({column} = @P{mark} OR ({column} IS NULL AND @P{mark} IS NULL))"));
        }
        parts.join(" AND ")
    }
}

/// One bound SQL Server value: text, or the bytes of a memo for its binary column.
enum Param {
    Text(Option<String>),
    Bytes(Option<Vec<u8>>),
}

impl ToSql for Param {
    fn to_sql(&self) -> tiberius::ColumnData<'_> {
        match self {
            Param::Text(value) => ToSql::to_sql(value),
            Param::Bytes(value) => ToSql::to_sql(value),
        }
    }
}

impl SqlServerTx<'_> {
    /// The value as the column takes it: the memo text of a known memo column becomes bytes for its binary (image,
    /// varbinary) column; everything else binds as text. Other binary columns never reach here (the plan refuses them).
    fn param(&self, table: &str, name: &str, value: &Option<String>) -> Result<Param, String> {
        identifier(table)?;
        identifier(name)?;
        let binary = self.tables.get(table).and_then(|columns| columns.get(name)).is_some_and(|column| compat_sql_server::binary_type(column.type_id));
        match (binary, value) {
            (true, Some(text)) if memo_column(table, name) => Ok(Param::Bytes(Some(memo_bytes(table, name, text)?))),
            (true, None) if memo_column(table, name) => Ok(Param::Bytes(None)),
            (true, _) => Err(format!("{table}.{name} holds a binary payload that SAM does not write")),
            _ => Ok(Param::Text(value.clone())),
        }
    }
}

impl Tx for SqlServerTx<'_> {
    fn columns(&mut self, table: &str) -> Result<Vec<Column>, String> {
        identifier(table)?;
        Ok(self.tables.get(table).map_or_else(Vec::new, |columns| {
            columns
.iter()
.filter(|(name, column)| !column.computed && compat_sql_server::expression(table, name, column.type_id).is_ok())
.map(|(name, column)| Column {
                    name: name.clone(),
                    required: !column.nullable && !column.has_default,
                    kind: match column.type_id {
                        id if compat_sql_server::binary_type(id) => Kind::Binary,
                        35 | 99 | 167 | 175 | 231 | 239 => Kind::Text,
                        _ => Kind::Numeric,
                    },
                })
.collect()
        }))
    }

    fn select(&mut self, table: &str, key: &Row) -> Result<Vec<Row>, String> {
        let columns = self.columns(table)?;
        check_key(&columns, table, key)?;
        let info = &self.tables[table];
        let list = columns
.iter()
.map(|c| compat_sql_server::expression(table, &c.name, info[&c.name].type_id))
.collect::<Result<Vec<_>, _>>()?
.join(",");
        let mut params: Vec<Param> = Vec::new();
        let filter = Self::filter(key, 1, &mut params);
        // Commit reads lock the rows they check until the transaction ends.
        let hint = if self.mode == Mode::Commit { " WITH (UPDLOCK, HOLDLOCK)" } else { "" };
        let sql = format!("SELECT {list} FROM {} AS compat_row{hint} WHERE {filter}", self.name(table));
        let refs: Vec<&dyn ToSql> = params.iter().map(|p| p as &dyn ToSql).collect();
        let (client, limit) = (&mut *self.client, self.limit);
        let failed = || format!("Could not read enterprise SQL Server table {table}. Check access and the schema.");
        crate::sql_log::record(&sql);
        let rows = self.runtime.block_on(async {
            timeout(limit, async { client.query(sql.as_str(), &refs).await?.into_first_result().await }).await
.map_err(|_| "Enterprise SQL Server timed out".to_owned())?
.map_err(|_| failed())
        })?;
        rows.iter()
.map(|row| {
                let mut cells = Row::new();
                for (index, column) in columns.iter().enumerate() {
                    let value = if column.kind == Kind::Binary {
                        let bytes = row.try_get::<&[u8], _>(index).map_err(|_| failed())?;
                        match bytes {
                            Some(bytes) if memo_column(table, &column.name) => Some(memo_text(table, &column.name, bytes)?),
                            other => other.map(hex),
                        }
                    } else {
                        row.try_get::<&str, _>(index).map_err(|_| failed())?.map(str::to_owned)
                    };
                    cells.insert(column.name.clone(), value);
                }
                Ok(cells)
            })
.collect()
    }

    fn execute(&mut self, statement: &Statement<'_>) -> Result<u64, String> {
        if self.mode != Mode::Commit {
            return Err("A Preview never writes".into());
        }
        let mut params: Vec<Param> = Vec::new();
        let (table, sql) = match statement {
            Statement::Insert { table, row } => {
                let mut names = Vec::new();
                for (name, value) in *row {
                    params.push(self.param(table, name, value)?);
                    names.push(compat_sql_server::quote(identifier(name)?));
                }
                let marks = (1..=names.len()).map(|n| format!("@P{n}")).collect::<Vec<_>>().join(",");
                (table, format!("INSERT INTO {} ({}) VALUES ({marks})", self.name(table), names.join(",")))
            }
            Statement::Update { table, key, set } => {
                let mut assignments = Vec::new();
                for (name, value) in *set {
                    params.push(self.param(table, name, value)?);
                    assignments.push(format!("{} = @P{}", compat_sql_server::quote(identifier(name)?), params.len()));
                }
                let filter = Self::filter(key, params.len() + 1, &mut params);
                (table, format!("UPDATE {} SET {} WHERE {filter}", self.name(table), assignments.join(",")))
            }
            Statement::Delete { table, key } => {
                let filter = Self::filter(key, 1, &mut params);
                (table, format!("DELETE FROM {} WHERE {filter}", self.name(table)))
            }
        };
        identifier(table)?;
        if !self.tables.contains_key(*table) {
            return Err(format!("{table} is not visible in this enterprise database"));
        }
        let refs: Vec<&dyn ToSql> = params.iter().map(|p| p as &dyn ToSql).collect();
        let (client, limit) = (&mut *self.client, self.limit);
        crate::sql_log::record(&sql);
        self.runtime.block_on(async {
            timeout(limit, client.execute(sql.as_str(), &refs)).await
.map_err(|_| "Enterprise SQL Server timed out".to_owned())?
.map(|result| {
                    // The statement's own count is the last one reported: The standard table triggers report their inner statements first.
                    result.rows_affected().last().copied().unwrap_or(0)
                })
.map_err(|error| match error {
                    // The server's own error number and text (a NOT NULL column, a key, a type), never a value SAM sent.
                    tiberius::error::Error::Server(server) => format!("SQL Server rejected the write to {table} (error {}: {})", server.code(), server.message()),
                    _ => format!("SQL Server rejected the write to {table}"),
                })
        })
    }
}

#[cfg(test)]
mod memo_tests {
    use super::*;

    #[test]
    fn sql_server_binds_a_memo_as_binary_and_everything_else_as_text() {
        use tiberius::ColumnData;
        let memo = Param::Bytes(Some("<HTML><BODY>Note</BODY></HTML>".as_bytes().to_vec()));
        assert!(matches!(memo.to_sql(), ColumnData::Binary(Some(bytes)) if bytes.as_ref() == "<HTML><BODY>Note</BODY></HTML>".as_bytes()));
        assert!(matches!(Param::Bytes(None).to_sql(), ColumnData::Binary(None)));
        assert!(matches!(Param::Text(Some("x".into())).to_sql(), ColumnData::String(Some(text)) if text.as_ref() == "x"));
        assert!(matches!(Param::Text(None).to_sql(), ColumnData::String(None)));
    }

    #[test]
    fn a_memo_round_trips_through_bytes_in_every_encoding_compat_may_hold() {
        let html = "<HTML><BODY><P>Caf\u{e9} \u{4e2d}\u{6587}</P></BODY></HTML>";
        let bytes = memo_bytes("TASKMEMO", "task_memo", html).unwrap();
        assert_eq!(memo_text("TASKMEMO", "task_memo", &bytes).unwrap(), html);
        let mut bom = vec![0xEF, 0xBB, 0xBF];
        bom.extend_from_slice(&bytes);
        assert_eq!(memo_text("TASKMEMO", "task_memo", &bom).unwrap(), html);
        let mut little = vec![0xFF, 0xFE];
        little.extend(html.encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(memo_text("TASKMEMO", "task_memo", &little).unwrap(), html);
        let mut big = vec![0xFE, 0xFF];
        big.extend(html.encode_utf16().flat_map(u16::to_be_bytes));
        assert_eq!(memo_text("TASKMEMO", "task_memo", &big).unwrap(), html);
        assert!(memo_text("TASKMEMO", "task_memo", &[0xC3, 0x28]).is_err());
        assert!(memo_bytes("TASKMEMO", "task_memo", "a\0b").is_err());
        assert!(memo_column("taskmemo", "TASK_MEMO") && memo_column("RSRC", "rsrc_notes"));
        assert!(!memo_column("RPT", "rpt_data") && memo_column("CALENDAR", "clndr_data") && !memo_column("TASKMEMO", "memo_id"));
    }
}
