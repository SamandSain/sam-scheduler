//! providers.
//!
//! `inspect` fingerprints the release structurally and classifies every one of the 347 tables
//! of PMDB 26.4 as a supported object, reporting or internal rows, or unsupported, and lists the
//! visible tables the catalogue does not know. `access` reads one user's EPPM access: the user,
//! profile, OBS grants, the projects derived from them (UACCESS), the publication copy
//! (PROJECTSECURITY) and resource access, and lists where the two derived copies differ.
//! `PmdbRemote` reads the mapped business objects through the same `Remote` contract as REST
//! and SOAP, so one object can be compared across all three providers.
//!
//! Business-object writes never go to the tables directly: `PmdbRemote::write` refuses and
//! names the REST or SOAP route (the Integration API, `super::review`). Direct writes are limited
//! to the D7 workspace and view rows (`super::views`) and need the company's agreement.
//!
//! Unverified until a capture: PROJECTSECURITY.rdbmsuserid as the
//! USERS.user_id, UACCESS as the effective project access (the standard behaviour derives it from OBS grants and
//! the OBS hierarchy, which SAM does not expand), and the release fingerprint markers.

use super::contract::{Error, Filter, JobPlan, JobReceipt, Literal, ObjectRow, Operation, ProviderKind, ReadRequest, Remote};
use super::objects;
use crate::compat_database::Provider;
use sam_storage::eppm_pmdb::{self, Fingerprint, TableClass};
use sam_storage::compat_write::{Row, Writer};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

fn writer(provider: &dyn Provider) -> Result<&dyn Writer, String> {
    provider.writer().ok_or_else(|| "This kind of database has no transaction reader for EPPM yet".to_owned())
}

#[derive(Debug, Serialize)]
pub struct TableReport {
    pub name: &'static str,
    pub class: TableClass,
    pub present: bool,
    pub visible_columns: usize,
    pub catalogue_columns: usize,
}

#[derive(Debug, Serialize)]
pub struct Inspection {
    pub fingerprint: Fingerprint,
    pub classes: BTreeMap<String, usize>,
    pub tables: Vec<TableReport>,
    pub catalogue_release: &'static str,
    pub writes: &'static str,
}

/// Fingerprint and table classification of a connected database. Nothing is written.
pub fn inspect(provider: &dyn Provider) -> Result<Inspection, String> {
    let catalogue = eppm_pmdb::catalogue();
    let mut names: BTreeSet<&str> = catalogue.iter().map(|entry| entry.name).collect();
    names.extend(eppm_pmdb::markers().iter().map(|marker| marker.table));
    names.extend(eppm_pmdb::signature_tables());
    let names: Vec<&str> = names.into_iter().collect();
    let probe = eppm_pmdb::probe(writer(provider)?, &names)?;
    let mut present: BTreeMap<String, BTreeSet<String>> = probe
.iter()
.filter(|(_, columns)| !columns.is_empty())
.map(|(table, columns)| (table.to_uppercase(), columns.iter().map(|column| column.name.to_lowercase()).collect()))
.collect();
    // Tables outside the catalogue, as the D1 inventory lists them.
    if let Ok(inspection) = crate::compat_database::inspect(provider) {
        for table in inspection.unmapped_tables {
            present.entry(table.to_uppercase()).or_default();
        }
    }
    let fingerprint = eppm_pmdb::fingerprint(&present);
    let mut classes = BTreeMap::new();
    let tables: Vec<TableReport> = catalogue
.iter()
.map(|entry| {
            let class = eppm_pmdb::classify(entry);
            *classes.entry(serde_json::to_value(class).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default()).or_insert(0) += 1;
            TableReport {
                name: entry.name,
                class,
                present: present.contains_key(entry.name),
                visible_columns: present.get(entry.name).map_or(0, BTreeSet::len),
                catalogue_columns: entry.columns,
            }
        })
.collect();
    Ok(Inspection {
        fingerprint,
        classes,
        tables,
        catalogue_release: eppm_pmdb::CATALOGUE_RELEASE,
        writes: "Business objects are written through the REST or SOAP alias (reviewed). Direct writes are limited to the D7 workspace and view rows and need the company's agreement.",
    })
}

