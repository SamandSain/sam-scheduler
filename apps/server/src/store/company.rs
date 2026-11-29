//! Company definitions and their revision-checked project projections.
mod calendar_lifecycle;
mod code_copy;

use super::{
    Account, Store, eps,
    migration::{
        BATCH_LOCK, ProjectReceipt, check_project_receipts, identity, invalid, lock_head,
        project_error, project_receipt, record_reviewed_receipt, reviewed_receipt, save_admin_edit,
    },
};
use crate::error::Failure;
use sam_commands::{Command, Session};
use sam_domain::{
    activity_codes::ActivityCode,
    activity_udf::Definition,
    schedule::Calendar,
    workspace::LocalResource,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use tokio_postgres::{IsolationLevel, Transaction};

pub(crate) async fn authorize_company_actor(tx: &Transaction<'_>, actor: Option<&Account>, lock: bool) -> Result<(), Failure> {
    let Some(actor) = actor else { return Ok(()) }; // Local server CLI uses the operator's database authority.
    if lock {
        tx.query_one("SELECT pg_advisory_xact_lock_shared($1)", &[&crate::global_security::LOCK]).await?;
    }
    // A3: the active service token or password session is checked and locked by authorize_admin.
    crate::authz::authorize_admin(tx, actor, lock).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    source_namespace: String,
    batch_id: String,
    expected_revision: i64,
    object: Option<CompanyObject>,
    copy: Option<CompanyCalendarCopy>,
    projects: Vec<Projection>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CompanyCalendarCopy {
    calendar_id: String,
    source: sam_commands::calendars::CopySource,
    destination_type: sam_domain::calendars::CalendarType,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BatchRequest {
    source_namespace: String,
    batch_id: String,
    objects: Vec<ObjectChange>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ObjectChange {
    expected_revision: i64,
    object: CompanyObject,
    projects: Vec<Projection>,
    eps_scope: Option<EpsScope>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EpsScope {
    owner_source_id: String,
    expected_revision: i64,
}

#[derive(Deserialize)]
#[serde(tag = "kind", content = "definition", rename_all = "snake_case", deny_unknown_fields)]
enum CompanyObject {
    Calendar(Calendar),
    Resource(LocalResource),
    ActivityCode(ActivityCode),
    ActivityUdf(Definition),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Projection {
    project_id: String,
    local_id: String,
    expected_revision: i64,
    expected_target: Option<TargetPin>,
    #[serde(default)]
    activity_edits: Vec<Command>,
}

#[derive(Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct TargetPin {
    source_project_id: String,
    state_sha256: String,
}

impl Projection {
    fn check_target(&self, source: &str, revision: i64, bytes: &[u8]) -> Result<(), Failure> {
        if revision != self.expected_revision {
            return Err(project_error(&self.project_id,
                format!("Expected revision {}, current revision {revision}.", self.expected_revision)));
        }
        if let Some(expected) = &self.expected_target
            && (expected.source_project_id != source || expected.state_sha256 != sam_domain::sha256(bytes))
        {
            return Err(project_error(&self.project_id, "The reviewed source identity or saved state changed."));
        }
        Ok(())
    }
}

#[derive(Deserialize, Serialize)]
struct Receipt {
    source_namespace: String,
    batch_id: String,
    kind: String,
    source_id: String,
    company_revision: i64,
    projects: Vec<ProjectReceipt>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    copied_calendar: Option<Calendar>,
}

#[derive(Serialize)]
pub(crate) struct CompanyResult {
    repeated: bool,
    receipt: Receipt,
}

#[derive(Serialize)]
pub(crate) struct CalendarPreview {
    result: CompanyResult,
    preview_sha256: String,
}

fn object_identity(reviewed: &[u8], receipt: &Receipt) -> Result<String, Failure> {
    let version = if receipt.kind == "resource" { "sam-company-resource-review-v1" } else { "sam-company-calendar-review-v1" };
    let bytes = serde_json::to_vec(&(version, format!("{:x}", Sha256::digest(reviewed)), receipt))?;
    Ok(format!("{:x}", Sha256::digest(bytes)))
}

#[derive(Deserialize, Serialize)]
struct ObjectReceipt {
    kind: String,
    source_id: String,
    company_revision: i64,
}

#[derive(Deserialize, Serialize)]
struct BatchReceipt {
    source_namespace: String,
    batch_id: String,
    objects: Vec<ObjectReceipt>,
    projects: Vec<ProjectReceipt>,
}

#[derive(Serialize)]
pub(crate) struct CompanyBatchResult {
    repeated: bool,
    receipt: BatchReceipt,
}

struct StagedProject {
    source_id: String,
    original: Vec<u8>,
    session: Session,
}

impl Store {
    pub(crate) async fn company_calendars(&self, actor: Option<&Account>, namespace: &str) -> Result<Value, Failure> {
        let mut client = self.pool.get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        authorize_company_actor(&tx, actor, false).await?;
        let row = tx.query_one(
            "SELECT coalesce(jsonb_agg(jsonb_build_object(
                'calendar_id', o.source_id, 'revision', o.revision, 'calendar', o.definition,
                'targets', coalesce((SELECT jsonb_agg(jsonb_build_object(
                    'project_id', b.project_id, 'local_id', b.local_id, 'expected_revision', p.head_revision)
                    ORDER BY b.project_id)
                    FROM sam_company_projections b JOIN sam_projects p USING(project_id)
                    WHERE (b.source_namespace, b.kind, b.source_id) = (o.source_namespace, o.kind, o.source_id)
), '[]'::jsonb)
) ORDER BY o.source_id), '[]'::jsonb)
            FROM sam_company_objects o WHERE o.source_namespace = $1 AND o.kind = 'calendar' AND NOT o.retired",
            &[&namespace],
).await?;
        tx.commit().await?;
        Ok(row.get(0))
    }

    pub(crate) async fn check_company_fields(&self, reviewed: &[u8]) -> Result<(), Failure> {
        let request: BatchRequest = serde_json::from_slice(reviewed)?;
        let expected = request.validate()?;
        let mut client = self.pool.get().await?;
        let tx = client.build_transaction().read_only(true)
.isolation_level(IsolationLevel::RepeatableRead).start().await?;
        for entry in expected.values() {
            if entry.expected_target.is_none() {
                return Err(project_error(&entry.project_id, "A checked field batch requires source and state pins."));
            }
            let row = tx.query_opt(
                "SELECT m.source_id, p.head_revision, r.state_payload
                 FROM sam_migration_projects m
                 JOIN sam_projects p ON p.project_id = m.project_id
                 JOIN sam_project_revisions r ON r.project_id = p.project_id AND r.revision = p.head_revision
                 WHERE m.source_namespace = $1 AND m.project_id = $2",
                &[&request.source_namespace, &entry.project_id],
).await?.ok_or_else(|| project_error(&entry.project_id, "The destination is not mapped in this migration namespace."))?;
            let payload = super::xer_sources::materialize(&*tx, row.get(2)).await?;
            entry.check_target(row.get(0), row.get(1), &payload)?;
        }
        for change in &request.objects {
            let (kind, id) = change.object.identity();
            let row = tx.query_opt(
                "SELECT revision FROM sam_company_objects WHERE source_namespace = $1 AND kind = $2 AND source_id = $3",
                &[&request.source_namespace, &kind, &id],
).await?;
            let current = row.map_or(0, |row| row.get(0));
            check_object_revision(id, change.expected_revision, current)?;
        }
        check_eps_scopes(&tx, &request.source_namespace, &request.objects).await?;
        tx.commit().await?;
        Ok(())
    }

    pub(crate) async fn apply_company_object(&self, reviewed: &[u8]) -> Result<CompanyResult, Failure> {
        Ok(self.review_company_object(reviewed, None, false, None, None).await?.result)
    }

    pub(crate) async fn preview_company_calendar(&self, actor: Option<&Account>, reviewed: &[u8]) -> Result<Value, Failure> {
        self.review_calendar(actor, reviewed, None).await
    }

    pub(crate) async fn commit_company_calendar(&self, actor: Option<&Account>, reviewed: &[u8], approval: &str) -> Result<Value, Failure> {
        self.review_calendar(actor, reviewed, Some(approval)).await
    }

    pub(crate) async fn preview_company_resource(&self, actor: Option<&Account>, reviewed: &[u8]) -> Result<CalendarPreview, Failure> {
        self.review_company_object(reviewed, None, true, Some("resource"), actor).await
    }

    pub(crate) async fn commit_company_resource(&self, actor: Option<&Account>, reviewed: &[u8], approval: &str) -> Result<CalendarPreview, Failure> {
        self.review_company_object(reviewed, Some(approval), false, Some("resource"), actor).await
    }

    async fn review_calendar(&self, actor: Option<&Account>, reviewed: &[u8], approval: Option<&str>) -> Result<Value, Failure> {
        let body: Value = sam_domain::strict_json::parse(reviewed).map_err(Failure::Invalid)?;
        if body.get("operation").is_some() {
            let request = serde_json::from_value(body).map_err(|error| invalid(error.to_string()))?;
            return self.review_calendar_lifecycle(actor, &request, approval).await;
        }
        Ok(serde_json::to_value(
            self.review_company_object(reviewed, approval, approval.is_none(), Some("calendar"), actor).await?
)?)
    }

    /// One reviewed route for a single company object. `expected_kind` pins the calendar or
    /// resource review routes;
    /// `None` is the general apply-company-object path, which refuses resources.
    async fn review_company_object(
        &self, reviewed: &[u8], approval: Option<&str>, preview: bool, expected_kind: Option<&str>, actor: Option<&Account>,
) -> Result<CalendarPreview, Failure> {
        let calendar_only = expected_kind == Some("calendar");
        let mut request: Request = if expected_kind.is_some() {
            sam_domain::strict_json::parse(reviewed).map_err(Failure::Invalid)?
        } else { serde_json::from_slice(reviewed)? };
        use sam_domain::calendars::CalendarType;
        // A calendar copy carries no object; it always produces a calendar.
        let kind = request.object.as_ref().map_or("calendar", |object| object.identity().0);
        if let Some(expected) = expected_kind
            && kind != expected
        {
            return Err(invalid(format!("This company review route accepts only a {expected} definition.")));
        }
        if kind == "resource" {
            if expected_kind.is_none() {
                return Err(invalid("Use preview-company-resource and commit-company-resource to maintain a company resource."));
            }
            if request.projects.iter().any(|p| !p.activity_edits.is_empty()) {
                return Err(invalid("Company resource reviews accept only the resource definition and its project projections."));
            }
        }
        if calendar_only && request.projects.iter().flat_map(|p| &p.activity_edits).any(|c|
            !matches!(c, Command::AssignActivityCalendar { .. } | Command::AssignResourceCalendar { .. })) {
            return Err(invalid("Calendar reviews accept only calendar reference edits."));
        }
        let namespace = &request.source_namespace;
        let digest = Sha256::digest(reviewed);
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&BATCH_LOCK]).await?;
        authorize_company_actor(&tx, actor, true).await?;
        let (object, copied_calendar) = match (request.object, request.copy) {
            (Some(object), None) => (object, None),
            (None, Some(copy)) if calendar_only && request.projects.is_empty() && request.expected_revision == 0 => {
                let account = actor.ok_or(Failure::AdminRequired)?;
                let pin = &copy.source;
                let source = Self::calendar_source_in(&tx, account, pin).await?;
                let calendar = sam_commands::calendars::copy_definition(
                    &source, pin, &copy.calendar_id, copy.destination_type, false,
).map_err(invalid)?;
                (CompanyObject::Calendar(calendar.clone()), Some(calendar))
            }
            _ => return Err(invalid("Supply one definition, or copy into a new unbound catalog calendar.")),
        };
        if calendar_only && !matches!(&object, CompanyObject::Calendar(_)) {
            return Err(invalid("The calendar review route accepts only a calendar definition."));
        }
        if let CompanyObject::Calendar(calendar) = &object {
            if calendar.base_calendar_id.is_some() || calendar.calendar_type == Some(CalendarType::Project)
                || calendar.calendar_type == Some(CalendarType::Resource) && (!calendar_only || !request.projects.is_empty())
            {
                return Err(invalid("Catalog calendars have no base. Only Global calendars support company project bindings."));
            }
            if calendar_only && request.projects.is_empty() {
                sam_commands::calendars::validate_catalog_definition(calendar).map_err(invalid)?;
            }
        }
        request.projects.sort_by(|left, right| left.project_id.cmp(&right.project_id));
        let changes = [ObjectChange {
            expected_revision: request.expected_revision,
            object,
            projects: request.projects,
            eps_scope: None,
        }];
        let expected = validate_changes(namespace, &request.batch_id, &changes, calendar_only)?;
        check_eps_scopes(&tx, namespace, &changes).await?;
        if let Some(receipt) = reviewed_receipt::<Receipt>(&tx, namespace, &request.batch_id, &digest).await? {
            check_object_receipt(&tx, namespace, &receipt.kind, &receipt.source_id, receipt.company_revision).await?;
            check_project_receipts(&tx, &receipt.projects).await?;
            let preview_sha256 = object_identity(reviewed, &receipt)?;
            if approval.is_some_and(|a|a != preview_sha256) { return Err(invalid(format!("Company {} preview mismatch.", receipt.kind))); }
            if preview { tx.rollback().await?; } else { tx.commit().await?; }
            return Ok(CalendarPreview { result: CompanyResult { repeated: true, receipt }, preview_sha256 });
        }

        let (mut objects, projects) = stage_changes(&tx, namespace, &changes, expected).await?;
        let object = objects.pop().ok_or(Failure::Invariant("Missing company object receipt."))?;
        let receipt = Receipt {
            source_namespace: request.source_namespace,
            batch_id: request.batch_id,
            kind: object.kind,
            source_id: object.source_id,
            company_revision: object.company_revision,
            projects,
            copied_calendar,
        };
        record_reviewed_receipt(&tx, &receipt.source_namespace, &receipt.batch_id, &digest, &receipt).await?;
        let preview_sha256 = object_identity(reviewed, &receipt)?;
        if approval.is_some_and(|a|a != preview_sha256) { return Err(invalid(format!("Company {} preview mismatch.", receipt.kind))); }
        if preview {
            tx.rollback().await?;
        } else {
            // ADMINISTRATION-010: failure points on the publishing commit.
            fault_point!("pg:before-commit")?;
            tx.commit().await?;
            fault_point!("pg:after-commit")?;
        }
        Ok(CalendarPreview { result: CompanyResult { repeated: false, receipt }, preview_sha256 })
    }

    pub(crate) async fn apply_company_fields(&self, reviewed: &[u8]) -> Result<CompanyBatchResult, Failure> {
        let request: BatchRequest = serde_json::from_slice(reviewed)?;
        let expected = request.validate()?;
        let namespace = &request.source_namespace;
        let digest = Sha256::digest(reviewed);
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&BATCH_LOCK]).await?;
        check_eps_scopes(&tx, namespace, &request.objects).await?;
        if let Some(receipt) = reviewed_receipt::<BatchReceipt>(&tx, namespace, &request.batch_id, &digest).await? {
            for entry in &receipt.objects {
                check_object_receipt(&tx, namespace, &entry.kind, &entry.source_id, entry.company_revision).await?;
            }
            check_project_receipts(&tx, &receipt.projects).await?;
            tx.commit().await?;
            return Ok(CompanyBatchResult { repeated: true, receipt });
        }

        let (objects, projects) = stage_changes(&tx, namespace, &request.objects, expected).await?;
        let receipt = BatchReceipt {
            source_namespace: request.source_namespace,
            batch_id: request.batch_id,
            objects,
            projects,
        };
        record_reviewed_receipt(&tx, &receipt.source_namespace, &receipt.batch_id, &digest, &receipt).await?;
        fault_point!("pg:before-commit")?;
        tx.commit().await?;
        fault_point!("pg:after-commit")?;
        Ok(CompanyBatchResult { repeated: false, receipt })
    }
}

