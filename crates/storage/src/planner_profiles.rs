use super::{MAX_PAYLOAD, Workspace, error, integrity};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use sam_domain::{planner_profiles::{self as profiles, Listing, Preview, Request, Scope}, sha256, strict_json};

pub(super) fn read(connection: &Connection) -> Result<Listing, String> {
    let exists: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='planner_profiles')",
        [], |row| row.get(0),
).map_err(error)?;
    if !exists { return Ok(Listing::default()); }
    let book = |scope| {
        let saved: Option<(String, String)> = connection.query_row(
            "SELECT payload, sha256 FROM planner_profiles WHERE scope=?1",
            [scope], |row| Ok((row.get(0)?, row.get(1)?)),
).optional().map_err(error)?;
        saved.map_or_else(|| Ok(profiles::Book::default()), |(payload, digest)| {
            integrity(&payload, &digest)?;
            strict_json::parse(payload.as_bytes())
        })
    };
    Ok(Listing { personal: book("personal")?, everyone: book("everyone")? })
}

impl Workspace {
    /// delivers global changes with a new database: save SAM's delivered ones for All Users, once, when the scope holds
    /// none (revision 0). A workspace that already has specifications (or had them removed) is left as it is.
    pub fn seed_delivered_global_changes(&mut self) -> Result<(), String> {
        let current = self.planner_profiles()?;
        if current.everyone.revision != 0 || !current.everyone.rules.is_empty() {
            return Ok(());
        }
        let request = Request {
            scope: Scope::Everyone,
            expected_revision: 0,
            change: profiles::Change::SaveRules { rules: sam_domain::global_change_delivered::delivered_rules(), replace: false },
        };
        let preview = self.preview_planner_profiles(&request)?;
        self.commit_planner_profiles(&request, &preview.preview_sha256).map(|_| ())
    }

    pub fn planner_profiles(&self) -> Result<Listing, String> {
        let tx = self.connection.unchecked_transaction().map_err(error)?;
        read(&tx)
    }

    pub fn preview_planner_profiles(&self, request: &Request) -> Result<Preview, String> {
        profiles::preview(&self.planner_profiles()?, "standalone", true, request)
    }

    pub fn commit_planner_profiles(&mut self, request: &Request, approved: &str) -> Result<Preview, String> {
        let tx = self.connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(error)?;
        let preview = profiles::preview(&read(&tx)?, "standalone", true, request)?;
        if approved != preview.preview_sha256 { return Err("The result changed after Preview. Nothing was saved.".into()); }
        let payload = serde_json::to_string(&preview.after).map_err(|e| e.to_string())?;
        if payload.len() > MAX_PAYLOAD { return Err("The saved profiles exceed the workspace size limit.".into()); }
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS planner_profiles (
                scope TEXT PRIMARY KEY CHECK (scope IN ('personal','everyone')),
                payload TEXT NOT NULL, sha256 TEXT NOT NULL
) STRICT;"
).map_err(error)?;
        let scope = match request.scope { Scope::CurrentUser => "personal", Scope::Everyone => "everyone" };
        tx.execute(
            "INSERT INTO planner_profiles (scope, payload, sha256) VALUES (?1, ?2, ?3)
             ON CONFLICT (scope) DO UPDATE SET payload=excluded.payload, sha256=excluded.sha256",
             params![scope, payload, sha256(payload.as_bytes())],
).map_err(error)?;
        tx.commit().map_err(error)?;
        Ok(preview)
    }
}
