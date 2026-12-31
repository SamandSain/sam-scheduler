mod company;
mod baseline;
mod catalog;
mod eps;
mod layouts;
/// Records of the 0.4 features on a shared project (migration 075).
mod shared_records;
pub(crate) mod migration;
mod project_copy;
/// A new Project ID: the project re-keyed with every record naming it, in one transaction.
mod project_rename;
#[cfg(test)]
mod project_rename_tests;
mod new_project;
pub(crate) mod bring_in;
mod project_import;
mod reports;
pub(crate) mod xer_sources;
mod export_base;
mod project_checker;
/// Enterprise data shared by the server's projects: one Commit changes it in every project that holds it.
mod shared_enterprise;
pub(crate) use company::authorize_company_actor;
pub(crate) use catalog::LISTING_FORMAT;
pub(crate) const COMPANY_BATCH_LOCK: i64 = migration::BATCH_LOCK;
#[cfg(test)]
mod authz_tests;
#[cfg(test)]
mod command_privilege_tests;
#[cfg(test)]
mod checkout_tests;
#[cfg(test)]
mod discussion_tests;
#[cfg(test)]
mod shared_records_tests;
#[cfg(test)]
mod notify_tests;
#[cfg(test)]
mod categories_tests;
#[cfg(test)]
mod offline_tests;
#[cfg(test)]
mod record_merge_tests;
#[cfg(test)]
mod project_copy_tests;

use crate::{authz::{self, Held, Need, Privilege}, error::Failure};
use deadpool_postgres::{Manager, Pool};
use sam_commands::{Session, lan::{ProjectRevision, closed_peer_ids_with_settings, project_read_scope}, project_group::{ExpectedProject, SavedProject}};
use sam_domain::workspace::ProjectState;
use sha2::{Digest, Sha256};
use std::{collections::{BTreeMap, BTreeSet}, net::IpAddr, time::Duration};
use tokio_postgres::{Config, IsolationLevel, NoTls, config::Host};

macro_rules! migrations {
    ($($file:literal),+ $(,)?) => {
        &[$(($file, include_str!(concat!("../migrations/", $file)))),+]
    };
}

pub(crate) const MIGRATIONS: &[(&str, &str)] = migrations![
    "001.sql",
    "002-project-migration.sql",
    "003-company-objects.sql",
    "004-migration-eps.sql",
    "005-company-fields.sql",
    "006-eps-managers.sql",
    "007-company-code-eps.sql",
    "008-baseline-history.sql",
    "009-sam-jobs.sql",
    "010-account-lifecycle.sql",
    "011-shared-layouts.sql",
    "012-security-profiles.sql",
    "013-eps-order.sql",
    "014-access-items.sql",
    "020-currencies.sql",
    "022-project-locks.sql",
    "023-layout-scopes.sql",
    "025-discussions.sql",
    "024-admin-preferences.sql",
    "030-enterprise-codes.sql",
    "031-summarize-jobs.sql",
    "032-offline.sql",
    "037-identity.sql",
    "039-project-copy-log.sql",
    "041-admin-categories.sql",
    "040-user-preferences.sql",
    "045-finance-dictionary.sql",
    "047-mail-settings.sql",
    "050-xer-export-job.sql",
    "052-shared-reports.sql",
    "051-issue-notify.sql",
    "053-portfolios.sql",
    "054-obs.sql",
    "055-global-security.sql",
    "056-job-scope.sql",
    "057-job-recurrence.sql",
    "058-job-time-zone.sql",
    "059-planner-profiles.sql",
    "060-xer-sources.sql",
    "061-account-passwords.sql",
    "062-project-checker-profile.sql",
    "063-baseline-conversion.sql",
    "064-checkout-generations.sql",
    "065-company-calendar-retirement.sql",
    "066-exchange-templates.sql",
    "067-cpp-templates.sql",
    "068-account-deletion.sql",
    "069-project-job-kinds.sql",
    "070-mail-password-sealed.sql",
    "071-ldap-sign-in.sql",
    "072-timesheet-approvals.sql",
    "073-xer-source-limit.sql",
    "074-export-base.sql",
    "075-shared-records.sql",
    "076-account-seats.sql",
    "077-cloud-sign-in.sql",
    "078-agent-access.sql",
    "079-share-profiles.sql",
    "080-project-sharing.sql",
    "081-revision-changes.sql",
    "082-history-lines.sql",
    "083-exercises.sql",
    "084-progress-links.sql",
    "085-project-facts.sql",
    "086-updates.sql",
    "087-class-groups.sql",
    "088-files-brought.sql",
    "089-sheet-columns.sql",
];
/// The EPS every server starts with when it has none: the namespace, and its one root node.
pub(crate) const DEFAULT_EPS_NAMESPACE: &str = "Company";
pub(crate) const DEFAULT_EPS_NODE_ID: &str = "Projects";
pub(crate) const DEFAULT_EPS_NODE_NAME: &str = "Projects";

pub(crate) const SCHEMA_VERSION: i32 = MIGRATIONS.len() as i32;
pub(crate) const MIGRATION_LOCK: i64 = 0x5341_4d50_364c_414e;

// Check the objects used by sign-in and revision writes, including when the
// database already reports the current version. No rows are read.
const CHECK_AGENT_SCHEMA: &str =
    "SELECT r.via_app, c.client_id, a.digest, g.token_digest, s.grant_id, v.account_id
     FROM sam_project_revisions r, sam_agent_clients c, sam_agent_codes a,
          sam_agent_grants g, sam_spent_refresh s, sam_active_credentials v
     WHERE false";

/// Schema versions count applied migrations. The file prefix is independent of that count.
pub(crate) fn schema_before_migration(file: &str) -> i32 {
    usize::try_into(MIGRATIONS.iter().position(|(name, _)| *name == file)
.expect("migration must be registered"))
.expect("schema version must fit in i32")
}