impl BatchRequest {
    fn validate(&self) -> Result<BTreeMap<&str, &Projection>, Failure> {
        if self.objects.iter().any(|change| !change.object.can_create_projection()) {
            return Err(invalid("A company field batch accepts activity codes and activity UDFs."));
        }
        validate_changes(&self.source_namespace, &self.batch_id, &self.objects, false)
    }
}

fn validate_changes<'a>(
    namespace: &str, batch_id: &str, changes: &'a [ObjectChange], allow_unbound: bool,
) -> Result<BTreeMap<&'a str, &'a Projection>, Failure> {
    if !identity(namespace) || !identity(batch_id) || changes.is_empty() {
        return Err(invalid("Supply a company namespace, batch ID and at least one definition."));
    }
    let mut objects = BTreeSet::new();
    let mut targets = BTreeSet::new();
    let mut expected = BTreeMap::new();
    for change in changes {
        let (kind, source) = change.object.identity();
        if !identity(source) || change.expected_revision < 0 || change.projects.is_empty() && !allow_unbound
            || !objects.insert((kind, source))
        {
            return Err(invalid("Supply unique company object IDs, nonnegative object revisions and project projections."));
        }
        if let Some(scope) = &change.eps_scope {
            if !matches!(change.object, CompanyObject::ActivityCode(_))
                || !identity(&scope.owner_source_id) || scope.expected_revision < 1
            {
                return Err(invalid("EPS scope requires an activity code, an owner node and a positive EPS directory revision."));
            }
        }
        let mut projects = BTreeSet::new();
        for entry in &change.projects {
            let project = entry.project_id.as_str();
            if !identity(project) || !identity(&entry.local_id) || entry.expected_revision < 1
                || !projects.insert(project)
                || !targets.insert((project, kind, entry.local_id.as_str()))
            {
                return Err(project_error(project, "Supply unique projections, local object IDs and positive saved revisions."));
            }
            if let Some(pin) = &entry.expected_target
                && (!identity(&pin.source_project_id) || pin.state_sha256.len() != 64
                    || !pin.state_sha256.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)))
            {
                return Err(project_error(project, "Supply the source project ID and lowercase saved state SHA-256."));
            }
            if change.eps_scope.is_some() && entry.expected_target.is_none() {
                return Err(project_error(project, "EPS-scoped projections require source and state pins."));
            }
            if let Some(prior) = expected.insert(project, entry) {
                if prior.expected_revision != entry.expected_revision {
                    return Err(project_error(project, "Company fields must pin the same saved project revision."));
                }
                if prior.expected_target != entry.expected_target {
                    return Err(project_error(project, "Company fields must pin the same source identity and saved state."));
                }
            }
            if entry.activity_edits.iter().any(|cmd| !change.object.permits_edit(&entry.local_id, cmd)) {
                return Err(project_error(project, "Only assignments or values for this bound activity definition are allowed."));
            }
        }
    }
    Ok(expected)
}

