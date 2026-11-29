//! Authorization and a consistent project-head read for the integrity checker.
use super::Store;
use crate::{
    authz::{Privilege, authorize_active, authorize_admin, authorize_project},
    error::Failure,
    store::Account,
};
use sam_commands::project_checker::{self, Report, Request};
use sam_domain::workspace::ProjectState;
use tokio_postgres::{IsolationLevel, Transaction};

const PROJECT_SUPERUSER: &str = "Project Superuser";

async fn authorize_scope(
    tx: &Transaction<'_>,
    actor: &Account,
    projects: &[String],
) -> Result<(), Failure> {
    authorize_active(tx, actor).await?;
    if !crate::admin_preferences::load(tx, false)
.await?
.settings
.general
.project_checker_enabled
    {
        return Err(Failure::ProjectCheckerDisabled);
    }
    match authorize_admin(tx, actor, false).await {
        Ok(()) => return Ok(()),
        Err(Failure::AdminRequired) => {}
        Err(error) => return Err(error),
    }
    let builtin: bool = tx.query_one(
        "SELECT EXISTS(SELECT 1 FROM sam_security_profiles WHERE profile_name = $1 AND builtin)",
        &[&PROJECT_SUPERUSER],
).await?.get(0);
    for id in projects {
        let held = authorize_project(tx, actor, id, Privilege::View, false).await?;
        if !builtin || held.profile != PROJECT_SUPERUSER || !held.visibility().is_full() {
            return Err(Failure::NotFound);
        }
    }
    Ok(())
}

impl Store {
    pub(crate) async fn read_project_checker(
        &self,
        actor: &Account,
        request: Request,
) -> Result<Report, Failure> {
        request.validate().map_err(Failure::Invalid)?;
        let mut client = self.pool().get().await?;
        let tx = client
.build_transaction()
.isolation_level(IsolationLevel::RepeatableRead)
.read_only(true)
.start()
.await?;
        authorize_scope(&tx, actor, &request.projects).await?;
        let mut inputs = Vec::with_capacity(request.projects.len());
        for id in &request.projects {
            let row = tx.query_opt(
                "SELECT p.head_revision, r.state_payload
                 FROM sam_projects p JOIN sam_project_revisions r
                 ON r.project_id = p.project_id AND r.revision = p.head_revision
                 WHERE p.project_id = $1 AND p.converted_into IS NULL",
                &[id],
).await?.ok_or(Failure::NotFound)?;
            let payload = super::xer_sources::materialize(&*tx, row.get(1)).await?;
            let state: ProjectState =
                sam_domain::strict_json::parse_bounded(&payload, sam_domain::workspace::MAX_PROJECT_JSON_BYTES)
.map_err(Failure::Invalid)?;
            if state.document.schema_version != 1 || state.document.input.project.id != *id {
                return Err(Failure::Invariant(
                    "Stored project identity or document version is invalid.",
));
            }
            inputs.push((row.get(0), state));
        }
        tx.commit().await?;
        tokio::task::spawn_blocking(move || {
            project_checker::run(&request, &inputs).map_err(Failure::Invalid)
        })
.await
.map_err(Failure::internal)?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn checker_requires_enablement_and_authorizes_every_selected_project() {
        let Ok(url) = std::env::var("SAM_TEST_DATABASE_URL") else {
            return;
        };
        let store = Store::connect(&url).unwrap();
        let mut client = store.pool().get().await.unwrap();
        let tx = client.transaction().await.unwrap();
        let tag = format!("checker-{}", std::process::id());
        let actor_id = format!("{tag}-project");
        let admin_id = format!("{tag}-admin");
        let actor = |id: String, token: [u8; 32]| Account {
            id,
            token_digest: token,
            need: crate::authz::Need::Authenticated,
            global: None,
            also: vec![],
            also_items: vec![],
            resources: vec![],
        };
        let project_superuser = actor(actor_id, [47; 32]);
        let administrator = actor(admin_id, [49; 32]);
        for a in [&project_superuser, &administrator] {
            tx.execute(
                "INSERT INTO sam_accounts (account_id, token_digest) VALUES ($1, $2)",
                &[&a.id, &a.token_digest.as_slice()],
)
.await
.unwrap();
        }
        tx.execute(
            "INSERT INTO sam_admins (account_id) VALUES ($1)",
            &[&administrator.id],
)
.await
.unwrap();
        let projects = vec![format!("{tag}-one"), format!("{tag}-two")];
        for project in &projects {
            tx.execute(
                "INSERT INTO sam_projects (project_id, head_revision) VALUES ($1, 1)",
                &[project],
)
.await
.unwrap();
            let state = sam_commands::Session::new(
                sam_commands::new_document(project, project, "2026-11-23 08:00").unwrap(),
)
.unwrap();
            let payload = serde_json::to_vec(state.state()).unwrap();
            tx.execute("INSERT INTO sam_project_revisions (project_id, revision, state_payload) VALUES ($1, 1, $2)", &[project, &payload]).await.unwrap();
        }
        tx.execute("INSERT INTO sam_project_memberships (project_id, account_id, profile) VALUES ($1, $2, $3), ($4, $2, 'Editor')",
            &[&projects[0], &project_superuser.id, &PROJECT_SUPERUSER, &projects[1]]).await.unwrap();
        let mut prefs = crate::admin_preferences::load(&tx, false).await.unwrap();
        prefs.revision += 1;
        for enabled in [false, true] {
            prefs.settings.general.project_checker_enabled = enabled;
            let payload = serde_json::to_value(&prefs).unwrap();
            let digest = sam_domain::sha256(&serde_json::to_vec(&prefs).unwrap());
            tx.execute(
                "INSERT INTO sam_admin_preferences (only_row, revision, payload, sha256, updated_by)
                 VALUES (true, $1, $2, $3, $4) ON CONFLICT (only_row)
                 DO UPDATE SET revision = excluded.revision, payload = excluded.payload, sha256 = excluded.sha256",
                &[&prefs.revision, &payload, &digest, &administrator.id],
).await.unwrap();
            assert_eq!(
                authorize_scope(&tx, &administrator, &projects)
.await
.is_ok(),
                enabled
);
            assert_eq!(
                authorize_scope(&tx, &project_superuser, &projects[..1])
.await
.is_ok(),
                enabled
);
            assert!(
                authorize_scope(&tx, &project_superuser, &projects)
.await
.is_err()
);
        }
        tx.execute(
            "UPDATE sam_accounts SET disabled = true WHERE account_id = $1",
            &[&project_superuser.id],
)
.await
.unwrap();
        assert!(matches!(
            authorize_scope(&tx, &project_superuser, &projects[..1]).await,
            Err(Failure::Unauthorized)
));
        tx.rollback().await.unwrap();
    }
}
