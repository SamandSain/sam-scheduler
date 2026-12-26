// integration1: the shared kit of the feature-map workflow suite. Every row of
// RUN once at the end.
//
// Include next to temp_dir, in this order:
//   #[allow(dead_code)]
//   mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
//   #[allow(dead_code)]
//   mod integration { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/integration.rs")); }
//
// Import's reviewed route, or a project made in SAM), perform the feature through SAM's own route (the desktop's
// reviewed Apply: the Preview Review Changes shows, Confirm, then File > Commit Changes), check what the screen would
// show, save, reopen in a fresh connection and check again, export XER and XML and import each into a new
// workspace and check again; for Schedule, Level and save features also the four write-safety cases (`safety`):
// Preview writes nothing and Commit saves exactly it; a Preview made before another edit refuses; a moved head
// refuses; a lost write right refuses; every refusal leaves the workspace file byte for byte.
use sam_commands::{Command, ReviewPreview, ReviewRoute, Session, xer_export::Mode};
use sam_domain::workspace::ProjectDocument;
use sam_exchange::{TextEncoding, XerDocument, project_import::ImportContext};
use sam_storage::{Workspace, locks::LockKind};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// The designed capture database (capplan,: invented names, no client data; SHA-256 85c6d4ba...): one project
/// relationship types with lags, progress, labor/nonlabor/material resources, roles, activity/project/resource codes,
/// UDFs, steps, a notebook, expenses, cost accounts, funding, OBS, risks and issues.
pub const RICH_XER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/integration/capdb-rich-full.xer");
pub const RICH: &str = "CAPDB-RICH-01";
pub const RICH_DATA_DATE: &str = "2027-04-12 08:00";
pub const RICH_COMPLETE: &str = "A1010";
pub const RICH_IN_PROGRESS: &str = "A1020";
pub const RICH_NOT_STARTED: &str = "A1060";
pub const RICH_FINISH: &str = "A1090";
pub const RICH_LOE: &str = "A1100";
pub const RICH_WBS_SUMMARY: &str = "A1110";
pub const RICH_RESOURCE_DEPENDENT: &str = "A1120";
pub const EXPORT_DATE: &str = "2027-04-12";
pub const CURRENCY: &str = "USD";
/// The other actor of the lost-permission case: takes the project's exclusive lock after the Preview.
pub const OTHER_HOLDER: &str = "integration-other-holder";
/// A project made in SAM (File > New): four activities on the default calendar, A -> B -> C and A -> D -> C (FS).
pub const NATIVE: &str = "ES-NATIVE";
pub const NATIVE_START: &str = "2027-01-04 08:00";

/// File > Import's options: The standard defaults (no automatic schedule, level or cost recalculation on import).
pub fn context() -> ImportContext {
    ImportContext {
        automatic_scheduling: false,
        level_during_scheduling: false,
        recalculate_assignment_costs: false,
        admin_use_assigned_calendar_conversions: true,
    }
}

/// Every byte SQLite keeps for the workspace: the file and a non-empty write-ahead log beside it,
/// with the log folded into the file as SQLite folds it.
///
/// The connection that closes last folds the log into the file (a WAL checkpoint), so the same saved data sits in
/// the log or in the file depending on which connection closed last. groupcommit: the movers of
/// integration_schedule_006 and integration_structure_015 kept a read-only connection open while they saved, so their
/// frames stayed in the log; the refused Commit's connection, closing last, folded them in, and the byte check
/// called that a write ("the stale Commit wrote") although the Commit refused before writing anything. A non-empty
/// log is therefore folded into a private copy (never into the workspace itself) and the copy's file is hashed. A
/// refusal that writes anything still changes the fingerprint: its frames change the folded file.
pub fn fingerprint(db: &Path) -> String {
    let wal = PathBuf::from(format!("{}-wal", db.display()));
    let log = match std::fs::read(&wal) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => panic!("read {}: {e}", wal.display()),
    };
    let file = if log.is_empty() { None } else { settled(db, &log) };
    let mut all = Vec::new();
    match file {
        Some(bytes) => {
            all.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
            all.extend_from_slice(&bytes);
        }
        None => {
            let bytes = std::fs::read(db).unwrap_or_else(|e| panic!("read {}: {e}", db.display()));
            all.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
            all.extend_from_slice(&bytes);
            if !log.is_empty() {
                all.extend_from_slice(b"-wal");
                all.extend_from_slice(&(log.len() as u64).to_le_bytes());
                all.extend_from_slice(&log);
            }
        }
    }
    sam_domain::sha256(&all)
}

/// The workspace file with `log` folded in, made on a private copy: the file and its log copied, the copy opened alone
/// (SQLite reads the log afresh, as after a restart) and checkpointed in full. None when any step fails (the caller
/// then hashes the file and the log as they are).
fn settled(db: &Path, log: &[u8]) -> Option<Vec<u8>> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let copy = PathBuf::from(format!("{}.fingerprint-{}-{}", db.display(), std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let side = |suffix: &str| PathBuf::from(format!("{}{suffix}", copy.display()));
    fn fold(db: &Path, log: &[u8], copy: &Path, wal: &Path) -> Option<Vec<u8>> {
        std::fs::copy(db, copy).ok()?;
        std::fs::write(wal, log).ok()?;
        let connection = rusqlite::Connection::open_with_flags(copy, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE).ok()?;
        let busy: i64 = connection.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| row.get(0)).ok()?;
        drop(connection);
        if busy != 0 {
            return None;
        }
        std::fs::read(copy).ok()
    }
    let folded = fold(db, log, &copy, &side("-wal"));
    for path in [copy.clone(), side("-wal"), side("-shm")] {
        let _ = std::fs::remove_file(path);
    }
    folded
}

