use super::{Account, LoadedProject, ProjectAccess, Store};
use sam_commands::calendars::{self, Usage, UsageKind};
use crate::authz;
use crate::error::Failure;
use sam_commands::lan::{CatalogDates, CatalogNode, CatalogNodeId, CatalogProject, ProjectCatalog};
use serde::Deserialize;
use tokio_postgres::IsolationLevel;

#[derive(Deserialize)]
struct SavedName {
    document: DocumentName,
}

#[derive(Deserialize)]
struct DocumentName {
    name: String,
    input: CatalogInput,
    original_source_xer: Option<sam_domain::workspace::XerSource>,
    source_xer: Option<sam_domain::workspace::XerSource>,
    /// Status and responsible managers only; older documents omit the record.
    #[serde(default)]
    project_record: Option<CatalogRecord>,
    /// The retained file's Project IDs of projects renamed since import.
    #[serde(default)]
    source_project_ids: std::collections::BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct CatalogRecord {
    #[serde(default)]
    status: sam_domain::project_record::ProjectStatus,
    #[serde(default)]
    responsible_managers: std::collections::BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct CatalogInput {
    project: CatalogDates,
}

/// Raised when `Listing` changes, so that what was kept before is worked out again.
pub(crate) const LISTING_FORMAT: i32 = 1;

/// What the list says about one version of a project, kept in sam_project_listing: a version never changes, and reading a whole
/// project for five words would make the list slower with every big project a company has.
#[derive(Deserialize, serde::Serialize)]
struct Listing {
    name: String,
    dates: CatalogDates,
    /// From the file the project came in; one made in SAM has none.
    creation: Option<sam_domain::planner_profiles::ProjectCreation>,
    status: String,
    manager: Option<String>,
}

impl Listing {
    fn of(id: &str, payload: &[u8]) -> Result<Self, Failure> {
        let document = serde_json::from_slice::<SavedName>(payload)?.document;
        // The original file names the project by the ID it had there.
        let code = document.source_project_ids.iter().find(|(_, sam)| **sam == id).map_or(id, |(file, _)| file.as_str());
        let creation = sam_commands::lan::project_creation(code, document.original_source_xer.as_ref(), document.source_xer.as_ref());
        let status = document.project_record.as_ref().map(|r| r.status).unwrap_or_default().label().to_owned();
        let manager = document.project_record.as_ref().and_then(|r| r.responsible_managers.get("project").cloned());
        Ok(Self { name: document.name, dates: document.input.project, creation, status, manager })
    }
}

impl Store {
    pub(crate) fn calendar_usage(loaded: &LoadedProject, id: &str) -> Result<Vec<Usage>, Failure> {
        let doc = &loaded.project.state.document;
        if doc.input.calendar_by_id(id).is_none() {
            return Err(Failure::NotFound);
        }
        let visibility = loaded.held.visibility();
        Ok(calendars::used_by(doc, id).into_iter()
.filter(|row| row.kind != UsageKind::Resource || visibility.allows_resource(&row.id)).collect())
    }

    pub(crate) async fn company_calendar_usage(
        &self, account: &Account, namespace: &str, id: &str,
) -> Result<Vec<Usage>, Failure> {
        let mut client = self.pool.get().await?;
        let tx = client.build_transaction()
.isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        authz::authorize_active(&tx, account).await?;
        let bindings = tx.query(
            "SELECT b.project_id, b.local_id FROM sam_company_projections b
             JOIN sam_project_memberships m ON m.project_id = b.project_id AND m.account_id = $3
             WHERE b.source_namespace = $1 AND b.kind = 'calendar' AND b.source_id = $2
             ORDER BY b.project_id",
            &[&namespace, &id, &account.id],
).await?;
        let mut result = Vec::new();
        for row in bindings {
            let project: &str = row.get(0);
            let local_id: &str = row.get(1);
            match Self::load_in(&tx, project, account, ProjectAccess::FullRead).await {
                Ok(loaded) => result.extend(Self::calendar_usage(&loaded, local_id)?),
                Err(Failure::NotFound | Failure::PrivilegeRequired { .. }) => continue,
                Err(error) => return Err(error),
            }
        }
        tx.commit().await?;
        Ok(result)
    }

    pub(crate) async fn project_catalog(&self, account: &Account) -> Result<ProjectCatalog, Failure> {
        let mut client = self.pool.get().await?;
        // Grants, saved heads, placement and ancestors share one snapshot.
        let tx = client.build_transaction()
.isolation_level(IsolationLevel::RepeatableRead)
.read_only(true)
.start().await?;
        authz::authorize_active(&tx, account).await?;
        let rows = tx.query(
            "SELECT p.project_id, p.head_revision, sp.privileges && ARRAY['edit_activities', 'schedule', 'edit_resources', 'edit_costs', 'edit_codes',
                                           'edit_baselines', 'edit_layouts']::text[], CASE WHEN kept.line IS NULL THEN r.state_payload END,
                    e.source_namespace, e.eps_source_id, creation_revision.editor_account_id,
                    to_char(creation_revision.saved_at AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI:SS'),
                    CASE WHEN share.account_id IS NOT NULL THEN coalesce(nullif(btrim(sharer.display_name), ''), sharer.account_id,
                         CASE WHEN share.by_link THEN creation_revision.editor_account_id ELSE share.shared_by END, '') END,
                    kept.line, to_char(r.saved_at AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI'),
                    coalesce(r.via_app, nullif(btrim(saver.display_name), ''), r.editor_account_id),
                    (SELECT f.file_sha256 FROM sam_project_revisions f WHERE f.project_id = p.project_id AND f.file_sha256 IS NOT NULL ORDER BY f.revision DESC LIMIT 1),
                    r.file_sha256 IS NOT NULL
             FROM sam_active_credentials a
             JOIN sam_project_memberships m USING (account_id)
             JOIN sam_security_profiles sp ON sp.profile_name = m.profile
             JOIN sam_projects p USING (project_id)
             JOIN sam_project_revisions r
               ON (r.project_id, r.revision) = (p.project_id, p.head_revision)
             LEFT JOIN sam_project_listing kept ON (kept.project_id, kept.revision, kept.format) = (p.project_id, p.head_revision, $3)
             LEFT JOIN sam_account_info saver ON saver.account_id = r.editor_account_id
             LEFT JOIN sam_project_revisions creation_revision
               ON (creation_revision.project_id, creation_revision.revision) = (p.project_id, 1)
             LEFT JOIN sam_project_shares share ON share.project_id = p.project_id AND share.account_id = a.account_id
             LEFT JOIN sam_account_info sharer
               ON sharer.account_id = CASE WHEN share.by_link THEN creation_revision.editor_account_id ELSE share.shared_by END
             LEFT JOIN sam_migration_projects mp ON mp.project_id = p.project_id
             LEFT JOIN sam_migration_eps_placements e
               ON (e.source_namespace, e.project_source_id) = (mp.source_namespace, mp.source_id)
             WHERE a.account_id = $1 AND a.token_digest = $2
               AND p.converted_into IS NULL AND 'view' = ANY(sp.privileges)
             ORDER BY p.project_id",
            &[&account.id, &account.token_digest.as_slice(), &LISTING_FORMAT],
).await?;
        let mut projects = Vec::with_capacity(rows.len());
        let mut fresh = Vec::new();
        for row in &rows {
            let id: String = row.get(0);
            let kept = row.get::<_, Option<serde_json::Value>>(9).and_then(|line| serde_json::from_value::<Listing>(line).ok());
            let listing = match kept {
                Some(kept) => kept,
                None => {
                    // A kept line this version cannot read has no payload beside it.
                    let payload: Option<&[u8]> = row.get(3);
                    let stored;
                    let payload = match payload {
                        Some(payload) => payload,
                        None => {
                            stored = tx.query_one("SELECT state_payload FROM sam_project_revisions WHERE project_id = $1 AND revision = $2", &[&id, &row.get::<_, i64>(1)]).await?;
                            stored.get(0)
                        }
                    };
                    // A retained XER is stored once in sam_xer_sources and the revision keeps only its digest, so the payload
                    // is materialized first, as every other typed read of a saved project does (xer_sources::materialize).
                    let listing = Listing::of(&id, &super::xer_sources::materialize(&*tx, payload).await?)?;
                    fresh.push((id.clone(), row.get::<_, i64>(1), serde_json::to_value(&listing)?));
                    listing
                }
            };
            let created_utc = listing.creation.is_none();
            let creation = listing.creation
.or_else(|| {
                    let creator: Option<&str> = row.get(6);
                    creator.map(|creator| sam_domain::planner_profiles::ProjectCreation::from_source(Some(creator), row.get(7)))
                });
            // Where the team keeps a project is not for somebody it is shared with.
            let eps = row.get::<_, Option<String>>(4).filter(|_| account.guest.is_none()).map(|source_namespace| CatalogNodeId {
                source_namespace,
                source_id: row.get(5),
            });
            projects.push(CatalogProject {
                id, name: listing.name, revision: row.get(1), editor_grant: row.get(2),
                eps, dates: Some(listing.dates), creation, status: Some(listing.status), manager: listing.manager, shared_by: row.get(8),
                saved: row.get::<_, Option<String>>(10).zip(row.get::<_, Option<String>>(11)), here: Vec::new(), created_utc,
                file: row.get(12), untouched: row.get(13),
            });
        }
        let (namespaces, ids): (Vec<_>, Vec<_>) = projects.iter().filter_map(|p| p.eps.as_ref())
.map(|id| (id.source_namespace.as_str(), id.source_id.as_str())).unzip();
        let eps_nodes = tx.query(
            "WITH RECURSIVE ancestors AS (
                SELECT n.source_namespace, n.source_id, n.name, n.parent_source_id, n.position
                FROM sam_migration_eps_nodes n
                JOIN unnest($1::text[], $2::text[]) AS e(source_namespace, source_id)
                  USING (source_namespace, source_id)
                UNION
                SELECT p.source_namespace, p.source_id, p.name, p.parent_source_id, p.position
                FROM sam_migration_eps_nodes p
                JOIN ancestors a ON (p.source_namespace, p.source_id) = (a.source_namespace, a.parent_source_id)
)
             SELECT source_namespace, source_id, name, parent_source_id, position
             FROM ancestors ORDER BY source_namespace, source_id",
            &[&namespaces, &ids],
).await?.into_iter().map(|row| CatalogNode {
            id: CatalogNodeId { source_namespace: row.get(0), source_id: row.get(1) },
            name: row.get(2),
            parent_source_id: row.get(3),
            position: row.get(4),
        }).collect();
        tx.commit().await?;
        // The next list is quicker. One that cannot be kept is worked out again, so nobody waits for or hears of it.
        for (id, revision, line) in &fresh {
            let _ = client.execute(
                "INSERT INTO sam_project_listing (project_id, revision, format, line)
                 SELECT project_id, $2, $3, $4 FROM sam_projects WHERE project_id = $1 AND head_revision = $2
                 ON CONFLICT (project_id) DO UPDATE SET revision = excluded.revision, format = excluded.format, line = excluded.line",
                &[id, revision, &LISTING_FORMAT, line],
).await;
        }
        Ok(ProjectCatalog { projects, eps_nodes })
    }
}
