//! SAM-only shared backup and restore.
//!
//! A backup is one consistent snapshot (a read-only REPEATABLE READ transaction) of every table that
//! holds accounts, project roles and grants, project revisions, migrated baseline history and the
//! company and EPS directories. It is written as one JSON-lines file per table, with a manifest that
//! carries each table's row count and SHA-256, into a hidden partial folder that is renamed to its
//! final name only after every file and the manifest are complete. Restore verifies the files first,
//! needs an empty database, and compares the restored tables to the manifest before it commits.
use crate::{error::Failure, store::{MIGRATION_LOCK, MIGRATIONS, SCHEMA_VERSION, Store, schema_before_migration}};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{fs, io::{BufRead, BufReader, Write}, path::{Path, PathBuf}};
use tokio_postgres::{IsolationLevel, Transaction};

/// Table, then the order that makes a snapshot comparable between clusters. Restore inserts in this order.
pub(crate) const TABLES: &[(&str, &str)] = &[
    // Restore the live accounts and reserved author names before rows that refer to either.
    ("sam_accounts", "account_id COLLATE \"C\""),
    ("sam_projects", "project_id COLLATE \"C\""),
    ("sam_project_revisions", "project_id COLLATE \"C\", revision"),
    ("sam_security_profiles", "profile_name COLLATE \"C\""),
    ("sam_project_memberships", "project_id COLLATE \"C\", account_id COLLATE \"C\""),
    ("sam_admins", "account_id COLLATE \"C\""),
    ("sam_migration_projects", "source_namespace COLLATE \"C\", source_id COLLATE \"C\""),
    ("sam_migration_batches", "source_namespace COLLATE \"C\", batch_id COLLATE \"C\""),
    ("sam_migration_eps_directories", "source_namespace COLLATE \"C\""),
    ("sam_migration_eps_nodes", "source_namespace COLLATE \"C\", source_id COLLATE \"C\""),
    // The retired column is part of current backups. Older rows are restored as active.
    ("sam_company_objects", "source_namespace COLLATE \"C\", kind COLLATE \"C\", source_id COLLATE \"C\""),
    ("sam_company_projections", "project_id COLLATE \"C\", kind COLLATE \"C\", local_id COLLATE \"C\""),
    ("sam_migration_eps_placements", "source_namespace COLLATE \"C\", project_source_id COLLATE \"C\""),
    ("sam_eps_managers", "source_namespace COLLATE \"C\", account_id COLLATE \"C\""),
    ("sam_migrated_baseline_history", "project_id COLLATE \"C\", baseline_id COLLATE \"C\""),
    ("sam_layouts", "project_id COLLATE \"C\", scope COLLATE \"C\", owner_account COLLATE \"C\", name COLLATE \"C\""),
    ("sam_reports", "project_id COLLATE \"C\", name COLLATE \"C\""),
    ("sam_layout_scopes", "scope COLLATE \"C\", account_id COLLATE \"C\", view COLLATE \"C\", name COLLATE \"C\""),
    ("sam_offline_projects", "project_id COLLATE \"C\""),
    ("sam_offline_accounts", "account_id COLLATE \"C\""),
    ("sam_offline_sessions", "project_id COLLATE \"C\", account_id COLLATE \"C\""),
    ("sam_offline_history", "history_id"),
    ("sam_account_info", "account_id COLLATE \"C\""),
    ("sam_account_audit", "audit_id"),
    ("sam_consent_versions", "version"),
    ("sam_consent_acks", "account_id COLLATE \"C\", version"),
    ("sam_project_copy_log", "log_id"),
    // migrated server, and a restore would have lost them). Each refers only to tables restored above.
    ("sam_currency_dictionary", "only_row"),
    ("sam_admin_preferences", "only_row"),
    ("sam_activity_posts", "seq"),
    ("sam_activity_read_state", "project_id COLLATE \"C\", activity_id COLLATE \"C\", account_id COLLATE \"C\""),
    ("sam_activity_owners", "project_id COLLATE \"C\", activity_id COLLATE \"C\""),
    ("sam_enterprise_codes", "only_row"),
    ("sam_user_preferences", "account_id COLLATE \"C\""),
    ("sam_admin_categories", "only_row"),
    ("sam_finance_dictionary", "only_row"),
    ("sam_mail_settings", "account_id COLLATE \"C\""),
    ("sam_issue_notifications", "project_id COLLATE \"C\", issue_id COLLATE \"C\", seq"),
    ("sam_portfolios", "only_row"),
    ("sam_obs", "only_row"),
    ("sam_global_security", "only_row"),
    ("sam_planner_profiles", "account_id COLLATE \"C\""),
    ("sam_xer_sources", "sha256 COLLATE \"C\""),
    ("sam_revision_xer_sources", "project_id COLLATE \"C\", revision, role COLLATE \"C\""),
    ("sam_checkout_generations", "project_id COLLATE \"C\""),
    ("sam_exchange_template_catalog", "only_row"),
    ("sam_cpp_templates", "only_row"),
    // LDAP sign-in: the settings row (search password sealed) and the mapped accounts.
    ("sam_ldap_settings", "only_row"),
    ("sam_ldap_accounts", "account_id COLLATE \"C\""),
    // Timesheet approval.
    ("sam_timesheet_approvals", "only_row"),
    // The 0.4 features' records of a shared project and their audit log (r25, migration 075).
    ("sam_shared_records", "project_id COLLATE \"C\", kind COLLATE \"C\", name COLLATE \"C\""),
    ("sam_shared_record_log", "log_id"),
    // Account seats (migration 076): editor or viewer. An account with no row is an editor.
    ("sam_account_seats", "account_id COLLATE \"C\""),
    // Sharing one project (migration 080). A restored link works again, as the project it opens is there again.
    ("sam_guests", "account_id COLLATE \"C\""),
    ("sam_project_sharing", "project_id COLLATE \"C\""),
    ("sam_project_shares", "project_id COLLATE \"C\", account_id COLLATE \"C\""),
    // Exercises of a class (migration 083).
    ("sam_exercises", "exercise_id"),
    ("sam_exercise_copies", "exercise_id, account_id COLLATE \"C\""),
    // Progress by phone (migration 084). A restored link works again until it ends, as the project it asks about is there again.
    ("sam_progress_links", "link_id"),
    // Updates somebody approves (migration 086).
    ("sam_updates", "project_id COLLATE \"C\", number"),
    // Links that need no account: what they show is there again, so they work again.
    ("sam_owner_links", "project_id COLLATE \"C\""),
    ("sam_table_links", "account_id COLLATE \"C\""),
    // A class (migration 087).
    ("sam_exercise_ways", "exercise_id"),
    ("sam_exercise_members", "exercise_id, account_id COLLATE \"C\""),
    ("sam_group_copies", "exercise_id, group_no"),
    ("sam_class_links", "account_id COLLATE \"C\""),
    ("sam_class_rules", "only_row"),
    // Projects the team's rule passes by (migration 088).
    ("sam_projects_apart", "project_id COLLATE \"C\""),
    // What people said about the columns of their spreadsheets (migration 089).
    ("sam_sheet_columns", "headings COLLATE \"C\""),
];
/// Operational tables a backup deliberately leaves out: job definitions and their log describe this server's
/// own schedule and history, and the schema version is rebuilt by the migrations.
// Check-out locks belong to the running server (a restore never revives an old lock), and captured mail is the test
// mode's outbox.
// Restore account hashes and audit history, but never resurrect a signed-in session.
pub(crate) const EXCLUDED: &[&str] = &["sam_schema_version", "sam_job_definitions", "sam_job_runs", "sam_project_locks", "sam_mail_capture", "sam_password_sessions", "sam_cloud_passes", "sam_agent_clients", "sam_agent_codes", "sam_agent_grants", "sam_spent_refresh", "sam_export_bases", "sam_revision_changes", "sam_project_listing", "sam_project_facts", "sam_project_found", "sam_project_kept", "sam_brings", "sam_bring_files", "sam_bring_projects"];
const FORMAT: u32 = 1;
const PROJECT_CHECKER_PROFILE_MIGRATION: &str = "062-project-checker-profile.sql";
const BASELINE_CONVERSION_MIGRATION: &str = "063-baseline-conversion.sql";
const CHECKOUT_GENERATIONS_MIGRATION: &str = "064-checkout-generations.sql";
const CALENDAR_RETIREMENT_MIGRATION: &str = "065-company-calendar-retirement.sql";
const EXCHANGE_TEMPLATES_MIGRATION: &str = "066-exchange-templates.sql";
const CPP_TEMPLATES_MIGRATION: &str = "067-cpp-templates.sql";
const ACCOUNT_DELETION_MIGRATION: &str = "068-account-deletion.sql";
/// Changes only a check on sam_job_definitions, which no backup holds: a backup from just before it has the shape of one
/// from just before the mail password migration.
const PROJECT_JOB_KINDS_MIGRATION: &str = "069-project-job-kinds.sql";
const MAIL_PASSWORD_SEALED_MIGRATION: &str = "070-mail-password-sealed.sql";
const LDAP_SIGN_IN_MIGRATION: &str = "071-ldap-sign-in.sql";
const TIMESHEET_APPROVALS_MIGRATION: &str = "072-timesheet-approvals.sql";
/// before it has the current shape.
const XER_SOURCE_LIMIT_MIGRATION: &str = "073-xer-source-limit.sql";
/// before it has the current shape.
const EXPORT_BASE_MIGRATION: &str = "074-export-base.sql";
/// r25: adds `sam_shared_records` and `sam_shared_record_log`. A backup written just before it restores without them,
/// which leaves the records of the 0.4 features empty.
const SHARED_RECORDS_MIGRATION: &str = "075-shared-records.sql";
/// Cloud round r32: adds `sam_account_seats`. A backup written just before it restores without it, which leaves every
/// account an editor.
const ACCOUNT_SEATS_MIGRATION: &str = "076-account-seats.sql";
/// Cloud sign-in passes are excluded. Only the app name on saved revisions survives a restore.
const CLOUD_SIGN_IN_MIGRATION: &str = "077-cloud-sign-in.sql";
const AGENT_ACCESS_MIGRATION: &str = "078-agent-access.sql";
/// Sharing one project (0.4.9): four built-in profiles, then the tables. A backup written before them restores with nothing
/// shared, and gets the profiles.
const SHARE_PROFILES_MIGRATION: &str = "079-share-profiles.sql";
const PROJECT_SHARING_MIGRATION: &str = "080-project-sharing.sql";
/// Adds `sam_revision_changes`, which the server works out again (see EXCLUDED), so a backup written just before it has the
/// current shape.
const REVISION_CHANGES_MIGRATION: &str = "081-revision-changes.sql";
/// Which version a restored one came from. A backup written just before it restores without that.
const HISTORY_LINES_MIGRATION: &str = "082-history-lines.sql";
/// Adds `sam_exercises` and `sam_exercise_copies`. A backup written just before it restores without exercises.
const EXERCISES_MIGRATION: &str = "083-exercises.sql";
/// Adds `sam_progress_links`. A backup written just before it restores without links.
const PROGRESS_LINKS_MIGRATION: &str = "084-progress-links.sql";
/// Adds `sam_project_facts`, `sam_project_found` and `sam_project_kept`, which the server works out again (see EXCLUDED), so a backup written just before
/// it has the current shape.
const PROJECT_FACTS_MIGRATION: &str = "085-project-facts.sql";
/// Adds `sam_updates`. A backup written just before it restores without updates.
const UPDATES_MIGRATION: &str = "086-updates.sql";
/// Adds the groups and the rules of a class. A backup written just before it restores with everybody working alone.
const CLASS_MIGRATION: &str = "087-class-groups.sql";
const FILES_BROUGHT_MIGRATION: &str = "088-files-brought.sql";
/// Adds `sam_sheet_columns`. A backup written just before it restores without it, and people are asked once more.
const SHEET_COLUMNS_MIGRATION: &str = "089-sheet-columns.sql";
const MAIL_SEALED_COLUMNS: [&str; 1] = ["password_sealed"];
const RETIREMENT_COLUMNS: [&str; 1] = ["retired"];
const PASSWORD_COLUMNS: [&str; 4] = ["password_algorithm", "password_iterations", "password_salt", "password_hash"];
const DELETION_COLUMNS: [&str; 1] = ["deleted_at"];
const CONVERSION_COLUMNS: [&str; 3] = ["converted_into", "converted_baseline", "converted_placement"];
const CHUNK: usize = 200;
const INSERT_BATCH_BYTES: usize = 8 << 20;

