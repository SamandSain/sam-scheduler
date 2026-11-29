//! The shared layout store (SAM-only). The decisions are `sam_commands::shared_layouts::plan`;
//! this module reads the visible records, applies the planned writes in one transaction under a
//! per-project advisory lock, and never touches the project's saved revisions.
use super::{Account, ProjectAccess, Store};
use crate::authz::{Held, Privilege};
use crate::error::Failure;
use sam_commands::shared_layouts::{self as sl, Actor, Listing, Plan, Preview, Receipt, Record, Refusal, Request, Scope, Standing, Write};
use tokio_postgres::{IsolationLevel, Transaction};

fn refuse(refusal: Refusal) -> Failure {
    match refusal {
        Refusal::NotAllowed(m) => Failure::LayoutDenied(m),
        Refusal::Stale { current, message } => Failure::LayoutStale { current, message },
        Refusal::Invalid(m) => Failure::Invalid(m),
    }
}

fn scope_text(scope: Scope) -> &'static str {
    match scope {
        Scope::User => "user",
        Scope::Project => "project",
    }
}

async fn read_book(tx: &Transaction<'_>, project: &str, account: &str) -> Result<Vec<Record>, Failure> {
    let rows = tx.query(
        "SELECT scope, owner_account, name, revision, updated_by, layout FROM sam_layouts
         WHERE project_id = $1 AND (scope = 'project' OR owner_account = $2)
         ORDER BY scope COLLATE \"C\", owner_account COLLATE \"C\", name COLLATE \"C\"",
        &[&project, &account],
).await?;
    rows.iter().map(|row| {
        let scope = match row.get::<_, &str>(0) {
            "user" => Scope::User,
            "project" => Scope::Project,
            _ => return Err(Failure::Invariant("A stored layout has an unknown scope.")),
        };
        let layout = serde_json::from_value(row.get::<_, serde_json::Value>(5))
.map_err(|_| Failure::Invariant("A stored layout is not a layout this server reads."))?;
        Ok(Record { scope, owner: row.get(1), name: row.get(2), revision: row.get(3), updated_by: row.get(4), layout })
    }).collect()
}

/// A profile that holds the layout-sharing privilege stands as an Editor for the shared-layout planner; any other as a Viewer.
fn standing(held: &Held) -> Standing {
    if held.has(Privilege::EditLayouts) { Standing::Editor } else { Standing::Viewer }
}

/// Plan a request against the committed records inside `tx`, which must already hold the lock
/// when the plan will be applied.
async fn stage(tx: &Transaction<'_>, id: &str, account: &Account, request: &Request) -> Result<(Actor, Plan), Failure> {
    let loaded = Store::load_in(tx, id, account, ProjectAccess::VisibleRead).await?;
    // A layout shared with the project is the layout-sharing privilege's own route; the planner then decides the rest.
    if request.scope == Scope::Project {
        loaded.held.require(Privilege::EditLayouts)?;
    }
    let actor = Actor { account: account.id.clone(), standing: standing(&loaded.held) };
    let book = read_book(tx, id, &account.id).await?;
    let doc = loaded.project.state.document;
    let request = request.clone();
    let plan = sl::plan(&book, &actor, &doc, &request).map_err(refuse)?;
    Ok((actor, plan))
}

async fn apply(tx: &Transaction<'_>, project: &str, plan: &Plan) -> Result<(), Failure> {
    for write in &plan.writes {
        match write {
            Write::Put { record } => {
                let layout = serde_json::to_value(&record.layout)?;
                let scope = scope_text(record.scope);
                tx.execute(
                    "INSERT INTO sam_layouts (project_id, scope, owner_account, name, revision, updated_by, layout)
                     VALUES ($1, $2, $3, $4, $5, $6, $7)
                     ON CONFLICT (project_id, scope, owner_account, name) DO UPDATE
                       SET revision = excluded.revision, updated_by = excluded.updated_by, layout = excluded.layout",
                    &[&project, &scope, &record.owner, &record.name, &record.revision, &record.updated_by, &layout],
).await?;
            }
            Write::Delete { scope, owner, name, revision } => {
                let scope = scope_text(*scope);
                let removed = tx.execute(
                    "DELETE FROM sam_layouts WHERE project_id = $1 AND scope = $2 AND owner_account = $3 AND name = $4 AND revision = $5",
                    &[&project, &scope, owner, name, revision],
).await?;
                if removed != 1 {
                    return Err(Failure::Invariant("A layout changed while it was being removed."));
                }
            }
        }
    }
    Ok(())
}

