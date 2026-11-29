//! EPPM access tables, and the ten workspace and view tables the reviewed writer may change.
//!
//! `eppm_pmdb/pmdb-26.4-tables.tsv` lists all 347 tables of PMDB 26.4 (pmSchema.xml: table
//! type, options, publication flag, presence in the Professional 22.12 PPMDB, column count and
//! primary key). `eppm_pmdb/release-markers.tsv` lists every table and column change from 22.1 to
//! 26.4 (schema timeline). A connected database is fingerprinted structurally: its tables and
//! columns are compared with the markers, which leaves the set of releases it can be. Unverified
//! until a capture: EPPM keeps no documented version row, so releases
//! with identical schemas (for example 25.4 to 26.4) cannot be told apart this way.
//!
//! Reads run in a Preview transaction of the D1 writers, which is always rolled back and refuses
//! every write statement. Stored credentials are removed from every row read.

use crate::compat_write::{Column, Evaluation, Mode, Row, Tx, Writer};

pub mod status;
pub mod views;
pub use status::{STATUS_TABLES, status_table};
pub use views::{VIEW_TABLES, view_table};

/// A table the gated EPPM route may change: a D7 workspace or view table, or a P4 status-review
/// or timesheet-delegate table.
pub fn direct_table(table: &str) -> Option<&'static crate::compat_write::AdminTable> {
    view_table(table).or_else(|| status_table(table))
}
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

const TABLES: &str = include_str!("eppm_pmdb/pmdb-26.4-tables.tsv");
const MARKERS: &str = include_str!("eppm_pmdb/release-markers.tsv");
pub const CATALOGUE_RELEASE: &str = "26.4";

#[derive(Clone, Debug, Serialize)]
pub struct TableEntry {
    pub name: &'static str,
    pub table_type: &'static str,
    pub options: &'static str,
    /// ISPXTABLE: a publication (reporting) table that EPPM's services fill.
    pub publication: bool,
    /// The table exists in the 22.12 release database (PPMDB) as well.
    pub in_professional: bool,
    pub columns: usize,
    pub primary_key: &'static str,
}