#[derive(Debug)]
pub(crate) enum BackupError {
    Cancelled,
    Failed(String),
}
impl From<Failure> for BackupError {
    fn from(error: Failure) -> Self {
        Self::Failed(match error { Failure::Invalid(m) => m, other => format!("The database refused the backup read: {other}") })
    }
}
impl From<std::io::Error> for BackupError {
    fn from(error: std::io::Error) -> Self { Self::Failed(format!("The backup folder could not be written: {error}")) }
}
impl From<tokio_postgres::Error> for BackupError {
    fn from(error: tokio_postgres::Error) -> Self { Self::Failed(format!("The database read failed during the backup: {error}")) }
}
impl From<deadpool_postgres::PoolError> for BackupError {
    fn from(error: deadpool_postgres::PoolError) -> Self { Self::Failed(format!("The database could not be reached for the backup: {error}")) }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
pub(crate) struct TableDigest {
    pub(crate) table: String,
    pub(crate) rows: u64,
    pub(crate) bytes: u64,
    pub(crate) sha256: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    format: u32,
    backup_id: String,
    schema_version: i32,
    snapshot_taken_at: String,
    tables: Vec<TableDigest>,
}

#[derive(Clone, Copy)]
struct BackupSchema {
    xer_sources: bool,
    account_passwords: bool,
    project_checker_profile_migration_applied: bool,
    baseline_conversion: bool,
    checkout_generations: bool,
    /// Migration 065: `sam_company_objects.retired`. Older rows restore as active (the column default).
    calendar_retirement: bool,
    /// Migration 066: `sam_exchange_template_catalog` (N24/N34). Earlier backups restore without it.
    exchange_templates: bool,
    /// Migration 067: `sam_cpp_templates` (N21 CPP export templates). Earlier backups restore without it.
    cpp_templates: bool,
    /// Migration 068: `sam_accounts.deleted_at` (A3 account deletion). Older rows restore as current accounts.
    account_deletion: bool,
    /// Migration 070: `sam_mail_settings.password_sealed`. Older rows carry the SMTP password as plain text in
    /// `password`; restore checks them against the manifest as they are and then encrypts them (mail.rs).
    mail_password_sealed: bool,
    /// Migration 071 (LDAP sign-in): `sam_ldap_settings` and `sam_ldap_accounts`. Earlier backups restore without them,
    /// which leaves LDAP sign-in off.
    ldap_sign_in: bool,
    /// Migration 072: `sam_timesheet_approvals`. Earlier backups restore without it, which leaves the
    /// timesheet approval book empty.
    timesheet_approvals: bool,
    /// Migration 075: `sam_shared_records` and `sam_shared_record_log` (r25). Earlier backups restore without them.
    shared_records: bool,
    /// Migration 076: `sam_account_seats`. Earlier backups restore without it.
    account_seats: bool,
    /// Migration 078 adds the app name to revision history. Earlier revisions restore with NULL.
    via_app: bool,
    /// Migration 080: `sam_guests`, `sam_project_sharing` and `sam_project_shares`. Earlier backups restore without them.
    sharing: bool,
    restored_from: bool,
    /// Migration 083: `sam_exercises` and `sam_exercise_copies`. Earlier backups restore without them.
    exercises: bool,
    /// Migration 084: `sam_progress_links`. Earlier backups restore without it.
    progress_links: bool,
    /// Migration 086: `sam_updates`, `sam_owner_links` and `sam_table_links`. Earlier backups restore without it.
    updates: bool,
    /// Migration 087: the groups and the rules of a class. Earlier backups restore without them.
    class: bool,
    /// Migration 088: the file a version came from. Earlier versions restore with NULL.
    file_sha256: bool,
    /// Migration 089: `sam_sheet_columns`. Earlier backups restore without it.
    sheet_columns: bool,
}

impl BackupSchema {
    const CURRENT: Self = Self {
        xer_sources: true,
        account_passwords: true,
        project_checker_profile_migration_applied: true,
        baseline_conversion: true,
        checkout_generations: true,
        calendar_retirement: true,
        exchange_templates: true,
        cpp_templates: true,
        account_deletion: true,
        mail_password_sealed: true,
        ldap_sign_in: true,
        timesheet_approvals: true,
        shared_records: true,
        account_seats: true,
        via_app: true,
        sharing: true,
        restored_from: true,
        exercises: true,
        progress_links: true,
        updates: true,
        class: true,
        file_sha256: true,
        sheet_columns: true,
    };