async fn lock(tx: &Transaction<'_>, project: &str) -> Result<(), Failure> {
    let key = format!("sam-layouts:{project}");
    tx.query_one("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))", &[&key]).await?;
    Ok(())
}

impl Store {
    pub(crate) async fn layouts_list(&self, id: &str, account: &Account) -> Result<Listing, Failure> {
        let mut client = self.pool.get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        let loaded = Self::load_in(&tx, id, account, ProjectAccess::VisibleRead).await?;
        let records = read_book(&tx, id, &account.id).await?;
        tx.commit().await?;
        Ok(Listing { project_id: id.into(), account: account.id.clone(), role: loaded.held.client_role().into(), records })
    }

    pub(crate) async fn layouts_preview(&self, id: &str, account: &Account, request: Request) -> Result<Preview, Failure> {
        let mut client = self.pool.get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        let (actor, plan) = stage(&tx, id, account, &request).await?;
        tx.commit().await?;
        sl::preview(id, &actor, &request, &plan).map_err(|e| Failure::Invalid(e))
    }

    pub(crate) async fn layouts_commit(&self, id: &str, account: &Account, request: Request, approved: &str) -> Result<Receipt, Failure> {
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        lock(&tx, id).await?;
        let required = if request.scope == Scope::Project { Privilege::EditLayouts } else { Privilege::View };
        crate::authz::authorize_project(&tx, account, id, required, true).await?;
        let (actor, plan) = stage(&tx, id, account, &request).await?;
        let preview = sl::preview(id, &actor, &request, &plan).map_err(Failure::Invalid)?;
        if preview.preview_sha256 != approved {
            return Err(Failure::PreviewMismatch);
        }
        let privilege = if request.scope == Scope::Project { Privilege::EditLayouts } else { Privilege::View };
        crate::authz::authorize_project(&tx, account, id, privilege, true).await?;
        apply(&tx, id, &plan).await?;
        tx.commit().await?;
        Ok(sl::receipt(&plan))
    }