fn key<const N: usize>(pairs: [(&str, &str); N]) -> Row {
    pairs.into_iter().map(|(k, v)| (k.to_owned(), Some(v.to_owned()))).collect()
}

fn value<'a>(row: &'a Row, column: &str) -> Option<&'a str> {
    row.get(column).and_then(Option::as_deref)
}

fn active(rows: Vec<Row>) -> Vec<Row> {
    rows.into_iter().filter(|row| value(row, "delete_date").is_none_or(str::is_empty)).collect()
}

#[derive(Debug, Serialize)]
pub struct Access {
    pub user: Row,
    pub profile: Option<Row>,
    pub admin_superuser: bool,
    pub obs_grants: Vec<Row>,
    /// OBSPROJ rows of the granted OBS elements (direct grants only; children not expanded).
    pub obs_projects: Vec<Row>,
    /// UACCESS: the project access derived.
    pub derived_access: Vec<Row>,
    /// PROJECTSECURITY: the publication (reporting) copy of project access.
    pub published_access: Vec<Row>,
    pub resource_access: Vec<Row>,
    pub visible_projects: Vec<i64>,
    /// Projects in exactly one of the derived and published copies (publication not current).
    pub publication_differences: Vec<i64>,
}

/// One user's EPPM access, read only. Stored credentials are never read.
pub fn access(provider: &dyn Provider, user_name: &str) -> Result<Access, String> {
    let writer = writer(provider)?;
    let users = active(eppm_pmdb::select(writer, &[("USERS", key([("user_name", user_name)]))])?.remove(0));
    let [user] = users.as_slice() else {
        return Err(format!("{user_name} is not exactly one EPPM user"));
    };
    let user_id = value(user, "user_id").ok_or("USERS.user_id is empty")?.to_owned();
    let mut reads = vec![
        ("USEROBS", key([("user_id", user_id.as_str())])),
        ("UACCESS", key([("user_id", user_id.as_str())])),
        ("PROJECTSECURITY", key([("rdbmsuserid", user_id.as_str())])),
        ("RSRCSEC", key([("user_id", user_id.as_str())])),
    ];
    if let Some(profile) = value(user, "prof_id") {
        reads.push(("PROFILE", key([("prof_id", profile)])));
    }
    let mut results = eppm_pmdb::select(writer, &reads)?.into_iter();
    let obs_grants = active(results.next().unwrap_or_default());
    let derived_access = results.next().unwrap_or_default();
    let published_access = results.next().unwrap_or_default();
    let resource_access = active(results.next().unwrap_or_default());
    let profile = results.next().and_then(|rows| active(rows).into_iter().next());
    let admin_superuser = profile.as_ref().is_some_and(|profile| value(profile, "superuser_flag") == Some("Y"));
    let obs_reads: Vec<(&str, Row)> = obs_grants.iter().filter_map(|grant| value(grant, "obs_id")).map(|obs| ("OBSPROJ", key([("obs_id", obs)]))).collect();
    let obs_projects: Vec<Row> = eppm_pmdb::select(writer, &obs_reads)?.into_iter().flatten().collect();
    let ids = |rows: &[Row], column: &str| -> BTreeSet<i64> { rows.iter().filter_map(|row| value(row, column)?.parse().ok()).collect() };
    let derived = ids(&derived_access, "proj_id");
    let published = ids(&published_access, "projectobjectid");
    Ok(Access {
        user: user.clone(),
        profile,
        admin_superuser,
        obs_grants,
        obs_projects,
        visible_projects: derived.iter().copied().collect(),
        publication_differences: derived.symmetric_difference(&published).copied().collect(),
        derived_access,
        published_access,
        resource_access,
    })
}

/// Reads the mapped business objects from the database through the `Remote` contract.
pub struct PmdbRemote<'a> {
    pub provider: &'a dyn Provider,
    /// The login whose access the reads are compared under (informational: the database
    /// login decides what is visible).
    pub login: String,
}