pub fn catalogue() -> Vec<TableEntry> {
    TABLES
.lines()
.filter(|line| !line.starts_with('#') && !line.trim().is_empty())
.filter_map(|line| {
            let mut c = line.split('\t');
            Some(TableEntry {
                name: c.next()?,
                table_type: c.next()?,
                options: c.next()?,
                publication: c.next()? == "Y",
                in_professional: c.next()? == "Y",
                columns: c.next()?.parse().ok()?,
                primary_key: c.next().unwrap_or_default(),
            })
        })
.collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TableClass {
    /// A business object SAM maps (D1 to D7, N3 and the EPPM access tables).
    SupportedObject,
    /// Publication, summary, session, queue, audit, temporary or standard-managed rows: read as
    /// evidence, never written.
    ReportingOrInternal,
    /// A table SAM does not map yet; its rows stay in the database untouched.
    Unsupported,
}

/// The ten D7 tables.
pub const D7_TABLES: &[&str] = &["DASHBOARD", "DASHUSER", "WORKSPACE", "USERWKSP", "TASKWKSP", "PROJWSRPT", "VIEWPREF", "VWPREFDASH", "VWPREFDATA", "VWPREFUSER"];
/// EPPM access tables: users, profiles, OBS grants and the access the standard behaviour derives from them.
pub const ACL_TABLES: &[&str] = &["USERS", "PROFILE", "PROFPRIV", "USEROBS", "OBS", "OBSPROJ", "UACCESS", "RSRCSEC", "PROJECTSECURITY", "GLOBALSECURITY"];
/// Timesheet approval (N3) and Team Member status update (P4, UI-08) tables.
pub const WORKFLOW_TABLES: &[&str] = &["TIMESHT", "TSDATES", "TSAUDIT", "TSDELEGATE", "TSAPPROVERS", "RSRCHOUR", "CHGHEAD", "CHGTASK", "CHGTRSRC"];

fn sam_maps(name: &str) -> bool {
    crate::compat_source::d1_columns(name).is_some()
        || crate::compat_business::PROFILES.iter().any(|profile| profile.name() == name)
        || crate::compat_write::ADMIN_TABLES.iter().any(|table| table.name == name)
        || D7_TABLES.contains(&name)
        || ACL_TABLES.contains(&name)
        || WORKFLOW_TABLES.contains(&name)
}

fn internal(entry: &TableEntry) -> bool {
    let name = entry.name;
    entry.publication
        || entry.table_type == "SESSION"
        || crate::compat_admin::MANAGED.iter().any(|managed| managed.table == name)
        || ["GTT_", "DLT", "SUM", "JOB", "PX", "TMP", "TEMP", "USESS", "PAUDIT", "PRMQUEUE", "BGPLOG", "DBERRLOG", "REFRDEL", "ARBITER", "PKXREF", "PC_", "UPKLIST", "WRK_LOG"]
.iter()
.any(|prefix| name.starts_with(prefix))
}

pub fn classify(entry: &TableEntry) -> TableClass {
    if sam_maps(entry.name) && !(entry.publication && !ACL_TABLES.contains(&entry.name)) {
        TableClass::SupportedObject
    } else if internal(entry) {
        TableClass::ReportingOrInternal
    } else {
        TableClass::Unsupported
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Marker {
    pub release: &'static str,
    pub change: &'static str,
    pub table: &'static str,
    pub column: &'static str,
}

const SIGNATURES: &str = include_str!("eppm_pmdb/professional-signatures.tsv");

/// (kind, table, column) rows of the Professional signatures: what the 25.12 release's database has that 22.12's lacks
/// ("in-25.12-only") and the reverse ("in-22.12-only"). An empty column names a whole table.
pub fn signatures() -> Vec<(&'static str, &'static str, &'static str)> {
    SIGNATURES
.lines()
.filter(|line| !line.starts_with('#') && !line.trim().is_empty())
.filter_map(|line| {
            let mut c = line.split('\t');
            Some((c.next()?, c.next()?, c.next().unwrap_or_default()))
        })
.collect()
}

/// The tables the Professional signatures name (probed with the rest).
pub fn signature_tables() -> Vec<&'static str> {
    signatures().into_iter().map(|(_, table, _)| table).collect()
}

/// Which of the standard two run releases a database's schema matches. All of the 25.12-only items and none of the
/// 22.12-only ones: 25.12 (and later releases that did not change the schema). The reverse: 22.12. Anything else is a schema
/// of neither: some other release (the releases between, when it holds every 22.12 item), which no real database was read for.
fn professional_candidates(present: &BTreeMap<String, BTreeSet<String>>, order: &[&'static str]) -> (Vec<&'static str>, Vec<String>) {
    let has = |table: &str, column: &str| {
        if column.is_empty() {
            present.contains_key(table)
        } else {
            present.get(table).is_some_and(|columns| columns.contains(column))
        }
    };
    let (mut new_have, mut new_total, mut old_have, mut old_total) = (0usize, 0usize, 0usize, 0usize);
    let (mut new_missing, mut old_missing): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
    for (kind, table, column) in signatures() {
        // A table the probe did not see at all says nothing about a column of it.
        if kind == "in-25.12-only" {
            new_total += 1;
            new_have += usize::from(has(table, column));
            if !has(table, column) {
                new_missing.push(format!("{table}.{column}"));
            }
        } else {
            old_total += 1;
            old_have += usize::from(has(table, column));
            if !has(table, column) {
                old_missing.push(format!("{table}.{column}"));
            }
        }
    }
    let pick = |names: &[&'static str]| names.iter().copied().filter(|n| order.contains(n)).collect::<Vec<_>>();
    let evidence = vec![format!("{new_have} of {new_total} items only source Professional database has, {old_have} of {old_total} only source has; 25.12 items absent: {}; 22.12 items absent: {}", new_missing.join(" "), old_missing.join(" "))];
    // on SQL Server: neither release has the SUMTASKSPREAD /
    // SUMTRSRC summary tables or TSAPPROVERS, and the 22.12 copy already holds the timesheet tables and columns the SQLite
    // signatures call 25.12-only. The one item that still tells them apart is PREFER.deny_list (25.12 has it, 22.12 does not).
    let deny_list = has("PREFER", "deny_list");
    if new_have == new_total && old_have == 0 {
        (pick(&["25.12"]), evidence)
    } else if new_have == 0 && old_have == old_total {
        (pick(&["22.12"]), evidence)
    } else if old_have == 0 && deny_list {
        (pick(&["25.12"]), evidence)
    } else if old_have == 0 && new_have > 0 {
        // The timesheet items without PREFER.deny_list and none of the SQLite-only 22.12 summary tables: SQL Server's 22.12.
        (pick(&["22.12"]), evidence)
    } else if old_have == old_total && new_have > 0 {
        // Holds everything 22.12 has and some of 25.12's additions: a release between them.
        (pick(&["23.1", "23.4", "23.10", "23.12", "24.1", "24.4", "24.10", "24.12", "25.1", "25.4"]), evidence)
    } else {
        (Vec::new(), evidence)
    }
}

/// Whether `table.column` is one a database (or an earlier release) may lack: a column a later release added
/// (`added_in`), or a column EPPM's table has and the real Professional database's lacks (DISCUSSION.is_rejected: the real
/// 22.12 and 25.12 Professional DISCUSSION tables have neither it nor proj_id). Writers leave such a column out of a row
/// for a database without it instead of refusing the row.
pub fn edition_only(table: &str, column: &str) -> bool {
    added_in(table, column).is_some() || (table == "DISCUSSION" && column == "is_rejected")
}

/// The release that added `table.column` (release-markers.tsv), when a marker says so: a column that databases of
/// earlier releases do not have.
pub fn added_in(table: &str, column: &str) -> Option<&'static str> {
    markers().into_iter().find(|m| m.change == "column_added" && m.table == table && m.column == column).map(|m| m.release)
}

/// Every release in the timeline, oldest first.
pub fn releases() -> Vec<&'static str> {
    MARKERS.lines().find_map(|line| line.strip_prefix("# releases\t")).map(|list| list.split(' ').collect()).unwrap_or_default()
}

pub fn markers() -> Vec<Marker> {
    MARKERS
.lines()
.filter(|line| !line.starts_with('#') && !line.trim().is_empty())
.filter_map(|line| {
            let mut c = line.split('\t');
            Some(Marker { release: c.next()?, change: c.next()?, table: c.next()?, column: c.next().unwrap_or_default() })
        })
.collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DatabaseKind {
    /// The EPPM database: EPPM-only tables are present.
    Pmdb,
    /// A database: only Professional tables are present.
    Ppmdb,
    Unknown,
}

#[derive(Debug, Serialize)]
pub struct Fingerprint {
    pub kind: DatabaseKind,
    /// Releases whose schema matches every marker; oldest first.
    pub candidate_releases: Vec<&'static str>,
    /// The markers that decided it, in words.
    pub evidence: Vec<String>,
    pub eppm_only_tables_present: usize,
    pub catalogue_tables_missing: Vec<&'static str>,
    /// Tables in the database that the 26.4 catalogue does not list (custom or newer).
    pub tables_not_in_catalogue: Vec<String>,
    pub note: &'static str,
}

/// A structural fingerprint from the visible tables and their columns (upper-case table names,
/// lower-case column names).
pub fn fingerprint(present: &BTreeMap<String, BTreeSet<String>>) -> Fingerprint {
    let catalogue = catalogue();
    let eppm_only = catalogue.iter().filter(|entry| !entry.in_professional && present.contains_key(entry.name)).count();
    let professional_present = catalogue.iter().filter(|entry| entry.in_professional && present.contains_key(entry.name)).count();
    let kind = if eppm_only >= 10 {
        DatabaseKind::Pmdb
    } else if professional_present >= 50 {
        DatabaseKind::Ppmdb
    } else {
        DatabaseKind::Unknown
    };
    let order = releases();
    let mut candidates: Vec<&'static str> = order.clone();
    let mut evidence = Vec::new();
    if kind == DatabaseKind::Ppmdb {
        // A Professional database follows its own schema, not the EPPM timeline: 8 of the EPPM markers are contradicted by
        // the real the 22.12 release and 25.12 databases (DISCUSSION.proj_id, USERS.global_usr_pref,
        // PROJECT.checkout_module and others). It is read against the signatures of those two real databases.
        let (found, notes) = professional_candidates(present, &order);
        candidates = found;
        evidence = notes;
    } else if kind == DatabaseKind::Pmdb {
        for marker in markers() {
            let position = order.iter().position(|release| *release == marker.release).unwrap_or(0);
            let observed = match marker.change {
                "table_added" => Some(present.contains_key(marker.table)),
                "table_removed" => Some(!present.contains_key(marker.table)),
                "column_added" => present.get(marker.table).map(|columns| columns.contains(marker.column)),
                "column_removed" => present.get(marker.table).map(|columns| !columns.contains(marker.column)),
                _ => None,
            };
            let Some(after) = observed else { continue };
            let before = candidates.len();
            candidates.retain(|release| {
                let index = order.iter().position(|r| r == release).unwrap_or(0);
                (index >= position) == after
            });
            if candidates.len() != before {
                let what = if marker.column.is_empty() { marker.table.to_owned() } else { format!("{}.{}", marker.table, marker.column) };
                evidence.push(format!("{what} {} ({} {})", if after { "present" } else { "absent" }, marker.change.replace('_', " "), marker.release));
            }
        }
    } else {
        candidates.clear();
    }
    let known: BTreeSet<&str> = catalogue.iter().map(|entry| entry.name).collect();
    Fingerprint {
        kind,
        candidate_releases: candidates,
        evidence,
        eppm_only_tables_present: eppm_only,
        catalogue_tables_missing: if kind == DatabaseKind::Pmdb {
            catalogue.iter().filter(|entry| !present.contains_key(entry.name)).map(|entry| entry.name).collect()
        } else {
            Vec::new()
        },
        tables_not_in_catalogue: present.keys().filter(|name| !known.contains(name.as_str())).cloned().collect(),
        note: "Structural fingerprint from tables and columns; EPPM keeps no documented version row, so releases with identical schemas are listed together.",
    }
}

/// The release of a connected database as far as its schema tells, and what SAM does about it: the
/// version profile (`sam_domain::compat_version`) whose file layout, column set and calculation rules SAM then applies.
#[derive(Debug, Serialize)]
pub struct ReleaseDetection {
    pub kind: DatabaseKind,
    /// Every release whose schema matches the database (oldest first); empty when the schema says nothing.
    pub candidates: Vec<String>,
    /// The release SAM's profile is taken from, when the schema names candidates.
    pub release: Option<String>,
    pub profile: sam_domain::compat_version::Profile,
    /// One line for the connection's status.
    pub status: String,
}

/// Turns a fingerprint into the release SAM works with. One candidate is that release. Several candidates (releases whose
/// schemas are identical, for example 25.4 to 26.4) take the newest release among them SAM has run (22.12 or 25.12), else
/// the oldest candidate; either way the status line names the whole set, because the schema cannot tell them apart.
pub fn detect(print: &Fingerprint) -> ReleaseDetection {
    use sam_domain::compat_version::{Profile, Release};
    let candidates: Vec<String> = print.candidate_releases.iter().map(|r| (*r).to_owned()).collect();
    let parsed: Vec<Release> = candidates.iter().filter_map(|c| Release::parse(c)).collect();
    let (release, profile) = match parsed.first() {
        None => (None, Profile::for_release(None)),
        Some(first) => {
            let run = parsed.iter().rev().find(|r| Profile::for_release(Some(**r)).proof == sam_domain::compat_version::Proof::Run).copied();
            let chosen = run.unwrap_or(*first);
            (Some(chosen.label()), Profile::for_release(Some(chosen)))
        }
    };
    let status = match (&release, candidates.len()) {
        (None, _) => format!("Source release not detected from the schema{}; SAM applies {}.", if print.evidence.is_empty() { String::new() } else { format!(" ({})", print.evidence.join("; ")) }, profile.describe()),
        (Some(r), 1) => format!("Release {r} (from the schema). {}", profile.describe()),
        (Some(r), n) => format!(
            "Release {r} (the schema matches {} to {}, {n} releases). {}",
            candidates[0],
            candidates[n - 1],
            profile.describe()
),
    };
    ReleaseDetection { kind: print.kind, candidates, release, profile, status }
}

fn empty_evaluation() -> Evaluation {
    Evaluation { actor: String::new(), projects: Vec::new(), access_sha256: String::new(), schema_sha256: String::new(), rows: Vec::new(), sha256: String::new() }
}

/// Reads inside one rolled-back Preview transaction of a D1 writer.
pub struct Reader<'a> {
    tx: &'a mut dyn Tx,
}

impl Reader<'_> {
    /// True when the table is visible to this database login.
    pub fn visible(&mut self, table: &str) -> bool {
        self.tx.columns(table).is_ok_and(|columns| !columns.is_empty())
    }

    pub fn columns(&mut self, table: &str) -> Result<Vec<Column>, String> {
        self.tx.columns(table)
    }

    /// Rows matching the key (a `None` value matches NULL), stored credentials removed. An
    /// invisible table reads as no rows.
    pub fn rows(&mut self, table: &str, key: &Row) -> Result<Vec<Row>, String> {
        if !self.visible(table) {
            return Ok(Vec::new());
        }
        let mut rows = self.tx.select(table, key)?;
        for row in &mut rows {
            row.retain(|name, _| !crate::compat_admin::PROTECTED_COLUMNS.iter().any(|protected| protected.eq_ignore_ascii_case(name)));
        }
        Ok(rows)
    }
}

/// Runs `body` with a `Reader` in one Preview transaction, which is always rolled back and
/// refuses every write statement.
pub fn read<T>(writer: &dyn Writer, mut body: impl FnMut(&mut Reader<'_>) -> Result<T, String>) -> Result<T, String> {
    let mut out = None;
    writer.transact(Mode::Preview, &mut |tx| {
        let mut reader = Reader { tx };
        out = Some(body(&mut reader)?);
        Ok(empty_evaluation())
    })?;
    out.ok_or_else(|| "The EPPM database read returned nothing".to_owned())
}

/// The visible columns of each named table (an empty list: not visible).
pub fn probe(writer: &dyn Writer, tables: &[&str]) -> Result<BTreeMap<String, Vec<Column>>, String> {
    read(writer, |reader| tables.iter().map(|table| Ok(((*table).to_owned(), reader.columns(table)?))).collect())
}

/// Rows matching each (table, key) in one transaction.
pub fn select(writer: &dyn Writer, reads: &[(&str, Row)]) -> Result<Vec<Vec<Row>>, String> {
    read(writer, |reader| reads.iter().map(|(table, key)| reader.rows(table, key)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_catalogue_lists_every_26_4_table_once() {
        let catalogue = catalogue();
        assert_eq!(catalogue.len(), 347);
        let names: BTreeSet<_> = catalogue.iter().map(|entry| entry.name).collect();
        assert_eq!(names.len(), 347);
        for table in D7_TABLES.iter().chain(ACL_TABLES).chain(WORKFLOW_TABLES) {
            let entry = catalogue.iter().find(|entry| entry.name == *table).unwrap_or_else(|| panic!("{table}"));
            if *table != "PROJECTSECURITY" && *table != "GLOBALSECURITY" {
                assert_eq!(classify(entry), TableClass::SupportedObject, "{table}");
            }
        }
        let classes: BTreeSet<_> = catalogue.iter().map(classify).collect();
        assert_eq!(classes.len(), 3);
    }

    fn database(release: &str) -> BTreeMap<String, BTreeSet<String>> {
        let order = releases();
        let index = order.iter().position(|r| *r == release).unwrap();
        let mut present: BTreeMap<String, BTreeSet<String>> = catalogue().iter().map(|entry| (entry.name.to_owned(), BTreeSet::new())).collect();
        for marker in markers() {
            let at = order.iter().position(|r| *r == marker.release).unwrap();
            let exists_now = at <= index;
            match marker.change {
                "table_added" if !exists_now => {
                    present.remove(marker.table);
                }
                "column_added" => {
                    if exists_now {
                        present.entry(marker.table.into()).or_default().insert(marker.column.into());
                    }
                }
                _ => {}
            }
        }
        present
    }

    #[test]
    fn fingerprints_narrow_to_the_releases_with_that_schema() {
        let print = fingerprint(&database("24.4"));
        assert_eq!(print.kind, DatabaseKind::Pmdb);
        assert_eq!(print.candidate_releases, ["24.4"]);
        let print = fingerprint(&database("25.12"));
        assert_eq!(print.candidate_releases, ["25.4", "25.12", "26.1", "26.4"]);
        let print = fingerprint(&database("22.1"));
        assert_eq!(print.candidate_releases, ["22.1", "22.2", "22.3", "22.4"]);
        let professional: BTreeMap<String, BTreeSet<String>> =
            catalogue().iter().filter(|entry| entry.in_professional).map(|entry| (entry.name.to_owned(), BTreeSet::new())).collect();
        assert_eq!(fingerprint(&professional).kind, DatabaseKind::Ppmdb);
    }

    /// A database as the two real ones look (professional-signatures.tsv): the Professional tables plus the
    /// items of the named release.
    fn professional(release: &str) -> BTreeMap<String, BTreeSet<String>> {
        let mut present: BTreeMap<String, BTreeSet<String>> =
            catalogue().iter().filter(|e| e.in_professional).map(|e| (e.name.to_owned(), BTreeSet::new())).collect();
        for (kind, table, column) in signatures() {
            let mine = (kind == "in-25.12-only") == (release == "25.12");
            if !mine {
                if column.is_empty() {
                    present.remove(table);
                }
                continue;
            }
            let columns = present.entry(table.to_owned()).or_default();
            if !column.is_empty() {
                columns.insert(column.to_owned());
            }
        }
        present
    }

    #[test]
    fn a_professional_database_names_its_release_by_the_columns_it_has() {
        let old = fingerprint(&professional("22.12"));
        assert_eq!(old.kind, DatabaseKind::Ppmdb);
        assert!(old.candidate_releases.contains(&"22.12"), "{:?}", old.candidate_releases);
        assert!(!old.candidate_releases.contains(&"25.12"));
        let new = fingerprint(&professional("25.12"));
        assert_eq!(new.candidate_releases, ["25.12"]);
        // The profile: 22.12's rules for the first, 25.12's for the second.
        let (a, b) = (detect(&old), detect(&new));
        assert_eq!(a.profile.basis, sam_domain::compat_version::Basis::P22_12);
        assert_eq!(b.profile.basis, sam_domain::compat_version::Basis::P25_12);
        assert_eq!(a.release.as_deref(), Some("22.12"));
        assert_eq!(b.release.as_deref(), Some("25.12"));
        // Everything 22.12 has plus some of 25.12's additions: a release between them, unproven.
        let mut between = professional("22.12");
        let (kind, table, column) = signatures().into_iter().find(|(k, _, c)| *k == "in-25.12-only" && !c.is_empty()).unwrap();
        assert_eq!(kind, "in-25.12-only");
        between.entry(table.to_owned()).or_default().insert(column.to_owned());
        let mid = fingerprint(&between);
        assert!(mid.candidate_releases.contains(&"24.4") && !mid.candidate_releases.contains(&"22.12"), "{:?}", mid.candidate_releases);
        assert_eq!(detect(&mid).profile.proof, sam_domain::compat_version::Proof::Unproven);
        // on SQL Server: no summary tables, no TSAPPROVERS; PREFER.deny_list tells 25.12 from 22.12.
        let mut sql22 = professional("25.12");
        sql22.remove("TSAPPROVERS");
        sql22.get_mut("PREFER").unwrap().remove("deny_list");
        assert_eq!(fingerprint(&sql22).candidate_releases, ["22.12"]);
        let mut sql25 = sql22.clone();
        sql25.get_mut("PREFER").unwrap().insert("deny_list".to_owned());
        assert_eq!(fingerprint(&sql25).candidate_releases, ["25.12"]);
        // Nothing to go on: the newest rules, and it says so.
        let none = detect(&fingerprint(&BTreeMap::new()));
        assert_eq!(none.release, None);
        assert!(none.status.contains("not detected"));
    }
}