/// The digest the workspace stores for a project state.
pub fn digest(session: &Session) -> String {
    sam_storage::state_digest(session.state()).unwrap_or_else(|e| panic!("digest: {e}"))
}

/// One desktop Apply: a change the ordinary route accepts runs at once; a reviewed one stages its Preview (Review
/// Changes) and is Confirmed exactly as previewed.
pub fn stage(session: &mut Session, command: Command) -> Result<(), String> {
    let shown: String = format!("{command:?}").chars().take(160).collect();
    let result = match session.route_for_review(command.clone()) {
        Ok(ReviewRoute::Review(preview)) => session.apply_review_preview(preview),
        Ok(ReviewRoute::Direct) => session.execute(command),
        Err(e) => Err(e),
    };
    result.map_err(|e| format!("{e} [command {shown}]"))
}

/// The calculated values of one activity (what the Activities table shows after Schedule).
pub fn calc<'a>(session: &'a Session, activity: &str) -> &'a BTreeMap<String, String> {
    let calculation = session.state().displayed_calculation()
.unwrap_or_else(|| panic!("{}: no calculated dates are shown", session.document().input.project.id));
    &calculation.activities.iter().find(|row| row.key.activity == activity)
.unwrap_or_else(|| panic!("no calculated row for {activity}")).values
}

/// One calculated value of one activity, as text ("" when the field is not shown).
pub fn value(session: &Session, activity: &str, field: &str) -> String {
    calc(session, activity).get(field).cloned().unwrap_or_default()
}

/// One activity's inputs.
pub fn activity<'a>(session: &'a Session, id: &str) -> &'a sam_domain::schedule::Activity {
    session.document().input.activities.iter().find(|a| a.id == id)
.unwrap_or_else(|| panic!("no activity {id} in {}", session.document().input.project.id))
}

/// The first activity's WBS (a place for a new activity in any project).
pub fn first_wbs(session: &Session) -> String {
    session.document().input.activities.first().map(|a| a.wbs.clone()).unwrap_or_else(|| "ROOT".into())
}

/// A small edit another writer makes (the stale-revision and edited-after-Preview cases): the first of these the
/// project's own rules accept.
pub fn other_edit(session: &mut Session) -> Result<(), String> {
    let wbs = first_wbs(session);
    let id = format!("ES-OTHER-{}", session.revision());
    let candidates = vec![
        Command::UpsertActivity { previous_id: None, id: id.clone(), name: "Another writer's activity".into(), wbs: wbs.clone(), duration_hours: 8 },
        Command::UpsertActivityPrecise {
            previous_id: None, id: id.clone(), name: "Another writer's activity".into(), wbs,
            duration_hours: sam_domain::schedule::Hours::from_whole(8), activity_type: None,
        },
    ];
    let mut why = Vec::new();
    for command in candidates {
        match stage(session, command) {
            Ok(()) => return Ok(()),
            Err(e) => why.push(e),
        }
    }
    Err(format!("no edit of another writer was accepted: {why:?}"))
}

/// A written XER file and its parsed tables.
pub struct Exported {
    pub path: PathBuf,
    pub bytes: Vec<u8>,
    pub doc: XerDocument,
    pub warnings: Vec<String>,
}

impl Exported {
    pub fn has_table(&self, table: &str) -> bool {
        self.doc.table(table).is_ok()
    }
    /// Every row of a table as field -> text.
    pub fn rows(&self, table: &str) -> Vec<BTreeMap<String, String>> {
        let Ok(t) = self.doc.table(table) else { return Vec::new() };
        t.rows.iter().map(|row| t.fields.iter().cloned().zip(row.iter().cloned()).collect()).collect()
    }
    /// The row of `table` whose `key` field holds `value`.
    pub fn row(&self, table: &str, key: &str, value: &str) -> BTreeMap<String, String> {
        self.rows(table).into_iter().find(|r| r.get(key).map(String::as_str) == Some(value))
.unwrap_or_else(|| panic!("{}: no {table} row with {key} = {value}", self.path.display()))
    }
    /// One cell: the `field` of the row of `table` whose `key` field holds `value`.
    pub fn cell(&self, table: &str, key: &str, value: &str, field: &str) -> String {
        self.row(table, key, value).get(field).cloned()
.unwrap_or_else(|| panic!("{}: {table} has no field {field}", self.path.display()))
    }
    /// The one row of a one-row table (PROJECT, SCHEDOPTIONS of a one-project file).
    pub fn only(&self, table: &str) -> BTreeMap<String, String> {
        let rows = self.rows(table);
        assert_eq!(rows.len(), 1, "{}: {table} holds {} rows", self.path.display(), rows.len());
        rows.into_iter().next().unwrap()
    }
    /// The TASK row of an Activity ID.
    pub fn task(&self, activity: &str) -> BTreeMap<String, String> {
        self.row("TASK", "task_code", activity)
    }
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.bytes).into_owned()
    }
}

/// The release override is one setting for the whole process, and the checks of one file run side by side: `run_as` changes it only
/// between exports, never between another check's Preview and its Save (which then refused as "The export preview changed").
pub static RELEASE: std::sync::RwLock<()> = std::sync::RwLock::new(());
#[allow(dead_code)]
pub fn run_as(release: sam_domain::compat_version::Release) {
    let _alone = RELEASE.write().unwrap_or_else(std::sync::PoisonError::into_inner);
    sam_domain::compat_version::set_release_override(Some(release));
}