async fn check_eps_scopes(
    tx: &Transaction<'_>, namespace: &str, changes: &[ObjectChange],
) -> Result<(), Failure> {
    let directory = if changes.iter().any(|change| change.eps_scope.is_some()) {
        Some(eps::read(tx, namespace).await?)
    } else {
        None
    };
    for change in changes {
        let (kind, id) = change.object.identity();
        if kind != "activity_code" {
            continue;
        }
        let owner = change.eps_scope.as_ref().map(|scope| scope.owner_source_id.as_str());
        if let Some(row) = tx.query_opt(
            "SELECT eps_owner_source_id FROM sam_company_objects
             WHERE source_namespace = $1 AND kind = $2 AND source_id = $3",
            &[&namespace, &kind, &id],
).await? {
            let saved: Option<&str> = row.get(0);
            if saved != owner {
                return Err(invalid(format!("Company activity code {id}: the request must retain its saved EPS scope.")));
            }
        }
        if let Some(scope) = &change.eps_scope {
            let current = directory.as_ref().ok_or(Failure::Invariant("Missing EPS scope snapshot."))?;
            current.check_scope(scope.expected_revision, &scope.owner_source_id)?;
            for entry in &change.projects {
                let target = entry.expected_target.as_ref().ok_or(Failure::Invariant("Missing EPS projection target pin."))?;
                if !current.includes_project(&scope.owner_source_id, &target.source_project_id, &entry.project_id) {
                    return Err(project_error(&entry.project_id, format!(
                        "The destination is not placed at or below EPS node {} in this migration namespace.",
                        scope.owner_source_id,
)));
                }
            }
        }
    }
    Ok(())
}