/// How many times a Serializable transaction runs when PostgreSQL cancels it to keep serial order.
const SERIALIZABLE_ATTEMPTS: u32 = 4;

/// True when PostgreSQL cancelled the transaction for a read/write dependency (SQLSTATE 40001). Nothing of it was
/// kept, and running it again from the start is PostgreSQL's documented remedy.
pub(crate) fn is_serialization_failure(error: &Failure) -> bool {
    match error {
        Failure::Internal(inner) => inner.downcast_ref::<tokio_postgres::Error>()
.and_then(tokio_postgres::Error::code) == Some(&tokio_postgres::error::SqlState::T_R_SERIALIZATION_FAILURE),
        _ => false,
    }
}

/// Run a Serializable transaction (`run` opens, checks and commits it), again from the start after a serialization
/// failure, a bounded number of times. Every attempt recomputes and rechecks its Preview, revisions and authority.
pub(crate) async fn serializable<T, F, Fut>(mut run: F) -> Result<T, Failure>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<T, Failure>>,
{
    let mut attempt = 1;
    loop {
        match run().await {
            Err(error) if attempt < SERIALIZABLE_ATTEMPTS && is_serialization_failure(&error) => attempt += 1,
            outcome => return outcome,
        }
    }
}

#[derive(Clone)]
pub(crate) struct Store {
    pool: Pool,
    pub(crate) passwords: std::sync::Arc<crate::passwords::State>,
    /// The key that seals stored secrets (sealing.rs), from SAM_SECRET_KEY_FILE; None when the server has none.
    secret_key: Option<std::sync::Arc<crate::sealing::SecretKey>>,
    /// Who has which project open now (live.rs).
    pub(crate) live: std::sync::Arc<crate::live::Hub>,
    /// What the people in a live project are answered when they open it (open_answers.rs).
    pub(crate) answers: std::sync::Arc<crate::open_answers::Answers>,
    /// What was lately saved to a live project, and whose save is worked out now (live_steps.rs).
    pub(crate) steps: std::sync::Arc<crate::live_steps::Kept>,
    /// Rings when there is something to bring in (bring.rs).
    pub(crate) bell: std::sync::Arc<tokio::sync::Notify>,
}

#[derive(Clone)]
pub(crate) struct Account {
    pub(crate) id: String,
    pub(crate) token_digest: [u8; 32],
    /// What the route this request came in on needs (authz::route_need). Authentication alone grants nothing.
    pub(crate) need: Need,
    /// The global privilege an administration route needs (authz::route_global), which a global profile may grant.
    pub(crate) global: Option<&'static str>,
    /// The privileges the request's commands need beyond the route's own (command_privileges.rs), each with the
    /// reason in plain words. Empty until a handler has read the body. `load_in` (writes) and `save_in` require
    /// them from the profile read in their own transaction, so a Preview and a Commit are both bounded.
    pub(crate) also: Vec<(Privilege, String)>,
    /// The access items the request's commands need (edit secure codes), each with its reason; required like `also`.
    pub(crate) also_items: Vec<(sam_domain::privileges::AccessItem, String)>,
    /// The resource IDs the request's commands write; every one must be inside the grant's resource access roots.
    pub(crate) resources: Vec<String>,
    /// Not on the team: somebody a project was shared with, or whoever opened its link (sharing.rs).
    pub(crate) guest: Option<crate::sharing::Guest>,
}

impl Account {
    pub(crate) fn needing(&self, need: Need) -> Self {
        Self { need, ..self.clone() }
    }

    /// The same account for a request whose commands need `needs` as well (A5 fix round).
    pub(crate) fn requiring(&self, needs: &crate::command_privileges::Needs) -> Self {
        let mut also = self.also.clone();
        for (privilege, because) in needs {
            if !also.iter().any(|(held, _)| held == privilege) {
                also.push((*privilege, because.clone()));
            }
        }
        also.sort_by_key(|(privilege, _)| *privilege);
        Self { also, ..self.clone() }
    }

    /// The same account for a request that needs access items (command_privileges::secure_codes_items).
    pub(crate) fn requiring_items(&self, items: Vec<(sam_domain::privileges::AccessItem, String)>) -> Self {
        let mut also_items = self.also_items.clone();
        for (item, because) in items {
            if !also_items.iter().any(|(held, _)| *held == item) { also_items.push((item, because)); }
        }
        Self { also_items, ..self.clone() }
    }

    /// The same account for a request whose commands write these resources (command_privileges::resource_scope).
    pub(crate) fn touching(&self, resources: Vec<String>) -> Self {
        let mut all = self.resources.clone();
        all.extend(resources);
        all.sort();
        all.dedup();
        Self { resources: all, ..self.clone() }
    }

    /// The project privilege this request must hold when it writes; a request on any other kind of route never writes a project.
    fn write_privilege(&self) -> Result<Privilege, Failure> {
        match self.need {
            Need::Project(privilege) if privilege != Privilege::View => Ok(privilege),
            _ => Err(Failure::Invariant("A project write came in on a route that needs no write privilege.")),
        }
    }