    pub(crate) async fn layouts_save_own(&self, id: &str, account: &Account, request: Request) -> Result<Receipt, Failure> {
        if sl::needs_review(&request) {
            return Err(Failure::Invalid("This layout change needs Preview and Commit. Nothing was written.".into()));
        }
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        lock(&tx, id).await?;
        let (_, plan) = stage(&tx, id, account, &request).await?;
        if sl::touches_reviewed_layout(&request, &plan.read) {
            return Err(Failure::Invalid("This layout change needs Preview and Commit. Nothing was written.".into()));
        }
        apply(&tx, id, &plan).await?;
        tx.commit().await?;
        Ok(sl::receipt(&plan))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sam_domain::layouts::{ActivityColumn, ActivityLayout, EXTERNAL_RELATIONSHIPS_FILTER_KEY};

    #[tokio::test]
    async fn scoped_catalog_and_external_layout_commits_recheck_access() {
        let Ok(url) = std::env::var("SAM_TEST_DATABASE_URL") else { return; };
        let store = Store::connect(&url).unwrap();
        let tag = std::process::id();
        let alice_id = format!("layout-alice-{tag}");
        let bob_id = format!("layout-bob-{tag}");
        let alice_token = super::super::token_digest(&sam_domain::sha256(alice_id.as_bytes())).unwrap();
        let bob_token = super::super::token_digest(&sam_domain::sha256(bob_id.as_bytes())).unwrap();
        store.provision_account(&alice_id, alice_token).await.unwrap();
        store.provision_account(&bob_id, bob_token).await.unwrap();
        let alice = store.account(alice_token).await.unwrap();
        let bob = store.account(bob_token).await.unwrap();
        let client = store.pool().get().await.unwrap();
        let shared = format!("R7-Public-{tag}");
        let hidden = format!("R7-Private-{tag}");
        for project in [&shared, &hidden] {
            let session = sam_commands::Session::new(
                sam_commands::new_document(project, project, "2026-11-21 08:00").unwrap()
).unwrap();
            let bytes = serde_json::to_vec(session.state()).unwrap();
            let mut writer = store.pool().get().await.unwrap();
            let tx = writer.transaction().await.unwrap();
            tx.execute("INSERT INTO sam_projects (project_id, head_revision) VALUES ($1, 1)", &[project]).await.unwrap();
            tx.execute(
                "INSERT INTO sam_project_revisions (project_id, revision, state_payload, editor_account_id, saved_at)
                 VALUES ($1, 1, $2, $3, '2026-11-21 23:59:59+00')",
                &[project, &bytes, &alice.id],
).await.unwrap();
            tx.execute(
                "INSERT INTO sam_project_memberships (project_id, account_id, profile) VALUES ($1, $2, 'Editor')",
                &[project, &alice.id],
).await.unwrap();
            tx.commit().await.unwrap();
        }
        client.execute(
            "INSERT INTO sam_project_memberships (project_id, account_id, profile) VALUES ($1, $2, 'Viewer')",
            &[&shared, &bob.id],
).await.unwrap();
        let wider = store.project_catalog(&alice).await.unwrap();
        let restricted = store.project_catalog(&bob).await.unwrap();
        assert_eq!(wider.projects.len(), 2);
        assert_eq!(restricted.projects.len(), 1);
        assert_eq!(restricted.projects[0].id, shared);
        let creation = restricted.projects[0].creation.as_ref().unwrap();
        assert_eq!(creation.added_by.as_deref(), Some(alice_id.as_str()));
        assert_eq!(creation.date_added.unwrap().to_string(), "2026-11-21 23:59:59");

        let layout = ActivityLayout {
            columns: vec![ActivityColumn::Id, ActivityColumn::HasExternalRelationships],
            active_filter: Some(EXTERNAL_RELATIONSHIPS_FILTER_KEY.into()),
..Default::default()
        }.migrated();
        let request = |scope| Request {
            scope, name: "External links".into(), expected_revision: 0,
            action: sl::Action::Save { layout: layout.clone() },
        };
        let own = request(Scope::User);
        assert!(store.layouts_save_own(&shared, &alice, own.clone()).await.is_err());
        let preview = store.layouts_preview(&shared, &alice, own.clone()).await.unwrap();
        assert!(store.layouts_list(&shared, &alice).await.unwrap().records.is_empty());
        assert!(matches!(store.layouts_commit(&shared, &alice, own.clone(), "wrong").await, Err(Failure::PreviewMismatch)));
        assert!(store.layouts_list(&shared, &alice).await.unwrap().records.is_empty());
        let receipt = store.layouts_commit(&shared, &alice, own.clone(), &preview.preview_sha256).await.unwrap();
        assert_eq!(receipt.revision, preview.result_revision);
        assert!(matches!(store.layouts_commit(&shared, &alice, own, &preview.preview_sha256).await, Err(Failure::LayoutStale { .. })));
        let saved = store.layouts_list(&shared, &alice).await.unwrap().records;
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].layout, layout);
        assert!(store.layouts_list(&shared, &bob).await.unwrap().records.is_empty());

        let publish = request(Scope::Project);
        let preview = store.layouts_preview(&shared, &alice, publish.clone()).await.unwrap();
        client.execute(
            "UPDATE sam_project_memberships SET profile = 'Viewer' WHERE project_id = $1 AND account_id = $2",
            &[&shared, &alice.id],
).await.unwrap();
        assert!(matches!(store.layouts_commit(&shared, &alice, publish, &preview.preview_sha256).await, Err(Failure::PrivilegeRequired { .. })));
        assert_eq!(store.layouts_list(&shared, &alice).await.unwrap().records, saved);
    }
}