    fn for_version(version: i32) -> Option<Self> {
        // Every schema before migration 072 has no timesheet approval table; every one before 071 no LDAP tables;
        // every one before 070 keeps the SMTP password in plain text.
        let before_columns = Self { sheet_columns: false, ..Self::CURRENT };
        let before_files = Self { file_sha256: false, ..before_columns };
        let before_class = Self { class: false, ..before_files };
        let before_updates = Self { updates: false, ..before_class };
        let before_links = Self { progress_links: false, ..before_updates };
        let before_exercises = Self { exercises: false, ..before_links };
        let before_restore = Self { restored_from: false, ..before_exercises };
        let before_sharing = Self { sharing: false, ..before_restore };
        let before_agents = Self { via_app: false, ..before_sharing };
        let before_seats = Self { account_seats: false, ..before_agents };
        let before_records = Self { shared_records: false, ..before_seats };
        let before_timesheets = Self { timesheet_approvals: false, ..before_records };
        let before_ldap = Self { ldap_sign_in: false, ..before_timesheets };
        let plain = Self { mail_password_sealed: false, ..before_ldap };
        let legacy = Self { calendar_retirement: false, exchange_templates: false, cpp_templates: false, account_deletion: false, ..plain };
        if version == SCHEMA_VERSION {
            Some(Self::CURRENT)
        } else if version == schema_before_migration(SHEET_COLUMNS_MIGRATION) {
            Some(before_columns)
        } else if version == schema_before_migration(FILES_BROUGHT_MIGRATION) {
            Some(before_files)
        } else if version == schema_before_migration(CLASS_MIGRATION) {
            Some(before_class)
        } else if version == schema_before_migration(UPDATES_MIGRATION) || version == schema_before_migration(PROJECT_FACTS_MIGRATION) {
            Some(before_updates)
        } else if version == schema_before_migration(PROGRESS_LINKS_MIGRATION) {
            Some(before_links)
        } else if version == schema_before_migration(EXERCISES_MIGRATION) {
            Some(before_exercises)
        } else if version == schema_before_migration(HISTORY_LINES_MIGRATION) || version == schema_before_migration(REVISION_CHANGES_MIGRATION) {
            Some(before_restore)
        } else if version == schema_before_migration(PROJECT_SHARING_MIGRATION) || version == schema_before_migration(SHARE_PROFILES_MIGRATION) {
            Some(before_sharing)
        } else if version == schema_before_migration(AGENT_ACCESS_MIGRATION) || version == schema_before_migration(CLOUD_SIGN_IN_MIGRATION) {
            Some(before_agents)
        } else if version == schema_before_migration(ACCOUNT_SEATS_MIGRATION) {
            Some(before_seats)
        } else if version == schema_before_migration(SHARED_RECORDS_MIGRATION) || version == schema_before_migration(XER_SOURCE_LIMIT_MIGRATION)
            || version == schema_before_migration(EXPORT_BASE_MIGRATION) {
            Some(before_records)
        } else if version == schema_before_migration(TIMESHEET_APPROVALS_MIGRATION) {
            Some(before_timesheets)
        } else if version == schema_before_migration(LDAP_SIGN_IN_MIGRATION) {
            Some(before_ldap)
        } else if version == schema_before_migration(MAIL_PASSWORD_SEALED_MIGRATION) || version == schema_before_migration(PROJECT_JOB_KINDS_MIGRATION) {
            Some(plain)
        } else if version == schema_before_migration(ACCOUNT_DELETION_MIGRATION) {
            Some(Self { account_deletion: false, ..plain })
        } else if version == schema_before_migration(CPP_TEMPLATES_MIGRATION) {
            Some(Self { cpp_templates: false, account_deletion: false, ..plain })
        } else if version == schema_before_migration(EXCHANGE_TEMPLATES_MIGRATION) {
            Some(Self { exchange_templates: false, cpp_templates: false, account_deletion: false, ..plain })
        } else if version == schema_before_migration(CALENDAR_RETIREMENT_MIGRATION) {
            Some(legacy)
        } else if version == schema_before_migration(CHECKOUT_GENERATIONS_MIGRATION) {
            Some(Self { checkout_generations: false, ..legacy })
        } else if version == schema_before_migration(BASELINE_CONVERSION_MIGRATION) {
            Some(Self { baseline_conversion: false, checkout_generations: false, ..legacy })
        } else if version == schema_before_migration(PROJECT_CHECKER_PROFILE_MIGRATION) {
            Some(Self { sheet_columns: false, file_sha256: false, class: false, updates: false, xer_sources: true, account_passwords: true, project_checker_profile_migration_applied: false, baseline_conversion: false, checkout_generations: false, calendar_retirement: false, exchange_templates: false, cpp_templates: false, account_deletion: false, mail_password_sealed: false, ldap_sign_in: false, timesheet_approvals: false, shared_records: false, account_seats: false, via_app: false, sharing: false, restored_from: false, exercises: false, progress_links: false })
        } else if version == schema_before_migration("061-account-passwords.sql") {
            Some(Self { sheet_columns: false, file_sha256: false, class: false, updates: false, xer_sources: true, account_passwords: false, project_checker_profile_migration_applied: false, baseline_conversion: false, checkout_generations: false, calendar_retirement: false, exchange_templates: false, cpp_templates: false, account_deletion: false, mail_password_sealed: false, ldap_sign_in: false, timesheet_approvals: false, shared_records: false, account_seats: false, via_app: false, sharing: false, restored_from: false, exercises: false, progress_links: false })
        } else if version == schema_before_migration("060-xer-sources.sql") {
            Some(Self { sheet_columns: false, file_sha256: false, class: false, updates: false, xer_sources: false, account_passwords: false, project_checker_profile_migration_applied: false, baseline_conversion: false, checkout_generations: false, calendar_retirement: false, exchange_templates: false, cpp_templates: false, account_deletion: false, mail_password_sealed: false, ldap_sign_in: false, timesheet_approvals: false, shared_records: false, account_seats: false, via_app: false, sharing: false, restored_from: false, exercises: false, progress_links: false })
        } else {
            None
        }
    }

    fn includes_table(self, table: &str) -> bool {
        match table {
            "sam_xer_sources" | "sam_revision_xer_sources" => self.xer_sources,
            "sam_checkout_generations" => self.checkout_generations,
            "sam_exchange_template_catalog" => self.exchange_templates,
            "sam_cpp_templates" => self.cpp_templates,
            "sam_ldap_settings" | "sam_ldap_accounts" => self.ldap_sign_in,
            "sam_timesheet_approvals" => self.timesheet_approvals,
            "sam_shared_records" | "sam_shared_record_log" => self.shared_records,
            "sam_account_seats" => self.account_seats,
            "sam_guests" | "sam_project_sharing" | "sam_project_shares" => self.sharing,
            "sam_exercises" | "sam_exercise_copies" => self.exercises,
            "sam_progress_links" => self.progress_links,
            "sam_updates" | "sam_owner_links" | "sam_table_links" => self.updates,
            "sam_exercise_ways" | "sam_exercise_members" | "sam_group_copies" | "sam_class_links" | "sam_class_rules" => self.class,
            "sam_projects_apart" => self.file_sha256,
            "sam_sheet_columns" => self.sheet_columns,
            _ => true,
        }
    }

    /// Column groups later migrations added to a table, each with whether this schema carries it.
    fn versioned_columns(self, table: &str) -> Vec<(&'static [&'static str], bool)> {
        match table {
            "sam_project_revisions" => vec![(&["via_app"], self.via_app), (&["restored_from"], self.restored_from), (&["file_sha256"], self.file_sha256)],
            "sam_accounts" => vec![(&PASSWORD_COLUMNS, self.account_passwords), (&DELETION_COLUMNS, self.account_deletion)],
            "sam_projects" => vec![(&CONVERSION_COLUMNS, self.baseline_conversion)],
            "sam_company_objects" => vec![(&RETIREMENT_COLUMNS, self.calendar_retirement)],
            "sam_mail_settings" => vec![(&MAIL_SEALED_COLUMNS, self.mail_password_sealed)],
            _ => Vec::new(),
        }
    }

    /// The columns of a table that this schema's backups leave out.
    fn omitted_columns(self, table: &str) -> Vec<&'static str> {
        self.versioned_columns(table).into_iter().filter(|(_, present)| !present)
.flat_map(|(columns, _)| columns.iter().copied()).collect()
    }

    fn check_row(self, table: &str, line: &[u8]) -> Result<(), String> {
        let groups = self.versioned_columns(table);
        if groups.is_empty() { return Ok(()); }
        let row: serde_json::Value = serde_json::from_slice(line)
.map_err(|error| format!("The backup has an unreadable {table} row: {error}"))?;
        let object = row.as_object().ok_or_else(|| format!("The backup has a {table} row that is not an object."))?;
        if groups.iter().any(|(columns, present)| columns.iter().any(|column| object.contains_key(*column) != *present)) {
            return Err(format!("The {table} columns do not match the backup schema."));
        }
        if table == "sam_project_revisions" && object.get("via_app").is_some_and(|app| !app.is_null() && !app.is_string()) {
            return Err("The backup has an invalid app name on a project revision.".into());
        }
        Ok(())
    }
}

