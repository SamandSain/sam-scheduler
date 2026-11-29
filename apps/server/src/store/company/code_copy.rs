//! Checks the company source of an independent project activity-code copy.
use super::*;
use sam_commands::{activity_code_definitions::Request, company_activity_codes::Scope, lan::ProjectRevision};
use sam_domain::workspace::ProjectState;

async fn check_sources(
    tx: &Transaction<'_>, account: &Account, project: &str, request: &Request, lock: bool,
) -> Result<(), Failure> {
    for source in request.company_sources() {
        let admin = crate::codes::dictionary_authority(tx, account, &source.namespace, lock).await?;
        if !admin && source.scope == Scope::Global {
            return Err(Failure::AdminRequired);
        }
        let row = tx.query_opt(
            "SELECT o.revision, o.definition, o.eps_owner_source_id, m.source_id
             FROM sam_company_objects o JOIN sam_migration_projects m USING (source_namespace)
             WHERE o.source_namespace = $1 AND o.kind = 'activity_code' AND o.source_id = $2 AND m.project_id = $3",
            &[&source.namespace, &source.code.id, &project],
).await?.ok_or_else(|| invalid("The code and destination project must belong to the same company namespace."))?;
        let revision: i64 = row.get(0);
        let definition = ActivityCode::read(&row.get(1)).map_err(Failure::Invalid)?;
        let scope = row.get::<_, Option<String>>(2).map_or(Scope::Global, |owner_source_id| Scope::Eps { owner_source_id });
        if revision != source.expected_revision || definition != source.code || scope != source.scope {
            return Err(invalid("The company activity code changed. Open the dictionary and review the copy again."));
        }
        if let Scope::Eps { owner_source_id } = scope {
            let directory = eps::read(tx, &source.namespace).await?;
            if !directory.includes_project(&owner_source_id, row.get(3), project) {
                return Err(invalid("This project is outside the company activity code's EPS branch."));
            }
        }
    }
    Ok(())
}

impl Store {
    pub(crate) async fn check_company_code_copies(
        &self, account: &Account, project: &str, request: &Request,
) -> Result<(), Failure> {
        if request.company_sources().next().is_none() { return Ok(()) }
        let mut client = self.pool.get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        check_sources(&tx, account, project, request, false).await?;
        tx.commit().await?;
        Ok(())
    }

    pub(crate) async fn save_activity_code_review(
        &self, project: &str, account: &Account, request: &Request, state: ProjectState, changed: bool,
) -> Result<ProjectRevision, Failure> {
        if request.company_sources().next().is_none() {
            return self.save_checked(project, account, request.expected_revision, state, changed).await;
        }
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        // Migration, EPS and the company dictionary use these gates before their updates.
        for lock in [BATCH_LOCK, crate::codes::LOCK] {
            tx.query_one("SELECT pg_advisory_xact_lock_shared($1)", &[&lock]).await?;
        }
        check_sources(&tx, account, project, request, true).await?;
        let saved = Self::save_in(&tx, project, account, request.expected_revision, state, changed).await?;
        fault_point!("pg:before-commit")?;
        tx.commit().await?;
        fault_point!("pg:after-commit")?;
        Ok(saved)
    }
}
