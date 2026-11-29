//! Layout availability beyond one project (INTERFACE-013, bundle IF-H-LAYOUT-SCOPES-1). SAM's own
//! specification, held in the shared server's layout-scope store: a layout available to ALL users, or one
//! handed to ANOTHER user. The standard sharing was never observed in the installed application (the database help
//! only), so no parity is claimed. A user's own layouts stay in the project (standalone) or in the
//! per-project shared-layout store; this module only adds the two scopes a SAM administrator controls.
//!
//! The planner is pure: it decides every write from the stored records, whether the actor is an
//! administrator and the request, and writes nothing. The server applies the writes in one transaction
//! after Preview, so a refusal leaves the store unchanged.
use crate::layouts::ActivityLayout;
use crate::plf::{LayoutView, MAX_LAYOUTS, PlfFile, check_name};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// Available to every enabled account on every project.
    Global,
    /// Handed to one named account.
    Account,
}

impl Scope {
    pub fn id(self) -> &'static str {
        match self {
            Scope::Global => "global",
            Scope::Account => "account",
        }
    }
    pub fn parse(text: &str) -> Option<Scope> {
        match text {
            "global" => Some(Scope::Global),
            "account" => Some(Scope::Account),
            _ => None,
        }
    }
    /// The Open Layout dialog's own words.
    pub fn words(self) -> &'static str {
        match self {
            Scope::Global => "layouts available to all users",
            Scope::Account => "layouts handed to one user",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub scope: Scope,
    /// The receiving account for Scope::Account; empty for Scope::Global.
    pub account: String,
    pub view: LayoutView,
    pub name: String,
    /// 1 when created, +1 at each replacement.
    pub revision: i64,
    pub updated_by: String,
    pub layout: ActivityLayout,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub scope: Scope,
    /// The receiving account for Scope::Account; must be empty for Scope::Global.
    #[serde(default)]
    pub account: String,
    pub change: Change,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "command", rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    /// Create (`expected_revision` 0, the name must be free) or replace (the revision it was read at).
    Save { view: LayoutView, name: String, expected_revision: i64, layout: ActivityLayout },
    Delete { view: LayoutView, name: String, expected_revision: i64 },
    /// Create every layout of a PLF file in this scope; a name already present refuses the whole file.
    Import { file: PlfFile },
}

/// A refusal in plain words. Nothing was written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    NotAllowed(String),
    /// The layout changed (or does not exist). `current` is its revision now, 0 when absent.
    Stale { current: i64, message: String },
    Invalid(String),
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refusal::NotAllowed(m) | Refusal::Invalid(m) | Refusal::Stale { message: m, .. } => f.write_str(m),
        }
    }
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(tag = "write", rename_all = "snake_case")]
pub enum Write {
    Put { record: Record },
    Delete { scope: Scope, account: String, view: LayoutView, name: String, revision: i64 },
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub writes: Vec<Write>,
    /// The layouts the plan read (the ones it replaces or removes), as they were.
    pub read: Vec<Record>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Receipt {
    pub scope: Scope,
    pub account: String,
    pub names: Vec<String>,
    pub writes: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Preview {
    pub lines: Vec<String>,
    pub preview_sha256: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Listing {
    pub account: String,
    /// True when the account may change these scopes.
    pub administrator: bool,
    pub records: Vec<Record>,
}

/// The records an account sees: every global layout and the layouts handed to it.
pub fn visible_to<'a>(book: &'a [Record], account: &str) -> Vec<&'a Record> {
    book.iter().filter(|r| r.scope == Scope::Global || r.account == account).collect()
}

fn find<'a>(book: &'a [Record], scope: Scope, account: &str, view: LayoutView, name: &str) -> Option<&'a Record> {
    book.iter().find(|r| r.scope == scope && r.account == account && r.view == view && r.name == name)
}

fn count(book: &[Record], scope: Scope, account: &str) -> usize {
    book.iter().filter(|r| r.scope == scope && r.account == account).count()
}

fn stale(current: i64, name: &str) -> Refusal {
    let message = if current == 0 {
        format!("The layout \"{name}\" does not exist now. Nothing was written.")
    } else {
        format!("The layout \"{name}\" is now at revision {current}; it changed after you read it. Nothing was written.")
    };
    Refusal::Stale { current, message }
}