    pub(crate) fn privilege_for(&self, access: ProjectAccess) -> Result<Privilege, Failure> {
        if access == ProjectAccess::Write { self.write_privilege() } else { Ok(Privilege::View) }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProjectAccess {
    FullRead,
    VisibleRead,
    Write,
}

pub(crate) struct LoadedProject {
    pub(crate) project: ProjectRevision,
    /// The account's profile on the project, as read in the same transaction.
    pub(crate) held: Held,
    pub(crate) full_access: bool,
    /// Nothing in it comes from another project, so being allowed to read it depends on this project alone.
    pub(crate) alone: bool,
    /// When this version was saved.
    pub(crate) saved_at: std::time::SystemTime,
}

pub(crate) fn token_digest(token: &str) -> Option<[u8; 32]> {
    let valid = token.len() == 64
        && token
.bytes()
.all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
    valid.then(|| Sha256::digest(token.as_bytes()).into())
}

impl Store {
    pub(crate) fn pool(&self) -> &Pool {
        &self.pool
    }

    /// Each test runtime gets its own pool. Migrate the shared disposable schema once
    /// before any test uses it, even when many tests start together.
    #[cfg(test)]
    pub(crate) async fn connect_test_database() -> Option<Self> {
        static READY: tokio::sync::OnceCell<()> = tokio::sync::OnceCell::const_new();
        let url = std::env::var("SAM_TEST_DATABASE_URL").ok()?;
        let store = Self::connect(&url).unwrap();
        READY.get_or_init(|| async {
            store.migrate().await.unwrap();
            store.check_schema().await.unwrap();
        }).await;
        Some(store)
    }

    pub(crate) fn connect(database_url: &str) -> Result<Self, Failure> {
        let config: Config = database_url.parse().map_err(|_| {
            Failure::Invalid("SAM_DATABASE_URL is not a valid PostgreSQL connection string.".into())
        })?;
        Self::connect_config(config)
    }

    pub(crate) fn connect_config(mut config: Config) -> Result<Self, Failure> {
        require_loopback_database(&config)?;
        config.connect_timeout(Duration::from_secs(5));
        let manager = Manager::new(config, NoTls);
        let pool = Pool::builder(manager)
.max_size(16)
.runtime(deadpool_postgres::Runtime::Tokio1)
.wait_timeout(Some(Duration::from_secs(5)))
.build()
.map_err(Failure::internal)?;
        Ok(Self { pool, passwords: Default::default(), secret_key: None, live: Default::default(), answers: Default::default(), steps: Default::default(), bell: Default::default() })
    }

    /// The same store holding `key` for sealing and opening stored secrets.
    pub(crate) fn with_secret_key(self, key: Option<crate::sealing::SecretKey>) -> Self {
        Self { secret_key: key.map(std::sync::Arc::new), ..self }
    }

    pub(crate) fn secret_key(&self) -> Option<&crate::sealing::SecretKey> {
        self.secret_key.as_deref()
    }

    /// Applies the pending migrations and, in the same transaction, encrypts any E-Mail password still stored as plain
    /// text (written before encryption at rest). Returns how many it encrypted. Without the server's key and with such a
    /// password present it refuses, and the database stays exactly as it was.
    pub(crate) async fn migrate(&self) -> Result<u64, Failure> {
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&MIGRATION_LOCK])
.await?;
        tx.batch_execute(
            "CREATE TABLE IF NOT EXISTS sam_schema_version (
                only_row boolean PRIMARY KEY CHECK (only_row),
                version integer NOT NULL
)",
)
.await?;
        let version = tx
.query_opt("SELECT version FROM sam_schema_version WHERE only_row", &[])
.await?;
        let current: i32 = version.as_ref().map_or(0, |row| row.get(0));
        if version.is_some() && !(1..=SCHEMA_VERSION).contains(&current) {
            require_schema_version(current)?;
        }
        for (_, migration) in &MIGRATIONS[current as usize..] {
            tx.batch_execute(migration).await?;
        }
        tx.batch_execute(CHECK_AGENT_SCHEMA).await?;
        let sealed = crate::mail::seal_plaintext_passwords(&tx, self.secret_key()).await?;
        // A server with no EPS gets a plain one to start from, so a team working only in the browser can make its
        // first project. A server that already has an EPS is left alone, so running this again changes nothing.
        let started = tx.execute(
            "INSERT INTO sam_migration_eps_directories (source_namespace, revision)
             SELECT $1, 1 WHERE NOT EXISTS (SELECT 1 FROM sam_migration_eps_directories)",
            &[&DEFAULT_EPS_NAMESPACE],
).await?;
        if started == 1 {
            tx.execute(
                "INSERT INTO sam_migration_eps_nodes (source_namespace, source_id, name, parent_source_id) VALUES ($1, $2, $3, NULL)",
                &[&DEFAULT_EPS_NAMESPACE, &DEFAULT_EPS_NODE_ID, &DEFAULT_EPS_NODE_NAME],
).await?;
        }
        if current != SCHEMA_VERSION {
            tx.execute(
                "INSERT INTO sam_schema_version (only_row, version) VALUES (true, $1)
                 ON CONFLICT (only_row) DO UPDATE SET version = excluded.version",
                &[&SCHEMA_VERSION],
).await?;
        }
        let repairs = project_rename::repair_ids(&tx).await?;
        tx.commit().await?;
        for message in repairs {
            crate::logging::line(message.trim_end());
        }
        Ok(sealed)
    }

    pub(crate) async fn check_schema(&self) -> Result<(), Failure> {
        let client = self.pool.get().await?;
        let row = client
.query_opt("SELECT version FROM sam_schema_version WHERE only_row", &[])
.await?;
        let version = row.ok_or(Failure::Invariant(
            "Run sam-server migrate for this database.",
))?;
        require_schema_version(version.get(0))?;
        client.batch_execute(CHECK_AGENT_SCHEMA).await?;
        Ok(())
    }

    pub(crate) async fn account(&self, digest: [u8; 32]) -> Result<Account, Failure> {
        let client = self.pool.get().await?;
        let row = client
.query_opt(
                "SELECT c.account_id, g.kind FROM sam_active_credentials c LEFT JOIN sam_guests g ON g.account_id = c.account_id WHERE c.token_digest = $1",
                &[&digest.as_slice()],
)
.await?
.ok_or(Failure::Unauthorized)?;
        let guest = crate::sharing::Guest::parse(row.get(1));
        // Sharing outside the team was turned off: it ends for sign-ins that are still open too.
        if guest.is_some() && !crate::sharing::outside() { return Err(Failure::Unauthorized); }
        Ok(Account {
            id: row.get(0),
            token_digest: digest,
            need: Need::Authenticated,
            global: None,
            also: Vec::new(),
            also_items: Vec::new(),
            resources: Vec::new(),
            guest,
        })
    }

    pub(crate) async fn load(
        &self,
        project_id: &str,
        account: &Account,
        access: ProjectAccess,
) -> Result<LoadedProject, Failure> {
        let mut client = self.pool.get().await?;
        let tx = client.build_transaction()
.isolation_level(IsolationLevel::RepeatableRead)
.read_only(true)
.start().await?;
        let project = Self::load_in(&tx, project_id, account, access).await?;
        tx.commit().await?;
        Ok(project)
    }

    /// `load` for a write whose needs depend on what the project already holds (a global change applies a
    /// stored rule). `check` runs on the document this same transaction read and the profile read in it must
    /// hold every privilege it returns; the privileges are returned so the saving transaction requires them again.
    pub(crate) async fn load_checked(
        &self,
        project_id: &str,
        account: &Account,
        check: impl FnOnce(&sam_domain::workspace::ProjectDocument) -> Result<crate::command_privileges::Needs, Failure>,
) -> Result<(LoadedProject, crate::command_privileges::Needs), Failure> {
        let mut client = self.pool.get().await?;
        let tx = client.build_transaction()
.isolation_level(IsolationLevel::RepeatableRead)
.read_only(true)
.start().await?;
        let loaded = Self::load_in(&tx, project_id, account, ProjectAccess::Write).await?;
        let needs = check(&loaded.project.state.document)?;
        let list: Vec<_> = needs.iter().map(|(privilege, because)| (*privilege, because.clone())).collect();
        loaded.held.require_all(&list)?;
        loaded.held.require_extras(account)?;
        tx.commit().await?;
        Ok((loaded, needs))
    }

    /// `load` for a code request: whether it touches a secure code type depends on the code records the project
    /// already stores, so the reason is computed from the document this same transaction read, the profile read in
    /// it must hold edit_secure_codes when there is one, and the reason is returned for the saving transaction.
    pub(crate) async fn load_secure_checked(
        &self,
        project_id: &str,
        account: &Account,
        reason: impl FnOnce(&sam_domain::workspace::ProjectDocument) -> Option<String>,
) -> Result<(LoadedProject, Option<String>), Failure> {
        self.load_item_checked(project_id, account, sam_domain::privileges::AccessItem::EditSecureCodes, reason).await
    }

    /// Load a project for writing and, when `reason` names why the request needs `item` on this
    /// document, require the account to hold it. The caller requires the same item again at save.
    pub(crate) async fn load_item_checked(
        &self,
        project_id: &str,
        account: &Account,
        item: sam_domain::privileges::AccessItem,
        reason: impl FnOnce(&sam_domain::workspace::ProjectDocument) -> Option<String>,
) -> Result<(LoadedProject, Option<String>), Failure> {
        let mut client = self.pool.get().await?;
        let tx = client.build_transaction()
.isolation_level(IsolationLevel::RepeatableRead)
.read_only(true)
.start().await?;
        let loaded = Self::load_in(&tx, project_id, account, ProjectAccess::Write).await?;
        let because = reason(&loaded.project.state.document);
        if let Some(because) = &because {
            loaded.held.require_item(item, because)?;
        }
        tx.commit().await?;
        Ok((loaded, because))
    }

    pub(crate) async fn load_group(
        &self,
        ids: &[&str],
        account: &Account,
        access: ProjectAccess,
) -> Result<Vec<LoadedProject>, Failure> {
        let mut client = self.pool.get().await?;
        let tx = client.build_transaction()
.isolation_level(IsolationLevel::RepeatableRead)
.read_only(true)
.start().await?;
        let mut projects = Vec::with_capacity(ids.len());
        for id in ids {
            projects.push(Self::load_in(&tx, id, account, access).await?);
        }
        tx.commit().await?;
        Ok(projects)
    }

    pub(crate) async fn load_schedule(
        &self, id: &str, account: &Account, expected: i64,
        options: Option<&sam_domain::schedule::ScheduleSettings>,
) -> Result<(ProjectRevision, BTreeMap<String, ProjectRevision>), Failure> {
        let mut client = self.pool.get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        let current = Self::load_in(&tx, id, account, ProjectAccess::Write).await?.project;
        if expected != current.revision {
            return Err(Failure::Conflict(current.revision));
        }
        let mut peers = BTreeMap::new();
        let settings = options.unwrap_or(&current.state.document.settings);
        for peer in closed_peer_ids_with_settings(&current.state.document, settings) {
            let loaded = Self::load_in(&tx, peer, account, ProjectAccess::FullRead).await?;
            peers.insert(peer.into(), loaded.project);
        }
        tx.commit().await?;
        Ok((current, peers))
    }

    pub(crate) async fn load_in(
        tx: &tokio_postgres::Transaction<'_>,
        project_id: &str,
        account: &Account,
        access: ProjectAccess,
) -> Result<LoadedProject, Failure> {
        let required = account.privilege_for(access)?;
        if access == ProjectAccess::Write && let Some(privilege) = account.global {
            crate::global_security::authorize_privilege(tx, account, privilege, false).await?;
        }
        let held = authz::authorize_project(tx, account, project_id, required, false).await?;
        if access == ProjectAccess::Write {
            // The route's privilege is held; the commands of the body may need more (command_privileges.rs).
            held.require_all(&account.also)?;
            held.require_extras(account)?;
        }
        if access == ProjectAccess::Write {
            // A change another person's lock would refuse at the save is refused at its Preview too.
            crate::checkout::require_writable_in_preview(tx, project_id, account).await?;
        }
        let row = tx
.query_opt(
                "SELECT p.head_revision, r.state_payload, r.saved_at
             FROM sam_project_memberships m
             JOIN sam_active_credentials a ON a.account_id = m.account_id
             JOIN sam_projects p ON p.project_id = m.project_id
             JOIN sam_project_revisions r
               ON r.project_id = p.project_id AND r.revision = p.head_revision
             WHERE m.project_id = $1 AND a.account_id = $2 AND a.token_digest = $3 AND p.converted_into IS NULL",
                &[&project_id, &account.id, &account.token_digest.as_slice()],
)
.await?
.ok_or(Failure::NotFound)?;
        let state = xer_sources::read_state(tx, row.get(1)).await?;
        if state.document.input.project.id != project_id {
            return Err(Failure::Invariant(
                "Stored project identity does not match its revision.",
));
        }
        let (full_access, alone) = match require_read_scope(tx, account, &state, false).await {
            Ok(alone) => (true, alone),
            Err(Failure::NotFound) if access == ProjectAccess::VisibleRead => (false, false),
            Err(error) => return Err(error),
        };
        Ok(LoadedProject {
            project: ProjectRevision {
                revision: row.get(0),
                state,
            },
            held,
            full_access,
            alone,
            saved_at: row.get(2),
        })
    }

    pub(crate) async fn save(
        &self,
        project_id: &str,
        account: &Account,
        expected: i64,
        state: ProjectState,
) -> Result<ProjectRevision, Failure> {
        self.save_checked(project_id, account, expected, state, true).await
    }

    pub(crate) async fn save_schedule(
        &self, id: &str, account: &Account, expected: i64, state: ProjectState,
        peers: &BTreeMap<String, i64>, changed: bool,
) -> Result<ProjectRevision, Failure> {
        if peers.is_empty() {
            let saved = self.save_checked(id, account, expected, state, changed).await?;
            self.keep_export_base_after_save(id, &saved);
            return Ok(saved);
        }
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        // Match the group and administrative save order before locking any head.
        tx.query_one("SELECT pg_advisory_xact_lock_shared($1)", &[&migration::BATCH_LOCK]).await?;
        let ids: Vec<_> = peers.keys().map(String::as_str).chain(std::iter::once(id)).collect();
        let rows = tx.query(
            "SELECT project_id, head_revision FROM sam_projects WHERE project_id = ANY($1)
             ORDER BY project_id FOR NO KEY UPDATE",
            &[&ids],
).await?;
        if rows.len() != ids.len() {
            return Err(Failure::NotFound);
        }
        for row in rows {
            let project: &str = row.get(0);
            let current: i64 = row.get(1);
            if project == id {
                if current != expected {
                    return Err(Failure::Conflict(current));
                }
            } else if peers.get(project) != Some(&current) {
                return Err(Failure::PreviewMismatch);
            }
        }
        for peer in peers.keys() {
            let loaded = Self::load_in(&tx, peer, account, ProjectAccess::FullRead).await?;
            require_read_scope(&tx, account, &loaded.project.state, true).await?;
        }
        let saved = Self::save_in(&tx, id, account, expected, state, changed).await?;
        fault_point!("pg:before-commit")?;
        tx.commit().await?;
        fault_point!("pg:after-commit")?;
        self.keep_export_base_after_save(id, &saved);
        Ok(saved)
    }

    pub(crate) async fn save_checked(
        &self,
        project_id: &str,
        account: &Account,
        expected: i64,
        state: ProjectState,
        changed: bool,
) -> Result<ProjectRevision, Failure> {
        self.save_with_specifications(project_id, account, ProjectRevision { revision: expected, state }, changed, &[]).await
    }

    pub(crate) async fn save_with_specifications(
        &self,
        id: &str,
        account: &Account,
        project: ProjectRevision,
        changed: bool,
        pins: &[(&sam_domain::planner_profiles::SpecificationPin, &sam_domain::global_change::Rule)],
) -> Result<ProjectRevision, Failure> {
        let ProjectRevision { revision, state } = project;
        let (revision, _) = self.save_text(id, account, revision, &state, changed, pins, None).await?;
        Ok(ProjectRevision { revision, state })
    }

    /// `save_with_specifications`; `text` is `state` as it is stored, when the caller made it already. The revision, and when it
    /// was saved if it is a new one.
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn save_text(
        &self,
        id: &str,
        account: &Account,
        expected: i64,
        state: &ProjectState,
        changed: bool,
        pins: &[(&sam_domain::planner_profiles::SpecificationPin, &sam_domain::global_change::Rule)],
        text: Option<&[u8]>,
) -> Result<(i64, Option<std::time::SystemTime>), Failure> {
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        if !pins.is_empty() {
            tx.query_one("SELECT pg_advisory_xact_lock_shared($1)", &[&crate::planner_profiles::LOCK]).await?;
            crate::planner_profiles::read(&tx, account).await?
.check_specifications(pins).map_err(|_| Failure::PreviewMismatch)?;
        }
        // Admin Preferences, ID Lengths: each ID a staged edit adds or changes fits the server's lengths,
        // as the standard behaviour applies them "when you add new codes or edit existing codes"; IDs already saved are not checked.
        if changed {
            let lengths = crate::admin_preferences::load(&tx, false).await?.settings.id_lengths;
            // The saved version is read, which takes a while for a big project, only to excuse an ID that does not fit.
            if !lengths.fit(&state.document) && let Some(row) = tx.query_opt(
                "SELECT r.state_payload FROM sam_project_revisions r
                 JOIN sam_projects p ON (p.project_id, p.head_revision) = (r.project_id, r.revision)
                 WHERE p.project_id = $1",
                &[&id],
).await? {
                let saved: serde_json::Value = serde_json::from_slice(&row.get::<_, Vec<u8>>(0))?;
                lengths.check_new_ids_saved(&saved["document"], &state.document).map_err(Failure::Invalid)?;
            }
        }
        let revision = Self::save_text_in(&tx, id, account, expected, state, changed, text).await?;
        let saved_at = if changed {
            Some(tx.query_one("SELECT saved_at FROM sam_project_revisions WHERE project_id = $1 AND revision = $2", &[&id, &revision]).await?.get(0))
        } else { None };
        fault_point!("pg:before-commit")?;
        tx.commit().await?;
        fault_point!("pg:after-commit")?;
        Ok((revision, saved_at))
    }

    pub(crate) async fn calendar_source_in(
        tx: &tokio_postgres::Transaction<'_>,
        account: &Account,
        source: &sam_commands::calendars::CopySource,
) -> Result<ProjectRevision, Failure> {
        authz::authorize_project(tx, account, &source.project_id, Privilege::View, true).await?;
        let head: i64 = tx.query_opt(
            "SELECT head_revision FROM sam_projects WHERE project_id = $1 FOR SHARE",
            &[&source.project_id],
).await?.ok_or(Failure::NotFound)?.get(0);
        let loaded = Self::load_in(tx, &source.project_id, account, ProjectAccess::FullRead).await?;
        require_read_scope(tx, account, &loaded.project.state, true).await?;
        if head != source.expected_revision {
            return Err(Failure::Conflict(head).for_group_member(&source.project_id));
        }
        Ok(loaded.project)
    }

    pub(crate) async fn save_calendar_copy(
        &self, id: &str, account: &Account, project: ProjectRevision, changed: bool,
        source: &sam_commands::calendars::CopySource,
) -> Result<ProjectRevision, Failure> {
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        Self::calendar_source_in(&tx, account, source).await?;
        let saved = Self::save_in(&tx, id, account, project.revision, project.state, changed).await?;
        fault_point!("pg:before-commit")?;
        tx.commit().await?;
        fault_point!("pg:after-commit")?;
        Ok(saved)
    }

    pub(crate) async fn save_group(
        &self,
        account: &Account,
        projects: Vec<(ExpectedProject, ProjectState, bool)>,
) -> Result<Vec<SavedProject>, Failure> {
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        // Owner-local batches lock heads in request order. Share their gate
        // before taking any head lock, while allowing group saves to overlap.
        tx.query_one("SELECT pg_advisory_xact_lock_shared($1)", &[&migration::BATCH_LOCK]).await?;
        let mut saved = Vec::with_capacity(projects.len());
        for (member, state, changed) in projects {
            let id = member.id;
            let revision = Self::save_in(&tx, &id, account, member.revision, state, changed)
.await.map_err(|error| error.for_group_member(&id))?;
            saved.push(SavedProject {
                id,
                revision: revision.revision,
                data_date: revision.state.document.input.project.data_date,
            });
            fault_point!("pg:group-after-member")?;
        }
        fault_point!("pg:before-commit")?;
        tx.commit().await?;
        fault_point!("pg:after-commit")?;
        Ok(saved)
    }

    pub(crate) async fn save_in(
        tx: &tokio_postgres::Transaction<'_>,
        project_id: &str,
        account: &Account,
        expected: i64,
        state: ProjectState,
        changed: bool,
) -> Result<ProjectRevision, Failure> {
        let revision = Self::save_text_in(tx, project_id, account, expected, &state, changed, None).await?;
        Ok(ProjectRevision { revision, state })
    }

    /// `save_in`; `text` is `state` as it is stored, from whoever made it already.
    async fn save_text_in(
        tx: &tokio_postgres::Transaction<'_>,
        project_id: &str,
        account: &Account,
        expected: i64,
        state: &ProjectState,
        changed: bool,
        text: Option<&[u8]>,
) -> Result<i64, Failure> {
        if state.document.input.project.id != project_id {
            return Err(Failure::Invariant(
                "Edited project identity does not match its revision.",
));
        }
        // A concurrent profile, grant or token change must commit before this check or wait until
        // this save commits. A pre-scheduling check alone is stale.
        if let Some(privilege) = account.global {
            crate::global_security::authorize_privilege(tx, account, privilege, true).await?;
        }
        let held = authz::authorize_project(tx, account, project_id, account.write_privilege()?, true).await?;
        held.require_all(&account.also)?;
        held.require_extras(account)?;
        crate::checkout::require_unlocked(tx, project_id, account).await?;
        require_read_scope(tx, account, state, true).await?;
        if !state.document.interproject_relationships.is_empty() {
            let peers = state.document.interproject_relationships.iter()
.flat_map(|link| [&link.predecessor.project, &link.successor.project])
.filter(|peer| peer.as_str() != project_id).collect::<BTreeSet<_>>()
.into_iter().collect::<Vec<_>>();
            let heads = tx.query(
                "SELECT converted_into FROM sam_projects WHERE project_id = ANY($1) ORDER BY project_id FOR SHARE",
                &[&peers],
).await?;
            if heads.iter().any(|row| row.get::<_, Option<String>>(0).is_some()) {
                return Err(Failure::Invalid("An external relationship references a project converted to a baseline.".into()));
            }
        }
        fault_point!("pg:after-membership")?;
        if !changed {
            let current: i64 = tx.query_one(
                "SELECT head_revision FROM sam_projects WHERE project_id = $1 FOR UPDATE",
                &[&project_id],
).await?.get(0);
            if current != expected {
                return Err(Failure::Conflict(current));
            }
            return Ok(current);
        }
        let next = expected
.checked_add(1)
.ok_or(Failure::Invariant("Project revisions exhausted."))?;
        let made;
        let bytes = match text {
            Some(text) => text,
            None => { made = serde_json::to_vec(state)?; &made }
        };
        let changed = tx
.execute(
                "UPDATE sam_projects SET head_revision = $3
             WHERE project_id = $1 AND head_revision = $2",
                &[&project_id, &expected, &next],
)
.await?;
        if changed == 0 {
            let row = tx
.query_one(
                    "SELECT head_revision FROM sam_projects WHERE project_id = $1",
                    &[&project_id],
)
.await?;
            return Err(Failure::Conflict(row.get(0)));
        }
        fault_point!("pg:after-head-update")?;
        xer_sources::insert_revision(tx, project_id, next, bytes, state, Some(&account.id)).await?;
        crate::agents::attribute(tx, account, project_id, next).await?;
        fault_point!("pg:after-history-insert")?;
        // A changed responsible manager moves the OBS-derived grants with it (ADMINISTRATION-002).
        crate::global_security::sync(tx, Some((project_id, state))).await?;
        Ok(next)
    }

    pub(crate) async fn seed(&self, state: ProjectState) -> Result<String, Failure> {
        sam_commands::resource_distribution::require_unplanned_recovery(&state.document).map_err(Failure::Invalid)?;
        let session = Session::from_persisted_state(state, 1).map_err(Failure::Invalid)?;
        sam_domain::structure_codes::require_reviewed_admission(session.document()).map_err(Failure::Invalid)?;
        sam_domain::thresholds::require_reviewed_admission(session.document()).map_err(Failure::Invalid)?;
        sam_domain::summaries::require_reviewed_admission(&session.state().summaries).map_err(Failure::Invalid)?;
        sam_domain::subject_udf::require_reviewed_admission(session.document()).map_err(Failure::Invalid)?;
        sam_domain::reflections::require_reviewed_admission(&session.state().reflections).map_err(Failure::Invalid)?;
        sam_commands::compat_conversion::require_conversion_record(session.document(), "Nothing was created.").map_err(Failure::Invalid)?;
        let id = session.document().input.project.id.clone();
        let bytes = serde_json::to_vec(session.state())?;
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        if !insert_initial_project(&tx, &id, &bytes).await? {
            return Err(Failure::Invalid(
                "This project is already provisioned.".into(),
));
        }
        crate::team_access::project(&tx, Some(&id)).await?;
        tx.commit().await?;
        Ok(id)
    }

    pub(crate) async fn provision_account(
        &self,
        id: &str,
        digest: [u8; 32],
) -> Result<(), Failure> {
        if id.is_empty() || id.trim() != id {
            return Err(Failure::Invalid(
                "Use a non-empty account ID without surrounding spaces.".into(),
));
        }
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&crate::accounts::ACCOUNT_LOCK]).await?;
        // The server-machine operator path. A name that differs only in letter case is a different
        // spelling of an existing account, so it is refused rather than creating a second one.
        let existing = tx.query_opt(
            "SELECT account_id, deleted_at IS NOT NULL FROM sam_accounts WHERE lower(account_id) = lower($1)", &[&id]).await?;
        if let Some(row) = existing {
            if row.get::<_, bool>(1) {
                return Err(Failure::Invalid("The deleted SAM account name is reserved for history.".into()));
            }
            if row.get::<_, &str>(0) != id {
                return Err(Failure::Invalid("An account with this name, ignoring letter case, already exists.".into()));
            }
        }
        tx
