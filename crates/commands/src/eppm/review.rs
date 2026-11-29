//! P3, reused by P4 and N3 when they publish to EPPM).
//!
//! Preview reads every object the plan touches, the projects they belong to and the signed-in
//! user's access rows, and fingerprints all of it with the resulting values. Commit repeats the
//! Preview and sends nothing unless the fingerprint equals the reviewed one: a changed object
//! (stale), a changed user, profile or OBS row (lost permission), a project checked out since,
//! or any difference in the result writes nothing. After the one provider request, Commit
//! reads every object back and reports each as confirmed or different. A lost answer after the
//! request left is reported as indeterminate with the readback, never retried automatically.
//!
//! is the provider's checkout flag, that a user's access is decided by the User and UserOBS rows
//! SAM fingerprints (EPPM also applies global and project profile privileges server-side, which
//! the provider enforces at the request), and that a multi-object request is all or nothing.

use super::contract::{Change, Error, Filter, JobPlan, JobReceipt, Literal, ObjectRow, Operation, Plan, ProviderKind, ReadRequest, Remote};
use super::objects::{self, BusinessObject};
use super::rest::MAX_OBJECTS_PER_CALL;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

const NOTHING: &str = "Nothing was written.";

fn digest<T: Serialize>(value: &T) -> Result<String, Error> {
    serde_json::to_vec(value).map(|bytes| sam_domain::sha256(&bytes)).map_err(|error| Error::parse(error.to_string()))
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct RowPreview {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<ObjectRow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<ObjectRow>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Preview {
    pub provider: ProviderKind,
    pub actor: String,
    pub object: String,
    pub operation: Operation,
    pub projects: Vec<ObjectRow>,
    pub access_sha256: String,
    pub rows: Vec<RowPreview>,
    pub sha256: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RowOutcome {
    Confirmed,
    Differs,
    Missing,
    Unread,
}

#[derive(Clone, Debug, Serialize)]
pub struct RowReceipt {
    pub object_id: Option<String>,
    pub outcome: RowOutcome,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stored: Option<ObjectRow>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// Every object reads back as reviewed.
    Applied,
    /// The provider answered, but some objects read back differently or not at all.
    PartlyApplied,
    /// The provider refused the request; the readback shows no change.
    NotApplied,
    /// No answer after the request left. Read back before doing anything else.
    Indeterminate,
}

#[derive(Clone, Debug, Serialize)]
pub struct Receipt {
    pub provider: ProviderKind,
    pub reviewed_sha256: String,
    pub outcome: Outcome,
    pub rows: Vec<RowReceipt>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider_error: Option<String>,
    /// What to do next, in words.
    pub next: String,
}

fn business_object(plan_object: &str) -> Result<&'static BusinessObject, Error> {
    let object = objects::object(plan_object).ok_or_else(|| Error::refused(format!("SAM does not map the EPPM object {plan_object}. {NOTHING}")))?;
    if !object.writable {
        return Err(Error::refused(format!("SAM reads {} but leaves changes to EPPM. {NOTHING}", object.name)));
    }
    Ok(object)
}

fn validate(plan: &Plan, object: &BusinessObject) -> Result<(), Error> {
    if plan.changes.is_empty() || plan.changes.len() > MAX_OBJECTS_PER_CALL {
        return Err(Error::refused(format!("A reviewed EPPM change holds 1 to {MAX_OBJECTS_PER_CALL} objects. {NOTHING}")));
    }
    let mut seen = BTreeSet::new();
    for change in &plan.changes {
        match plan.operation {
            Operation::Create => {
                if change.object_id.is_some() || change.base.is_some() || change.values.is_empty() {
                    return Err(Error::refused(format!("A create gives values only (no ObjectId or base). {NOTHING}")));
                }
            }
            Operation::Update | Operation::Delete => {
                let id = identity(object, change)?;
                if !seen.insert(id.clone()) {
                    return Err(Error::refused(format!("The plan changes {} {id} twice. {NOTHING}", object.name)));
                }
                if change.base.as_ref().is_none_or(ObjectRow::is_empty) {
                    return Err(Error::refused(format!("Give each object as it was read (its base). {NOTHING}")));
                }
                if (plan.operation == Operation::Delete) != change.values.is_empty() {
                    return Err(Error::refused(format!("An update sets values; a delete sets none. {NOTHING}")));
                }
            }
        }
        for field in change.values.keys() {
            super::contract::check_field(field)?;
            if object.column(field).is_none() {
                return Err(Error::refused(format!("{}.{field} is not a field SAM maps. {NOTHING}", object.name)));
            }
            let managed = Some(field.as_str()) == object.revision_field || (plan.operation != Operation::Create && object.key_fields.contains(&field.as_str()));
            if managed {
                return Err(Error::refused(format!("{}.{field} is set by EPPM, not by a change. {NOTHING}", object.name)));
            }
        }
    }
    Ok(())
}

/// True when the object is named by one ObjectId.
fn single_key(object: &BusinessObject) -> bool {
    object.key_fields == ["ObjectId"]
}

/// The object a change names: its ObjectId, or `Field=value,...` for a multi-part key. Every key
/// value must be a whole number.
fn identity(object: &BusinessObject, change: &Change) -> Result<String, Error> {
    if single_key(object) {
        let id = change.object_id.as_deref().ok_or_else(|| Error::refused(format!("Name the ObjectId of each object to change. {NOTHING}")))?;
        id.parse::<i64>().map_err(|_| Error::refused(format!("ObjectId {id} is not a whole number. {NOTHING}")))?;
        return Ok(id.to_owned());
    }
    let source = if change.key.is_empty() { &change.values } else { &change.key };
    object
.key_fields
.iter()
.map(|field| {
            let value = source.get(*field).cloned().flatten().ok_or_else(|| Error::refused(format!("Give {}'s key field {field}. {NOTHING}", object.name)))?;
            value.parse::<i64>().map_err(|_| Error::refused(format!("{field} {value} is not a whole number. {NOTHING}")))?;
            Ok(format!("{field}={value}"))
        })
.collect::<Result<Vec<_>, Error>>()
.map(|parts| parts.join(","))
}

/// The identity of a row as read.
fn row_identity(object: &BusinessObject, row: &ObjectRow) -> Option<String> {
    if single_key(object) {
        return row.get("ObjectId").cloned().flatten();
    }
    object.key_fields.iter().map(|field| row.get(*field).cloned().flatten().map(|value| format!("{field}={value}"))).collect::<Option<Vec<_>>>().map(|parts| parts.join(","))
}

/// The current rows of the objects the changes name, by identity. ObjectId objects are read in
/// one request; multi-part keys one object per request.
fn read_current(remote: &mut dyn Remote, object: &BusinessObject, changes: &[&Change], fields: &BTreeSet<String>) -> Result<BTreeMap<String, ObjectRow>, Error> {
    if single_key(object) {
        let ids: Vec<String> = changes.iter().filter_map(|change| change.object_id.clone()).collect();
        return read_by_ids(remote, object, &ids, fields);
    }
    let mut fields: BTreeSet<String> = fields.clone();
    fields.extend(object.key_fields.iter().map(|field| (*field).to_owned()));
    let mut found = BTreeMap::new();
    for change in changes {
        let source = if change.key.is_empty() { &change.values } else { &change.key };
        let parts = object
.key_fields
.iter()
.map(|field| {
                let value = source.get(*field).cloned().flatten().and_then(|v| v.parse::<i64>().ok());
                value.map(|value| Filter::eq(field, Literal::Integer(value))).ok_or_else(|| Error::refused(format!("Give {}'s key field {field}. {NOTHING}", object.name)))
            })
.collect::<Result<Vec<_>, Error>>()?;
        let request = ReadRequest { object: object.name.into(), fields: fields.iter().cloned().collect(), filter: Some(Filter::And { all: parts }), order_by: None };
        for row in remote.read(&request)? {
            if let Some(id) = row_identity(object, &row) {
                found.insert(id, row);
            }
        }
    }
    Ok(found)
}

fn ids_filter(ids: &[String]) -> Result<Filter, Error> {
    let values = ids.iter().map(|id| id.parse::<i64>().map_err(|_| Error::refused(format!("ObjectId {id} is not a whole number")))).collect::<Result<Vec<_>, _>>()?;
    Ok(Filter::In { field: "ObjectId".into(), values })
}

fn read_by_ids(remote: &mut dyn Remote, object: &BusinessObject, ids: &[String], fields: &BTreeSet<String>) -> Result<BTreeMap<String, ObjectRow>, Error> {
    if ids.is_empty() {
        return Ok(BTreeMap::new());
    }
    let mut fields: BTreeSet<String> = fields.clone();
    fields.insert("ObjectId".into());
    let request = ReadRequest { object: object.name.into(), fields: fields.into_iter().collect(), filter: Some(ids_filter(ids)?), order_by: Some("ObjectId".into()) };
    let rows = remote.read(&request)?;
    Ok(rows.into_iter().filter_map(|row| row.get("ObjectId").cloned().flatten().map(|id| (id, row))).collect())
}

/// The signed-in user's User and UserOBS rows plus the touched projects, fingerprinted.
fn access(remote: &mut dyn Remote, projects: &[String]) -> Result<(String, Vec<ObjectRow>), Error> {
    let login = remote.login_name().to_owned();
    let users = remote.read(&ReadRequest {
        object: "User".into(),
        fields: ["ObjectId", "Name", "GlobalProfileObjectId", "AllResourceAccessFlag", "LastUpdateDate"].map(str::to_owned).to_vec(),
        filter: Some(Filter::eq("Name", Literal::Text(login.clone()))),
        order_by: None,
    })?;
    let [user] = users.as_slice() else {
        return Err(Error::refused(format!("The EPPM user {login} is not exactly one visible User. {NOTHING}")));
    };
    let user_id = user.get("ObjectId").cloned().flatten().and_then(|id| id.parse::<i64>().ok()).ok_or_else(|| Error::refused(format!("The EPPM user {login} has no ObjectId. {NOTHING}")))?;
    let obs = remote.read(&ReadRequest {
        object: "UserOBS".into(),
        fields: ["UserObjectId", "OBSObjectId", "ProjectProfileObjectId", "LastUpdateDate"].map(str::to_owned).to_vec(),
        filter: Some(Filter::eq("UserObjectId", Literal::Integer(user_id))),
        order_by: Some("OBSObjectId".into()),
    })?;
    let project_rows = if projects.is_empty() {
        Vec::new()
    } else {
        let rows = remote.read(&ReadRequest {
            object: "Project".into(),
            fields: ["ObjectId", "Id", "CheckOutStatus", "LastUpdateDate"].map(str::to_owned).to_vec(),
            filter: Some(ids_filter(projects)?),
            order_by: Some("ObjectId".into()),
        })?;
        for id in projects {
            let row = rows.iter().find(|row| row.get("ObjectId").and_then(Option::as_deref) == Some(id.as_str()));
            let Some(row) = row else {
                return Err(Error::refused(format!("Project {id} is not visible to {login} (deleted, or access was removed). {NOTHING}")));
            };
            if matches!(row.get("CheckOutStatus").and_then(Option::as_deref), Some("true" | "Y" | "1")) {
                return Err(Error::refused(format!("Project {id} is checked out elsewhere. {NOTHING}")));
            }
        }
        rows
    };
    Ok((digest(&(user, &obs, &project_rows))?, project_rows))
}

fn projects_of(object: &BusinessObject, rows: &[&ObjectRow]) -> Vec<String> {
    let Some(field) = object.project_field else { return Vec::new() };
    let mut projects: BTreeSet<String> = BTreeSet::new();
    for row in rows {
        if let Some(Some(id)) = row.get(field) {
            projects.insert(id.clone());
        }
    }
    projects.into_iter().collect()
}

/// Step 1: what the plan would change, read live from EPPM. Nothing is sent that changes state.
pub fn preview(remote: &mut dyn Remote, plan: &Plan) -> Result<Preview, Error> {
    let object = business_object(&plan.object)?;
    validate(plan, object)?;
    let mut fields: BTreeSet<String> = object.key_fields.iter().map(|field| (*field).to_owned()).collect();
    fields.extend(object.revision_field.map(str::to_owned));
    fields.extend(object.project_field.map(str::to_owned));
    for change in &plan.changes {
        fields.extend(change.values.keys().cloned());
        fields.extend(change.base.iter().flat_map(|base| base.keys().cloned()));
    }
    let named: Vec<&Change> = if plan.operation == Operation::Create { Vec::new() } else { plan.changes.iter().collect() };
    let current = read_current(remote, object, &named, &fields)?;
    let mut rows = Vec::new();
    for change in &plan.changes {
        rows.push(row_preview(object, plan.operation, change, &current)?);
    }
    let touched: Vec<&ObjectRow> = rows.iter().flat_map(|row| row.before.iter().chain(row.after.iter())).collect();
    let projects = projects_of(object, &touched);
    let (access_sha256, project_rows) = access(remote, &projects)?;
    let actor = remote.login_name().to_owned();
    let sha256 = digest(&(&actor, object.name, plan.operation, &access_sha256, &project_rows, &rows))?;
    Ok(Preview { provider: remote.kind(), actor, object: object.name.to_owned(), operation: plan.operation, projects: project_rows, access_sha256, rows, sha256 })
}

fn row_preview(object: &BusinessObject, operation: Operation, change: &Change, current: &BTreeMap<String, ObjectRow>) -> Result<RowPreview, Error> {
    if operation == Operation::Create {
        return Ok(RowPreview { object_id: None, before: None, after: Some(change.values.clone()) });
    }
    let id = identity(object, change)?;
    let now = current.get(&id).ok_or_else(|| Error::refused(format!("{} {id} is not visible: it was deleted or access was removed. {NOTHING}", object.name)))?;
    let base = change.base.as_ref().expect("validated");
    for (field, value) in base {
        let stored = now.get(field).ok_or_else(|| Error::refused(format!("{}.{field} is not a field EPPM returned. {NOTHING}", object.name)))?;
        if stored.as_deref().map(str::trim) != value.as_deref().map(str::trim) {
            return Err(Error::refused(format!("{} {id}: {field} changed since it was read. Reopen and review again. {NOTHING}", object.name)));
        }
    }
    if let Some(revision) = object.revision_field
        && now.contains_key(revision)
        && !base.contains_key(revision)
    {
        return Err(Error::refused(format!("{} {id}: the base must include {revision}, so a change by anyone else is caught. {NOTHING}", object.name)));
    }
    let after = match operation {
        Operation::Delete => None,
        _ => {
            let mut after = now.clone();
            after.extend(change.values.clone());
            Some(after)
        }
    };
    Ok(RowPreview { object_id: Some(id), before: Some(now.clone()), after })
}

/// Step 2: apply the plan only if it still produces the reviewed Preview, then read it back.
pub fn commit(remote: &mut dyn Remote, plan: &Plan, reviewed_sha256: &str) -> Result<Receipt, Error> {
    let preview = preview(remote, plan)?;
    if preview.sha256 != reviewed_sha256 {
        return Err(Error::refused(format!("The reviewed Preview no longer matches EPPM. {NOTHING} Preview again.")));
    }
    let object = business_object(&plan.object)?;
    let request: Vec<ObjectRow> = plan
.changes
.iter()
.map(|change| {
            let mut row = change.values.clone();
            if let Some(id) = &change.object_id {
                row.insert("ObjectId".into(), Some(id.clone()));
            }
            row.extend(change.key.clone());
            row
        })
.collect();
    let sent = remote.write(object.name, plan.operation, &request);
    let (ids, provider_error, indeterminate) = match sent {
        Ok(created) if plan.operation == Operation::Create && single_key(object) => (created, None, false),
        Ok(_) => (Vec::new(), None, false),
        Err(error) => (Vec::new(), Some(error.to_string()), error.indeterminate()),
    };
    let fields: BTreeSet<String> = preview.rows.iter().flat_map(|row| row.after.iter().chain(row.before.iter()).flat_map(|r| r.keys().cloned())).collect();
    // ObjectId creates read back by the new ObjectIds; everything else by the identities it names.
    let created: Vec<Change> = ids.iter().map(|id| Change { object_id: Some(id.clone()), key: ObjectRow::new(), values: ObjectRow::new(), base: None }).collect();
    let named: Vec<&Change> = if plan.operation == Operation::Create && single_key(object) { created.iter().collect() } else { plan.changes.iter().collect() };
    let stored = if plan.operation == Operation::Create && single_key(object) && ids.is_empty() {
        Ok(BTreeMap::new())
    } else {
        read_current(remote, object, &named, &fields)
    };
    let created_identity = |index: usize| -> Option<String> {
        if single_key(object) { ids.get(index).cloned() } else { identity(object, &plan.changes[index]).ok() }
    };
    let mut rows = Vec::new();
    for (index, row) in preview.rows.iter().enumerate() {
        let id = row.object_id.clone().or_else(|| created_identity(index));
        let found = match (&stored, &id) {
            (Ok(stored), Some(id)) => Some(stored.get(id).cloned()),
            _ => None,
        };
        let outcome = match (found.as_ref(), &row.after) {
            (None, _) => RowOutcome::Unread,
            (Some(None), None) => RowOutcome::Confirmed,
            (Some(None), Some(_)) => RowOutcome::Missing,
            (Some(Some(_)), None) => RowOutcome::Differs,
            (Some(Some(now)), Some(after)) => {
                let written = &plan.changes[index].values;
                let same = written.iter().all(|(field, value)| now.get(field).map(|v| v.as_deref().map(str::trim)) == Some(value.as_deref().map(str::trim)));
                let untouched = plan.operation == Operation::Create
                    || after.iter().filter(|(field, _)| !written.contains_key(*field) && Some(field.as_str()) != object.revision_field).all(|(field, value)| now.get(field) == Some(value));
                if same && untouched { RowOutcome::Confirmed } else { RowOutcome::Differs }
            }
        };
        rows.push(RowReceipt { object_id: id, outcome, stored: found.flatten() });
    }
    let all = |outcome: RowOutcome| rows.iter().all(|row| row.outcome == outcome);
    let unchanged = rows.iter().zip(&preview.rows).all(|(receipt, row)| receipt.stored.as_ref() == row.before.as_ref());
    let outcome = if indeterminate {
        Outcome::Indeterminate
    } else if provider_error.is_some() && unchanged {
        Outcome::NotApplied
    } else if all(RowOutcome::Confirmed) && provider_error.is_none() {
        Outcome::Applied
    } else {
        Outcome::PartlyApplied
    };
    let next = match outcome {
        Outcome::Applied => "Done. Reopen the project to see the saved values.".to_owned(),
        Outcome::NotApplied => "EPPM refused the change and nothing changed. Read the provider error, fix the cause and Preview again.".to_owned(),
        Outcome::PartlyApplied => "Some objects differ from the reviewed result. Reopen them, compare, and Preview a correction; do not repeat this plan.".to_owned(),
        Outcome::Indeterminate => if plan.operation == Operation::Create {
            "EPPM did not answer after the request left. Search for the new objects before trying again: repeating a create can add them twice.".to_owned()
        } else {
            "EPPM did not answer after the request left. Preview again: if the change was applied the Preview shows the objects as changed and refuses the old plan.".to_owned()
        },
    };
    Ok(Receipt { provider: preview.provider, reviewed_sha256: reviewed_sha256.to_owned(), outcome, rows, provider_error, next })
}

#[derive(Clone, Debug, Serialize)]
pub struct JobPreview {
    pub provider: ProviderKind,
    pub actor: String,
    pub job: String,
    pub projects: Vec<ObjectRow>,
    pub parameters: ObjectRow,
    pub access_sha256: String,
    pub sha256: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct JobCommit {
    pub reviewed_sha256: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub receipt: Option<JobReceipt>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider_error: Option<String>,
    pub indeterminate: bool,
}

/// Job submission, step 1: the projects it will change, as they are now.
pub fn preview_job(remote: &mut dyn Remote, plan: &JobPlan) -> Result<JobPreview, Error> {
    super::contract::check_field(&plan.job)?;
    if plan.projects.is_empty() {
        return Err(Error::refused(format!("Name at least one project for the job. {NOTHING}")));
    }
    let (access_sha256, projects) = access(remote, &plan.projects)?;
    let actor = remote.login_name().to_owned();
    let sha256 = digest(&(&actor, &plan.job, &plan.parameters, &access_sha256, &projects))?;
    Ok(JobPreview { provider: remote.kind(), actor, job: plan.job.clone(), projects, parameters: plan.parameters.clone(), access_sha256, sha256 })
}

/// Job submission, step 2: submit only if nothing changed since the reviewed Preview.
pub fn commit_job(remote: &mut dyn Remote, plan: &JobPlan, reviewed_sha256: &str) -> Result<JobCommit, Error> {
    let preview = preview_job(remote, plan)?;
    if preview.sha256 != reviewed_sha256 {
        return Err(Error::refused(format!("The reviewed job Preview no longer matches EPPM. {NOTHING} Preview again.")));
    }
    Ok(match remote.job(plan) {
        Ok(receipt) => JobCommit { reviewed_sha256: reviewed_sha256.into(), receipt: Some(receipt), provider_error: None, indeterminate: false },
        Err(error) => JobCommit { reviewed_sha256: reviewed_sha256.into(), receipt: None, indeterminate: error.indeterminate(), provider_error: Some(error.to_string()) },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::eppm::contract::TransportError;

    /// An in-memory provider: objects by name and ObjectId, with switches for the failures.
    #[derive(Default)]
    struct Fake {
        tables: BTreeMap<String, BTreeMap<String, ObjectRow>>,
        writes: usize,
        lose_answer: bool,
        change_on_write: Option<(String, String)>,
        next_id: i64,
    }

    fn row(pairs: &[(&str, &str)]) -> ObjectRow {
        pairs.iter().map(|(k, v)| ((*k).to_owned(), Some((*v).to_owned()))).collect()
    }

    impl Fake {
        fn seeded() -> Self {
            let mut fake = Self { next_id: 100, ..Self::default() };
            fake.put("User", "1", row(&[("ObjectId", "1"), ("Name", "ann"), ("GlobalProfileObjectId", "3"), ("AllResourceAccessFlag", "false"), ("LastUpdateDate", "t0")]));
            fake.put("UserOBS", "1", row(&[("UserObjectId", "1"), ("OBSObjectId", "9"), ("ProjectProfileObjectId", "4"), ("LastUpdateDate", "t0")]));
            fake.put("Project", "5", row(&[("ObjectId", "5"), ("Id", "P"), ("CheckOutStatus", "false"), ("LastUpdateDate", "t0")]));
            fake.put("Activity", "7", row(&[("ObjectId", "7"), ("ProjectObjectId", "5"), ("Name", "Pour"), ("LastUpdateDate", "t1")]));
            fake
        }

        fn put(&mut self, object: &str, id: &str, row: ObjectRow) {
            self.tables.entry(object.into()).or_default().insert(id.into(), row);
        }

        fn matches(filter: &Option<Filter>, row: &ObjectRow) -> bool {
            match filter {
                None => true,
                Some(Filter::In { field, values }) => row.get(field).and_then(Option::as_deref).and_then(|v| v.parse::<i64>().ok()).is_some_and(|v| values.contains(&v)),
                Some(Filter::Eq { field, value }) => {
                    let wanted = match value {
                        Literal::Integer(n) => n.to_string(),
                        Literal::Text(text) => text.clone(),
                    };
                    row.get(field).and_then(Option::as_deref) == Some(wanted.as_str())
                }
                Some(Filter::And { all }) => all.iter().all(|part| Self::matches(&Some(part.clone()), row)),
                Some(_) => false,
            }
        }
    }

    impl Remote for Fake {
        fn kind(&self) -> ProviderKind {
            ProviderKind::Rest
        }

        fn login_name(&self) -> &str {
            "ann"
        }

        fn read(&mut self, request: &ReadRequest) -> Result<Vec<ObjectRow>, Error> {
            Ok(self.tables.get(&request.object).map(|rows| rows.values().filter(|row| Self::matches(&request.filter, row)).cloned().collect()).unwrap_or_default())
        }

        fn write(&mut self, object: &str, operation: Operation, rows: &[ObjectRow]) -> Result<Vec<String>, Error> {
            self.writes += 1;
            let mut ids = Vec::new();
            for row in rows {
                match operation {
                    Operation::Create => {
                        self.next_id += 1;
                        let id = self.next_id.to_string();
                        let mut stored = row.clone();
                        stored.insert("ObjectId".into(), Some(id.clone()));
                        self.put(object, &id, stored);
                        ids.push(id);
                    }
                    Operation::Update => {
                        let id = row.get("ObjectId").cloned().flatten().unwrap_or_else(|| {
                            format!("{}:{}", row["TimesheetPeriodObjectId"].clone().unwrap(), row["ResourceObjectId"].clone().unwrap())
                        });
                        let stored = self.tables.get_mut(object).unwrap().get_mut(&id).unwrap();
                        stored.extend(row.clone());
                        stored.insert("LastUpdateDate".into(), Some("t2".into()));
                    }
                    Operation::Delete => {
                        let id = row["ObjectId"].clone().unwrap();
                        self.tables.get_mut(object).unwrap().remove(&id);
                    }
                }
            }
            if let Some((field, value)) = self.change_on_write.clone() {
                self.tables.get_mut(object).unwrap().get_mut("7").unwrap().insert(field, Some(value));
            }
            if self.lose_answer {
                return Err(TransportError::Indeterminate("timed out".into()).into());
            }
            Ok(ids)
        }

        fn job(&mut self, _plan: &JobPlan) -> Result<JobReceipt, Error> {
            self.writes += 1;
            Ok(JobReceipt { job_id: Some("J1".into()), status: Some("Running".into()) })
        }
    }

    fn rename() -> Plan {
        Plan {
            object: "Activity".into(),
            operation: Operation::Update,
            changes: vec![Change {
                object_id: Some("7".into()),
                key: ObjectRow::new(),
                values: row(&[("Name", "Pour slab")]),
                base: Some(row(&[("Name", "Pour"), ("LastUpdateDate", "t1")])),
            }],
        }
    }

    #[test]
    fn preview_then_commit_applies_and_reads_back() {
        let mut fake = Fake::seeded();
        let preview = preview(&mut fake, &rename()).unwrap();
        assert_eq!(preview.rows[0].after.as_ref().unwrap()["Name"].as_deref(), Some("Pour slab"));
        let receipt = commit(&mut fake, &rename(), &preview.sha256).unwrap();
        assert_eq!(receipt.outcome, Outcome::Applied);
        assert_eq!(fake.writes, 1);
    }

    #[test]
    fn mismatch_stale_and_lost_permission_write_nothing() {
        let mut fake = Fake::seeded();
        let reviewed = preview(&mut fake, &rename()).unwrap().sha256;
        assert!(commit(&mut fake, &rename(), "not-the-reviewed-digest").is_err());

        fake.put("Activity", "7", row(&[("ObjectId", "7"), ("ProjectObjectId", "5"), ("Name", "Pour"), ("LastUpdateDate", "t9")]));
        assert!(commit(&mut fake, &rename(), &reviewed).is_err(), "stale revision");

        let mut fake = Fake::seeded();
        let reviewed = preview(&mut fake, &rename()).unwrap().sha256;
        fake.tables.get_mut("UserOBS").unwrap().clear();
        assert!(commit(&mut fake, &rename(), &reviewed).is_err(), "lost OBS access");

        let mut fake = Fake::seeded();
        let reviewed = preview(&mut fake, &rename()).unwrap().sha256;
        fake.put("Project", "5", row(&[("ObjectId", "5"), ("Id", "P"), ("CheckOutStatus", "true"), ("LastUpdateDate", "t0")]));
        assert!(commit(&mut fake, &rename(), &reviewed).is_err(), "checked out");
        assert_eq!(fake.writes, 0);
    }

    #[test]
    fn readback_reports_differences_and_lost_answers() {
        let mut fake = Fake::seeded();
        let reviewed = preview(&mut fake, &rename()).unwrap().sha256;
        fake.change_on_write = Some(("Name".into(), "Something else".into()));
        assert_eq!(commit(&mut fake, &rename(), &reviewed).unwrap().outcome, Outcome::PartlyApplied);

        let mut fake = Fake::seeded();
        let reviewed = preview(&mut fake, &rename()).unwrap().sha256;
        fake.lose_answer = true;
        let receipt = commit(&mut fake, &rename(), &reviewed).unwrap();
        assert_eq!(receipt.outcome, Outcome::Indeterminate);
        assert!(preview(&mut fake, &rename()).is_err(), "the applied change makes the old plan stale");
    }

    #[test]
    fn plans_are_validated_before_any_read() {
        let mut fake = Fake::seeded();
        let mut plan = rename();
        plan.changes[0].values = row(&[("LastUpdateDate", "t3")]);
        assert!(preview(&mut fake, &plan).is_err());
        plan.object = "User".into();
        assert!(preview(&mut fake, &plan).is_err(), "read-only object");
        let create = Plan { object: "Activity".into(), operation: Operation::Create, changes: vec![Change { object_id: None, key: ObjectRow::new(), values: row(&[("Name", "New"), ("ProjectObjectId", "5")]), base: None }] };
        let reviewed = preview(&mut fake, &create).unwrap().sha256;
        assert_eq!(commit(&mut fake, &create, &reviewed).unwrap().outcome, Outcome::Applied);
    }

    #[test]
    fn multi_part_keys_review_timesheets() {
        let mut fake = Fake::seeded();
        fake.put("Timesheet", "3:8", row(&[("TimesheetPeriodObjectId", "3"), ("ResourceObjectId", "8"), ("Status", "Submitted"), ("LastUpdateDate", "t1")]));
        let plan = Plan {
            object: "Timesheet".into(),
            operation: Operation::Update,
            changes: vec![Change {
                object_id: None,
                key: row(&[("TimesheetPeriodObjectId", "3"), ("ResourceObjectId", "8")]),
                values: row(&[("Status", "Approved")]),
                base: Some(row(&[("Status", "Submitted"), ("LastUpdateDate", "t1")])),
            }],
        };
        let reviewed = preview(&mut fake, &plan).unwrap().sha256;
        assert_eq!(commit(&mut fake, &plan, &reviewed).unwrap().outcome, Outcome::Applied);
        let mut missing = plan.clone();
        missing.changes[0].key.remove("ResourceObjectId");
        assert!(preview(&mut fake, &missing).is_err());
    }

    #[test]
    fn jobs_are_reviewed_against_their_projects() {
        let mut fake = Fake::seeded();
        let plan = JobPlan { job: "Schedule".into(), projects: vec!["5".into()], parameters: ObjectRow::new() };
        let reviewed = preview_job(&mut fake, &plan).unwrap().sha256;
        fake.put("Project", "5", row(&[("ObjectId", "5"), ("Id", "P"), ("CheckOutStatus", "false"), ("LastUpdateDate", "t8")]));
        assert!(commit_job(&mut fake, &plan, &reviewed).is_err());
        let reviewed = preview_job(&mut fake, &plan).unwrap().sha256;
        assert_eq!(commit_job(&mut fake, &plan, &reviewed).unwrap().receipt.unwrap().job_id.as_deref(), Some("J1"));
    }
}