fn check_object_revision(id: &str, expected: i64, current: i64) -> Result<(), Failure> {
    if current != expected {
        return Err(invalid(format!("Company object {id}: expected revision {expected}, current revision {current}.")));
    }
    Ok(())
}

async fn check_object_receipt(
    tx: &Transaction<'_>, namespace: &str, kind: &str, source_id: &str, revision: i64,
) -> Result<(), Failure> {
    if current_object(tx, namespace, kind, source_id).await?.map(|(revision, _)| revision) != Some(revision) {
        return Err(invalid("The company object changed since this batch was applied. Review its current definition."));
    }
    Ok(())
}

async fn stage_changes<'a>(
    tx: &Transaction<'_>, namespace: &str, changes: &'a [ObjectChange], expected: BTreeMap<&'a str, &'a Projection>,
) -> Result<(Vec<ObjectReceipt>, Vec<ProjectReceipt>), Failure> {
    let mut staged = BTreeMap::new();
    // Lock every target in project order before staging any field.
    for (id, pinned) in expected {
        let mapping = tx.query_opt(
            "SELECT source_id FROM sam_migration_projects WHERE source_namespace = $1 AND project_id = $2",
            &[&namespace, &id],
).await?.ok_or_else(|| project_error(id, "The destination is not mapped in this migration namespace."))?;
        let (revision, original) = lock_head(tx, id).await?;
        let source_id: String = mapping.get(0);
        pinned.check_target(&source_id, revision, &original)?;
        let session = Session::from_persisted_state(serde_json::from_slice(&original)?, revision)
.map_err(|error| project_error(id, error))?;
        staged.insert(id, StagedProject { source_id, original, session });
    }

    let mut objects = Vec::with_capacity(changes.len());
    for change in changes {
        let (kind, source_id) = change.object.identity();
        let definition = change.object.definition()?;
        let before = current_object(tx, namespace, kind, source_id).await?;
        let current = before.as_ref().map_or(0, |(revision, _)| *revision);
        check_object_revision(source_id, change.expected_revision, current)?;
        let existing = bound_projects(tx, namespace, kind, source_id).await?;
        for (project, local_id) in &existing {
            if !change.projects.iter().any(|entry| &entry.project_id == project && &entry.local_id == local_id) {
                return Err(project_error(project, format!("The reviewed request must retain company projection {local_id}.")));
            }
        }
        let changed = before.as_ref().is_none_or(|(_, prior)| prior != &definition)
            || change.projects.len() != existing.len();
        let company_revision = if changed {
            let revision = current.checked_add(1).ok_or(Failure::Invariant("Company object revisions exhausted."))?;
            let owner = change.eps_scope.as_ref().map(|scope| scope.owner_source_id.as_str());
            tx.execute(
                "INSERT INTO sam_company_objects (source_namespace, kind, source_id, revision, definition, eps_owner_source_id)
                 VALUES ($1, $2, $3, $4, $5, $6)
                 ON CONFLICT (source_namespace, kind, source_id) DO UPDATE
                   SET revision = excluded.revision, definition = excluded.definition",
                &[&namespace, &kind, &source_id, &revision, &definition, &owner],
).await?;
            revision
        } else {
            current
        };

        for projection in &change.projects {
            let project = projection.project_id.as_str();
            let already_bound = existing.contains_key(project);
            let session = &mut staged.get_mut(project)
.ok_or(Failure::Invariant("Missing staged company projection."))?.session;
            stage_projection(tx, namespace, &change.object, projection, already_bound, session).await?;
            if !already_bound {
                tx.execute(
                    "INSERT INTO sam_company_projections (project_id, kind, local_id, source_namespace, source_id)
                     VALUES ($1, $2, $3, $4, $5)",
                    &[&project, &kind, &projection.local_id, &namespace, &source_id],
).await?;
            }
        }
        objects.push(ObjectReceipt { kind: kind.into(), source_id: source_id.into(), company_revision });
    }
    let mut projects = Vec::with_capacity(staged.len());
    for (id, stage) in staged {
        let (revision, bytes) = save_admin_edit(tx, id, stage.session, stage.original).await?;
        projects.push(project_receipt(tx, stage.source_id, id.into(), revision, &bytes).await?);
    }
    Ok((objects, projects))
}