fn hex(hasher: Sha256) -> String { format!("{:x}", hasher.finalize()) }

pub(crate) async fn snapshot(client: &mut deadpool_postgres::Client) -> Result<deadpool_postgres::Transaction<'_>, tokio_postgres::Error> {
    let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
    tx.batch_execute("SET LOCAL TIME ZONE 'UTC'").await?;
    Ok(tx)
}

/// Every SAM table must be either in a backup or deliberately excluded, so a new migration cannot be silently left out.
async fn require_known_tables(tx: &Transaction<'_>) -> Result<(), BackupError> {
    let rows = tx.query(
        "SELECT table_name::text FROM information_schema.tables WHERE table_schema = current_schema() AND table_name LIKE 'sam\\_%' AND table_type = 'BASE TABLE'",
        &[],
).await?;
    for row in rows {
        let name: String = row.get(0);
        if !TABLES.iter().any(|(table, _)| *table == name) && !EXCLUDED.contains(&name.as_str()) {
            return Err(BackupError::Failed(format!("The backup does not know the table {name}, so it refuses to write an incomplete backup.")));
        }
    }
    Ok(())
}

async fn open_cursor(tx: &Transaction<'_>, table: &str, order: &str, schema: BackupSchema) -> Result<(), tokio_postgres::Error> {
    let omitted = schema.omitted_columns(table);
    let row = if !omitted.is_empty() {
        format!("(to_jsonb(t) - '{{{}}}'::text[])", omitted.join(","))
    } else {
        "to_jsonb(t)".into()
    };
    tx.batch_execute(&format!("DECLARE sam_backup_cursor NO SCROLL CURSOR FOR SELECT {row}::text FROM {table} t ORDER BY {order}")).await
}
async fn fetch_chunk(tx: &Transaction<'_>, table: &str) -> Result<Vec<String>, tokio_postgres::Error> {
    let count = match table {
        "sam_xer_sources" | "sam_project_revisions" | "sam_migrated_baseline_history" | "sam_shared_records" => 1,
        _ => CHUNK,
    };
    Ok(tx.query(&format!("FETCH {count} FROM sam_backup_cursor"), &[]).await?.into_iter().map(|row| row.get(0)).collect())
}

/// The digest of every table in one snapshot: the same figures a backup's manifest holds.
pub(crate) async fn table_digests(store: &Store) -> Result<Vec<TableDigest>, Failure> {
    let mut client = store.pool().get().await?;
    let tx = snapshot(&mut client).await?;
    digests_in_tx(&tx, BackupSchema::CURRENT).await
}

async fn digests_in_tx(tx: &Transaction<'_>, schema: BackupSchema) -> Result<Vec<TableDigest>, Failure> {
    digests_in(tx, schema).await.map_err(|error| match error {
        BackupError::Failed(m) => Failure::Invalid(m),
        BackupError::Cancelled => Failure::Invalid("Cancelled.".into()),
    })
}

async fn digests_in(tx: &Transaction<'_>, schema: BackupSchema) -> Result<Vec<TableDigest>, BackupError> {
    require_known_tables(tx).await?;
    let mut out = Vec::new();
    for (table, order) in TABLES {
        open_cursor(tx, table, order, schema).await?;
        let (mut hasher, mut rows, mut bytes) = (Sha256::new(), 0u64, 0u64);
        loop {
            let chunk = fetch_chunk(tx, table).await?;
            if chunk.is_empty() { break; }
            for line in chunk {
                hasher.update(line.as_bytes());
                hasher.update(b"\n");
                rows += 1;
                bytes += line.len() as u64 + 1;
            }
        }
        tx.batch_execute("CLOSE sam_backup_cursor").await?;
        out.push(TableDigest { table: (*table).into(), rows, bytes, sha256: hex(hasher) });
    }
    Ok(out)
}

/// The run number of a backup that no job run asked for (`sam-server backup-now`): it has nothing to cancel it.
pub(crate) const MANUAL_RUN: i64 = 0;

async fn cancel_requested(store: &Store, run_id: i64) -> Result<bool, BackupError> {
    if run_id == MANUAL_RUN { return Ok(false); }
    let client = store.pool().get().await?;
    let row = client.query_opt("SELECT cancel_requested FROM sam_job_runs WHERE run_id = $1", &[&run_id]).await?;
    Ok(row.is_none_or(|row| row.get(0)))
}

/// Write one backup under `dir`. Returns its folder name. On any failure or cancel the partial folder is removed.
pub(crate) async fn write_backup(store: &Store, dir: &Path, run_id: i64) -> Result<String, BackupError> {
    if !dir.is_dir() {
        return Err(BackupError::Failed(format!("The backup folder {} is missing or is not a folder. Create it, then retry the run.", dir.display())));
    }
    let mut client = store.pool().get().await?;
    let tx = snapshot(&mut client).await?;
    let stamp: String = tx.query_one("SELECT to_char(statement_timestamp() AT TIME ZONE 'UTC', 'YYYYMMDD\"T\"HH24MISS\"Z\"')", &[]).await?.get(0);
    let taken: String = tx.query_one("SELECT to_char(statement_timestamp() AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')", &[]).await?.get(0);
    let name = if run_id == MANUAL_RUN { format!("backup-{stamp}-manual") } else { format!("backup-{stamp}-run{run_id}") };
    let partial = dir.join(format!(".partial-{name}"));
    let result = write_into(store, &tx, &partial, &name, &taken, run_id).await;
    drop(tx);
    match result {
        Ok(()) => {
            if let Err(error) = fs::rename(&partial, dir.join(&name)) {
                let _ = fs::remove_dir_all(&partial);
                return Err(error.into());
            }
            Ok(name)
        }
        Err(error) => {
            let _ = fs::remove_dir_all(&partial);
            Err(error)
        }
    }
}

async fn write_into(store: &Store, tx: &Transaction<'_>, partial: &Path, name: &str, taken: &str, run_id: i64) -> Result<(), BackupError> {
    require_known_tables(tx).await?;
    fs::create_dir(partial)?;
    let mut tables = Vec::new();
    for (table, order) in TABLES {
        if cancel_requested(store, run_id).await? { return Err(BackupError::Cancelled); }
        let mut writer = std::io::BufWriter::new(fs::File::create(partial.join(format!("{table}.jsonl")))?);
        open_cursor(tx, table, order, BackupSchema::CURRENT).await?;
        let (mut hasher, mut rows, mut bytes) = (Sha256::new(), 0u64, 0u64);
        loop {
            if cancel_requested(store, run_id).await? { return Err(BackupError::Cancelled); }
            let chunk = fetch_chunk(tx, table).await?;
            if chunk.is_empty() { break; }
            for line in chunk {
                writer.write_all(line.as_bytes())?;
                writer.write_all(b"\n")?;
                hasher.update(line.as_bytes());
                hasher.update(b"\n");
                rows += 1;
                bytes += line.len() as u64 + 1;
            }
        }
        tx.batch_execute("CLOSE sam_backup_cursor").await?;
        writer.flush()?;
        writer.into_inner().map_err(|e| e.into_error())?.sync_all()?;
        tables.push(TableDigest { table: (*table).into(), rows, bytes, sha256: hex(hasher) });
    }
    if cancel_requested(store, run_id).await? { return Err(BackupError::Cancelled); }
    let manifest = Manifest { format: FORMAT, backup_id: name.into(), schema_version: SCHEMA_VERSION, snapshot_taken_at: taken.into(), tables };
    let mut file = fs::File::create(partial.join("manifest.json"))?;
    file.write_all(&serde_json::to_vec_pretty(&manifest).map_err(|e| BackupError::Failed(e.to_string()))?)?;
    file.sync_all()?;
    Ok(())
}

/// Read a backup folder and check every file against its manifest, without touching a database.
pub(crate) fn verify_backup(dir: &Path) -> Result<Vec<TableDigest>, String> {
    Ok(verified_manifest(dir)?.0.tables)
}

