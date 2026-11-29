// H5, the write-safety matrix: the shared
// fault-injection helper. A fixture in test-support/write_safety/<family>.json names one durable reviewed family:
// the projects and setup it needs, one request that changes the store, and the exact Preview and Commit calls on
// each store (the `sam-scheduler workspace` argv for SQLite, the Axum route and body for PostgreSQL). The two store
// harnesses (apps/cli/tests/write_safety_matrix.rs, apps/server/src/write_safety_tests.rs) run the four cases with
// it. Setup uses reviewed_seed (setup only, as in every other contract test); assertions never use it.
//
// Include next to reviewed_seed:
//   mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
//   mod write_safety { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/write_safety.rs")); }
use serde_json::{json, Map, Value};

/// The four cells of one durable command on one store (the `safety_case` of a write-safety row).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Case {
    /// Preview writes nothing, Commit saves exactly the Preview, and a fresh read equals both.
    PreviewCommitReopen,
    /// Commit with an approval other than the Preview's: refused, zero writes.
    ResultMismatch,
    /// The head moves after Preview: Commit refused, zero writes.
    StaleRevision,
    /// The writer loses the right to write after Preview: Commit refused, zero writes.
    LostPermission,
}

impl Case {
    pub const ALL: [Case; 4] = [Case::PreviewCommitReopen, Case::ResultMismatch, Case::StaleRevision, Case::LostPermission];

    pub fn name(self) -> &'static str {
        match self {
            Case::PreviewCommitReopen => "preview-commit-reopen",
            Case::ResultMismatch => "result-mismatch",
            Case::StaleRevision => "stale-revision",
            Case::LostPermission => "lost-permission",
        }
    }

    /// The case a harness test function is named after (`preview_commit_reopen` and so on).
    pub fn from_test_name(name: &str) -> Case {
        Case::ALL.into_iter().find(|case| case.name().replace('-', "_") == name)
.unwrap_or_else(|| panic!("H5: no case is named {name}"))
    }
}

/// The project every fixture starts from, before its setup commands.
pub const PROJECT_NAME: &str = "H5 write safety";
pub const PROJECT_START: &str = "2027-01-04 08:00";
/// The id of the activity the stale-revision case adds to move the head (never used by a fixture).
pub const STALE_ACTIVITY: &str = "H5-STALE";

/// One family's fixture, parsed and checked.
#[derive(Clone, Debug)]
pub struct Fixture {
    pub family: String,
    pub projects: Vec<String>,
    pub setup: Vec<Value>,
    pub request: Value,
    pub sqlite: Option<Value>,
    pub postgresql: Option<Value>,
    /// PostgreSQL only: the project profile the writer holds (default Editor) and whether it is a SAM administrator.
    pub profile: String,
    pub admin: bool,
    /// "legacy": each project starts as a pre-standard-rules native document (native_compat none, default settings), the only
    /// documents a conversion accepts. Default: the ordinary new document.
    pub document: Option<String>,
    /// Schedule each project after its setup, for families that read a saved calculation (Summarize).
    pub schedule: bool,
    /// "project" (default) or "global" (workspace- or server-level data with no project head to compare).
    pub scope: String,
    /// "move-head" (default for project scope) or "commit-twice" (default for global scope).
    pub stale: String,
    /// PostgreSQL "viewer" (default), "admin" or "disable"; SQLite always "lock".
    pub lost_permission: String,
    /// The Commit writes outside project state: skip the "first project moved by one revision" check.
    pub project_unchanged: bool,
    /// PostgreSQL: projects a successful Commit retires by design (a baseline conversion's source no longer opens).
    /// After the Commit they must answer 404; the heads of the other projects are compared as usual.
    pub retired_by_commit: Vec<String>,
    /// Where $REVISION comes from when it is not the first project's head (a read on the store).
    pub revision: Option<Value>,
    /// The read after Commit that shows the change (for data outside project state).
    pub reopen: Option<Value>,
    /// SQLite input files copied into the test's folder: name to source path (with $REPO).
    pub files: Vec<(String, String)>,
    /// False when each Preview stages a fresh random value by design (a password's credential reference), so two
    /// Previews give different approvals; the harness then skips the "same Preview, same approval" check.
    pub preview_repeatable: bool,
}