/// Decide every write. `book` holds at least the target scope's records (the global layouts and the target
/// account's); `administrator` is whether the actor is a SAM administrator right now.
pub fn plan(book: &[Record], actor: &str, administrator: bool, request: &Request) -> Result<Plan, Refusal> {
    if !administrator {
        return Err(Refusal::NotAllowed(format!(
            "Only a SAM administrator changes {}. Nothing was written.", request.scope.words()
)));
    }
    match (request.scope, request.account.is_empty()) {
        (Scope::Global, false) => return Err(Refusal::Invalid("A layout available to all users names no account.".into())),
        (Scope::Account, true) => return Err(Refusal::Invalid("A layout handed to one user names that user's account.".into())),
        (Scope::Account, false) if request.account.len() > 256 => {
            return Err(Refusal::Invalid("An account name is at most 256 bytes.".into()));
        }
        _ => {}
    }
    let (scope, account) = (request.scope, request.account.as_str());
    let put = |view, name: &str, revision, layout: &ActivityLayout| Write::Put {
        record: Record { scope, account: account.into(), view, name: name.into(), revision, updated_by: actor.into(), layout: layout.clone() },
    };
    match &request.change {
        Change::Save { view, name, expected_revision, layout } => {
            check_name(name).map_err(Refusal::Invalid)?;
            layout.validate().map_err(Refusal::Invalid)?;
            let existing = find(book, scope, account, *view, name);
            let current = existing.map_or(0, |r| r.revision);
            if *expected_revision != current {
                return Err(stale(current, name));
            }
            if existing.is_none() && count(book, scope, account) >= MAX_LAYOUTS {
                return Err(Refusal::Invalid(format!("There are already {MAX_LAYOUTS} {}. Delete one first.", scope.words())));
            }
            Ok(Plan {
                writes: vec![put(*view, name, current + 1, layout)],
                read: existing.cloned().into_iter().collect(),
            })
        }
        Change::Delete { view, name, expected_revision } => {
            let existing = find(book, scope, account, *view, name);
            let current = existing.map_or(0, |r| r.revision);
            if existing.is_none() || *expected_revision != current {
                return Err(stale(current, name));
            }
            Ok(Plan {
                writes: vec![Write::Delete { scope, account: account.into(), view: *view, name: name.clone(), revision: current }],
                read: existing.cloned().into_iter().collect(),
            })
        }
        Change::Import { file } => {
            file.validate().map_err(Refusal::Invalid)?;
            let taken: Vec<&str> = file.layouts.iter()
.filter(|e| find(book, scope, account, e.view, &e.name).is_some())
.map(|e| e.name.as_str())
.collect();
            if !taken.is_empty() {
                return Err(Refusal::Invalid(format!(
                    "These layouts already exist, so the file was not imported: {}. Nothing was written.", taken.join(", ")
)));
            }
            if count(book, scope, account) + file.layouts.len() > MAX_LAYOUTS {
                return Err(Refusal::Invalid(format!("The file would take {} past {MAX_LAYOUTS} layouts. Nothing was written.", scope.words())));
            }
            Ok(Plan {
                writes: file.layouts.iter().map(|e| put(e.view, &e.name, 1, &e.layout)).collect(),
                read: Vec::new(),
            })
        }
    }
}

/// The review the administrator reads and approves: what will be created, replaced or removed, in words, bound
/// by SHA-256 to the request and to the exact records it read.
pub fn preview(request: &Request, plan: &Plan) -> Result<Preview, String> {
    let target = match request.scope {
        Scope::Global => "all users".to_string(),
        Scope::Account => format!("account {}", request.account),
    };
    let lines = plan.writes.iter().map(|w| match w {
        Write::Put { record } if record.revision == 1 => format!("Create \"{}\" for {target}.", record.name),
        Write::Put { record } => format!("Replace \"{}\" for {target} (revision {} becomes {}).", record.name, record.revision - 1, record.revision),
        Write::Delete { name, revision, .. } => format!("Delete \"{name}\" for {target} (revision {revision}); this cannot be undone."),
    }).collect();
    let mut input = serde_json::to_value(("sam-layout-scopes-preview-v1", request, &plan.read, &plan.writes)).map_err(|e| e.to_string())?;
    input.sort_all_objects();
    Ok(Preview { lines, preview_sha256: crate::sha256(&serde_json::to_vec(&input).map_err(|e| e.to_string())?) })
}