fn verified_manifest(dir: &Path) -> Result<(Manifest, BackupSchema), String> {
    let bytes = fs::read(dir.join("manifest.json"))
.map_err(|_| format!("{} has no manifest.json, so it is not a complete SAM backup.", dir.display()))?;
    let manifest: Manifest = serde_json::from_slice(&bytes).map_err(|error| format!("The backup manifest is unreadable: {error}"))?;
    if manifest.format != FORMAT { return Err(format!("This backup uses format {}, which this server cannot restore.", manifest.format)); }
    let Some(schema) = BackupSchema::for_version(manifest.schema_version) else {
        return Err(format!("This backup was written for database schema {}, but this server uses schema {SCHEMA_VERSION}.", manifest.schema_version));
    };
    let expected: Vec<&str> = TABLES.iter().map(|(table, _)| *table).filter(|table| schema.includes_table(table)).collect();
    let listed: Vec<&str> = manifest.tables.iter().map(|t| t.table.as_str()).collect();
    if expected != listed { return Err("The backup does not list exactly the tables this server restores.".into()); }
    for entry in &manifest.tables {
        let file = fs::File::open(dir.join(format!("{}.jsonl", entry.table))).map_err(|_| format!("The backup is missing the file for {}.", entry.table))?;
        let (mut hasher, mut rows, mut bytes) = (Sha256::new(), 0u64, 0u64);
        let mut reader = BufReader::new(file);
        let mut line = Vec::new();
        loop {
            line.clear();
            let n = reader.read_until(b'\n', &mut line).map_err(|e| e.to_string())?;
            if n == 0 { break; }
            schema.check_row(&entry.table, &line)?;
            hasher.update(&line);
            rows += 1;
            bytes += n as u64;
        }
        if rows != entry.rows || bytes != entry.bytes || hex(hasher) != entry.sha256 {
            return Err(format!("The backup file for {} does not match its manifest ({rows} rows found, {} listed). Do not restore it.", entry.table, entry.rows));
        }
    }
    Ok((manifest, schema))
}

const REFUSE_LIVE: &str = "Restore needs a new empty database. This database already holds SAM data, and restore never overwrites a live database.";

/// Restore a verified backup into an empty database. A database that already holds SAM data is refused unchanged.
pub(crate) async fn restore(store: &Store, dir: &Path) -> Result<Vec<TableDigest>, Failure> {
    let (manifest, schema) = verified_manifest(dir).map_err(Failure::Invalid)?;
    require_empty(store).await?;
    store.migrate().await?;
    let mut client = store.pool().get().await?;
    let tx = client.transaction().await?;
    tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&MIGRATION_LOCK]).await?;
    tx.batch_execute("SET LOCAL TIME ZONE 'UTC'").await?;
    require_empty_in(&tx).await?;
    // Restore the backup's profiles and EPS in place of the seeded rows so its digest can be verified.
    tx.execute("DELETE FROM sam_security_profiles WHERE builtin", &[]).await?;
    tx.execute(&format!("DELETE FROM sam_migration_eps_nodes WHERE {STARTER_NODE}"), &[]).await?;
    tx.execute(&format!("DELETE FROM sam_migration_eps_directories WHERE {STARTER_DIRECTORY}"), &[]).await?;
    for entry in &manifest.tables {
        let table = entry.table.as_str();
        // For a table whose newer columns this backup omits, name only the columns it carries.
        let omitted = schema.omitted_columns(table);
        let restored_columns = if omitted.is_empty() {
            None
        } else {
            let rows = tx.query(
                "SELECT column_name::text FROM information_schema.columns WHERE table_schema = current_schema() AND table_name = $1 ORDER BY ordinal_position",
                &[&table],
).await?;
            let names: Vec<String> = rows.iter().map(|row| row.get::<_, String>(0))
.filter(|name| !omitted.contains(&name.as_str())).collect();
            Some(names.join(", "))
        };
        let mut reader = BufReader::new(fs::File::open(dir.join(format!("{table}.jsonl"))).map_err(Failure::internal)?);
        let mut batch = String::from("[");
        let mut count = 0usize;
        let mut line = String::new();
        loop {
            line.clear();
            let n = reader.read_line(&mut line).map_err(Failure::internal)?;
            if n > 0 {
                // Recheck before inserting because the file was reopened after verification.
                schema.check_row(table, line.as_bytes()).map_err(Failure::Invalid)?;
                if count > 0 { batch.push(','); }
                batch.push_str(line.trim_end_matches('\n'));
                count += 1;
            }
            if count > 0 && (n == 0 || batch.len() >= INSERT_BATCH_BYTES || count >= 100) {
                batch.push(']');
                // OVERRIDING SYSTEM VALUE keeps the saved values of "generated always" identity columns.
                let records = match &restored_columns {
                    // A legacy backup omits the newer columns, so their database defaults apply to every old row.
                    Some(columns) => format!("INSERT INTO {table} ({columns}) OVERRIDING SYSTEM VALUE SELECT {columns} FROM jsonb_populate_recordset(null::{table}, $1::text::jsonb)"),
                    None => format!("INSERT INTO {table} OVERRIDING SYSTEM VALUE SELECT * FROM jsonb_populate_recordset(null::{table}, $1::text::jsonb)"),
                };
                tx.execute(&records, &[&batch]).await?;
                batch.clear();
                batch.push('[');
                count = 0;
            }
            if n == 0 { break; }
        }
    }
    // row would have reused a restored number).
    for (table, _) in TABLES {
        let columns = tx.query(
            "SELECT column_name::text FROM information_schema.columns WHERE table_schema = current_schema() AND table_name = $1 AND (is_identity = 'YES' OR column_default LIKE 'nextval(%')",
            &[table],
).await?;
        for row in columns {
            let column: String = row.get(0);
            tx.execute(
                &format!("SELECT setval(pg_get_serial_sequence('{table}', '{column}'), COALESCE((SELECT max({column}) FROM {table}), 0) + 1, false)"),
                &[],
).await?;
        }
    }
    let restored = digests_in_tx(&tx, schema).await?;
    let mismatch = restored.iter().filter(|table| schema.includes_table(&table.table))
.zip(&manifest.tables).find(|(actual, expected)| actual != expected)
.map(|(table, _)| table);
    let unexpected = restored.iter().find(|table| !schema.includes_table(&table.table) && table.rows != 0);
    if let Some(table) = mismatch.or(unexpected) {
        let table = &table.table;
        return Err(Failure::Invalid(format!("The restored table {table} does not equal the backup. Nothing was restored.")));
    }
    // Apply the profile seed to the verified legacy rows, as an in-place upgrade would.
    // The migration preserves an existing custom profile of the same name.
    if !schema.project_checker_profile_migration_applied {
        let index = schema_before_migration(PROJECT_CHECKER_PROFILE_MIGRATION) as usize;
        tx.batch_execute(MIGRATIONS[index].1).await?;
    }
    if !schema.sharing {
        tx.batch_execute(MIGRATIONS[schema_before_migration(SHARE_PROFILES_MIGRATION) as usize].1).await?;
    }
    // A backup from before encryption at rest carries E-Mail passwords as plain text. Encrypt them now, after the rows
    // were checked against the manifest as they are, as the in-place upgrade does. Without the server's key this
    // refuses and nothing is restored.
    crate::mail::seal_plaintext_passwords(&tx, store.secret_key()).await?;
    tx.commit().await?;
    Ok(restored)
}

/// Setting up a server seeds the built-in security profiles and one starter EPS (store.rs, `migrate`), so a database that only
/// has those, untouched, is still empty. A renamed or extended EPS is somebody's work and is not.
fn seeded_filter(table: &str) -> String {
    match table {
        "sam_security_profiles" => " WHERE NOT builtin".into(),
        "sam_migration_eps_directories" => format!(" WHERE NOT ({STARTER_DIRECTORY})"),
        "sam_migration_eps_nodes" => format!(" WHERE NOT ({STARTER_NODE})"),
        _ => String::new(),
    }
}
const STARTER_DIRECTORY: &str = "source_namespace = 'Company' AND revision = 1";
const STARTER_NODE: &str = "source_namespace = 'Company' AND source_id = 'Projects' AND name = 'Projects' AND parent_source_id IS NULL";

async fn require_empty(store: &Store) -> Result<(), Failure> {
    let client = store.pool().get().await?;
    for (table, _) in TABLES {
        let exists: bool = client.query_one("SELECT to_regclass($1) IS NOT NULL", &[table]).await?.get(0);
        if exists && client.query_one(&format!("SELECT EXISTS (SELECT 1 FROM {table}{})", seeded_filter(table)), &[]).await?.get::<_, bool>(0) {
            return Err(Failure::Invalid(REFUSE_LIVE.into()));
        }
    }
    Ok(())
}