/// Parse a fixture file's text. Panics with the family name on a malformed fixture (a test-setup error).
pub fn fixture(text: &str) -> Fixture {
    let value: Value = serde_json::from_str(text).unwrap_or_else(|e| panic!("H5 fixture is not JSON: {e}"));
    let object = value.as_object().unwrap_or_else(|| panic!("H5 fixture is not an object"));
    let family = object.get("family").and_then(Value::as_str).unwrap_or_else(|| panic!("H5 fixture has no family")).to_string();
    let projects = match object.get("projects") {
        None => vec!["H5".to_string()],
        Some(list) => list.as_array().unwrap_or_else(|| panic!("{family}: projects is not a list"))
.iter().map(|id| id.as_str().unwrap_or_else(|| panic!("{family}: a project id is not text")).to_string()).collect(),
    };
    let text_field = |name: &str| object.get(name).and_then(Value::as_str).map(str::to_string);
    let scope = text_field("scope").unwrap_or_else(|| "project".into());
    assert!(scope == "project" || scope == "global", "{family}: unknown scope {scope}");
    assert!(scope == "global" || !projects.is_empty(), "{family}: a project-scope family needs a project");
    let stale = text_field("stale").unwrap_or_else(|| if scope == "global" { "commit-twice".into() } else { "move-head".into() });
    assert!(stale == "move-head" || stale == "commit-twice", "{family}: unknown stale case {stale}");
    assert!(stale == "commit-twice" || !projects.is_empty(), "{family}: move-head needs a project");
    let lost_permission = text_field("lost_permission").unwrap_or_else(|| "viewer".into());
    assert!(["viewer", "admin", "disable", "lock"].contains(&lost_permission.as_str()), "{family}: unknown lost_permission {lost_permission}");
    let files = match object.get("files") {
        None | Some(Value::Null) => Vec::new(),
        Some(map) => map.as_object().unwrap_or_else(|| panic!("{family}: files is not an object")).iter()
.map(|(name, path)| (name.clone(), path.as_str().unwrap_or_else(|| panic!("{family}: file {name} is not a path")).to_string()))
.collect(),
    };
    let setup = match object.get("setup") {
        None | Some(Value::Null) => Vec::new(),
        Some(list) => list.as_array().unwrap_or_else(|| panic!("{family}: setup is not a list")).clone(),
    };
    let request = object.get("request").cloned().unwrap_or_else(|| panic!("{family}: no request"));
    let store = |name: &str| object.get(name).filter(|v| !v.is_null()).cloned();
    let profile = object.get("profile").and_then(Value::as_str).unwrap_or("Editor").to_string();
    let admin = object.get("admin").and_then(Value::as_bool).unwrap_or(false);
    let document = object.get("document").and_then(Value::as_str).map(str::to_string);
    if let Some(kind) = &document {
        assert_eq!(kind, "legacy", "{family}: unknown document kind {kind}");
    }
    let schedule = object.get("schedule").and_then(Value::as_bool).unwrap_or(false);
    let project_unchanged = object.get("project_unchanged").and_then(Value::as_bool).unwrap_or(false);
    let preview_repeatable = object.get("preview_repeatable").and_then(Value::as_bool).unwrap_or(true);
    let retired_by_commit: Vec<String> = match object.get("retired_by_commit") {
        None | Some(Value::Null) => Vec::new(),
        Some(list) => list.as_array().unwrap_or_else(|| panic!("{family}: retired_by_commit is not a list"))
.iter().map(|id| id.as_str().unwrap_or_else(|| panic!("{family}: a retired project id is not text")).to_string()).collect(),
    };
    for id in &retired_by_commit {
        assert!(projects.contains(id) && projects.first() != Some(id), "{family}: retired project {id} is not one of the later projects");
    }
    Fixture {
        sqlite: store("sqlite"), postgresql: store("postgresql"), revision: store("revision"), reopen: store("reopen"),
        family, projects, setup, request, profile, admin, document, schedule, scope, stale, lost_permission, project_unchanged,
        retired_by_commit, files, preview_repeatable,
    }
}