pub fn receipt(request: &Request, plan: &Plan) -> Receipt {
    let names: BTreeSet<String> = plan.writes.iter().map(|w| match w {
        Write::Put { record } => record.name.clone(),
        Write::Delete { name, .. } => name.clone(),
    }).collect();
    Receipt { scope: request.scope, account: request.account.clone(), names: names.into_iter().collect(), writes: plan.writes.len() }
}

/// Apply a plan to an in-memory book (the standalone stand-in and the tests use this; the server applies
/// the same writes in one transaction).
pub fn apply(book: &mut Vec<Record>, plan: &Plan) {
    for write in &plan.writes {
        match write {
            Write::Put { record } => {
                book.retain(|r| !(r.scope == record.scope && r.account == record.account && r.view == record.view && r.name == record.name));
                book.push(record.clone());
            }
            Write::Delete { scope, account, view, name, .. } => {
                book.retain(|r| !(r.scope == *scope && r.account == *account && r.view == *view && r.name == *name));
            }
        }
    }
}

/// The records a PLF export carries for an account: what it sees, as a file.
pub fn export(book: &[Record], account: &str) -> Result<PlfFile, String> {
    // A global layout and one handed to this account may share a name; the handed one wins, as it is the
    // user's own copy.
    let mut seen = BTreeSet::new();
    let mut kept = Vec::new();
    let mut visible = visible_to(book, account);
    visible.sort_by_key(|r| r.scope != Scope::Account);
    for r in visible {
        if seen.insert((r.view, r.name.clone())) {
            kept.push(crate::plf::PlfLayout { view: r.view, name: r.name.clone(), layout: r.layout.clone() });
        }
    }
    PlfFile::new(kept)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(filter: &str) -> ActivityLayout {
        serde_json::from_value(serde_json::json!({
            "version": 2, "columns": ["id", "name"], "grouping": "none", "filter": filter
        }))
.expect("a plain layout")
    }
    fn save(scope: Scope, account: &str, name: &str, expected: i64, filter: &str) -> Request {
        Request {
            scope,
            account: account.into(),
            change: Change::Save { view: LayoutView::Activities, name: name.into(), expected_revision: expected, layout: layout(filter) },
        }
    }
    fn run(book: &mut Vec<Record>, admin: bool, request: &Request) -> Result<Plan, Refusal> {
        let plan = plan(book, "root", admin, request)?;
        apply(book, &plan);
        Ok(plan)
    }

    #[test]
    fn only_an_administrator_writes_and_a_refusal_changes_nothing() {
        let mut book = Vec::new();
        let before = book.clone();
        let error = run(&mut book, false, &save(Scope::Global, "", "A", 0, "")).unwrap_err();
        assert!(matches!(error, Refusal::NotAllowed(_)));
        assert_eq!(book, before);
    }

    #[test]
    fn the_account_rule_matches_the_scope() {
        let mut book = Vec::new();
        assert!(matches!(run(&mut book, true, &save(Scope::Global, "bob", "A", 0, "")), Err(Refusal::Invalid(_))));
        assert!(matches!(run(&mut book, true, &save(Scope::Account, "", "A", 0, "")), Err(Refusal::Invalid(_))));
        assert!(book.is_empty());
    }

    #[test]
    fn create_replace_and_stale_revisions() {
        let mut book = Vec::new();
        run(&mut book, true, &save(Scope::Global, "", "A", 0, "x")).unwrap();
        assert_eq!(book[0].revision, 1);
        // A create over an existing name, and a replace with a stale revision, are both stale.
        assert!(matches!(run(&mut book, true, &save(Scope::Global, "", "A", 0, "y")), Err(Refusal::Stale { current: 1, .. })));
        run(&mut book, true, &save(Scope::Global, "", "A", 1, "y")).unwrap();
        assert_eq!((book.len(), book[0].revision, book[0].layout.filter.as_str()), (1, 2, "y"));
        assert!(matches!(run(&mut book, true, &save(Scope::Global, "", "A", 1, "z")), Err(Refusal::Stale { current: 2, .. })));
        // The same name for another user is a different layout.
        run(&mut book, true, &save(Scope::Account, "bob", "A", 0, "b")).unwrap();
        assert_eq!(book.len(), 2);
    }

    #[test]
    fn delete_needs_the_exact_revision() {
        let mut book = Vec::new();
        run(&mut book, true, &save(Scope::Global, "", "A", 0, "")).unwrap();
        let delete = |revision| Request {
            scope: Scope::Global,
            account: String::new(),
            change: Change::Delete { view: LayoutView::Activities, name: "A".into(), expected_revision: revision },
        };
        assert!(matches!(run(&mut book, true, &delete(5)), Err(Refusal::Stale { current: 1, .. })));
        run(&mut book, true, &delete(1)).unwrap();
        assert!(book.is_empty());
        assert!(matches!(run(&mut book, true, &delete(1)), Err(Refusal::Stale { current: 0, .. })));
    }

    #[test]
    fn visibility_is_global_plus_your_own_handed_layouts() {
        let mut book = Vec::new();
        run(&mut book, true, &save(Scope::Global, "", "G", 0, "")).unwrap();
        run(&mut book, true, &save(Scope::Account, "bob", "B", 0, "")).unwrap();
        run(&mut book, true, &save(Scope::Account, "carol", "C", 0, "")).unwrap();
        let names = |who: &str| visible_to(&book, who).iter().map(|r| r.name.clone()).collect::<Vec<_>>();
        assert_eq!(names("bob"), ["G", "B"]);
        assert_eq!(names("carol"), ["G", "C"]);
        assert_eq!(names("dave"), ["G"]);
    }

    #[test]
    fn import_creates_all_or_refuses_all() {
        let mut book = Vec::new();
        run(&mut book, true, &save(Scope::Global, "", "A", 0, "")).unwrap();
        let entry = |name: &str| crate::plf::PlfLayout { view: LayoutView::Activities, name: name.into(), layout: layout("") };
        let import = |names: &[&str]| Request {
            scope: Scope::Global,
            account: String::new(),
            change: Change::Import { file: PlfFile::new(names.iter().map(|n| entry(n)).collect()).unwrap() },
        };
        let before = book.clone();
        let error = run(&mut book, true, &import(&["B", "A"])).unwrap_err();
        assert!(error.to_string().contains("A"), "{error}");
        assert_eq!(book, before, "a refused import writes nothing");
        run(&mut book, true, &import(&["B", "C"])).unwrap();
        assert_eq!(book.len(), 3);
        assert!(book.iter().all(|r| r.revision == 1 || r.name == "A"));
    }

    #[test]
    fn a_scope_holds_at_most_one_hundred() {
        let mut book = Vec::new();
        for i in 0..MAX_LAYOUTS {
            run(&mut book, true, &save(Scope::Global, "", &format!("n{i}"), 0, "")).unwrap();
        }
        assert!(matches!(run(&mut book, true, &save(Scope::Global, "", "extra", 0, "")), Err(Refusal::Invalid(_))));
        // Replacing one of the hundred is allowed, and another scope has its own hundred.
        run(&mut book, true, &save(Scope::Global, "", "n0", 1, "z")).unwrap();
        run(&mut book, true, &save(Scope::Account, "bob", "extra", 0, "")).unwrap();
    }

    #[test]
    fn preview_repeats_identically_and_binds_the_records_read() {
        let mut book = Vec::new();
        run(&mut book, true, &save(Scope::Global, "", "A", 0, "x")).unwrap();
        let request = save(Scope::Global, "", "A", 1, "y");
        let first = preview(&request, &plan(&book, "root", true, &request).unwrap()).unwrap();
        let second = preview(&request, &plan(&book, "root", true, &request).unwrap()).unwrap();
        assert_eq!(first, second);
        assert!(first.lines[0].contains("revision 1 becomes 2"), "{:?}", first.lines);
        // The same request over a changed record no longer matches the approved Preview.
        let mut changed = book.clone();
        changed[0].layout = layout("other");
        let third = preview(&request, &plan(&changed, "root", true, &request).unwrap()).unwrap();
        assert_ne!(first.preview_sha256, third.preview_sha256);
    }

    #[test]
    fn export_prefers_the_layout_handed_to_the_account() {
        let mut book = Vec::new();
        run(&mut book, true, &save(Scope::Global, "", "A", 0, "global")).unwrap();
        run(&mut book, true, &save(Scope::Account, "bob", "A", 0, "mine")).unwrap();
        let file = export(&book, "bob").unwrap();
        assert_eq!(file.layouts.len(), 1);
        assert_eq!(file.layouts[0].layout.filter, "mine");
    }
}