.execute(
                "INSERT INTO sam_accounts (account_id, token_digest) VALUES ($1, $2)
             ON CONFLICT (account_id) DO UPDATE SET token_digest = excluded.token_digest,
                 revision = sam_accounts.revision + 1",
                &[&id, &digest.as_slice()],
)
.await?;
        crate::team_access::account(&tx, id).await?;
        tx.commit().await?;
        Ok(())
    }

    /// The server-machine operator path: give the account the named profile on the project.
    pub(crate) async fn set_profile(
        &self,
        project: &str,
        account: &str,
        profile: &str,
) -> Result<(), Failure> {
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&crate::accounts::ACCOUNT_LOCK]).await?;
        if tx.query_opt("SELECT 1 FROM sam_accounts WHERE account_id = $1 AND deleted_at IS NULL", &[&account]).await?.is_none() {
            return Err(Failure::Invalid(format!("There is no current SAM account {account}.")));
        }
        if tx.query_opt("SELECT 1 FROM sam_projects WHERE project_id = $1", &[&project]).await?.is_none() {
            // Round 2: an unknown project reached the person as "db error" (the foreign key's refusal).
            let held: Vec<String> = tx.query("SELECT project_id FROM sam_projects ORDER BY project_id LIMIT 20", &[]).await?
.iter().map(|row| row.get::<_, String>(0)).collect();
            return Err(Failure::Invalid(if held.is_empty() {
                format!("There is no project {project} on this server, and it holds no projects yet.")
            } else {
                format!("There is no project {project} on this server. It holds: {}.", held.join(", "))
            }));
        }
        if tx.query_opt("SELECT 1 FROM sam_security_profiles WHERE profile_name = $1 FOR SHARE", &[&profile]).await?.is_none() {
            return Err(Failure::Invalid(format!("There is no security profile {profile}.")));
        }
        crate::seats::require_profile_fits(&tx, account, profile).await?;
        tx.execute(
            "INSERT INTO sam_project_memberships (project_id, account_id, profile) VALUES ($1, $2, $3)
             ON CONFLICT (project_id, account_id) DO UPDATE SET profile = excluded.profile, granted_by_obs = NULL",
            &[&project, &account, &profile],
).await?;
        tx.execute("UPDATE sam_accounts SET revision = revision + 1 WHERE account_id = $1", &[&account]).await?;
        tx.commit().await?;
        Ok(())
    }
}