async fn require_empty_in(tx: &Transaction<'_>) -> Result<(), Failure> {
    for (table, _) in TABLES {
        if tx.query_one(&format!("SELECT EXISTS (SELECT 1 FROM {table}{})", seeded_filter(table)), &[]).await?.get::<_, bool>(0) {
            return Err(Failure::Invalid(REFUSE_LIVE.into()));
        }
    }
    Ok(())
}

/// Backup folders under `dir` (complete ones only: a name `backup-...` that holds a manifest), oldest first.
fn complete_backups(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir).into_iter().flatten().flatten()
.filter(|e| e.path().join("manifest.json").is_file())
.map(|e| e.file_name().to_string_lossy().into_owned())
.filter(|n| n.starts_with("backup-"))
.collect();
    names.sort();
    names
}

/// The backups retention removes: everything but the newest `keep`. The stamp in a folder name is fixed-width UTC,
/// so name order is age order.
pub(crate) fn to_prune(mut names: Vec<String>, keep: usize) -> Vec<String> {
    names.sort();
    let cut = names.len().saturating_sub(keep);
    names.truncate(cut);
    names
}

/// Keep the newest `keep` complete backups under `dir` and remove the rest. `keep` is at least 1, so retention can
/// never leave a folder with no backup. Returns the names removed.
pub(crate) fn prune(dir: &Path, keep: usize) -> Result<Vec<String>, String> {
    if keep == 0 { return Err("Keep at least 1 backup; retention never removes the newest one.".into()); }
    let mut removed = Vec::new();
    for name in to_prune(complete_backups(dir), keep) {
        fs::remove_dir_all(dir.join(&name)).map_err(|e| format!("The old backup {name} could not be removed: {e}"))?;
        removed.push(name);
    }
    Ok(removed)
}

/// Copy a finished backup to another folder (a second disk or a mounted share), verify the copy against its own
/// manifest, and only then give it its final name.
pub(crate) fn copy_backup(from_dir: &Path, to_dir: &Path, name: &str) -> Result<(), String> {
    if !to_dir.is_dir() {
        return Err(format!("The copy folder {} is missing or is not a folder.", to_dir.display()));
    }
    let partial = to_dir.join(format!(".partial-{name}"));
    let _ = fs::remove_dir_all(&partial);
    let result = (|| -> Result<(), String> {
        fs::create_dir(&partial).map_err(|e| e.to_string())?;
        for entry in fs::read_dir(from_dir.join(name)).map_err(|e| e.to_string())?.flatten() {
            if entry.path().is_file() { fs::copy(entry.path(), partial.join(entry.file_name())).map_err(|e| e.to_string())?; }
        }
        verify_backup(&partial).map(|_| ())?;
        fs::rename(&partial, to_dir.join(name)).map_err(|e| e.to_string())
    })();
    if result.is_err() { let _ = fs::remove_dir_all(&partial); }
    result.map_err(|e| format!("The copy of {name} to {} failed: {e}", to_dir.display()))
}

/// What a finished backup run does next, from the server's environment: SAM_BACKUP_COPY_DIR (a second copy) and
/// SAM_BACKUP_KEEP (how many backups to keep in each folder). Neither set means the earlier behaviour.
/// Returns the note the run log keeps as the run's result.
pub(crate) fn after_backup(dir: &Path, name: &str) -> Result<String, String> {
    let keep = match crate::settings::var("SAM_BACKUP_KEEP") {
        Some(v) => Some(v.trim().parse::<usize>().ok().filter(|k| *k >= 1)
.ok_or_else(|| format!("SAM_BACKUP_KEEP must be a whole number of 1 or more, not {v:?}. The backup {name} was written and kept."))?),
        None => None,
    };
    let copy = crate::settings::var_os("SAM_BACKUP_COPY_DIR").map(PathBuf::from);
    let mut note = name.to_string();
    if let Some(copy) = &copy {
        copy_backup(dir, copy, name).map_err(|e| format!("{e} The backup {name} itself was written and kept."))?;
        note.push_str(&format!(" (copied to {})", copy.display()));
    }
    if let Some(keep) = keep {
        let mut removed = prune(dir, keep)?;
        if let Some(copy) = &copy { removed.extend(prune(copy, keep)?); }
        if !removed.is_empty() { note.push_str(&format!(" (retention kept {keep}, removed {})", removed.len())); }
    }
    Ok(note)
}

/// PostgreSQL's jsonb writes bytea as a backslash, an x and hex digits; this turns that text into bytes.
fn decode_bytea(text: &str) -> Result<Vec<u8>, String> {
    let hex = text.strip_prefix("\\x").ok_or("The saved project state is not in the backup's bytea form.")?;
    if hex.len() % 2 != 0 { return Err("The saved project state in the backup is cut short.".into()); }
    (0..hex.len()).step_by(2)
.map(|i| hex.get(i..i + 2).and_then(|pair| u8::from_str_radix(pair, 16).ok()).ok_or_else(|| "The saved project state in the backup is not valid hex.".to_string()))
.collect()
}