impl CompanyObject {
    fn identity(&self) -> (&'static str, &str) {
        match self {
            Self::Calendar(calendar) => ("calendar", &calendar.id),
            Self::Resource(resource) => ("resource", &resource.id),
            Self::ActivityCode(code) => ("activity_code", &code.id),
            Self::ActivityUdf(field) => ("activity_udf", &field.id),
        }
    }

    fn definition(&self) -> Result<Value, Failure> {
        Ok(match self {
            Self::Calendar(calendar) => serde_json::to_value(calendar)?,
            Self::Resource(resource) => serde_json::to_value(resource)?,
            Self::ActivityCode(code) => serde_json::to_value(code)?,
            Self::ActivityUdf(field) => serde_json::to_value(field)?,
        })
    }

    fn local_definition(&self, session: &Session, id: &str) -> Result<Option<Value>, Failure> {
        let document = session.document();
        match self {
            Self::Calendar(_) => document.input.calendar_by_id(id)
.map(serde_json::to_value),
            Self::Resource(_) => document.resource_directory.iter().find(|resource| resource.id == id)
.map(serde_json::to_value),
            Self::ActivityCode(_) => return Ok(find_local(&document.activity_code_directory, id)),
            Self::ActivityUdf(_) => return Ok(find_local(&document.activity_udf_definitions, id)),
        }.transpose().map_err(Failure::from)
    }