impl Fixture {
    /// The store section, or a panic naming the family (the matrix lists a cell only where the fixture has it).
    pub fn store(&self, name: &str) -> &Value {
        let section = if name == "sqlite" { &self.sqlite } else { &self.postgresql };
        section.as_ref().unwrap_or_else(|| panic!("{}: the fixture has no {name} section", self.family))
    }

    /// Every project as a fresh Session state: the new document, then the setup commands through reviewed_seed (with
    /// `$ID` standing for that project), then a Schedule when the fixture asks for one.
    pub fn seeded_states(&self) -> Vec<sam_domain::workspace::ProjectState> {
        self.projects.iter().map(|id| {
            let mut document = sam_commands::new_document(id, PROJECT_NAME, PROJECT_START)
.unwrap_or_else(|e| panic!("{}: new document {id}: {e}", self.family));
            if self.document.as_deref() == Some("legacy") {
                document.native_compat = None;
                document.settings = sam_commands::default_settings(id);
            }
            let mut session = sam_commands::Session::new(document).unwrap_or_else(|e| panic!("{}: session {id}: {e}", self.family));
            let own = Bindings { ids: vec![id.clone()], ..Bindings::default() };
            for command in &self.setup {
                let command = bind(command, &own);
                super::reviewed_seed::try_run(&mut session, command.clone())
.unwrap_or_else(|e| panic!("{}: setup {command} on {id}: {e}", self.family));
            }
            if self.schedule {
                session.schedule().unwrap_or_else(|e| panic!("{}: schedule {id}: {e}", self.family));
            }
            session.state().clone()
        }).collect()
    }
}

/// The values the placeholders stand for.
#[derive(Clone, Debug, Default)]
pub struct Bindings {
    pub ids: Vec<String>,
    pub revisions: Vec<i64>,
    pub request: Option<Value>,
    pub sha: Option<String>,
    pub db: Option<String>,
    pub request_file: Option<String>,
    /// $REVISION when it comes from the fixture's `revision` read rather than the first project's head.
    pub revision: Option<i64>,
    /// The Preview's response, for $PREVIEW:<pointer>.
    pub preview: Option<Value>,
    pub repo: Option<String>,
    pub temp: Option<String>,
}

fn indexed<'a, T>(list: &'a [T], text: &str, prefix: &str) -> Option<&'a T> {
    let rest = text.strip_prefix(prefix)?;
    if rest.is_empty() { return list.first(); }
    let n: usize = rest.strip_prefix(':')?.parse().ok()?;
    list.get(n)
}

/// Replace whole-string placeholders with their values, recursively; `$ID` inside longer text is replaced as text.
pub fn bind(template: &Value, b: &Bindings) -> Value {
    match template {
        Value::String(text) => bind_text(text, b),
        Value::Array(items) => Value::Array(items.iter().map(|item| bind(item, b)).collect()),
        Value::Object(map) => Value::Object(map.iter().map(|(k, v)| (k.clone(), bind(v, b))).collect::<Map<_, _>>()),
        other => other.clone(),
    }
}

fn bind_text(text: &str, b: &Bindings) -> Value {
    if text == "$REVISION" {
        if let Some(revision) = b.revision { return json!(revision); }
    }
    if let Some(revision) = indexed(&b.revisions, text, "$REVISION") { return json!(revision); }
    if let Some(pointer) = text.strip_prefix("$PREVIEW:") {
        let preview = b.preview.as_ref().unwrap_or_else(|| panic!("H5 placeholder {text} has no Preview here"));
        return preview.pointer(pointer).cloned().unwrap_or_else(|| panic!("H5 placeholder {text}: the Preview has nothing there: {preview}"));
    }
    if let Some(id) = indexed(&b.ids, text, "$ID") { return json!(id); }
    let whole = |value: &Option<String>, name: &str| -> String {
        value.clone().unwrap_or_else(|| panic!("H5 placeholder {name} has no value here"))
    };
    match text {
        "$REQUEST" => return b.request.clone().unwrap_or_else(|| panic!("H5 placeholder $REQUEST has no value here")),
        "$SHA" => return json!(whole(&b.sha, "$SHA")),
        "$DB" => return json!(whole(&b.db, "$DB")),
        "$REQUEST_FILE" => return json!(whole(&b.request_file, "$REQUEST_FILE")),
        _ => {}
    }
    let mut out = text.to_string();
    if let Some(repo) = &b.repo { out = out.replace("$REPO", repo); }
    if let Some(temp) = &b.temp { out = out.replace("$TEMP", temp); }
    for (n, id) in b.ids.iter().enumerate().rev() {
        out = out.replace(&format!("$ID:{n}"), id);
    }
    if let Some(first) = b.ids.first() { out = out.replace("$ID", first); }
    json!(out)
}

