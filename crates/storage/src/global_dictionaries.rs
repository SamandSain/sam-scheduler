//! The workspace's global dictionaries: one revisioned, digest-checked row, created on first save, so
//! older workspaces open with none. See sam_domain::global_dictionaries.
use super::{MAX_PAYLOAD, Workspace, error, integrity};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use sam_domain::{
    global_dictionaries::{CodeScope, GlobalActivityCode, GlobalDictionaries},
    sha256, strict_json,
};

fn read(connection: &Connection) -> Result<GlobalDictionaries, String> {
    let exists: bool = connection
.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='global_dictionaries')", [], |row| row.get(0))
.map_err(error)?;
    if !exists {
        return Ok(GlobalDictionaries::default());
    }
    let stored: Option<(String, String)> = connection
.query_row("SELECT payload, sha256 FROM global_dictionaries WHERE only_row=1", [], |row| Ok((row.get(0)?, row.get(1)?)))
.optional()
.map_err(error)?;
    let (payload, digest) = stored.ok_or("The saved global dictionaries are missing.")?;
    integrity(&payload, &digest).map_err(|_| "The saved global dictionaries failed their integrity check.")?;
    let value: GlobalDictionaries = strict_json::parse(payload.as_bytes())?;
    value.validate()?;
    Ok(value)
}

/// An activity code type of the EPS scope that this save adds or moves must name a node of the workspace's EPS.
/// Types already saved under a node are not checked again, so a later EPS edit never blocks unrelated lists.
fn require_eps_nodes(connection: &Connection, current: &GlobalDictionaries, next: &GlobalDictionaries) -> Result<(), String> {
    let unchanged = |code: &GlobalActivityCode| {
        current.activity_codes.iter().any(|old| old.definition.id == code.definition.id && old.scope == code.scope)
    };
    let named: Vec<(&str, &str)> = next
.activity_codes
.iter()
.filter(|code| !unchanged(*code))
.filter_map(|code| match &code.scope {
            CodeScope::Eps { eps_id } => Some((code.definition.id.as_str(), eps_id.as_str())),
            CodeScope::Global => None,
        })
.collect();
    if named.is_empty() {
        return Ok(());
    }
    let eps = super::eps::read(connection)?;
    for (code, node) in named {
        if !eps.nodes.contains_key(node) {
            return Err(format!("Activity code {code}: the EPS node {node} is not in this workspace's EPS."));
        }
    }
    Ok(())
}

impl Workspace {
    /// The global dictionaries (revision 0 and empty before the first save).
    pub fn global_dictionaries(&self) -> Result<GlobalDictionaries, String> {
        read(&self.connection)
    }

    /// Save the lists in one immediate transaction; refused if `expected_revision` is not the saved revision or the
    /// lists are invalid. Returns the saved record at its new revision.
    pub fn save_global_dictionaries(&mut self, expected_revision: i64, lists: &GlobalDictionaries) -> Result<GlobalDictionaries, String> {
        let tx = self.connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(error)?;
        let next = write_in(&tx, expected_revision, lists)?;
        tx.commit().map_err(error)?;
        Ok(next)
    }
}