    async fn projected(
        &self, tx: &Transaction<'_>, namespace: &str, projection: &Projection,
) -> Result<Self, Failure> {
        Ok(match self {
            Self::Calendar(calendar) => {
                let mut local = calendar.clone();
                local.id.clone_from(&projection.local_id);
                // A projected company calendar is the project's Global calendar, so
                // project and resource calendars of the project may be based on it.
                local.calendar_type = Some(sam_domain::calendars::CalendarType::Global);
                Self::Calendar(local)
            }
            Self::Resource(resource) => {
                let mut local = resource.clone();
                local.id.clone_from(&projection.local_id);
                if let Some(calendar) = &resource.calendar_id {
                    let mapped = tx.query_opt(
                        "SELECT local_id FROM sam_company_projections WHERE source_namespace = $1
                         AND kind = 'calendar' AND source_id = $2 AND project_id = $3",
                        &[&namespace, &calendar, &projection.project_id],
).await?.ok_or_else(|| project_error(&projection.project_id,
                        format!("Company calendar {calendar} must have a local projection before the resource can use it.")))?;
                    local.calendar_id = Some(mapped.get(0));
                }
                if let Some(parent) = &resource.parent_id {
                    let mapped = tx.query_opt(
                        "SELECT local_id FROM sam_company_projections WHERE source_namespace = $1
                         AND kind = 'resource' AND source_id = $2 AND project_id = $3",
                        &[&namespace, &parent, &projection.project_id],
).await?.ok_or_else(|| project_error(&projection.project_id,
                        format!("Company parent resource {parent} must have a local projection first.")))?;
                    local.parent_id = Some(mapped.get(0));
                }
                Self::Resource(local)
            }
            Self::ActivityCode(code) => Self::ActivityCode(ActivityCode {
                id: projection.local_id.clone(), ..code.clone()
            }),
            Self::ActivityUdf(field) => Self::ActivityUdf(Definition {
                id: projection.local_id.clone(), ..field.clone()
            }),
        })
    }

    fn permits_edit(&self, local_id: &str, command: &Command) -> bool {
        match (self, command) {
            (Self::ActivityCode(_), Command::AssignActivityCode { code_id, .. } | Command::ClearActivityCode { code_id, .. }) => code_id == local_id,
            (Self::ActivityUdf(_),
                Command::SetActivityFieldText { field_id, .. } | Command::ClearActivityFieldText { field_id, .. }
                | Command::SetActivityFieldIndicator { field_id, .. } | Command::ClearActivityFieldIndicator { field_id, .. }
                | Command::SetActivityFieldInteger { field_id, .. } | Command::ClearActivityFieldInteger { field_id, .. }
                | Command::SetActivityFieldNumber { field_id, .. } | Command::ClearActivityFieldNumber { field_id, .. }
                | Command::SetActivityFieldExact { field_id, .. } | Command::ClearActivityFieldExact { field_id, .. }) => field_id == local_id,
            _ => false,
        }
    }