/// A bound argv list as strings.
pub fn argv(template: &Value, b: &Bindings) -> Vec<String> {
    let list = bind(template, b);
    list.as_array().unwrap_or_else(|| panic!("H5 argv template is not a list: {template}")).iter().map(|item| match item {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }).collect()
}

/// The value at a JSON pointer named by the store section (`sha` or `state`); None when the section names none.
pub fn at<'a>(section: &Value, key: &str, value: &'a Value) -> Option<&'a Value> {
    let pointer = section.get(key)?.as_str()?;
    value.pointer(pointer)
}

/// The Preview's approval, or a panic naming where it was looked for.
pub fn approval(section: &Value, preview: &Value) -> String {
    at(section, "sha", preview).and_then(Value::as_str)
.unwrap_or_else(|| panic!("H5: the Preview has no approval at {:?}: {preview}", section.get("sha")))
.to_string()
}

/// An approval of the same form that differs from the Preview's (the result-mismatch fault).
pub fn wrong_approval(right: &str) -> String {
    let mut chars: Vec<char> = right.chars().collect();
    match chars.last_mut() {
        Some(last) => *last = if *last == '0' { '1' } else { '0' },
        None => chars.push('0'),
    }
    let wrong: String = chars.into_iter().collect();
    assert_ne!(wrong, right);
    wrong
}

/// The command the stale-revision case replays (through reviewed_seed) to move a project's head after Preview.
pub fn stale_change() -> Value {
    json!({"command":"upsert_activity","previous_id":null,"id":STALE_ACTIVITY,"name":"H5 stale revision","wbs":"ROOT","duration_hours":8})
}

/// Move a stored state on by one real change, as another writer would between Preview and Commit.
pub fn moved_state(state: sam_domain::workspace::ProjectState, revision: i64) -> sam_domain::workspace::ProjectState {
    let mut session = sam_commands::Session::from_persisted_state(state, revision)
.unwrap_or_else(|e| panic!("H5 stale revision: reopen: {e}"));
    super::reviewed_seed::try_run(&mut session, stale_change()).unwrap_or_else(|e| panic!("H5 stale revision: move: {e}"));
    session.state().clone()
}

/// Compare a previewed or committed state with the state read back, naming the first differing path.
pub fn assert_same_state(family: &str, what: &str, expected: &Value, reopened: &Value) {
    if expected != reopened {
        panic!("{family}: {what} differs from the reopened state at {}", first_difference(expected, reopened, String::new()));
    }
}

fn first_difference(a: &Value, b: &Value, path: String) -> String {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for key in x.keys().chain(y.keys()) {
                match (x.get(key), y.get(key)) {
                    (Some(l), Some(r)) if l == r => {}
                    (Some(l), Some(r)) => return first_difference(l, r, format!("{path}/{key}")),
                    _ => return format!("{path}/{key} (present on one side only)"),
                }
            }
            path
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            for (n, (l, r)) in x.iter().zip(y).enumerate() {
                if l != r { return first_difference(l, r, format!("{path}/{n}")); }
            }
            path
        }
        (l, r) => format!("{path}: {} against {}", short(l), short(r)),
    }
}

fn short(value: &Value) -> String {
    let text = value.to_string();
    if text.chars().count() > 160 { format!("{}...", text.chars().take(160).collect::<String>()) } else { text }
}