fn literal_text(value: &Literal) -> String {
    match value {
        Literal::Integer(n) => n.to_string(),
        Literal::Text(text) => text.clone(),
    }
}

/// Keys for the database read and the parts left for the in-memory filter.
fn keys(object: &objects::BusinessObject, filter: &Filter) -> Result<Vec<Row>, Error> {
    let column = |field: &str| object.column(field).ok_or_else(|| Error::refused(format!("{}.{field} is not mapped to a database column", object.name)));
    match filter {
        Filter::Eq { field, value } => Ok(vec![key([(column(field)?, literal_text(value).as_str())])]),
        Filter::In { field, values } => {
            let column = column(field)?;
            Ok(values.iter().map(|value| key([(column, value.to_string().as_str())])).collect())
        }
        Filter::IsNull { field } => Ok(vec![[(column(field)?.to_owned(), None)].into()]),
        Filter::And { all } => all
.iter()
.find_map(|part| keys(object, part).ok())
.ok_or_else(|| Error::refused("A database read needs an equality, IN or null test on a mapped field")),
        _ => Err(Error::refused("A database read needs an equality, IN or null test on a mapped field")),
    }
}

fn number_equal(a: &str, b: &str) -> bool {
    a == b || matches!((a.parse::<f64>(), b.parse::<f64>()), (Ok(x), Ok(y)) if x == y)
}

/// The in-memory test of a filter on a row in API names.
pub fn matches(filter: &Filter, row: &ObjectRow) -> bool {
    let get = |field: &str| row.get(field).and_then(Option::as_deref);
    let compare = |field: &str, value: &Literal| -> Option<std::cmp::Ordering> {
        let stored = get(field)?;
        match value {
            Literal::Integer(n) => stored.parse::<f64>().ok().and_then(|s| s.partial_cmp(&(*n as f64))),
            Literal::Text(text) => Some(stored.cmp(text.as_str())),
        }
    };
    use std::cmp::Ordering::*;
    match filter {
        Filter::Eq { field, value } => get(field).is_some_and(|stored| number_equal(stored, &literal_text(value))),
        Filter::Gt { field, value } => compare(field, value) == Some(Greater),
        Filter::Gte { field, value } => matches!(compare(field, value), Some(Greater | Equal)),
        Filter::Lt { field, value } => compare(field, value) == Some(Less),
        Filter::Lte { field, value } => matches!(compare(field, value), Some(Less | Equal)),
        Filter::In { field, values } => get(field).and_then(|stored| stored.parse::<f64>().ok()).is_some_and(|stored| values.iter().any(|v| *v as f64 == stored)),
        Filter::Like { field, pattern } => get(field).is_some_and(|stored| like(stored, pattern)),
        Filter::IsNull { field } => get(field).is_none(),
        Filter::And { all } => all.iter().all(|part| matches(part, row)),
        Filter::Or { any } => any.iter().any(|part| matches(part, row)),
    }
}

/// SQL LIKE with `%` and `_`, case sensitive.
fn like(text: &str, pattern: &str) -> bool {
    fn go(t: &[char], p: &[char]) -> bool {
        match p.first() {
            None => t.is_empty(),
            Some('%') => (0..=t.len()).any(|skip| go(&t[skip..], &p[1..])),
            Some('_') => !t.is_empty() && go(&t[1..], &p[1..]),
            Some(c) => t.first() == Some(c) && go(&t[1..], &p[1..]),
        }
    }
    let t: Vec<char> = text.chars().collect();
    let p: Vec<char> = pattern.chars().collect();
    go(&t, &p)
}