    fn can_create_projection(&self) -> bool {
        matches!(self, Self::Resource(_) | Self::ActivityCode(_) | Self::ActivityUdf(_))
    }

    fn apply(self, session: &mut Session, replace: bool) -> Result<(), Failure> {
        match self {
            // Company calendar projection is a reviewed route; it holds the calendar-definition authority.
            Self::Calendar(calendar) => sam_commands::calendars::apply_company_projection(session, calendar).map_err(invalid),
            Self::Resource(resource) => apply_resource(session, resource),
            // Company projection of a code or field definition is a reviewed route; it holds that family's authority.
            Self::ActivityCode(code) => sam_commands::activity_code_definitions::apply_company_projection(session, code, replace).map_err(invalid),
            Self::ActivityUdf(field) => sam_commands::activity_udf_definitions::apply_company_projection(session, field, replace).map_err(invalid),
        }
    }
}

fn find_local(rows: &[Value], id: &str) -> Option<Value> {
    rows.iter().find(|row| row.get("id").and_then(Value::as_str) == Some(id)).cloned()
}

fn execute(session: &mut Session, command: Command) -> Result<(), Failure> {
    session.execute(command).map_err(invalid)
}

fn apply_resource(session: &mut Session, new: LocalResource) -> Result<(), Failure> {
    let old = session.document().resource_directory.iter().find(|resource| resource.id == new.id);
    let changes = resource_projection_changes(old, new);
    match session.review_resource_changes(changes).map_err(invalid)? {
        sam_commands::ReviewRoute::Review(preview) => session.apply_review_preview(preview).map_err(invalid),
        sam_commands::ReviewRoute::Direct => Err(Failure::Invariant("Company resource requires a reviewed projection.")),
    }
}

fn resource_projection_changes(old: Option<&LocalResource>, new: LocalResource) -> Vec<sam_commands::resource_network::Change> {
    use sam_commands::resource_network::Change;
    let mut changes = Vec::new();
    let id = &new.id;
    let old_shift = old.and_then(|r| r.shift.as_ref());
    let old_flat = old.and_then(|r| r.flat_price_per_hour.as_ref());
    let old_dated = old.map(|r| r.dated_prices.as_slice()).unwrap_or_default();
    let old_capacity = old.and_then(|r| r.capacity_units_per_hour.as_ref());
    let old_dated_capacity = old.map(|r| r.dated_capacities.as_slice()).unwrap_or_default();
    if old_shift.is_some() && old_shift != new.shift.as_ref() {
        changes.push(Change::SetResourceShift { resource_id: id.clone(), shift: None });
    }
    // Clear modes that conflict with the requested input before establishing its type and rates.
    let clear_prices = !old_dated.is_empty() && (new.flat_price_per_hour.is_some() || new.dated_prices.is_empty());
    let old_mirrored = old_dated.iter().any(|rate| rate.max_units_per_hour.is_some());
    let new_mirrored = new.dated_prices.iter().any(|rate| rate.max_units_per_hour.is_some());
    if clear_prices {
        changes.push(Change::SetDatedResourcePrices { resource_id: id.clone(), prices: vec![] });
    }
    if old_flat.is_some() && new.flat_price_per_hour.is_none() {
        changes.push(Change::SetResourcePrice { resource_id: id.clone(), price: None });
    }
    if old_capacity.is_some() && new.capacity_units_per_hour.is_none() {
        changes.push(Change::SetResourceCapacity { resource_id: id.clone(), units_per_hour: None });
    }
    if !old_mirrored && !old_dated_capacity.is_empty() && new.dated_capacities.is_empty() {
        changes.push(Change::SetDatedResourceCapacities { resource_id: id.clone(), capacities: vec![] });
    }
    if old.is_some_and(|r| r.calendar_id.is_some()) && new.calendar_id.is_none() {
        changes.push(Change::AssignResourceCalendar { resource_id: id.clone(), calendar_id: None });
    }
    match old {
        None => changes.push(Change::AddResource { id: id.clone(), name: new.name, resource_type: new.resource_type }),
        Some(r) if r.name != new.name || r.resource_type != new.resource_type =>
            changes.push(Change::EditResource { id: id.clone(), name: new.name, resource_type: new.resource_type }),
        Some(_) => {}
    }
    if new.calendar_id.is_some() && old.and_then(|r| r.calendar_id.as_ref()) != new.calendar_id.as_ref() {
        changes.push(Change::AssignResourceCalendar { resource_id: id.clone(), calendar_id: new.calendar_id });
    }
    if old.and_then(|r| r.parent_id.as_ref()) != new.parent_id.as_ref() {
        changes.push(Change::SetResourceParent { resource_id: id.clone(), parent_id: new.parent_id });
    }
    if new.flat_price_per_hour.is_some() && old_flat != new.flat_price_per_hour.as_ref() {
        changes.push(Change::SetResourcePrice { resource_id: id.clone(), price: new.flat_price_per_hour });
    }
    if !clear_prices && old_dated != new.dated_prices {
        changes.push(Change::SetDatedResourcePrices { resource_id: id.clone(), prices: new.dated_prices });
    }
    if !new_mirrored && !new.dated_capacities.is_empty() && (old_mirrored || old_dated_capacity != new.dated_capacities) {
        changes.push(Change::SetDatedResourceCapacities { resource_id: id.clone(), capacities: new.dated_capacities });
    }
    if new.capacity_units_per_hour.is_some() && old_capacity != new.capacity_units_per_hour.as_ref() {
        changes.push(Change::SetResourceCapacity { resource_id: id.clone(), units_per_hour: new.capacity_units_per_hour });
    }
    if old.and_then(|r| r.overtime_factor.as_ref()) != new.overtime_factor.as_ref() {
        changes.push(Change::SetOvertimeFactor { resource_id: id.clone(), activity_id: None, factor: new.overtime_factor });
    }
    if new.shift.is_some() && old_shift != new.shift.as_ref() {
        changes.push(Change::SetResourceShift { resource_id: new.id, shift: new.shift });
    }
    changes
}