/// One workspace file in its own folder, and the project a workflow works on.
pub struct Bench {
    pub dir: super::test_temp::TempDir,
    pub db: PathBuf,
    pub id: String,
}

impl Bench {
    /// A new, empty workspace (SAM's first start).
    pub fn empty() -> Self {
        let dir = super::test_temp::TempDir::new();
        let db = dir.path().join("integration.db");
        Workspace::create(&db).unwrap_or_else(|e| panic!("create the workspace: {e}"));
        Bench { dir, db, id: String::new() }
    }

    pub fn rich() -> Self {
        let mut bench = Self::empty();
        let ids = bench.import_xer(Path::new(RICH_XER));
        assert!(ids.iter().any(|id| id == RICH), "File > Import did not create {RICH}: {ids:?}");
        bench.id = RICH.into();
        bench
    }

    /// An empty project made in SAM (File > New), saved as its first revision.
    pub fn native(id: &str) -> Self {
        let mut bench = Self::empty();
        bench.id = id.into();
        let document = sam_commands::new_document(id, "Endsuite native project", NATIVE_START)
.unwrap_or_else(|e| panic!("File > New {id}: {e}"));
        bench.create(document);
        bench
    }

    /// A project made in SAM with four activities and four Finish to Start links (A 40h, B 16h, C 24h, D 8h;
    /// A -> B -> C, A -> D -> C), saved as its second revision.
    pub fn native_network(id: &str) -> Self {
        let bench = Self::native(id);
        let mut commands = Vec::new();
        for (activity, hours) in [("A", 40), ("B", 16), ("C", 24), ("D", 8)] {
            commands.push(Command::UpsertActivity {
                previous_id: None, id: activity.into(), name: format!("Activity {activity}"), wbs: "ROOT".into(), duration_hours: hours,
            });
        }
        for (p, s) in [("A", "B"), ("B", "C"), ("A", "D"), ("D", "C")] {
            commands.push(Command::AddRelationship { predecessor: p.into(), successor: s.into(), relationship_type: "FS".into(), lag_hours: 0 });
        }
        bench.apply_all(commands);
        bench
    }

    /// Save a new project as its first revision (File > New's reviewed first save).
    pub fn create(&self, document: ProjectDocument) -> Session {
        let mut session = Session::new(document).unwrap_or_else(|e| panic!("open the new project: {e}"));
        let revision = session.save(&mut self.write()).unwrap_or_else(|e| panic!("save the new project: {e}"));
        assert_eq!(revision, 1, "a new project is saved as revision 1");
        session
    }