impl Remote for PmdbRemote<'_> {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Database
    }

    fn login_name(&self) -> &str {
        &self.login
    }

    fn read(&mut self, request: &ReadRequest) -> Result<Vec<ObjectRow>, Error> {
        request.check()?;
        let object = objects::object(&request.object).ok_or_else(|| Error::refused(format!("SAM does not map the EPPM object {}", request.object)))?;
        let filter = request.filter.as_ref().ok_or_else(|| Error::refused("A database read needs a filter on a mapped field"))?;
        let reads: Vec<(&str, Row)> = keys(object, filter)?.into_iter().map(|key| (object.pmdb_table, key)).collect();
        let writer = writer(self.provider).map_err(Error::refused)?;
        let rows = eppm_pmdb::select(writer, &reads).map_err(Error::refused)?;
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for row in rows.into_iter().flatten() {
            if value(&row, "delete_date").is_some_and(|date| !date.is_empty()) {
                continue;
            }
            let seen_as = object.pmdb_key.split_whitespace().map(|column| value(&row, column).unwrap_or_default().to_owned()).collect::<Vec<_>>();
            if !seen.insert(seen_as) {
                continue;
            }
            let api = object.from_pmdb(&row);
            if !matches(filter, &api) {
                continue;
            }
            let mut projected: ObjectRow = request.fields.iter().map(|field| (field.clone(), api.get(field).cloned().flatten())).collect();
            for field in object.key_fields {
                projected.entry((*field).to_owned()).or_insert_with(|| api.get(*field).cloned().flatten());
            }
            out.push(projected);
        }
        if let Some(order) = &request.order_by {
            let mut words = order.split_whitespace();
            let field = words.next().unwrap_or_default().to_owned();
            let descending = words.next().is_some_and(|word| word.eq_ignore_ascii_case("desc"));
            out.sort_by(|a, b| {
                let (x, y) = (a.get(&field).cloned().flatten().unwrap_or_default(), b.get(&field).cloned().flatten().unwrap_or_default());
                let ordering = match (x.parse::<f64>(), y.parse::<f64>()) {
                    (Ok(x), Ok(y)) => x.partial_cmp(&y).unwrap_or(std::cmp::Ordering::Equal),
                    _ => x.cmp(&y),
                };
                if descending { ordering.reverse() } else { ordering }
            });
        }
        Ok(out)
    }

    fn write(&mut self, object: &str, _operation: Operation, _rows: &[ObjectRow]) -> Result<Vec<String>, Error> {
        Err(Error::refused(format!(
            "SAM does not write {object} rows into the EPPM database directly. Use a REST or SOAP alias for this change (the reviewed Integration API route)."
)))
    }

    fn job(&mut self, plan: &JobPlan) -> Result<JobReceipt, Error> {
        Err(Error::refused(format!("EPPM runs {} jobs through its services; use a REST or SOAP alias.", plan.job)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_memory_filters_follow_the_provider_rules() {
        let row: ObjectRow = [("ObjectId".to_owned(), Some("7".to_owned())), ("Name".to_owned(), Some("Pour slab".to_owned())), ("WBSObjectId".to_owned(), None)].into();
        assert!(matches(&Filter::eq("ObjectId", Literal::Integer(7)), &row));
        assert!(matches(&Filter::Like { field: "Name".into(), pattern: "Pour%".into() }, &row));
        assert!(matches(&Filter::IsNull { field: "WBSObjectId".into() }, &row));
        assert!(!matches(&Filter::In { field: "ObjectId".into(), values: vec![1, 2] }, &row));
        assert!(matches(&Filter::Or { any: vec![Filter::eq("Name", Literal::Text("x".into())), Filter::Gt { field: "ObjectId".into(), value: Literal::Integer(6) }] }, &row));
    }

    #[test]
    fn database_reads_need_a_key_on_a_mapped_field() {
        let activity = objects::object("Activity").unwrap();
        assert_eq!(keys(activity, &Filter::In { field: "ObjectId".into(), values: vec![1, 2] }).unwrap().len(), 2);
        let mixed = Filter::And { all: vec![Filter::Like { field: "Name".into(), pattern: "A%".into() }, Filter::eq("ProjectObjectId", Literal::Integer(5))] };
        assert_eq!(keys(activity, &mixed).unwrap()[0]["proj_id"].as_deref(), Some("5"));
        assert!(keys(activity, &Filter::Like { field: "Name".into(), pattern: "A%".into() }).is_err());
        assert!(keys(activity, &Filter::eq("Unknown", Literal::Integer(1))).is_err());
    }
}