async fn current_object(
    tx: &Transaction<'_>, namespace: &str, kind: &str, source: &str,
) -> Result<Option<(i64, Value)>, Failure> {
    let row = tx.query_opt(
        "SELECT revision, definition, retired FROM sam_company_objects
         WHERE source_namespace = $1 AND kind = $2 AND source_id = $3 FOR UPDATE",
        &[&namespace, &kind, &source],
).await?;
    if row.as_ref().is_some_and(|row| row.get::<_, bool>(2)) {
        return Err(invalid("This company calendar ID was retired. Create a calendar with a new ID."));
    }
    Ok(row.map(|row| (row.get(0), row.get(1))))
}

async fn bound_projects(
    tx: &Transaction<'_>, namespace: &str, kind: &str, source: &str,
) -> Result<BTreeMap<String, String>, Failure> {
    let rows = tx.query(
        "SELECT project_id, local_id FROM sam_company_projections
         WHERE source_namespace = $1 AND kind = $2 AND source_id = $3",
        &[&namespace, &kind, &source],
).await?;
    Ok(rows.iter().map(|row| (row.get(0), row.get(1))).collect())
}

async fn stage_projection(
    tx: &Transaction<'_>, namespace: &str, definition: &CompanyObject, projection: &Projection,
    already_bound: bool, session: &mut Session,
) -> Result<(), Failure> {
    let id = &projection.project_id;
    let local = definition.projected(tx, namespace, projection).await?;
    let requested = local.definition()?;
    let stored = definition.local_definition(session, &projection.local_id)
.map_err(|error| project_error(id, error))?;
    if stored.as_ref() != Some(&requested) {
        if !(already_bound || stored.is_none() && local.can_create_projection()) {
            return Err(project_error(id, format!("Saved local definition {} differs from the reviewed company definition.", projection.local_id)));
        }
        local.apply(session, stored.is_some()).map_err(|error| project_error(id, error))?;
        if definition.local_definition(session, &projection.local_id)?.as_ref() != Some(&requested) {
            return Err(project_error(id, "The validated local definition differs from the reviewed projection."));
        }
    }
    for command in &projection.activity_edits {
        execute(session, command.clone()).map_err(|error| project_error(id, error))?;
    }
    Ok(())
}


#[cfg(test)]
#[test]
fn company_projection_stages_hierarchy_rates_and_replacement_atomically() {
    use serde_json::json;
    let doc = sam_commands::new_document("P", "P", "2027-01-04 08:00").unwrap();
    let mut session = Session::new(doc).unwrap();
    let resource = |id: &str, parent: Option<&str>| serde_json::from_value::<LocalResource>(json!({
        "id":id,"name":id,"resource_type":"nonlabor","calendar_id":null,"parent_id":parent
    })).unwrap();
    apply_resource(&mut session, resource("PARENT", None)).unwrap();
    let mut child = resource("PUMP", Some("PARENT"));
    child.flat_price_per_hour = Some(sam_domain::costs::Money { currency: "CAD".into(), amount: "12.5".into() });
    child.capacity_units_per_hour = Some("2".into());
    child.overtime_factor = Some("1.5".into());
    apply_resource(&mut session, child.clone()).unwrap();
    assert_eq!(serde_json::to_value(&session.document().resource_directory[1]).unwrap(), serde_json::to_value(&child).unwrap());
    child.parent_id = Some("MISSING".into());
    child.overtime_factor = Some("2".into());
    let before = serde_json::to_value(session.state()).unwrap();
    assert!(apply_resource(&mut session, child).is_err());
    assert_eq!(serde_json::to_value(session.state()).unwrap(), before);
}