/// One project's revision out of a verified backup folder: the given revision, or the newest the backup holds.
pub(crate) fn project_revision_from_backup(dir: &Path, project: &str, revision: Option<i64>) -> Result<(i64, Vec<u8>), String> {
    verify_backup(dir)?;
    let file = fs::File::open(dir.join("sam_project_revisions.jsonl")).map_err(|e| e.to_string())?;
    let mut best: Option<(i64, String)> = None;
    for line in BufReader::new(file).lines() {
        let row: serde_json::Value = serde_json::from_str(&line.map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        if row["project_id"] != project { continue; }
        let n = row["revision"].as_i64().ok_or("A revision row in the backup has no revision number.")?;
        if revision.is_some_and(|want| want != n) { continue; }
        if best.as_ref().is_none_or(|(b, _)| n > *b) {
            best = Some((n, row["state_payload"].as_str().ok_or("A revision row in the backup has no saved state.")?.to_string()));
        }
    }
    match best {
        Some((n, text)) => {
            let bytes = decode_bytea(&text)?;
            let payload = std::str::from_utf8(&bytes).map_err(|e| e.to_string())?;
            // Recovery can copy historically opaque revision bytes. Only a
            // recognized detached payload needs an attachment read.
            let Ok(slots) = sam_domain::workspace_sources::Slots::inspect(payload) else {
                return Ok((n, bytes));
            };
            let digests: std::collections::BTreeSet<_> = slots.detached_digests().collect();
            if digests.is_empty() {
                return Ok((n, bytes));
            }
            let file = fs::File::open(dir.join("sam_xer_sources.jsonl")).map_err(|e| e.to_string())?;
            let mut sources = std::collections::BTreeMap::new();
            for line in BufReader::new(file).lines() {
                let row: serde_json::Value = serde_json::from_str(&line.map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
                let digest = row["sha256"].as_str().ok_or("An XER source in the backup has no digest.")?;
                if digests.contains(digest) {
                    let text = row["bytes"].as_str().ok_or("An XER source in the backup has no bytes.")?;
                    sources.insert(digest.to_owned(), decode_bytea(text)?);
                    if sources.len() == digests.len() {
                        break;
                    }
                }
            }
            let restored = slots.materialize(|digest| {
                sources.get(digest).map(Vec::as_slice).ok_or_else(|| format!("The backup is missing XER attachment {digest}."))
            })?;
            Ok((n, restored.into_bytes()))
        }
        None => Err(match revision {
            Some(n) => format!("The backup holds no revision {n} of project {project}."),
            None => format!("The backup holds no project {project}."),
        }),
    }
}

/// Single-project restore into a live store: the backed-up state becomes a new head revision of the project, so
/// the project's history is extended and never rewritten, and nothing else in the database is touched.
/// The project must exist now; a deleted project comes back by restoring the whole backup into a new database.
/// Returns the backup's revision number and the new head revision.
pub(crate) async fn restore_project(store: &Store, dir: &Path, project: &str, revision: Option<i64>) -> Result<(i64, i64), Failure> {
    let (from, bytes) = project_revision_from_backup(dir, project, revision).map_err(Failure::Invalid)?;
    let state = serde_json::from_slice::<sam_domain::workspace::ProjectState>(&bytes)
.map_err(|e| Failure::Invalid(format!("The saved state of revision {from} is not a project this server can read: {e}")))?;
    let mut client = store.pool().get().await?;
    let tx = client.transaction().await?;
    let head = tx.query_opt("SELECT head_revision FROM sam_projects WHERE project_id = $1 FOR UPDATE", &[&project]).await?
.ok_or_else(|| Failure::Invalid(format!("This server has no project {project}. Restore the whole backup into a new database to bring a deleted project back.")))?;
    let head: i64 = head.get(0);
    let next = head.checked_add(1).ok_or(Failure::Invariant("Project revisions exhausted."))?;
    let canonical = serde_json::to_vec(&state)?;
    crate::store::xer_sources::insert_revision(&tx, project, next, &canonical, &state, None).await?;
    tx.execute("UPDATE sam_projects SET head_revision = $2 WHERE project_id = $1", &[&project, &next]).await?;
    tx.commit().await?;
    Ok((from, next))
}

/// Remove partial folders a stopped listener left behind. Only names this module creates are touched.
pub(crate) fn remove_partials(dir: &Path) -> Vec<PathBuf> {
    let mut removed = Vec::new();
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            if name.to_string_lossy().starts_with(".partial-backup-") && entry.path().is_dir() && fs::remove_dir_all(entry.path()).is_ok() {
                removed.push(entry.path());
            }
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    /// The starter EPS named here is the one store.rs makes.
    #[test]
    fn the_starter_eps_is_the_one_a_new_server_gets() {
        use crate::store::{DEFAULT_EPS_NAMESPACE, DEFAULT_EPS_NODE_ID, DEFAULT_EPS_NODE_NAME};
        assert_eq!(super::STARTER_DIRECTORY, format!("source_namespace = '{DEFAULT_EPS_NAMESPACE}' AND revision = 1"));
        assert_eq!(super::STARTER_NODE, format!("source_namespace = '{DEFAULT_EPS_NAMESPACE}' AND source_id = '{DEFAULT_EPS_NODE_ID}' AND name = '{DEFAULT_EPS_NODE_NAME}' AND parent_source_id IS NULL"));
    }

    use super::*;

    /// Every table any migration creates is either in the backup or excluded by name, so adding a table
    /// in a later migration without deciding about it fails here before it can be silently left out.
    #[test]
    fn every_migrated_table_is_backed_up_or_excluded() {
        let mut created = Vec::new();
        for (_, migration) in crate::store::MIGRATIONS {
            for line in migration.lines() {
                let words: Vec<&str> = line.split_whitespace().collect();
                if words.len() >= 3 && words[0].eq_ignore_ascii_case("CREATE") && words[1].eq_ignore_ascii_case("TABLE") {
                    let name = words.iter().skip(2).find(|w| w.starts_with("sam_")).expect("table name");
                    created.push(name.trim_end_matches('(').to_string());
                }
            }
        }
        assert!(created.len() >= 15, "found {created:?}");
        for name in &created {
            assert!(TABLES.iter().any(|(t, _)| t == name) || EXCLUDED.contains(&name.as_str()), "{name} is neither backed up nor excluded");
        }
        for (table, _) in TABLES {
            assert!(created.iter().any(|c| c == table), "{table} is not created by any migration");
        }
    }

    #[test]
    fn restore_order_puts_parents_first() {
        let position = |name: &str| TABLES.iter().position(|(t, _)| *t == name).unwrap();
        for (child, parent) in [
            ("sam_project_memberships", "sam_security_profiles"), ("sam_project_revisions", "sam_projects"), ("sam_project_memberships", "sam_accounts"), ("sam_project_memberships", "sam_projects"),
            ("sam_admins", "sam_accounts"), ("sam_migration_projects", "sam_projects"), ("sam_company_objects", "sam_migration_eps_nodes"),
            ("sam_migration_eps_nodes", "sam_migration_eps_directories"), ("sam_company_projections", "sam_company_objects"),
            ("sam_company_projections", "sam_migration_projects"), ("sam_migration_eps_placements", "sam_migration_eps_nodes"),
            ("sam_migration_eps_placements", "sam_migration_projects"), ("sam_eps_managers", "sam_migration_eps_directories"),
            ("sam_eps_managers", "sam_accounts"), ("sam_migrated_baseline_history", "sam_migration_projects"), ("sam_layouts", "sam_projects"), ("sam_reports", "sam_projects"),
            ("sam_cpp_templates", "sam_accounts"), ("sam_shared_records", "sam_projects"), ("sam_account_seats", "sam_accounts"),
            ("sam_guests", "sam_accounts"), ("sam_project_sharing", "sam_projects"), ("sam_project_sharing", "sam_accounts"), ("sam_project_shares", "sam_projects"), ("sam_project_shares", "sam_accounts"),
            ("sam_exercises", "sam_projects"), ("sam_exercises", "sam_accounts"), ("sam_exercise_copies", "sam_exercises"), ("sam_exercise_copies", "sam_projects"), ("sam_exercise_copies", "sam_accounts"),
            ("sam_progress_links", "sam_projects"), ("sam_progress_links", "sam_accounts"), ("sam_updates", "sam_projects"), ("sam_updates", "sam_accounts"), ("sam_owner_links", "sam_projects"), ("sam_owner_links", "sam_accounts"), ("sam_table_links", "sam_accounts"),
            ("sam_exercise_ways", "sam_exercises"), ("sam_exercise_members", "sam_exercises"), ("sam_exercise_members", "sam_accounts"), ("sam_group_copies", "sam_exercises"), ("sam_group_copies", "sam_projects"), ("sam_group_copies", "sam_accounts"), ("sam_class_links", "sam_accounts"),
        ] {
            assert!(position(parent) < position(child), "{parent} must be restored before {child}");
        }
    }

    #[test]
    fn verify_refuses_a_folder_without_a_manifest_and_a_changed_file() {
        let dir = std::env::temp_dir().join(format!("sam-backup-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        assert!(verify_backup(&dir).unwrap_err().contains("no manifest.json"));
        let tables: Vec<TableDigest> = TABLES.iter().map(|(t, _)| {
            let body: &[u8] = match *t {
                "sam_accounts" => b"{\"password_algorithm\":null,\"password_iterations\":null,\"password_salt\":null,\"password_hash\":null,\"deleted_at\":null}\n",
                "sam_projects" => b"{\"converted_into\":null,\"converted_baseline\":null,\"converted_placement\":null}\n",
                "sam_project_revisions" => b"{\"project_id\":\"A\",\"revision\":1,\"via_app\":null,\"restored_from\":null,\"file_sha256\":null}\n",
                "sam_company_objects" => b"{\"retired\":false}\n",
                "sam_mail_settings" => b"{\"password\":null,\"password_sealed\":null}\n",
                _ => b"{\"a\":1}\n",
            };
            fs::write(dir.join(format!("{t}.jsonl")), body).unwrap();
            TableDigest { table: (*t).into(), rows: 1, bytes: body.len() as u64, sha256: sam_domain::sha256(body) }
        }).collect();
        let mut manifest = Manifest { format: FORMAT, backup_id: "x".into(), schema_version: SCHEMA_VERSION, snapshot_taken_at: "t".into(), tables };
        fs::write(dir.join("manifest.json"), serde_json::to_vec(&manifest).unwrap()).unwrap();
        assert_eq!(verify_backup(&dir).unwrap().len(), TABLES.len());
        // A legacy manifest cannot claim a current revision, even when its app is null.
        manifest.schema_version = schema_before_migration(AGENT_ACCESS_MIGRATION);
        // One written before 080 has none of the sharing tables, nor what came after them.
        let mut sharing = manifest.tables.split_off(TABLES.len() - 16);
        let exercises = sharing.split_off(3);
        assert_eq!(exercises.iter().map(|t| t.table.as_str()).collect::<Vec<_>>(), ["sam_exercises", "sam_exercise_copies", "sam_progress_links", "sam_updates", "sam_owner_links", "sam_table_links", "sam_exercise_ways", "sam_exercise_members", "sam_group_copies", "sam_class_links", "sam_class_rules", "sam_projects_apart", "sam_sheet_columns"]);
        assert_eq!(sharing.iter().map(|t| t.table.as_str()).collect::<Vec<_>>(), ["sam_guests", "sam_project_sharing", "sam_project_shares"]);
        fs::write(dir.join("manifest.json"), serde_json::to_vec(&manifest).unwrap()).unwrap();
        assert!(verify_backup(&dir).unwrap_err().contains("sam_project_revisions columns do not match"));
        let revisions = b"{\"project_id\":\"A\",\"revision\":1}\n";
        fs::write(dir.join("sam_project_revisions.jsonl"), revisions).unwrap();
        let entry = manifest.tables.iter_mut().find(|t| t.table == "sam_project_revisions").unwrap();
        (entry.bytes, entry.sha256) = (revisions.len() as u64, sam_domain::sha256(revisions));
        fs::write(dir.join("manifest.json"), serde_json::to_vec(&manifest).unwrap()).unwrap();
        assert_eq!(verify_backup(&dir).unwrap().len(), TABLES.len() - 16);
        manifest.schema_version = SCHEMA_VERSION;
        manifest.tables.extend(sharing.into_iter().chain(exercises));
        fs::write(dir.join("manifest.json"), serde_json::to_vec(&manifest).unwrap()).unwrap();
        assert!(verify_backup(&dir).unwrap_err().contains("sam_project_revisions columns do not match"));
        manifest.tables.truncate(TABLES.len() - 16);
        assert!(BackupSchema::CURRENT.check_row("sam_project_revisions", br#"{"via_app":42,"restored_from":null,"file_sha256":null}"#).is_err());
        assert!(BackupSchema::for_version(schema_before_migration(HISTORY_LINES_MIGRATION)).unwrap().check_row("sam_project_revisions", br#"{"via_app":null}"#).is_ok());
        // Earlier backups also omit the tables added from 072 onwards.
        manifest.schema_version = crate::store::schema_before_migration(TIMESHEET_APPROVALS_MIGRATION);
        manifest.tables.retain(|t| t.table != "sam_timesheet_approvals" && t.table != "sam_shared_records" && t.table != "sam_shared_record_log" && t.table != "sam_account_seats");
        fs::write(dir.join("manifest.json"), serde_json::to_vec(&manifest).unwrap()).unwrap();
        assert_eq!(verify_backup(&dir).unwrap().len(), TABLES.len() - 20);
        assert!(BackupSchema::CURRENT.includes_table("sam_timesheet_approvals") && BackupSchema::CURRENT.includes_table("sam_shared_records"));
        // One written just before migration 071 also has no LDAP tables.
        manifest.schema_version = crate::store::schema_before_migration(LDAP_SIGN_IN_MIGRATION);
        manifest.tables.retain(|t| t.table != "sam_ldap_settings" && t.table != "sam_ldap_accounts");
        fs::write(dir.join("manifest.json"), serde_json::to_vec(&manifest).unwrap()).unwrap();
        assert_eq!(verify_backup(&dir).unwrap().len(), TABLES.len() - 22);
        // A backup written before migration 070 has no password_sealed; a current mail row is refused for it.
        manifest.schema_version = crate::store::schema_before_migration(MAIL_PASSWORD_SEALED_MIGRATION);
        fs::write(dir.join("manifest.json"), serde_json::to_vec(&manifest).unwrap()).unwrap();
        assert!(verify_backup(&dir).unwrap_err().contains("sam_mail_settings columns do not match"));
        let mail: &[u8] = b"{\"password\":\"plain text from an earlier build\"}\n";
        fs::write(dir.join("sam_mail_settings.jsonl"), mail).unwrap();
        let entry = manifest.tables.iter_mut().find(|t| t.table == "sam_mail_settings").unwrap();
        (entry.bytes, entry.sha256) = (mail.len() as u64, sam_domain::sha256(mail));
        fs::write(dir.join("manifest.json"), serde_json::to_vec(&manifest).unwrap()).unwrap();
        assert_eq!(verify_backup(&dir).unwrap().len(), TABLES.len() - 22);
        // Migration 069 changes no backed-up table: a backup written just before it has the shape from before 070.
        manifest.schema_version = crate::store::schema_before_migration(PROJECT_JOB_KINDS_MIGRATION);
        fs::write(dir.join("manifest.json"), serde_json::to_vec(&manifest).unwrap()).unwrap();
        assert_eq!(verify_backup(&dir).unwrap().len(), TABLES.len() - 22);
        // A backup written before migration 068 has no deleted_at; a current account row is refused for it.
        manifest.schema_version = crate::store::schema_before_migration(ACCOUNT_DELETION_MIGRATION);
        fs::write(dir.join("manifest.json"), serde_json::to_vec(&manifest).unwrap()).unwrap();
        assert!(verify_backup(&dir).unwrap_err().contains("sam_accounts columns do not match"));
        let accounts: &[u8] = b"{\"password_algorithm\":null,\"password_iterations\":null,\"password_salt\":null,\"password_hash\":null}\n";
        fs::write(dir.join("sam_accounts.jsonl"), accounts).unwrap();
        let entry = manifest.tables.iter_mut().find(|t| t.table == "sam_accounts").unwrap();
        (entry.bytes, entry.sha256) = (accounts.len() as u64, sam_domain::sha256(accounts));
        fs::write(dir.join("manifest.json"), serde_json::to_vec(&manifest).unwrap()).unwrap();
        assert_eq!(verify_backup(&dir).unwrap().len(), TABLES.len() - 22);
        // A backup written just before migration 067 lists every table except sam_cpp_templates.
        manifest.schema_version = crate::store::schema_before_migration(CPP_TEMPLATES_MIGRATION);
        manifest.tables.retain(|t| t.table != "sam_cpp_templates");
        fs::write(dir.join("manifest.json"), serde_json::to_vec(&manifest).unwrap()).unwrap();
        assert_eq!(verify_backup(&dir).unwrap().len(), TABLES.len() - 23);
        fs::write(dir.join("sam_projects.jsonl"), b"{\"converted_into\":\"P\",\"converted_baseline\":null,\"converted_placement\":null}\n").unwrap();
        assert!(verify_backup(&dir).unwrap_err().contains("sam_projects does not match its manifest"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn retention_keeps_the_newest_and_never_all() {
        let names: Vec<String> = ["backup-20261101T000000Z-run3", "backup-20261103T000000Z-run9", "backup-20261102T000000Z-run5"].iter().map(|s| s.to_string()).collect();
        assert_eq!(to_prune(names.clone(), 2), vec!["backup-20261101T000000Z-run3".to_string()]);
        assert!(to_prune(names.clone(), 3).is_empty() && to_prune(names, 10).is_empty());
        assert!(prune(Path::new("."), 0).is_err());
    }

    #[test]
    fn decode_bytea_reads_postgres_hex() {
        assert_eq!(decode_bytea("\\x7b7d0a").unwrap(), b"{}\n".to_vec());
        assert!(decode_bytea("7b7d").is_err() && decode_bytea("\\x7b7").is_err() && decode_bytea("\\xzz").is_err());
    }

    #[test]
    fn copy_and_single_project_read_use_a_verified_folder() {
        let root = std::env::temp_dir().join(format!("sam-backup-copy-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (src, dst) = (root.join("src"), root.join("dst"));
        let name = "backup-20261101T000000Z-run1";
        fs::create_dir_all(src.join(name)).unwrap();
        fs::create_dir_all(&dst).unwrap();
        let folder = src.join(name);
        let rows = [
            r#"{"project_id":"p1","revision":1,"state_payload":"\\x7b7d","via_app":null,"restored_from":null,"file_sha256":null}"#,
            r#"{"project_id":"p1","revision":2,"state_payload":"\\x5b5d","via_app":"Planner app","restored_from":1,"file_sha256":null}"#,
            r#"{"project_id":"p2","revision":1,"state_payload":"\\x7b7d","via_app":null,"restored_from":null,"file_sha256":null}"#,
        ].join("\n") + "\n";
        let tables: Vec<TableDigest> = TABLES.iter().map(|(t, _)| {
            let body = if *t == "sam_project_revisions" { rows.as_str() } else { "" };
            fs::write(folder.join(format!("{t}.jsonl")), body).unwrap();
            TableDigest { table: (*t).into(), rows: body.lines().count() as u64, bytes: body.len() as u64, sha256: sam_domain::sha256(body.as_bytes()) }
        }).collect();
        let manifest = Manifest { format: FORMAT, backup_id: name.into(), schema_version: SCHEMA_VERSION, snapshot_taken_at: "t".into(), tables };
        fs::write(folder.join("manifest.json"), serde_json::to_vec(&manifest).unwrap()).unwrap();
        assert_eq!(project_revision_from_backup(&folder, "p1", None).unwrap(), (2, b"[]".to_vec()));
        assert_eq!(project_revision_from_backup(&folder, "p1", Some(1)).unwrap(), (1, b"{}".to_vec()));
        assert!(project_revision_from_backup(&folder, "p1", Some(9)).unwrap_err().contains("revision 9"));
        assert!(project_revision_from_backup(&folder, "nope", None).unwrap_err().contains("no project nope"));
        copy_backup(&src, &dst, name).unwrap();
        assert!(verify_backup(&dst.join(name)).is_ok());
        assert_eq!(complete_backups(&dst), vec![name.to_string()]);
        assert!(copy_backup(&src, &root.join("missing"), name).unwrap_err().contains("missing"));
        let _ = fs::remove_dir_all(&root);
    }
}