    /// A path in this bench's folder that does not exist yet.
    pub fn fresh_path(&self, stem: &str, extension: &str) -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let path = self.dir.path().join(format!("{stem}-{}.{extension}", NEXT.fetch_add(1, Ordering::Relaxed)));
            if !path.exists() {
                return path;
            }
        }
    }

    pub fn read(&self) -> Workspace {
        Workspace::open_read_only(&self.db).unwrap_or_else(|e| panic!("open the workspace read-only: {e}"))
    }
    pub fn write(&self) -> Workspace {
        Workspace::open(&self.db).unwrap_or_else(|e| panic!("open the workspace: {e}"))
    }
    /// File > Open: the project as stored.
    pub fn open(&self) -> Session {
        Session::open(&self.read(), &self.id).unwrap_or_else(|e| panic!("open {}: {e}", self.id))
    }
    /// Another project of this workspace.
    pub fn open_other(&self, id: &str) -> Session {
        Session::open(&self.read(), id).unwrap_or_else(|e| panic!("open {id}: {e}"))
    }
    /// The stored head revision.
    pub fn head(&self) -> i64 {
        self.read().load(&self.id).unwrap_or_else(|e| panic!("load {}: {e}", self.id)).revision
    }
    /// A copy of the workspace to try something on. A backup comes without SAM's journal mode, which the first opening for writing
    /// gives a file: done here, so that `fingerprint` shows only what was tried.
    fn copy_of_it(&self, what: &str, name: &str) -> PathBuf {
        let db = self.fresh_path(name, "db");
        self.read().backup(&db).unwrap_or_else(|e| panic!("{what}: back up the workspace: {e}"));
        drop(Workspace::open(&db).unwrap_or_else(|e| panic!("{what}: open the copy: {e}")));
        db
    }

    pub fn fingerprint(&self) -> String {
        fingerprint(&self.db)
    }

    /// Edit the open project, then File > Commit Changes: exactly one new revision.
    pub fn commit(&self, edit: impl FnOnce(&mut Session) -> Result<(), String>) -> Session {
        let before = self.head();
        let mut session = self.open();
        edit(&mut session).unwrap_or_else(|e| panic!("{}: the change was refused: {e}", self.id));
        assert!(session.dirty(), "{}: the change left nothing to commit", self.id);
        let revision = session.save(&mut self.write()).unwrap_or_else(|e| panic!("{}: Commit Changes refused: {e}", self.id));
        assert_eq!(revision, before + 1, "{}: Commit Changes saves exactly one new revision", self.id);
        session
    }
    /// One reviewed Apply (Review Changes, Confirm) and Commit Changes.
    pub fn apply(&self, command: Command) -> Session {
        self.commit(|s| stage(s, command))
    }
    /// Several Applies in one working copy, then one Commit Changes.
    pub fn apply_all(&self, commands: Vec<Command>) -> Session {
        self.commit(|s| commands.into_iter().try_for_each(|c| stage(s, c)))
    }
    /// A change SAM refuses: the refusal is said in words and nothing is written.
    pub fn refused(&self, command: Command) -> String {
        let before = self.fingerprint();
        let mut session = self.open();
        let error = stage(&mut session, command).err().unwrap_or_else(|| panic!("{}: the change was accepted", self.id));
        assert!(!error.trim().is_empty(), "a refusal says why");
        assert_eq!(self.fingerprint(), before, "a refused change wrote to the workspace");
        error
    }
    /// Tools > Schedule (F9) through its reviewed Preview, Confirm, then Commit Changes.
    pub fn schedule(&self, data_date: Option<&str>) -> Session {
        // A Schedule that reproduces the saved results leaves the session clean and Commit saves no revision by design
        // (desktop_review.rs "Nothing differs"): a repeat Schedule returns the project as stored.
        let mut session = self.open();
        let preview = session.preview_schedule(Some(&self.read()), data_date)
.unwrap_or_else(|e| panic!("{}: the change was refused: {e}", self.id));
        session.apply_review_preview(preview).unwrap_or_else(|e| panic!("{}: the change was refused: {e}", self.id));
        if !session.dirty() {
            return session;
        }
        let before = self.head();
        let revision = session.save(&mut self.write()).unwrap_or_else(|e| panic!("{}: Commit Changes refused: {e}", self.id));
        assert_eq!(revision, before + 1, "{}: Commit Changes saves exactly one new revision", self.id);
        session
    }
    /// Schedule Options saved with Close > Yes (no calculation): the reviewed options save.
    pub fn save_options(&self, edit: impl FnOnce(&mut sam_domain::schedule::ScheduleSettings)) -> Session {
        let mut settings = self.open().document().settings.clone();
        let held = settings.clone();
        edit(&mut settings);
        // Saving options the project already holds makes no difference, so the product refuses it and saves no
        // revision: the project is as it was (the caller's check that the option holds still runs).
        if settings == held {
            return self.open();
        }
        self.apply(Command::SaveScheduleOptions { settings })
    }
    /// Schedule with changed options (the Schedule dialog with Options... changed): one reviewed Preview binds both.
    pub fn schedule_with(&self, edit: impl FnOnce(&mut sam_domain::schedule::ScheduleSettings)) -> Session {
        self.commit(|s| {
            let mut settings = s.document().settings.clone();
            edit(&mut settings);
            s.stage_schedule_options(settings)?;
            let preview = s.preview_schedule(Some(&self.read()), None)?;
            s.apply_review_preview(preview)
        })
    }

    /// File > Close All, then Open: a fresh connection reads exactly what was committed.
    pub fn reopen(&self, saved: &Session) -> Session {
        let back = self.open();
        assert_eq!(back.revision(), saved.revision(), "{}: the reopened project is another revision", self.id);
        assert_eq!(digest(&back), digest(saved), "{}: the reopened project differs from what was committed", self.id);
        back
    }

    /// File > Import of an XER: the import Preview twice gives one approval and writes nothing; Commit Import saves.
    /// Returns the imported Project IDs.
    pub fn import_xer(&self, file: &Path) -> Vec<String> {
        use sam_commands::xer_import_actions::{commit_reviewed_at_with_policy, review_with_policy};
        let choices = BTreeMap::new();
        let (previews, policy, approval) = {
            let store = self.read();
            let globals = sam_commands::workspace_global_data(&store).unwrap_or_else(|e| panic!("global data: {e}"));
            let previews = sam_commands::preview_workspace_xer_into(file, TextEncoding::Windows1252, context(), &globals)
.unwrap_or_else(|e| panic!("File > Import {}: the Preview refused: {e}", file.display()));
            let policy = store.admin_preferences().unwrap_or_else(|e| panic!("admin preferences: {e}")).settings.xer_responsible_manager;
            let first = review_with_policy(&store, &previews, &choices, policy).unwrap_or_else(|e| panic!("import review: {e}"));
            let second = review_with_policy(&store, &previews, &choices, policy).unwrap_or_else(|e| panic!("import review: {e}"));
            assert_eq!(first.preview_sha256, second.preview_sha256, "the same import Preview gave another approval");
            (previews, policy, first.preview_sha256)
        };
        let before = self.fingerprint();
        let outcome = commit_reviewed_at_with_policy(&self.db, previews, &choices, policy, &approval)
.unwrap_or_else(|e| panic!("Commit Import {}: {e}", file.display()));
        assert_ne!(self.fingerprint(), before, "Commit Import wrote nothing");
        let ids: Vec<String> = outcome.imported.into_iter().map(|p| p.project_id).collect();
        for id in &ids {
            // As the CLI and desktop do: a new project takes the default financial period calendar.
            let _ = sam_commands::finance_dictionary::seed_default_calendar(&self.db, id);
        }
        ids
    }

    /// File > Import of an XML file (or a.zip holding one) into this workspace. Returns the imported Project IDs.
    pub fn import_xml(&self, file: &Path) -> Vec<String> {
        let previews = sam_commands::xml_exchange::import_packet_check(file, context())
.unwrap_or_else(|e| panic!("File > Import XML {}: {e}", file.display()));
        let members: Vec<(i64, ProjectDocument)> = previews.iter().map(|p| (0, p.document.clone())).collect();
        let ids: Vec<String> = members.iter().map(|(_, d)| d.input.project.id.clone()).collect();
        let mut store = self.write();
        let policy = sam_domain::obs::ImportPolicy::default();
        match sam_commands::obs_import::preview_with_policy(&store, &members, policy).unwrap_or_else(|e| panic!("XML import review: {e}")) {
            Some(review) => {
                sam_commands::obs_import::commit_with_policy(&mut store, members, policy, &review.preview_sha256)
.unwrap_or_else(|e| panic!("Commit Import XML: {e}"));
            }
            None => {
                for (_, document) in members {
                    Session::new(document).and_then(|mut s| s.save(&mut store))
.unwrap_or_else(|e| panic!("Commit Import XML: {e}"));
                }
            }
        }
        ids
    }

    /// File > Export > XER: Preview (writes nothing), then Save of exactly that Preview.
    pub fn xer(&self, mode: Mode) -> Exported {
        let _same_release = RELEASE.read().unwrap_or_else(std::sync::PoisonError::into_inner);
        let session = self.open();
        let path = self.fresh_path("export", "xer");
        let obs = self.read().obs().unwrap_or_else(|e| panic!("OBS: {e}"));
        let preview = session.preview_xer_export(&path, EXPORT_DATE, CURRENCY, Some(&obs), mode)
.unwrap_or_else(|e| panic!("{}: the XER export Preview refused: {e}", self.id));
        assert!(!path.exists(), "the export Preview wrote the file");
        let report = session.commit_xer_export(&path, EXPORT_DATE, CURRENCY, Some(&obs), mode, &preview.approval_sha256)
.unwrap_or_else(|e| panic!("{}: the XER export Save refused: {e}", self.id));
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        assert_eq!(sam_domain::sha256(&bytes), report.sha256, "the file is not the exported Preview");
        let doc = XerDocument::parse(bytes.clone(), TextEncoding::Windows1252).unwrap_or_else(|e| panic!("the written XER does not parse: {e}"));
        Exported { path, bytes, doc, warnings: report.warnings }
    }
    /// The XER mode File > Export offers first: calculated when the project holds a current calculation (the prior
    /// results shown after an options-only save are not exportable), inputs otherwise.
    pub fn xer_auto(&self) -> Exported {
        let calculated = self.open().state().calculation.is_some();
        self.xer(if calculated { Mode::Calculated } else { Mode::Inputs })
    }
    /// Export XER, then File > Import it into a new workspace: the project comes back as a project.
    pub fn xer_back(&self) -> (Exported, Bench) {
        let exported = self.xer_auto();
        let mut back = Bench::empty();
        let ids = back.import_xer(&exported.path);
        back.id = ids.iter().find(|id| **id == self.id).or(ids.first()).cloned()
.unwrap_or_else(|| panic!("the exported XER imported no project"));
        (exported, back)
    }
    /// File > Export > XML (APIBusinessObjects).
    pub fn xml(&self) -> PathBuf {
        let path = self.fresh_path("export", "xml");
        self.open().export_xml(&path).unwrap_or_else(|e| panic!("{}: File > Export > XML refused: {e}", self.id));
        assert!(path.exists(), "the XML export wrote no file");
        path
    }
    /// Export XML, then File > Import it into a new workspace.
    pub fn xml_back(&self) -> (PathBuf, Bench) {
        let path = self.xml();
        let mut back = Bench::empty();
        let ids = back.import_xml(&path);
        back.id = ids.iter().find(|id| **id == self.id).or(ids.first()).cloned()
.unwrap_or_else(|| panic!("the exported XML imported no project"));
        (path, back)
    }
    /// The XML text of an export (for field checks).
    pub fn xml_text(&self) -> String {
        String::from_utf8_lossy(&std::fs::read(self.xml()).unwrap()).into_owned()
    }

    /// The four write-safety cases of one reviewed change, each on its own verified backup of this workspace:
    /// - Preview twice: one approval, no write; Confirm and Commit Changes save one new revision equal to what a fresh
    ///   connection reads;
    /// - a Preview made before another edit of the same working copy refuses to apply (nothing written);
    /// - another writer moves the head after the Preview: Commit refuses and leaves the moved file byte for byte;
    /// - another actor takes the project's exclusive lock after the Preview: Commit refuses, the file is unchanged.
    pub fn safety(&self, what: &str, preview: impl Fn(&Session, &Workspace) -> Result<ReviewPreview, String>) {
        for case in ["preview-commit-reopen", "edited-after-preview", "stale-revision", "lost-permission"] {
            let db = self.copy_of_it(what, &format!("safety-{case}"));
            let start = fingerprint(&db);
            let head = Workspace::open_read_only(&db).unwrap().load(&self.id).unwrap().revision;
            let (mut session, first) = {
                let store = Workspace::open_read_only(&db).unwrap();
                let session = Session::open(&store, &self.id).unwrap_or_else(|e| panic!("{what}: open: {e}"));
                let first = preview(&session, &store).unwrap_or_else(|e| panic!("{what} ({case}): the Preview refused: {e}"));
                let second = preview(&session, &store).unwrap_or_else(|e| panic!("{what} ({case}): the second Preview refused: {e}"));
                assert_eq!(first.preview_sha256().unwrap(), second.preview_sha256().unwrap(), "{what}: the same Preview twice gave another approval");
                (session, first)
            };
            assert_eq!(fingerprint(&db), start, "{what}: the Preview wrote to the workspace");
            match case {
                "preview-commit-reopen" => {
                    session.apply_review_preview(first).unwrap_or_else(|e| panic!("{what}: Confirm refused: {e}"));
                    // One Commit is one new revision. A Schedule that reproduces the saved results (the project was
                    // already scheduled with nothing changed since) leaves nothing to commit: the session is clean, Commit
                    // saves no revision and writes nothing, by design (desktop_review.rs "Nothing differs").
                    let changed = session.dirty();
                    let revision = session.save(&mut Workspace::open(&db).unwrap()).unwrap_or_else(|e| panic!("{what}: Commit refused: {e}"));
                    if changed {
                        assert_eq!(revision, head + 1, "{what}: Commit saves exactly one new revision");
                        assert_ne!(fingerprint(&db), start, "{what}: Commit wrote nothing");
                    } else {
                        assert_eq!(revision, head, "{what}: a Preview that changes nothing saves no revision");
                        assert_eq!(fingerprint(&db), start, "{what}: a Preview that changes nothing wrote to the workspace");
                    }
                    let back = Session::open(&Workspace::open_read_only(&db).unwrap(), &self.id).unwrap();
                    assert_eq!(digest(&back), digest(&session), "{what}: a fresh read differs from the Commit");
                }
                "edited-after-preview" => {
                    other_edit(&mut session).unwrap_or_else(|e| panic!("{what}: {e}"));
                    assert!(session.apply_review_preview(first).is_err(), "{what}: a Preview made before another edit was applied");
                    assert_eq!(fingerprint(&db), start, "{what}: the refused Confirm wrote to the workspace");
                }
                "stale-revision" => {
                    let mut other = Session::open(&Workspace::open_read_only(&db).unwrap(), &self.id).unwrap();
                    other_edit(&mut other).unwrap_or_else(|e| panic!("{what}: {e}"));
                    other.save(&mut Workspace::open(&db).unwrap()).unwrap_or_else(|e| panic!("{what}: move the head: {e}"));
                    let moved = fingerprint(&db);
                    assert_ne!(moved, start, "{what}: the other writer moved nothing");
                    session.apply_review_preview(first).unwrap_or_else(|e| panic!("{what}: Confirm refused: {e}"));
                    // A Preview that changes nothing leaves nothing to commit: Commit writes nothing and refuses nothing.
                    if !session.dirty() {
                        assert_eq!(fingerprint(&db), moved, "{what}: a clean Commit wrote to the workspace");
                        continue;
                    }
                    let refused = session.save(&mut Workspace::open(&db).unwrap());
                    assert!(refused.is_err(), "{what}: a Commit over a moved head was saved");
                    assert_eq!(fingerprint(&db), moved, "{what}: the refused Commit wrote to the workspace");
                }
                _ => {
                    Workspace::open(&db).unwrap().take_project_lock(&self.id, LockKind::Exclusive, OTHER_HOLDER)
.unwrap_or_else(|e| panic!("{what}: take the lock: {e}"));
                    let locked = fingerprint(&db);
                    session.apply_review_preview(first).unwrap_or_else(|e| panic!("{what}: Confirm refused: {e}"));
                    if !session.dirty() {
                        assert_eq!(fingerprint(&db), locked, "{what}: a clean Commit wrote to the workspace");
                        continue;
                    }
                    let refused = session.save(&mut Workspace::open(&db).unwrap());
                    assert!(refused.is_err(), "{what}: a Commit without the write right was saved");
                    assert_eq!(fingerprint(&db), locked, "{what}: the refused Commit wrote to the workspace");
                }
            }
        }
    }
    /// `safety` of Tools > Schedule (F9) at the saved or a given Data Date.
    pub fn schedule_safety(&self, data_date: Option<&str>) {
        let date = data_date.map(str::to_owned);
        self.safety("Schedule", move |s, w| s.preview_schedule(Some(w), date.as_deref()));
    }
    /// `safety` of one reviewed Apply.
    pub fn command_safety(&self, what: &str, command: Command) {
        // A change the product applies directly (activity, WBS and similar edits take no Preview) has no Preview to
        // approve: its write safety is the working copy's Commit (one new revision, a fresh read equal), a moved head
        // and a lost write right, each refusing with nothing written.
        if matches!(self.open().route_for_review(command.clone()), Ok(ReviewRoute::Direct)) {
            return self.direct_safety(what, command);
        }
        self.safety(what, move |s, _| match s.route_for_review(command.clone())? {
            ReviewRoute::Review(preview) => Ok(preview),
            ReviewRoute::Direct => Err(format!("{what}: the change was not reviewed")),
        });
    }
    /// The write-safety cases of one directly applied change, each on its own verified backup of this workspace.
    fn direct_safety(&self, what: &str, command: Command) {
        for case in ["edit-commit-reopen", "stale-revision", "lost-permission"] {
            let db = self.copy_of_it(what, &format!("direct-safety-{case}"));
            let start = fingerprint(&db);
            let head = Workspace::open_read_only(&db).unwrap().load(&self.id).unwrap().revision;
            let mut session = Session::open(&Workspace::open_read_only(&db).unwrap(), &self.id).unwrap_or_else(|e| panic!("{what}: open: {e}"));
            session.execute(command.clone()).unwrap_or_else(|e| panic!("{what} ({case}): the change was refused: {e}"));
            assert_eq!(fingerprint(&db), start, "{what}: the edit wrote to the workspace before Commit");
            // The change was already made (the project holds it): nothing to commit, nothing written.
            if !session.dirty() {
                return;
            }
            match case {
                "edit-commit-reopen" => {
                    let revision = session.save(&mut Workspace::open(&db).unwrap()).unwrap_or_else(|e| panic!("{what}: Commit refused: {e}"));
                    assert_eq!(revision, head + 1, "{what}: Commit saves exactly one new revision");
                    assert_ne!(fingerprint(&db), start, "{what}: Commit wrote nothing");
                    let back = Session::open(&Workspace::open_read_only(&db).unwrap(), &self.id).unwrap();
                    assert_eq!(digest(&back), digest(&session), "{what}: a fresh read differs from the Commit");
                }
                "stale-revision" => {
                    let mut other = Session::open(&Workspace::open_read_only(&db).unwrap(), &self.id).unwrap();
                    other_edit(&mut other).unwrap_or_else(|e| panic!("{what}: {e}"));
                    other.save(&mut Workspace::open(&db).unwrap()).unwrap_or_else(|e| panic!("{what}: move the head: {e}"));
                    let moved = fingerprint(&db);
                    assert!(session.save(&mut Workspace::open(&db).unwrap()).is_err(), "{what}: a Commit over a moved head was saved");
                    assert_eq!(fingerprint(&db), moved, "{what}: the refused Commit wrote to the workspace");
                }
                _ => {
                    Workspace::open(&db).unwrap().take_project_lock(&self.id, LockKind::Exclusive, OTHER_HOLDER)
.unwrap_or_else(|e| panic!("{what}: take the lock: {e}"));
                    let locked = fingerprint(&db);
                    assert!(session.save(&mut Workspace::open(&db).unwrap()).is_err(), "{what}: a Commit without the write right was saved");
                    assert_eq!(fingerprint(&db), locked, "{what}: the refused Commit wrote to the workspace");
                }
            }
        }
    }

    /// The write-safety cases of a change approved by a SHA-256 (workspace-level data, exports, imports): `preview`
    /// gives the approval and writes nothing; `commit` saves the approved change; a different approval refuses with
    /// zero writes; when `mover` is given, another writer moves the data after the Preview and the Commit refuses
    /// with zero writes (else the same approved Commit sent twice is refused the second time); when `lock` is set,
    /// another actor's exclusive lock on this project after the Preview refuses the Commit with zero writes.
    pub fn approval_safety(
        &self,
        what: &str,
        preview: impl Fn(&Path) -> Result<String, String>,
        commit: impl Fn(&Path, &str) -> Result<(), String>,
        mover: Option<&dyn Fn(&Path)>,
        lock: bool,
) {
        let copy = |case: &str| {
            let db = self.copy_of_it(what, &format!("approval-{case}"));
            db
        };
        // Preview writes nothing and is repeatable; Commit saves.
        let db = copy("commit");
        let start = fingerprint(&db);
        let sha = preview(&db).unwrap_or_else(|e| panic!("{what}: the Preview refused: {e}"));
        assert_eq!(preview(&db).unwrap_or_else(|e| panic!("{what}: the second Preview refused: {e}")), sha, "{what}: the same Preview gave another approval");
        assert_eq!(fingerprint(&db), start, "{what}: the Preview wrote");
        commit(&db, &sha).unwrap_or_else(|e| panic!("{what}: the approved Commit refused: {e}"));
        assert_ne!(fingerprint(&db), start, "{what}: the Commit wrote nothing");
        // Another approval: refused, zero writes.
        let db = copy("mismatch");
        let start = fingerprint(&db);
        let sha = preview(&db).unwrap();
        let wrong: String = sha.chars().rev().collect();
        assert!(commit(&db, &wrong).is_err(), "{what}: a Commit with another approval was saved");
        assert_eq!(fingerprint(&db), start, "{what}: the refused Commit wrote");
        // A moved head (or the same approval twice): refused, zero writes.
        let db = copy("stale");
        let sha = preview(&db).unwrap();
        match mover {
            Some(mover) => mover(&db),
            None => commit(&db, &sha).unwrap_or_else(|e| panic!("{what}: the first Commit refused: {e}")),
        }
        let moved = fingerprint(&db);
        assert!(commit(&db, &sha).is_err(), "{what}: a stale Commit was saved");
        assert_eq!(fingerprint(&db), moved, "{what}: the stale Commit wrote");
        // A lost write right: refused, zero writes.
        if lock {
            let db = copy("lock");
            let sha = preview(&db).unwrap();
            Workspace::open(&db).unwrap().take_project_lock(&self.id, LockKind::Exclusive, OTHER_HOLDER)
.unwrap_or_else(|e| panic!("{what}: take the lock: {e}"));
            let locked = fingerprint(&db);
            assert!(commit(&db, &sha).is_err(), "{what}: a Commit without the write right was saved");
            assert_eq!(fingerprint(&db), locked, "{what}: the refused Commit wrote");
        }
    }
}