/// The built-in profile that carries a legacy role name (the server-machine `role` command and the older account requests).
pub(crate) fn builtin_profile_for_role(role: &str) -> Option<&'static str> {
    match role {
        "viewer" => Some("Viewer"),
        "editor" => Some("Editor"),
        _ => None,
    }
}

/// What is made in a class says so wherever it goes.
fn marked(mut state: ProjectState) -> Result<ProjectState, Failure> {
    if let Some(mark) = crate::class::mark().filter(|mark| sam_commands::exercises::mark_of(&state.document).as_deref() != Some(mark.as_str())) {
        sam_commands::exercises::put_mark(&mut state.document, &mark).map_err(Failure::Invalid)?;
    }
    Ok(state)
}

async fn insert_initial_project(
    tx: &tokio_postgres::Transaction<'_>,
    id: &str,
    bytes: &[u8],
) -> Result<bool, Failure> {
    let read: ProjectState = serde_json::from_slice(bytes)?;
    let before = sam_commands::exercises::mark_of(&read.document);
    let incoming = marked(read)?;
    let changed = if sam_commands::exercises::mark_of(&incoming.document) != before { Some(serde_json::to_vec(&incoming)?) } else { None };
    let bytes = changed.as_deref().unwrap_or(bytes);
    sam_domain::baselines::require_readable_admission(&incoming).map_err(Failure::Invalid)?;
    sam_commands::resource_distribution::require_unplanned_recovery(&incoming.document).map_err(Failure::Invalid)?;
    let inserted = tx.execute(
        "INSERT INTO sam_projects (project_id, head_revision) VALUES ($1, 1)
         ON CONFLICT (project_id) DO NOTHING",
        &[&id],
).await?;
    if inserted == 0 {
        return Ok(false);
    }
    xer_sources::insert_revision(tx, id, 1, bytes, &incoming, None).await?;
    Ok(true)
}