/// Write the lists inside an open transaction (the caller commits; xchgacct: a reviewed XER copy saves them with its
/// project). Refused if `expected_revision` is not the saved revision or the lists are invalid. Returns the record at
/// its new revision.
pub(crate) fn write_in(tx: &Connection, expected_revision: i64, lists: &GlobalDictionaries) -> Result<GlobalDictionaries, String> {
    let current = read(tx)?;
    if current.revision != expected_revision {
        return Err(format!("The global dictionaries changed since they were read (revision {} now, {expected_revision} read). Open the window again.", current.revision));
    }
    let mut next = lists.clone();
    next.revision = current.revision + 1;
    next.validate()?;
    require_eps_nodes(tx, &current, &next)?;
    let payload = serde_json::to_string(&next).map_err(error)?;
    if payload.len() > MAX_PAYLOAD {
        return Err("The global dictionaries are too large.".into());
    }
    let digest = sha256(payload.as_bytes());
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS global_dictionaries (
            only_row INTEGER PRIMARY KEY CHECK (only_row=1),
            payload TEXT NOT NULL,
            sha256 TEXT NOT NULL
) STRICT;",
)
.map_err(error)?;
    tx.execute(
        "INSERT INTO global_dictionaries(only_row, payload, sha256) VALUES (1, ?1, ?2)
         ON CONFLICT(only_row) DO UPDATE SET payload=excluded.payload, sha256=excluded.sha256",
        params![payload, digest],
)
.map_err(error)?;
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sam_domain::global_dictionaries::GlobalCurve;

    #[test]
    fn the_lists_save_at_the_next_revision_and_a_stale_save_changes_nothing() {
        let dir = std::env::temp_dir().join(format!("sam-global-dictionaries-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut w = Workspace::create(&dir.join("w.db")).unwrap();
        assert_eq!(w.global_dictionaries().unwrap(), GlobalDictionaries::default());
        let mut lists = w.global_dictionaries().unwrap();
        lists.curves.push(GlobalCurve { id: "C1".into(), name: "Flat".into(), weights: vec![50_000; 21] });
        assert_eq!(w.save_global_dictionaries(0, &lists).unwrap().revision, 1);
        assert_eq!(w.global_dictionaries().unwrap().curves.len(), 1);
        assert!(w.save_global_dictionaries(0, &lists).is_err(), "a stale revision is refused");
        drop(w);
        let _ = std::fs::remove_dir_all(dir);
    }

    fn code(id: &str) -> sam_domain::activity_codes::ActivityCode {
        sam_domain::activity_codes::ActivityCode {
            kind: sam_domain::activity_codes::CodeKind::Local,
            id: id.into(),
            name: format!("{id} name"),
            max_length: 20,
            values: vec![sam_domain::activity_codes::CodeValue {
                id: "V1".into(),
                name: "One".into(),
                description: String::new(),
                parent_id: None,
                color: Some("#3366CC".into()),
            }],
            secure: false,
            scope: None,
        }
    }

    /// Every globaldict list saves, reopens from the file and reads back exactly (durable data).
    #[test]
    fn every_globaldict_list_round_trips_through_the_workspace_file() {
        use sam_domain::{
            activity_udf,
            cost_accounts::{AccountKind, CostAccount},
            subject_udf,
        };
        let dir = std::env::temp_dir().join(format!("sam-globaldict-round-trip-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("w.db");
        let mut w = Workspace::create(&path).unwrap();
        let mut lists = w.global_dictionaries().unwrap();
        lists.activity_codes.push(GlobalActivityCode { scope: CodeScope::Global, definition: code("PHASE") });
        lists.cost_accounts.push(CostAccount {
            kind: AccountKind::Local,
            id: "100".into(),
            name: "Labour".into(),
            description: "Site labour\nand plant".into(),
            parent_id: None,
        });
        lists.cost_accounts.push(CostAccount {
            kind: AccountKind::Local,
            id: "110".into(),
            name: "Crew".into(),
            description: String::new(),
            parent_id: Some("100".into()),
        });
        lists.udf_definitions.push(subject_udf::Definition {
            subject: subject_udf::Subject::Resource,
            id: "GRADE".into(),
            name: "Grade".into(),
            data_type: subject_udf::DataType::Integer,
            default_value: Some("3".into()),
        });
        lists.activity_udf_definitions.push(activity_udf::Definition {
            kind: activity_udf::DefinitionKind::Local,
            id: "RISK".into(),
            name: "Risk rating".into(),
            data_type: activity_udf::DataType::Indicator,
        });
        let saved = w.save_global_dictionaries(0, &lists).unwrap();
        assert_eq!(saved.revision, 1);
        drop(w);
        let reopened = Workspace::open(&path).unwrap().global_dictionaries().unwrap();
        assert_eq!(reopened, saved);
        assert_eq!(reopened.activity_codes[0].definition.values[0].color.as_deref(), Some("#3366CC"));
        assert_eq!(reopened.cost_accounts[1].parent_id.as_deref(), Some("100"));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A workspace saved before globaldict (featwin's payload, no new keys) and one without the table both load, with
    /// the new lists empty; re-saving a row that does not use them writes no new keys.
    #[test]
    fn an_older_workspace_loads_and_an_unused_row_keeps_its_earlier_shape() {
        let dir = std::env::temp_dir().join(format!("sam-globaldict-old-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut w = Workspace::create(&dir.join("w.db")).unwrap();
        assert_eq!(w.global_dictionaries().unwrap(), GlobalDictionaries::default(), "no table yet");
        let old = r#"{"revision":4,"curves":[],"shifts":[{"id":"DAY","name":"Day","period_starts":[8,16]}],"step_templates":[],"roles":[{"id":"ENG","name":"Engineer"}],"resource_codes":[{"id":"SKILL","name":"Skill","values":[{"id":"W","name":"Welder"}]}]}"#;
        w.connection
.execute_batch(
                "CREATE TABLE global_dictionaries (only_row INTEGER PRIMARY KEY CHECK (only_row=1), payload TEXT NOT NULL, sha256 TEXT NOT NULL) STRICT;",
)
.unwrap();
        w.connection
.execute("INSERT INTO global_dictionaries(only_row, payload, sha256) VALUES (1, ?1, ?2)", params![old, sha256(old.as_bytes())])
.unwrap();
        let loaded = w.global_dictionaries().unwrap();
        assert_eq!(loaded.revision, 4);
        assert_eq!(loaded.shifts.len(), 1);
        assert_eq!(loaded.resource_codes[0].values[0].name, "Welder");
        assert!(loaded.activity_codes.is_empty() && loaded.cost_accounts.is_empty());
        assert!(loaded.udf_definitions.is_empty() && loaded.activity_udf_definitions.is_empty());
        let mut next = loaded.clone();
        next.roles.push(sam_domain::global_dictionaries::GlobalRole { id: "PM".into(), name: "Manager".into(), parent_id: None, responsibilities: None });
        w.save_global_dictionaries(4, &next).unwrap();
        let payload: String = w.connection.query_row("SELECT payload FROM global_dictionaries WHERE only_row=1", [], |r| r.get(0)).unwrap();
        for key in ["activity_codes", "cost_accounts", "udf_definitions", "activity_udf_definitions"] {
            assert!(!payload.contains(key), "{key} is written only when used: {payload}");
        }
        drop(w);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// An EPS-scope activity code must name a node of the workspace's EPS; the refused save changes nothing.
    #[test]
    fn an_eps_scope_code_needs_a_node_of_the_workspace_eps() {
        let dir = std::env::temp_dir().join(format!("sam-globaldict-eps-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut w = Workspace::create(&dir.join("w.db")).unwrap();
        let mut lists = GlobalDictionaries::default();
        lists.activity_codes.push(GlobalActivityCode { scope: CodeScope::Eps { eps_id: "NOWHERE".into() }, definition: code("AREA") });
        let refused = w.save_global_dictionaries(0, &lists).unwrap_err();
        assert!(refused.contains("NOWHERE"), "{refused}");
        assert_eq!(w.global_dictionaries().unwrap().revision, 0, "nothing was saved");
        drop(w);
        let _ = std::fs::remove_dir_all(dir);
    }
}