/// One editing command as the CLI and the desktop's routes take it (`{"command": "...",...}`, the shapes the
/// contract tests use).
pub fn cmd(value: serde_json::Value) -> Command {
    serde_json::from_value(value.clone()).unwrap_or_else(|e| panic!("{value}: {e}"))
}

/// A project an earlier build saved on Sam's own rules (no native record, the legacy option values): since Run 7 E1 it
/// schedules only after the reviewed conversion to the rules.
pub fn legacy_document(id: &str) -> ProjectDocument {
    let mut document = sam_commands::new_document(id, "Endsuite legacy project", NATIVE_START)
.unwrap_or_else(|e| panic!("new document {id}: {e}"));
    document.native_compat = None;
    document.settings = sam_commands::default_settings(&document.input.project.id);
    assert!(sam_commands::compat_conversion::is_legacy(&document), "{id} is a legacy project");
    document
}

impl Bench {
    /// A legacy project (`legacy_document`) with the four-activity network of `native_network`, saved.
    pub fn legacy_network(id: &str) -> Self {
        let mut bench = Self::empty();
        bench.id = id.into();
        bench.create(legacy_document(id));
        let mut commands = Vec::new();
        for (activity, hours) in [("A", 40), ("B", 16), ("C", 24), ("D", 8)] {
            commands.push(Command::UpsertActivity {
                previous_id: None, id: activity.into(), name: format!("Activity {activity}"), wbs: "ROOT".into(), duration_hours: hours,
            });
        }
        for (p, s) in [("A", "B"), ("B", "C"), ("A", "D"), ("D", "C")] {
            commands.push(Command::Link { predecessor: p.into(), successor: s.into() });
        }
        bench.apply_all(commands);
        bench
    }