/// Whether the account may read every project this one holds something of; `true` when it holds nothing of another one.
pub(crate) async fn require_read_scope(
    tx: &tokio_postgres::Transaction<'_>,
    account: &Account,
    state: &ProjectState,
    lock_memberships: bool,
) -> Result<bool, Failure> {
    let scope = project_read_scope(state).map_err(|_| Failure::NotFound)?;
    if scope.is_empty() {
        return Ok(true);
    }
    let ids: Vec<_> = scope.keys().collect();
    let converted_sources: Vec<_> = state.baselines.values().filter_map(|b| b.converted_from.as_deref()).collect();
    let query = "SELECT p.project_id,
                        convert_from(r.state_payload, 'UTF8')::jsonb #>> '{document,original_source_xer,sha256}',
                        convert_from(r.state_payload, 'UTF8')::jsonb #>> '{document,source_xer,sha256}'
                 FROM sam_project_memberships m
                 JOIN sam_security_profiles sp ON sp.profile_name = m.profile
                 JOIN sam_projects p USING (project_id)
                 JOIN sam_project_revisions r ON (r.project_id, r.revision) = (p.project_id, p.head_revision)
                 WHERE p.project_id = ANY($1) AND m.account_id = $2
                   AND (NOT (p.project_id = ANY($3)) OR
                     (sp.privileges @> ARRAY['see_costs', 'see_proficiency', 'see_resources']::text[]
                       AND COALESCE(cardinality(m.resource_roots), 0) = 0))";
    let rows = if lock_memberships {
        tx.query(&format!("{query} ORDER BY p.project_id FOR SHARE OF m, sp"), &[&ids, &account.id, &converted_sources]).await?
    } else {
        tx.query(query, &[&ids, &account.id, &converted_sources]).await?
    };
    if rows.len() != ids.len() || rows.iter().any(|row| !origins_match(row, &scope[row.get::<_, &str>(0)])) {
        return Err(Failure::NotFound);
    }
    Ok(false)
}

fn origins_match(row: &tokio_postgres::Row, required: &BTreeSet<String>) -> bool {
    let original: Option<&str> = row.get(1);
    let working: Option<&str> = row.get(2);
    required.iter().all(|digest| [original, working].contains(&Some(digest.as_str())))
}

fn require_loopback_database(config: &Config) -> Result<(), Failure> {
    let hosts = config.get_hosts();
    let addresses = config.get_hostaddrs();
    let all_hosts_are_loopback = hosts.iter().all(|host| match host {
        Host::Tcp(address) => address.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback()),
        #[cfg(unix)]
        Host::Unix(_) => false,
    });
    if (hosts.is_empty() && addresses.is_empty())
        || !all_hosts_are_loopback
        || !addresses.iter().all(IpAddr::is_loopback)
    {
        return Err(Failure::Invalid(
            "Set SAM_DATABASE_URL to PostgreSQL on a loopback IP address.".into(),
));
    }
    Ok(())
}

fn require_schema_version(version: i32) -> Result<(), Failure> {
    if version != SCHEMA_VERSION {
        return Err(Failure::Invariant(
            "The database schema version is incompatible with this build.",
));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn shared_test_store_is_ready_for_agent_access() {
        let Some(store) = Store::connect_test_database().await else { return };
        store.check_schema().await.unwrap();
        let client = store.pool().get().await.unwrap();
        let version: i32 = client.query_one(
            "SELECT version FROM sam_schema_version WHERE only_row", &[],
).await.unwrap().get(0);
        assert!(version > schema_before_migration("078-agent-access.sql"));
    }

    #[test]
    fn accepts_only_canonical_synthetic_tokens() {
        assert!(token_digest(&"a7".repeat(32)).is_some());
        assert!(token_digest(&"a7".repeat(31)).is_none());
        assert!(token_digest(&"A7".repeat(32)).is_none());
        assert!(token_digest(&"g7".repeat(32)).is_none());
    }

    #[test]
    fn database_credentials_stay_on_the_server_machine() {
        for valid in ["host=127.0.0.1", "host=::1", "hostaddr=127.0.0.1"] {
            assert!(
                require_loopback_database(&valid.parse().unwrap()).is_ok(),
                "{valid}"
);
        }
        for invalid in [
            "dbname=sam",
            "host=192.168.0.4",
            "host=localhost",
            "host=127.0.0.1 hostaddr=192.168.0.4",
            "host=127.0.0.1,192.168.0.4",
        ] {
            assert!(
                require_loopback_database(&invalid.parse().unwrap()).is_err(),
                "{invalid}"
);
        }
    }
}