    /// A project made in SAM with one Labor resource R (Crew, Standard 5 day calendar, 1 unit an hour) on three short
    /// activities, A (4 h, 4 units) beside B (2 h, 2 units) -> C (2 h, 1 unit): Level Resources has an overload to
    /// resolve (the leveling acceptance contract's network).
    pub fn native_crew(id: &str) -> Self {
        let bench = Self::native(id);
        let mut commands = vec![
            cmd(serde_json::json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"})),
            cmd(serde_json::json!({"command":"assign_resource_calendar","resource_id":"R","calendar_id":"STANDARD-5D"})),
            cmd(serde_json::json!({"command":"set_resource_capacity","resource_id":"R","units_per_hour":"1"})),
        ];
        for (activity, hours, units) in [("A", 4, "4"), ("B", 2, "2"), ("C", 2, "1")] {
            commands.push(Command::UpsertActivity {
                previous_id: None, id: activity.into(), name: activity.into(), wbs: "ROOT".into(), duration_hours: hours,
            });
            commands.push(cmd(serde_json::json!({"command":"add_resource_assignment","activity_id":activity,"resource_id":"R","planned_units_hours":units,"remaining_units_hours":units})));
        }
        commands.push(Command::AddRelationship { predecessor: "B".into(), successor: "C".into(), relationship_type: "FS".into(), lag_hours: 0 });
        bench.apply_all(commands);
        bench
    }

    /// Another project in the same workspace (a group member), made in SAM with the four-activity network.
    pub fn add_native_network(&self, id: &str) {
        let document = sam_commands::new_document(id, &format!("Endsuite member {id}"), NATIVE_START)
.unwrap_or_else(|e| panic!("File > New {id}: {e}"));
        let mut session = Session::new(document).unwrap();
        for (activity, hours) in [("A", 40), ("B", 16), ("C", 24), ("D", 8)] {
            stage(&mut session, Command::UpsertActivity {
                previous_id: None, id: activity.into(), name: format!("Activity {activity}"), wbs: "ROOT".into(), duration_hours: hours,
            }).unwrap_or_else(|e| panic!("{id}: {e}"));
        }
        for (p, s) in [("A", "B"), ("B", "C"), ("A", "D"), ("D", "C")] {
            stage(&mut session, Command::AddRelationship { predecessor: p.into(), successor: s.into(), relationship_type: "FS".into(), lag_hours: 0 })
.unwrap_or_else(|e| panic!("{id}: {e}"));
        }
        session.save(&mut self.write()).unwrap_or_else(|e| panic!("save {id}: {e}"));
    }

    /// The Level Resources request the dialog builds: every assigned resource, for the open document. The product requires every Activity ID exactly once, so the
    /// priorities hold every activity at the same priority (a tie) unless `extra` ranks some; the rest join it at 1.
    pub fn leveling_request(&self, session: &Session, extra: serde_json::Value) -> Vec<u8> {
        let document = serde_json::to_vec(session.document()).unwrap();
        let mut request = serde_json::json!({"kind":"sam_serial_leveling_v1","document_sha256":sam_domain::sha256(&document),"priorities":[]});
        if let (Some(target), Some(more)) = (request.as_object_mut(), extra.as_object()) {
            for (k, v) in more {
                target.insert(k.clone(), v.clone());
            }
        }
        let mut priorities = request["priorities"].as_array().cloned().unwrap_or_default();
        for activity in &session.document().input.activities {
            if !priorities.iter().any(|row| row["activity_id"] == activity.id.as_str()) {
                priorities.push(serde_json::json!({"activity_id": activity.id, "priority": 1}));
            }
        }
        request["priorities"] = serde_json::Value::Array(priorities);
        serde_json::to_vec(&request).unwrap()
    }

    /// Tools > Level Resources: the proposal (read-only), then Accept (one new revision, a backup beside it).
    pub fn level(&self, extra: serde_json::Value) -> Session {
        let before = self.head();
        let fingerprint = self.fingerprint();
        let mut session = self.open();
        let request = self.leveling_request(&session, extra);
        let proposal = session.prepare_workspace_leveling(&self.read(), &request)
.unwrap_or_else(|e| panic!("{}: Level Resources refused: {e}", self.id));
        assert_eq!(self.fingerprint(), fingerprint, "the leveling proposal wrote to the workspace");
        let backup = self.fresh_path("level-backup", "db");
        let saved = session.accept_leveling(&mut self.write(), &serde_json::to_vec(&proposal).unwrap(), &backup)
.unwrap_or_else(|e| panic!("{}: Accept leveling refused: {e}", self.id));
        assert_eq!(saved, before + 1, "Accept saves one new revision");
        assert!(backup.exists(), "Accept leaves a backup");
        assert!(session.state().accepted_leveling.is_some(), "the accepted scenario is held");
        session
    }
}

/// The text of an XML file.
pub fn read_text(path: &Path) -> String {
    String::from_utf8_lossy(&std::fs::read(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))).into_owned()
}
