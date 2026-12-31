use crate::{
    codes, command_privileges,
    error::Failure,
    open_answers::Answer,
    store::{Account, LoadedProject, ProjectAccess, Store, token_digest},
};
use axum::{
    Json, Router,
    body::{Body, Bytes, to_bytes},
    middleware::{self, Next},
    extract::{Request, DefaultBodyLimit, FromRequestParts, Path, Query, State, rejection::JsonRejection},
    http::{HeaderMap, HeaderValue, StatusCode, header, request::Parts},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use sam_commands::{
    Session,
    lan::{BaselineEditRequest, BaselineRestoreRequest},
    lan::{EditScheduleRequest, GroupLevelingReview, GroupProject, OpenGroupRequest, PreviewCommit, PROJECT_VIEW_MEDIA_TYPE, PROJECT_VIEW_V2_MEDIA_TYPE, ProjectRevision, SchedulePreview, ScheduleRequest, ScopedProjectRevision, preview_identity, project_view, schedule_project},
    leveling_group, project_group, wbs, calendars, activity_network, resource_network, cost_network, finance_network, structure_codes, activity_code_definitions, activity_udf_definitions,
    controls_network, global_change, project_record, risk_network, thresholds, top_down_network,
    summaries,
    subject_udf,
    reflections,
};
use sam_domain::leveling::GroupLevelingRequest;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc, time::Duration};
use sam_commands::project_payload::PROJECT_DEFERRED_MEDIA_TYPE;
use tokio::sync::Semaphore;
/// How many requests with a body (a save, a preview, a sign-in) are worked on at once: as many as the computer has cores, at least two.
/// More than eight would only fill the memory with projects. It was two everywhere, so a computer of eight cores served a class of 300 no faster than one of two (tried 29 Dec 2026).
fn requests_at_once() -> usize {
    std::thread::available_parallelism().map_or(2, |cores| cores.get().clamp(2, 8))
}
/// How often the time for one body a request may wait for its turn. Everybody in a class presses at the same moment.
const TURNS_TO_WAIT: u32 = 3;
const REQUEST_BODY_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Serialize)]
struct ErrorBody {
    error: &'static str,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    current_revision: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    project_id: Option<String>,
}

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        let (status, error, current_revision) = match &self {
            Self::Unauthorized => (StatusCode::UNAUTHORIZED, "unauthorized", None),
            Self::InvalidPassword => (StatusCode::UNAUTHORIZED, "invalid_password", None),
            Self::CloudPassRefused => (StatusCode::UNAUTHORIZED, "cloud_pass_refused", None),
            Self::LinkClosed => (StatusCode::NOT_FOUND, "link_closed", None),
            Self::PasswordBusy => (StatusCode::TOO_MANY_REQUESTS, "password_busy", None),
            Self::Busy => (StatusCode::SERVICE_UNAVAILABLE, "server_busy", None),
            Self::SeatLimit(_) => (StatusCode::CONFLICT, "seat_limit", None),
            Self::ViewerSeat(_) => (StatusCode::UNPROCESSABLE_ENTITY, "viewer_seat", None),
            Self::ProjectCheckerDisabled => (StatusCode::FORBIDDEN, "project_checker_disabled", None),
            Self::Forbidden => (StatusCode::FORBIDDEN, "read_only", None),
            // The older code stays for a profile that can change nothing, so read-only clients keep working.
            Self::PrivilegeRequired { view_only: true, .. } => (StatusCode::FORBIDDEN, "read_only", None),
            Self::PrivilegeRequired { .. } => (StatusCode::FORBIDDEN, "privilege_required", None),
            Self::CommandPrivilegeRequired { .. } => (StatusCode::FORBIDDEN, "privilege_required", None),
            Self::AccessItemRequired { .. } => (StatusCode::FORBIDDEN, "privilege_required", None),
            Self::ResourceOutsideRoots { .. } => (StatusCode::FORBIDDEN, "resource_access", None),
            Self::UnmappedRoute => (StatusCode::FORBIDDEN, "route_not_mapped", None),
            Self::EpsForbidden => (StatusCode::FORBIDDEN, "eps_management_required", None),
            Self::JobConflict(revision) => (StatusCode::CONFLICT, "revision_conflict", Some(*revision)),
            Self::AccountConflict(revision) => (StatusCode::CONFLICT, "account_revision_conflict", Some(*revision)),
            Self::ProfileConflict(revision) => (StatusCode::CONFLICT, "profile_revision_conflict", Some(*revision)),
            Self::PreferencesConflict(revision) | Self::UserPreferencesConflict(revision) => (StatusCode::CONFLICT, "preferences_revision_conflict", Some(*revision)),
            Self::MailConflict(revision) => (StatusCode::CONFLICT, "mail_revision_conflict", Some(*revision)),
            Self::CurrencyConflict(revision) => (StatusCode::CONFLICT, "currency_revision_conflict", Some(*revision)),
            Self::CategoriesConflict(revision) => (StatusCode::CONFLICT, "categories_revision_conflict", Some(*revision)),
            Self::FundingDictionaryConflict(revision) => (StatusCode::CONFLICT, "funding_dictionary_revision_conflict", Some(*revision)),
            Self::ProjectLocked(_) => (StatusCode::LOCKED, "project_locked", None),
            Self::ProjectIdTaken(_) => (StatusCode::CONFLICT, "project_id_taken", None),
            Self::AdminRequired => (StatusCode::FORBIDDEN, "administrator_required", None),
            Self::GlobalPrivilegeRequired(_) => (StatusCode::FORBIDDEN, "global_privilege_required", None),
            Self::EpsConflict(revision) => (StatusCode::CONFLICT, "eps_revision_conflict", Some(*revision)),
            Self::PreviewMismatch => (StatusCode::CONFLICT, "preview_mismatch", None),
            Self::ConsentRequired(version) => (StatusCode::FORBIDDEN, "consent_required", Some(*version)),
            Self::NotFound => (StatusCode::NOT_FOUND, "project_not_found", None),
            Self::Conflict(revision) | Self::GroupConflict { revision, .. } => {
                (StatusCode::CONFLICT, "revision_conflict", Some(*revision))
            }
            Self::Invalid(_) => (StatusCode::UNPROCESSABLE_ENTITY, "invalid_edit", None),
            Self::LayoutDenied(_) => (StatusCode::FORBIDDEN, "read_only", None),
            Self::LayoutStale { current, .. } => (StatusCode::CONFLICT, "layout_revision_conflict", Some(*current)),
            Self::Internal(_) | Self::Invariant(_) => {
                (StatusCode::INTERNAL_SERVER_ERROR, "server_error", None)
            }
        };
        let project_id = match &self {
            Self::GroupConflict { project, .. } => Some(project.clone()),
            _ => None,
        };
        let message = if status.is_server_error() {
            crate::logging::problem(&format!("SAM server error: {self}"));
            "SAM could not complete the request. Check the server log.".into()
        } else {
            self.to_string()
        };
        let mut response = (
            status,
            Json(ErrorBody {
                error,
                message,
                current_revision,
                project_id,
            }),
)
.into_response();
        no_store(response.headers_mut());
        if status == StatusCode::UNAUTHORIZED {
            response.headers_mut().insert(
                header::WWW_AUTHENTICATE,
                HeaderValue::from_static("Bearer realm=\"SAM LAN\""),
);
        }
        response
    }
}

impl FromRequestParts<Store> for Account {
    type Rejection = Failure;

    async fn from_request_parts(parts: &mut Parts, store: &Store) -> Result<Self, Self::Rejection> {
        let digest = credential(&parts.headers).ok_or(Failure::Unauthorized)?;
        let account = store.account(digest).await?;
        // The one place a route's need is read: from the pattern the router matched (authz::route_need).
        let need = parts.extensions.get::<axum::extract::MatchedPath>()
.and_then(|matched| crate::authz::route_need(matched.as_str()))
.ok_or(Failure::UnmappedRoute)?;
        if let Some(matched) = parts.extensions.get::<axum::extract::MatchedPath>() { crate::class::admit(matched.as_str())?; }
        if let (Some(guest), Some(matched)) = (account.guest, parts.extensions.get::<axum::extract::MatchedPath>()) {
            crate::sharing::admit(guest, need, matched.as_str(), &parts.method)?;
        }
        let mut account = account.needing(need);
        account.global = parts.extensions.get::<axum::extract::MatchedPath>().and_then(|matched| crate::authz::route_global(matched.as_str()));
        // Refuse before the handler reads the body (the handler's own transaction decides again).
        let project = match axum::extract::RawPathParams::from_request_parts(parts, store).await {
            Ok(params) => params.iter().find(|(name, _)| *name == "id").map(|(_, value)| value.to_string()),
            Err(_) => None,
        };
        let project = if matches!(need, crate::authz::Need::Project(_)) { project } else { None };
        store.authorize_at_the_door(&account, project.as_deref()).await?;
        // A notice in force must be acknowledged first; only reading and acknowledging it, and reading one's own
        // stored personal information, are open before that.
        let open_before_consent = parts.extensions.get::<axum::extract::MatchedPath>()
.is_some_and(|matched| matches!(matched.as_str(), "/api/v1/consent" | "/api/v1/consent/acknowledge" | "/api/v1/me/personal-info" | "/api/v1/session/logout"));
        if !open_before_consent {
            store.require_consent(&account).await?;
        }
        Ok(account)
    }
}

pub(crate) fn router(store: Store) -> Router {
    let api = application_api(store.clone());
    let site = crate::cloud_sign_in::config().ok().flatten().map(|config| config.site);
    api.clone().merge(crate::agents::router(store.clone(), api)).merge(crate::progress_links::router(store.clone())).merge(crate::bring::router(store.clone())).merge(crate::outside::router(store.clone())).merge(crate::live::router(store))
.layer(axum::middleware::from_fn(move |request, next| crate::company_home::from_the_site(site.clone(), request, next)))
}

fn application_api(store: Store) -> Router {
    let uploads = Arc::new(Semaphore::new(requests_at_once()));
    let login_uploads = Arc::new(Semaphore::new(requests_at_once()));
    Router::new()
.route("/api/v1/projects", get(project_catalog))
.route("/api/v1/admin/jobs", get(admin_jobs).post(admin_job_commit))
.route("/api/v1/admin/jobs-preview", post(admin_job_preview))
.route("/api/v1/admin/jobs/{id}/run", post(admin_job_run))
.route("/api/v1/admin/job-runs", get(admin_job_runs))
.route("/api/v1/admin/job-runs/{run}", get(admin_job_run_inspect))
.route("/api/v1/admin/job-runs/{run}/cancel", post(admin_job_run_cancel))
.route("/api/v1/admin/job-runs/{run}/retry", post(admin_job_run_retry))
.route("/api/v1/admin/accounts", get(admin_accounts).post(admin_account_commit))
.route("/api/v1/admin/accounts-preview", post(admin_account_preview))
.route("/api/v1/admin/seats", get(admin_seats))
.route("/api/v1/admin/accounts/password-preview", post(admin_password_preview))
.route("/api/v1/me/password-preview", post(own_password_preview))
.route("/api/v1/me/password", post(own_password_commit))
.route("/api/v1/session/login", post(password_login))
.route("/api/v1/session/ldap-login", post(ldap_login))
.route("/api/v1/session/cloud-login", post(cloud_login))
.route("/api/v1/session/methods", get(sign_in_methods))
.route("/api/v1/session/link", post(link_login))
.route("/api/v1/links/open", post(link_open))
.route("/api/v1/admin/shares", get(admin_shares))
.route("/api/v1/admin/week", get(admin_week))
.route("/api/v1/admin/night", get(admin_night))
.route("/api/v1/home", get(company_home))
.route("/api/v1/now", get(right_now))
.route("/api/v1/pool", get(pool_of_everything))
.route("/api/v1/standards", get(standards_read))
.route("/api/v1/projects/{id}/calendar-from", post(calendar_from))
.route("/api/v1/table-link", get(table_link_read).post(table_link_change))
.route("/api/v1/projects/{id}/owner-link", get(owner_link_read).post(owner_link_change))
.route("/api/v1/updates", get(updates_read).post(updates_change))
.route("/api/v1/admin/update-news", get(admin_update_news))
.route("/api/v1/organization", get(organization_read).post(organization_change))
.route("/api/v1/projects/{id}/trend", get(project_trend))
.route("/api/v1/projects/{id}/sharing", get(sharing_read).post(sharing_change))
.route("/api/v1/projects/{id}/progress-links", get(progress_links_read).post(progress_links_change))
.route("/api/v1/projects/{id}/progress-links/{link}", get(progress_link_answers))
.route("/api/v1/exercises", get(exercises_read).post(exercises_change))
.route("/api/v1/admin/exercises/{id}", get(exercise_results))
.route("/api/v1/admin/exercises/{id}/groups", get(exercise_groups))
.route("/api/v1/admin/exercises/{id}/work/{project}", get(exercise_work))
.route("/api/v1/admin/ldap", get(ldap_read).post(ldap_commit))
.route("/api/v1/admin/ldap-preview", post(ldap_preview))
.route("/api/v1/session/logout", post(password_logout))
.route("/api/v1/admin/accounts-audit", get(admin_accounts_audit))
.route("/api/v1/admin/consent", get(admin_consent_read).post(admin_consent_commit))
.route("/api/v1/admin/consent-preview", post(admin_consent_preview))
.route("/api/v1/admin/ldif-preview", post(admin_ldif_preview))
.route("/api/v1/admin/ldif", post(admin_ldif_commit))
.route("/api/v1/consent", get(consent_read))
.route("/api/v1/consent/acknowledge", post(consent_acknowledge))
.route("/api/v1/me/personal-info", get(personal_info_read))
.route("/api/v1/me/preferences", get(user_preferences_read).post(user_preferences_save))
.route("/api/v1/me/preferences/preview", post(user_preferences_preview))
.route("/api/v1/me/preferences/commit", post(user_preferences_commit))
.route("/api/v1/me/mail", get(mail_read).post(mail_save))
.route("/api/v1/me/mail/test", get(mail_captured).post(mail_test))
.route("/api/v1/admin/profiles", get(admin_profiles).post(admin_profile_commit))
.route("/api/v1/admin/profiles-preview", post(admin_profile_preview))
.route("/api/v1/currencies", get(currencies_read))
.route("/api/v1/funding-dictionary", get(funding_dictionary_read))
.route("/api/v1/admin/funding-dictionary", post(admin_funding_dictionary_commit))
.route("/api/v1/admin/funding-dictionary-preview", post(admin_funding_dictionary_preview))
.route("/api/v1/admin/currencies", post(admin_currencies_commit))
.route("/api/v1/admin/currencies-preview", post(admin_currencies_preview))
.route("/api/v1/admin-categories", get(admin_categories_read))
.route("/api/v1/portfolios", get(portfolios_read).post(portfolios_commit))
.route("/api/v1/obs", get(obs_read))
.route("/api/v1/admin/obs", post(obs_commit))
.route("/api/v1/admin/obs-import-preview", post(obs_import_preview))
.route("/api/v1/admin/obs-import", post(obs_import_commit))
.route("/api/v1/admin/source-import-preview", post(project_import_preview))
.route("/api/v1/admin/source-import", post(project_import_commit))
.route(sam_domain::legacy_names::ROUTES[0].0, post(project_import_preview))
.route(sam_domain::legacy_names::ROUTES[1].0, post(project_import_commit))
.route(sam_domain::legacy_names::ROUTES[2].0, post(project_import_preview))
.route(sam_domain::legacy_names::ROUTES[3].0, post(project_import_commit))
.route("/api/v1/xlsx-import-preview", post(xlsx_import_preview))
.route("/api/v1/xlsx-import", post(xlsx_import_commit))
.route("/api/v1/exchange-templates", get(exchange_templates_read).post(exchange_template_commit))
.route("/api/v1/exchange-templates-preview", post(exchange_template_preview))
.route("/api/v1/admin/timesheet-approvals", get(timesheet_approvals_read).post(timesheet_approval_commit))
.route("/api/v1/admin/timesheet-approvals-preview", post(timesheet_approval_preview))
.route("/api/v1/admin/global-security", get(global_security_read).post(global_security_commit))
.route("/api/v1/admin/global-security-preview", post(global_security_preview))
.route("/api/v1/admin/admin-categories", post(admin_categories_commit))
.route("/api/v1/admin/admin-categories-preview", post(admin_categories_preview))
.route("/api/v1/projects/{id}/export-base", get(export_base))
.route("/api/v1/projects/{id}/lock", get(lock_status))
.route("/api/v1/projects/{id}/revisions", get(revision_history))
.route("/api/v1/projects/{id}/steps", get(project_steps))
.route("/api/v1/projects/{id}/revisions/{revision}", get(revision_changes))
.route("/api/v1/projects/{id}/revisions/{revision}/state", get(revision_state))
.route("/api/v1/projects/{id}/revisions/{revision}/restore-preview", post(revision_restore_preview))
.route("/api/v1/projects/{id}/revisions/{revision}/restore", post(revision_restore))
.route("/api/v1/projects/{id}/check-schedule", post(check_schedule))
.route("/api/v1/project-checker", post(project_checker))
.route("/api/v1/projects/{id}/lock-exclusive", post(lock_exclusive))
.route("/api/v1/projects/{id}/lock-check-out-preview", post(lock_check_out_preview))
.route("/api/v1/projects/{id}/lock-check-in-preview", post(lock_check_in_preview))
.route("/api/v1/projects/{id}/lock-check-out", post(lock_check_out))
.route("/api/v1/projects/{id}/lock-check-in", post(lock_check_in))
.route("/api/v1/projects/{id}/lock-release", post(lock_release))
.route("/api/v1/projects/{id}/lock-break", post(lock_break))
.route("/api/v1/projects/{id}/copy-preview", post(project_copy_preview))
.route("/api/v1/projects/{id}/copy", post(project_copy_commit))
.route("/api/v1/projects/{id}/reflection-project-preview", post(reflection_project_preview))
.route("/api/v1/projects/{id}/reflection-project", post(reflection_project_commit))
.route("/api/v1/projects/{id}/rename-preview", post(project_rename_preview))
.route("/api/v1/projects/{id}/rename", post(project_rename_commit))
.route("/api/v1/projects/{id}/delete-preview", post(project_delete_preview))
.route("/api/v1/projects/{id}/delete", post(project_delete_commit))
.route("/api/v1/layout-scopes", get(layout_scopes_read))
.route("/api/v1/layout-scopes/plf", get(layout_scopes_plf))
.route("/api/v1/planner-profiles", get(planner_profiles_read).post(planner_profiles_commit))
.route("/api/v1/planner-profiles-preview", post(planner_profiles_preview))
.route("/api/v1/new-project-preview", post(new_project_preview))
.route("/api/v1/new-project", post(new_project_commit))
.route("/api/v1/new-project-file", post(new_project_file))
.route("/api/v1/admin/layout-scopes", post(admin_layout_scopes_commit))
.route("/api/v1/admin/layout-scopes-preview", post(admin_layout_scopes_preview))
.route("/api/v1/preferences", get(preferences_read))
.route("/api/v1/admin/preferences", get(admin_preferences_read).post(admin_preferences_commit))
.route("/api/v1/admin/preferences-preview", post(admin_preferences_preview))
.route("/api/v1/cpp-templates", get(cpp_templates_read))
.route("/api/v1/admin/cpp-templates-preview", post(cpp_templates_preview))
.route("/api/v1/admin/cpp-templates", post(cpp_templates_commit))
.route("/api/v1/enterprise-codes", get(enterprise_codes_read))
.route("/api/v1/admin/enterprise-codes", post(admin_enterprise_codes_commit))
.route("/api/v1/admin/enterprise-codes-preview", post(admin_enterprise_codes_preview))
.route("/api/v1/admin/company-activity-codes", get(admin_company_activity_codes_read).post(admin_company_activity_codes_commit))
.route("/api/v1/admin/company-activity-codes-preview", post(admin_company_activity_codes_preview))
        // Company (Global) calendars of a migration namespace for a SAM administrator (CALENDARS-3): the
        // same reviewed company-calendar workflow the server's command line runs.
.route("/api/v1/admin/company-calendars", get(admin_company_calendars_read).post(admin_company_calendars_commit))
.route("/api/v1/admin/company-calendars-preview", post(admin_company_calendars_preview))
.route("/api/v1/projects/{id}/offline", get(offline_status))
.route("/api/v1/projects/{id}/offline-start", post(offline_start))
.route("/api/v1/projects/{id}/offline-cancel", post(offline_cancel))
.route("/api/v1/projects/{id}/offline-reconnect", post(offline_reconnect))
.route("/api/v1/projects/{id}/record-merge-preview", post(record_merge_preview))
.route("/api/v1/projects/{id}/record-merge", post(record_merge_commit))
.route("/api/v1/projects/{id}/undo", post(undo_own_change))
.route("/api/v1/admin/offline", get(admin_offline).post(admin_offline_set))
.route("/api/v1/eps", get(managed_eps_namespaces))
.route("/api/v1/eps/directory", get(managed_eps).post(commit_managed_eps))
.route("/api/v1/eps/directory/preview", post(preview_managed_eps))
.route("/api/v1/projects/{id}", get(open_project))
.route("/api/v1/projects/{id}/cpp-export-preview", post(cpp_export_preview))
.route("/api/v1/projects/{id}/cpp-export", post(cpp_export_read))
.route("/api/v1/projects/{id}/discussion", get(discussion_read).post(discussion_post))
.route("/api/v1/projects/{id}/discussion-read", post(discussion_mark_read))
.route("/api/v1/projects/{id}/discussion-summary", get(discussion_summary))
.route("/api/v1/projects/{id}/activity-owner", post(activity_owner_set))
.route("/api/v1/projects/{id}/issue-notify", post(issue_notify_send))
.route("/api/v1/projects/{id}/issue-notify-members", get(issue_notify_members))
.route("/api/v1/projects/{id}/issue-notify-history", get(issue_notify_history))
.route("/api/v1/projects/{id}/baselines", post(edit_baselines))
.route("/api/v1/projects/{id}/baseline-maintenance-preview",post(preview_baseline_maintenance))
.route("/api/v1/projects/{id}/baseline-maintenance",post(save_baseline_maintenance))
.route("/api/v1/projects/{id}/baseline-conversion-preview", post(preview_baseline_conversion))
.route("/api/v1/projects/{id}/baseline-conversion", post(save_baseline_conversion))
.route("/api/v1/projects/{id}/restore-baseline-preview", post(preview_baseline_restore))
.route("/api/v1/projects/{id}/restore-baseline", post(restore_baseline))
.route("/api/v1/projects/{id}/finance-network-preview", post(preview_finance_network))
.route("/api/v1/projects/{id}/finance-network", post(save_finance_network))
.route("/api/v1/projects/{id}/udfs-preview", post(preview_udfs))
.route("/api/v1/projects/{id}/udfs", post(save_udfs))
.route("/api/v1/projects/{id}/codes-preview", post(preview_codes))
.route("/api/v1/projects/{id}/codes", post(save_codes))
.route("/api/v1/projects/{id}/activity-codes-preview", post(preview_activity_codes))
.route("/api/v1/projects/{id}/activity-codes", post(save_activity_codes))
.route("/api/v1/projects/{id}/activity-udfs-preview", post(preview_activity_udfs))
.route("/api/v1/projects/{id}/activity-udfs", post(save_activity_udfs))
.route("/api/v1/projects/{id}/global-change-preview", post(preview_global_change))
.route("/api/v1/projects/{id}/global-change", post(save_global_change))
.route("/api/v1/projects/{id}/reflection-preview", post(preview_reflection))
.route("/api/v1/projects/{id}/reflection", post(save_reflection))
.route("/api/v1/projects/{id}/summary-preview", post(preview_summary))
.route("/api/v1/projects/{id}/summary", post(save_summary))
.route("/api/v1/projects/{id}/thresholds-preview", post(preview_thresholds))
.route("/api/v1/projects/{id}/thresholds", post(save_thresholds))
.route("/api/v1/projects/{id}/risks-preview", post(preview_risks))
.route("/api/v1/projects/{id}/risks", post(save_risks))
.route("/api/v1/projects/{id}/top-down-preview", post(preview_top_down))
.route("/api/v1/projects/{id}/top-down", post(save_top_down))
.route("/api/v1/projects/{id}/controls-network-preview", post(preview_controls_network))
.route("/api/v1/projects/{id}/controls-network", post(save_controls_network))
.route("/api/v1/projects/{id}/project-record-preview", post(preview_project_record))
.route("/api/v1/projects/{id}/project-record", post(save_project_record))
.route("/api/v1/projects/{id}/cost-network-preview", post(preview_cost_network))
.route("/api/v1/projects/{id}/cost-network", post(save_cost_network))
.route("/api/v1/projects/{id}/resource-network-preview", post(preview_resource_network))
.route("/api/v1/projects/{id}/resource-network", post(save_resource_network))
.route("/api/v1/projects/{id}/resource-availability-preview", post(preview_resource_availability))
.route("/api/v1/projects/{id}/resource-availability", post(save_resource_availability))
.route("/api/v1/projects/{id}/resource-distribution-preview", post(preview_resource_distribution))
.route("/api/v1/projects/{id}/resource-distribution", post(save_resource_distribution))
.route("/api/v1/projects/{id}/activity-network-preview", post(preview_activity_network))
.route("/api/v1/projects/{id}/activity-network", post(save_activity_network))
.route("/api/v1/projects/{id}/activity-network-now", post(save_activity_network_now))
.route("/api/v1/projects/{id}/wbs-preview", post(preview_wbs))
.route("/api/v1/projects/{id}/wbs", post(save_wbs))
.route("/api/v1/projects/{id}/calendar-used-by", get(calendar_used_by))
.route("/api/v1/company-calendar-used-by", get(company_calendar_used_by))
.route("/api/v1/projects/{id}/wbs-xlsx-preview", post(preview_wbs_xlsx))
.route("/api/v1/projects/{id}/wbs-xlsx", post(save_wbs_xlsx))
.route("/api/v1/projects/{id}/calendars-preview", post(preview_calendars))
.route("/api/v1/projects/{id}/calendars", post(save_calendars))
.route("/api/v1/projects/{id}/calendar-conversion", post(calendar_conversion))
.route("/api/v1/projects/{id}/edit-schedule", post(save_edit))
.route("/api/v1/projects/{id}/edit-schedule-preview", post(preview_edit))
.route("/api/v1/projects/{id}/schedule", post(save_project_schedule))
.route("/api/v1/projects/{id}/schedule-preview", post(preview_project_schedule))
.route("/api/v1/projects/{id}/layouts", get(list_layouts).post(commit_layouts))
.route("/api/v1/projects/{id}/layouts-preview", post(preview_layouts))
.route("/api/v1/projects/{id}/layouts-own", post(save_own_layout))
.route("/api/v1/projects/{id}/shared-records", get(list_shared_records))
.route("/api/v1/projects/{id}/shared-record", get(read_shared_record))
.route("/api/v1/projects/{id}/shared-record-write", post(write_shared_record))
.route("/api/v1/projects/{id}/shared-record-delete", post(delete_shared_record))
.route("/api/v1/projects/{id}/reports", get(list_reports).post(commit_report))
.route("/api/v1/projects/{id}/reports-preview", post(preview_report))
.route("/api/v1/projects/{id}/reports-reviewed", post(commit_reviewed_report))
.route("/api/v1/projects/{id}/reports-run", post(run_report))
.route("/api/v1/projects/{id}/performance-fields", get(performance_fields))
.route("/api/v1/projects/{id}/role-limits", post(role_limits))
.route("/api/v1/projects/{id}/project-detail", post(project_detail))
.route("/api/v1/project-groups/open", post(open_group))
.route("/api/v1/project-groups/schedule", post(save_group_schedule))
.route("/api/v1/project-groups/schedule-preview", post(preview_group_schedule))
.route("/api/v1/project-groups/conversion-preview", post(preview_group_conversion))
.route("/api/v1/project-groups/conversion", post(commit_group_conversion))
.route("/api/v1/project-groups/options-preview", post(preview_group_options))
.route("/api/v1/project-groups/options", post(save_group_options))
.route("/api/v1/project-groups/leveling-options", post(save_leveling_options))
.route("/api/v1/project-groups/leveling-preview", post(preview_group_leveling))
.route("/api/v1/project-groups/leveling", post(accept_group_leveling))
.layer(middleware::from_fn_with_state(store.clone(), crate::visibility::redact_project_responses))
.layer(DefaultBodyLimit::max(sam_domain::request_policy::MAX_REQUEST_BYTES))
.layer(middleware::from_fn_with_state((store.clone(), uploads, login_uploads), request_body_policy))
.layer(middleware::from_fn_with_state(store.clone(), crate::live::tell_changes))
.with_state(store.clone())
.merge(Router::new().route("/health", get(health)).with_state(store))
}

/// The monitoring check (r25-server-setup): no sign-in, no data. Answers "ok" and the server version when the database
/// answers, and 503 "unavailable" when it does not. `reads` names the newer request forms this server understands, so an
/// older or newer program sends the form this one reads (a file's bytes as base64 text: `file-base64`).
async fn health(State(store): State<Store>) -> Response {
    let (status, body) = if store.answers().await {
        (StatusCode::OK, serde_json::json!({ "status": "ok", "version": env!("CARGO_PKG_VERSION"), "reads": [sam_commands::obs_import::READS_FILE_BASE64] }))
    } else {
        (StatusCode::SERVICE_UNAVAILABLE, serde_json::json!({ "status": "unavailable" }))
    };
    let mut response = (status, Json(body)).into_response();
    no_store(response.headers_mut());
    response
}

// Authenticate headers before inspecting length or polling the upload. Handlers authenticate
// again after upload so token revocation during a slow body is not bypassed.
async fn request_body_policy(
    State((store, slots, login_slots)): State<(Store, Arc<Semaphore>, Arc<Semaphore>)>, request: Request, next: Next,
) -> Response {
    let version = request.version();
    // Signing in, and asking how one can, are open to anybody: there is no account yet.
    let open = request.extensions().get::<axum::extract::MatchedPath>().is_some_and(|path| {
        crate::authz::route_need(path.as_str()) == Some(crate::authz::Need::PasswordLogin)
            && (request.method() == axum::http::Method::POST
                || (request.method() == axum::http::Method::GET && path.as_str() == "/api/v1/session/methods"))
    });
    if open {
        return authenticated_body_policy(request, next, login_slots, REQUEST_BODY_TIMEOUT).await;
    }
    let Some(digest) = credential(request.headers()) else {
        return refuse_small_body(request, close_unread(Failure::Unauthorized.into_response(), version)).await;
    };
    if let Err(error) = crate::agents::check_api(&store, digest, request.extensions().get(), request.method(), request.headers()).await {
        return refuse_small_body(request, close_unread(error.into_response(), version)).await;
    }
    authenticated_body_policy(request, next, slots, REQUEST_BODY_TIMEOUT).await
}
/// The most of a refused request's body that is read before the refusal is sent, so a client still sending a small
/// body is not cut off before it can read the answer (a dropped connection instead of the refusal text).
const REFUSED_BODY_DRAIN: usize = 64 * 1024;
/// Send a refusal for `request`: when its body is declared and small, read it first (bounded in size and to two
/// seconds), so the client receives the answer and not a reset connection; a larger or undeclared body is left unread
/// as before and the connection closes.
async fn refuse_small_body(request: Request, response: Response) -> Response {
    let declared = request.headers().get(header::CONTENT_LENGTH).and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<usize>().ok());
    if declared.is_some_and(|n| n <= REFUSED_BODY_DRAIN) {
        let _ = tokio::time::timeout(Duration::from_secs(2), to_bytes(request.into_body(), REFUSED_BODY_DRAIN)).await;
    }
    response
}
fn close_unread(mut response: Response, version: axum::http::Version) -> Response {
    if version == axum::http::Version::HTTP_11 || version == axum::http::Version::HTTP_10 {
        response.headers_mut().insert(header::CONNECTION, HeaderValue::from_static("close"));
    }
    response
}
fn body_refusal(status: StatusCode, code: &'static str, message: String, version: axum::http::Version) -> Response {
    let mut response = (status, Json(ErrorBody {
        error: code, message, current_revision: None, project_id: None,
    })).into_response();
    no_store(response.headers_mut());
    close_unread(response, version)
}
async fn authenticated_body_policy(request: Request, next: Next, slots: Arc<Semaphore>, timeout: Duration) -> Response {
    let version = request.version();
    let limit = match request.uri().path() {
        "/api/v1/session/login" | "/api/v1/session/ldap-login" | "/api/v1/session/cloud-login" | "/api/v1/session/link" | "/api/v1/links/open" | "/api/v1/me/password-preview" | "/api/v1/admin/accounts/password-preview" => 16 * 1024,
        path => sam_domain::request_policy::limit_for_path(path),
    };
    if request.headers().get(header::CONTENT_LENGTH).and_then(|v| v.to_str().ok())
.and_then(|v| v.parse::<u64>().ok()).is_some_and(|n| n > limit as u64) {
        return body_refusal(StatusCode::PAYLOAD_TOO_LARGE, "request_too_large", sam_domain::request_policy::refusal_for_path(request.uri().path(), limit), version);
    }
    // Known-empty requests do not compete with uploads. Chunked/unknown-size bodies do.
    if axum::body::HttpBody::size_hint(request.body()).exact() == Some(0) {
        return next.run(request).await;
    }
    // A few requests with a body are worked on at once (requests_at_once); the others wait their turn with the body still unread, so a class or a
    // team that signs in or saves at the same moment is served one after the other instead of being told to try again.
    let Ok(Ok(_permit)) = tokio::time::timeout(timeout * TURNS_TO_WAIT, slots.acquire_owned()).await else {
        let busy = body_refusal(StatusCode::SERVICE_UNAVAILABLE, "request_body_busy",
            "SAM is busy with other people's requests. Wait a moment, then send the same request again; nothing was changed by this one.".into(), version);
        return refuse_small_body(request, busy).await;
    };
    let path = request.uri().path().to_owned();
    let (parts, body) = request.into_parts();
    match tokio::time::timeout(timeout, to_bytes(body, limit)).await {
        Err(_) => body_refusal(StatusCode::REQUEST_TIMEOUT, "request_body_timeout",
            "SAM request body did not finish within 10 seconds. Retry the upload and Preview again.".into(), version),
        Ok(Ok(bytes)) => next.run(Request::from_parts(parts, Body::from(bytes))).await,
        Ok(Err(error)) => {
            let too_large = std::error::Error::source(&error)
.is_some_and(|cause| cause.is::<http_body_util::LengthLimitError>());
            if !too_large { return close_unread(Failure::Invalid("Could not read SAM request body".into()).into_response(), version); }
            body_refusal(StatusCode::PAYLOAD_TOO_LARGE, "request_too_large", sam_domain::request_policy::refusal_for_path(&path, limit), version)
        }
    }
}

async fn managed_eps_namespaces(State(store): State<Store>, account: Account) -> Result<Response, Failure> {
    Ok(project_response(store.managed_eps_namespaces(&account).await?))
}

#[derive(Deserialize)]
struct EpsNamespace {
    namespace: String,
}

async fn managed_eps(
    State(store): State<Store>, account: Account, Query(EpsNamespace { namespace }): Query<EpsNamespace>,
) -> Result<Response, Failure> {
    Ok(project_response(store.managed_eps(&namespace, &account).await?))
}

async fn preview_managed_eps(
    State(store): State<Store>, account: Account, Query(EpsNamespace { namespace }): Query<EpsNamespace>, body: Bytes,
) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.preview_managed_eps(&namespace, &account, request).await?))
}

async fn commit_managed_eps(
    State(store): State<Store>, account: Account, Query(EpsNamespace { namespace }): Query<EpsNamespace>, body: Bytes,
) -> Result<Response, Failure> {
    let PreviewCommit { request, preview_sha256 }: PreviewCommit<sam_commands::lan::EpsRequest> =
        sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.commit_managed_eps(&namespace, &account, request, &preview_sha256).await?))
}

async fn project_catalog(State(store): State<Store>, account: Account) -> Result<Response, Failure> {
    let mut catalog = store.project_catalog(&account).await?;
    for project in &mut catalog.projects { project.here = store.live.names(&project.id); }
    Ok(project_response(catalog))
}

/// SAM's own project file as the body; `id` when it is to be added under another ID than its own, `replace` (the version here now)
/// when it is to take the place of the project with its ID; `file` is the SHA-256 of the file it was read from.
#[derive(serde::Deserialize)]
struct NewId { id: Option<String>, replace: Option<i64>, file: Option<String> }
async fn new_project_file(State(store): State<Store>, account: Account, Query(NewId { id, replace, file }): Query<NewId>, body: Bytes) -> Result<Response, Failure> {
    if file.as_ref().is_some_and(|sum| sum.len() != 64 || !sum.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))) { return Err(Failure::Invalid("file is not a SHA-256.".into())); }
    Ok(project_response(match replace {
        Some(revision) => store.replace_with_file(&account, body.to_vec(), revision, file).await?,
        None => store.bring_in(&account, body.to_vec(), id, file).await?,
    }))
}

async fn project_checker(
    State(store): State<Store>, account: Account, body: Bytes,
) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.read_project_checker(&account, request).await?))
}

async fn check_schedule(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let settings = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let LoadedProject { project, held, .. } = store.load(&id, &account, ProjectAccess::FullRead).await?;
    if !held.visibility().is_full() { return Err(Failure::Forbidden); }
    let report = tokio::task::spawn_blocking(move || {
        let checks = sam_commands::check_schedule_report(&project.state, &settings).map_err(Failure::Invalid)?;
        Ok::<_, Failure>(sam_commands::ScheduleCheckReport::new(id, project.revision, checks, &project.state))
    }).await.map_err(Failure::internal)??;
    Ok(project_response(report))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PerformanceFieldsQuery {
    #[serde(default)]
    csv: bool,
}

async fn performance_fields(
    State(store): State<Store>, account: Account, Path(id): Path<String>, Query(query): Query<PerformanceFieldsQuery>,
) -> Result<Response, Failure> {
    let loaded = store.load(&id, &account, ProjectAccess::FullRead).await?;
    let visibility = loaded.held.visibility();
    if !visibility.costs || !visibility.resources || !visibility.roots.is_all() {
        return Err(Failure::Forbidden);
    }
    tokio::task::spawn_blocking(move || {
        let project = loaded.project;
        let session = Session::from_persisted_state(project.state, project.revision).map_err(Failure::Invalid)?;
        let report = session.baseline_fields(sam_domain::baselines::BaselineSlot::Project, None).map_err(Failure::Invalid)?;
        if query.csv {
            Ok(project_response(report.performance_csv().map_err(Failure::Invalid)?))
        } else {
            Ok(project_response(report))
        }
    }).await.map_err(Failure::internal)?
}

async fn role_limits(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let loaded = store.load(&id, &account, ProjectAccess::FullRead).await?;
    let visibility = loaded.held.visibility();
    if !visibility.resources || !visibility.roots.is_all() {
        return Err(Failure::Forbidden);
    }
    let preferences = store.read_user_preferences(&account).await?;
    let settings: sam_domain::user_preferences::Preferences = serde_json::from_value(preferences)?;
    tokio::task::spawn_blocking(move || {
        sam_commands::usage_profile::role_limits(&loaded.project.state.document, &request, settings.settings.role_limit_source)
.map(project_response).map_err(Failure::Invalid)
    }).await.map_err(Failure::internal)?
}

async fn project_detail(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let request: sam_commands::project_payload::Request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let loaded = store.load(&id, &account, ProjectAccess::FullRead).await?;
    let visibility = loaded.held.visibility();
    let project = loaded.project;
    if request.expected_revision != project.revision {
        return Err(Failure::Conflict(project.revision));
    }
    use sam_commands::project_payload::Object;
    let doc = &project.state.document;
    let resource_detail = match &request.object {
        Object::Calendar { id } => doc.input.calendar_by_id(id).is_some_and(|cal|
            cal.calendar_type == Some(sam_domain::calendars::CalendarType::Resource))
            || doc.resource_directory.iter().any(|r| r.calendar_id.as_deref() == Some(id) && !visibility.allows_resource(&r.id)),
        Object::ResourceFeedback { .. } | Object::ResourceNotes { .. } => true,
        Object::Notebook { .. } => false,
    };
    if resource_detail && (!visibility.resources || !visibility.roots.is_all()) {
        return Err(Failure::Forbidden);
    }
    sam_commands::project_payload::materialized(&project.state.document, project.revision, &request)
.map(project_response).map_err(Failure::Invalid)
}

/// What an open answers: the established full or scoped read, or (N32) a full read with large text deferred.
enum OpenRead {
    /// The project as it is sent: its revision and its state.
    Full(Bytes),
    Scoped(Box<ScopedProjectRevision>),
    Deferred(Box<sam_commands::project_payload::DeferredRevision>),
}

async fn open_project(
    State(store): State<Store>,
    account: Account,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Response, Failure> {
    let mut view_media_type = None;
    for media in headers.get_all(header::ACCEPT).iter().filter_map(|h| h.to_str().ok())
.flat_map(|value| value.split(',')).map(str::trim)
    {
        if media.eq_ignore_ascii_case(PROJECT_VIEW_V2_MEDIA_TYPE) {
            view_media_type = Some(PROJECT_VIEW_V2_MEDIA_TYPE);
            break;
        }
        if media.eq_ignore_ascii_case(PROJECT_VIEW_MEDIA_TYPE) {
            view_media_type = Some(PROJECT_VIEW_MEDIA_TYPE);
        }
    }
    // N32/N33: a client that can show deferred large text says so; the account's own preference decides.
    let defer_offered = headers.get_all(header::ACCEPT).iter().filter_map(|h| h.to_str().ok())
.flat_map(|value| value.split(',')).map(str::trim)
.any(|media| media.eq_ignore_ascii_case(PROJECT_DEFERRED_MEDIA_TYPE));
    let access = if view_media_type.is_some() { ProjectAccess::VisibleRead } else { ProjectAccess::FullRead };
    let wants_deferred = defer_offered && store.read_user_preferences(&account).await
.ok()
.and_then(|saved| serde_json::from_value::<sam_domain::user_preferences::Preferences>(saved).ok())
.is_some_and(|saved| saved.settings.application.defer_large_text);
    // People who have the project open together get one answer, made once (open_answers.rs).
    let mut turn = if wants_deferred { None } else { store.answers.turn(&store.live, &id).await };
    if let Some(kept) = turn.as_ref().and_then(|turn| turn.answer())
        && let Some(held) = store.still_current(&id, &account, access, kept).await?
    {
        let body = kept.body.clone();
        drop(turn);
        return Ok(opened(json_response(body), &held, store.baseline_match_mode(&account).await?));
    }
    let LoadedProject { project, held, full_access, alone, saved_at } = store.load(&id, &account, access).await?;
    let match_mode = store.baseline_match_mode(&account).await?;
    let defer = wants_deferred && full_access;
    let ProjectRevision { revision, state } = project;
    let read = tokio::task::spawn_blocking(move || {
        let session = Session::from_persisted_state(state, revision)
.map_err(|error| Failure::internal(std::io::Error::other(error)))?;
        let full = |state| Ok::<_, Failure>(OpenRead::Full(serde_json::to_vec(&ProjectRevision { revision, state })?.into()));
        Ok::<_, Failure>(if full_access && !defer {
            full(session.into_state())?
        } else if full_access {
            let mut state = session.state().clone();
            let large_text = sam_commands::project_payload::defer(&mut state.document, revision);
            if large_text.objects.is_empty() {
                full(session.into_state())?
            } else {
                OpenRead::Deferred(Box::new(sam_commands::project_payload::DeferredRevision { revision, state, large_text }))
            }
        } else {
            OpenRead::Scoped(Box::new(project_view(&session, view_media_type == Some(PROJECT_VIEW_V2_MEDIA_TYPE))))
        })
    })
.await
.map_err(Failure::internal)??;
    let deferred = matches!(read, OpenRead::Deferred(_));
    let mut response = match read {
        OpenRead::Full(body) => {
            if let Some(turn) = turn.as_mut().filter(|_| alone) { store.answers.keep(turn, Answer { revision, saved_at, body: body.clone() }); }
            json_response(body)
        }
        OpenRead::Scoped(read) => project_response(*read),
        OpenRead::Deferred(read) => project_response(*read),
    };
    drop(turn);
    if !full_access && let Some(media) = view_media_type {
        response.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static(media));
    }
    if deferred {
        response.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static(PROJECT_DEFERRED_MEDIA_TYPE));
    }
    Ok(opened(response, &held, match_mode))
}

/// What an opened project says beside its data: the person's role and access on it.
fn opened(mut response: Response, held: &crate::authz::Held, match_mode: sam_domain::baselines::MatchMode) -> Response {
    if match_mode == sam_domain::baselines::MatchMode::Guid {
        response.headers_mut().insert("sam-baseline-match", HeaderValue::from_static("guid"));
    }
    response.headers_mut().insert(header::VARY, HeaderValue::from_static("Accept"));
    response.headers_mut().insert(
        "sam-project-role",
        HeaderValue::from_static(held.client_role()),
);
    // The profile's own name (profile names are ASCII, validated when they are created).
    if let Ok(name) = HeaderValue::from_str(&held.profile) {
        response.headers_mut().insert("sam-project-profile", name);
    }
    // What the profile holds, so the desktop can hide the modules this account may not see (ADM-PRIVILEGES-2).
    if let Ok(access) = HeaderValue::from_str(&held.access_header()) {
        response.headers_mut().insert(sam_commands::privilege_templates::ACCESS_HEADER, access);
    }
    if let Ok(roots) = HeaderValue::from_str(&held.roots_header()) {
        response.headers_mut().insert(sam_commands::privilege_templates::ROOTS_HEADER, roots);
    }
    response
}

async fn edit_baselines(
    State(store): State<Store>,
    account: Account,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Response, Failure> {
    let current = store.load(&id, &account, ProjectAccess::Write).await?.project;
    let request: BaselineEditRequest = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let expected = request.expected_revision;
    if expected != current.revision {
        return Err(Failure::Conflict(current.revision));
    }
    Err(Failure::Invalid("Baseline changes require Preview and Commit. Use an updated client or baseline-maintenance-preview and baseline-maintenance.".into()))
}
async fn stage_baseline_maintenance(store:&Store,account:&Account,id:&str,mut r:sam_commands::baseline_network::Request)->Result<(sam_commands::baseline_network::Preview,bool),Failure>{
 let loaded=store.load(id,account,ProjectAccess::Write).await?;
 if r.updates_baseline() && !loaded.held.visibility().is_full() { return Err(Failure::Forbidden); }
 let current=loaded.project;
 if current.revision!=r.expected_revision{return Err(Failure::Conflict(current.revision));}
 if r.uses_activity_options() { r.set_match_mode(store.baseline_match_mode(account).await?); }
 tokio::task::spawn_blocking(move||sam_commands::baseline_network::preview(current,&r).map_err(Failure::Invalid)).await.map_err(Failure::internal)?
}
async fn preview_baseline_maintenance(State(store):State<Store>,account:Account,Path(id):Path<String>,body:Bytes)->Result<Response,Failure>{
 let r=sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;let account=account.requiring(&command_privileges::baseline_request(&r));let(p,_)=stage_baseline_maintenance(&store,&account,&id,r).await?;Ok(project_response(p))
}
async fn save_baseline_maintenance(State(store):State<Store>,account:Account,Path(id):Path<String>,body:Bytes)->Result<Response,Failure>{
 let approval: PreviewCommit<sam_commands::baseline_network::Request> = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
 let account = account.requiring(&command_privileges::baseline_request(&approval.request));
 Ok(project_response(store.commit_baseline_maintenance(&id, &account, approval).await?))
}

async fn preview_baseline_conversion(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.preview_baseline_conversion(&id, &account, request).await?))
}

async fn save_baseline_conversion(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let approval = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.commit_baseline_conversion(&id, &account, approval).await?))
}

async fn preview_baseline_restore(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let request: BaselineRestoreRequest = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    store.prepare_baseline_restore(&id, &account, &request).await?;
    Ok(project_response(()))
}

async fn restore_baseline(
    State(store): State<Store>,
    account: Account,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Response, Failure> {
    let request: BaselineRestoreRequest = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.restore_baseline(&id, &account, request).await?))
}

async fn stage_wbs_xlsx(
    store: &Store, account: &Account, id: &str, request: sam_commands::wbs_xlsx::Request,
) -> Result<(bool, ProjectRevision, sam_commands::wbs_xlsx::Preview), Failure> {
    let current = store.load(id, account, ProjectAccess::Write).await?.project;
    if current.revision != request.expected_revision {
        return Err(Failure::Conflict(current.revision));
    }
    tokio::task::spawn_blocking(move || {
        let (session, preview) = sam_commands::wbs_xlsx::stage(current, &request).map_err(Failure::Invalid)?;
        Ok((session.dirty(), ProjectRevision { revision: session.revision(), state: session.state().clone() }, preview))
    }).await.map_err(Failure::internal)?
}

async fn preview_wbs_xlsx(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let (_, _, preview) = stage_wbs_xlsx(&store, &account, &id, request).await?;
    Ok(project_response(preview))
}

async fn save_wbs_xlsx(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let PreviewCommit { request, preview_sha256 }: PreviewCommit<sam_commands::wbs_xlsx::Request> =
        sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let (changed, project, preview) = stage_wbs_xlsx(&store, &account, &id, request).await?;
    check_preview(&preview_sha256, &preview.preview_sha256)?;
    let saved = store.save_checked(&id, &account, project.revision, project.state, changed).await?;
    Ok(project_response(saved))
}

async fn stage_wbs_request(
    store: &Store, account: &Account, id: &str, request: wbs::Request,
) -> Result<(SchedulePreview, bool), Failure> {
    let current = store.load(id, account, ProjectAccess::Write).await?.project;
    if current.revision != request.expected_revision {
        return Err(Failure::Conflict(current.revision));
    }
    tokio::task::spawn_blocking(move || {
        let session = wbs::stage(current, &request).map_err(Failure::Invalid)?;
        let preview_sha256 = preview_identity([(session.revision(), session.state())]).map_err(Failure::Invalid)?;
        let changed = session.dirty();
        let project = ProjectRevision { revision: session.revision(), state: session.state().clone() };
        Ok((SchedulePreview { project, preview_sha256 }, changed))
    }).await.map_err(Failure::internal)?
}

async fn preview_wbs(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let account = account.requiring(&command_privileges::wbs_request(&request));
    let (preview, _) = stage_wbs_request(&store, &account, &id, request).await?;
    Ok(project_response(preview))
}

async fn save_wbs(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let PreviewCommit { request, preview_sha256 }: PreviewCommit<wbs::Request> =
        sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let account = account.requiring(&command_privileges::wbs_request(&request));
    let (preview, changed) = stage_wbs_request(&store, &account, &id, request).await?;
    check_preview(&preview_sha256, &preview.preview_sha256)?;
    let project = preview.project;
    let saved = store.save_checked(&id, &account, project.revision, project.state, changed).await?;
    Ok(project_response(saved))
}

async fn stage_finance_network_request(
    store: &Store, account: &Account, id: &str, request: finance_network::Request,
) -> Result<(finance_network::Preview, bool), Failure> {
    let current = store.load(id, account, ProjectAccess::Write).await?.project;
    if current.revision != request.expected_revision {
        return Err(Failure::Conflict(current.revision));
    }
    tokio::task::spawn_blocking(move || {
        let session = finance_network::stage(current, &request).map_err(Failure::Invalid)?;

        let changed = session.dirty();
        let preview = finance_network::preview(&session).map_err(Failure::Invalid)?;
        Ok((preview, changed))
    }).await.map_err(Failure::internal)?
}

async fn preview_finance_network(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let account = account.requiring(&command_privileges::finance_request(&request)).touching(command_privileges::resource_scope(&request.changes));
    let (preview, _) = stage_finance_network_request(&store, &account, &id, request).await?;
    Ok(project_response(preview))
}

async fn save_finance_network(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let PreviewCommit { request, preview_sha256 }: PreviewCommit<finance_network::Request> =
        sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let account = account.requiring(&command_privileges::finance_request(&request)).touching(command_privileges::resource_scope(&request.changes));
    let (preview, changed) = stage_finance_network_request(&store, &account, &id, request).await?;
    check_preview(&preview_sha256, &preview.preview_sha256)?;
    let project = preview.project;
    let saved = store.save_checked(&id, &account, project.revision, project.state, changed).await?;
    Ok(project_response(saved))
}

async fn stage_udfs_request(
    store: &Store, account: &Account, id: &str, request: subject_udf::Request,
) -> Result<(subject_udf::Preview, bool, Option<String>), Failure> {
    // A Cost field value needs see_costs (UDF-3), checked on the loaded document and again at save.
    let (loaded, because) = store
.load_item_checked(id, account, sam_domain::privileges::AccessItem::SeeCosts, |document| {
            sam_commands::privilege_checks::subject_cost_value_reason(document, &request)
        })
.await?;
    let current = loaded.project;
    if current.revision != request.expected_revision {
        return Err(Failure::Conflict(current.revision));
    }
    tokio::task::spawn_blocking(move || {
        let session = subject_udf::stage(current, &request).map_err(Failure::Invalid)?;
        let changed = session.dirty();
        let preview = subject_udf::preview(&session).map_err(Failure::Invalid)?;
        Ok((preview, changed, because))
    }).await.map_err(Failure::internal)?
}

async fn preview_udfs(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let account = account.requiring(&command_privileges::codes_request());
    let (mut preview, _, _) = stage_udfs_request(&store, &account, &id, request).await?;
    let followers = store.shared_followers(&account, &id, &preview.project.state).await?;
    sam_commands::enterprise_sharing::bind(preview.project.revision, &preview.project.state, &mut preview.udf_report, &mut preview.preview_sha256, &followers).map_err(Failure::Invalid)?;
    Ok(project_response(preview))
}

async fn save_udfs(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let PreviewCommit { request, preview_sha256 }: PreviewCommit<subject_udf::Request> =
        sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let account = account.requiring(&command_privileges::codes_request());
    let (mut preview, changed, because) = stage_udfs_request(&store, &account, &id, request).await?;
    let followers = store.shared_followers(&account, &id, &preview.project.state).await?;
    sam_commands::enterprise_sharing::bind(preview.project.revision, &preview.project.state, &mut preview.udf_report, &mut preview.preview_sha256, &followers).map_err(Failure::Invalid)?;
    check_preview(&preview_sha256, &preview.preview_sha256)?;
    let project = preview.project;
    let account = account.requiring_items(because.map(|because| (sam_domain::privileges::AccessItem::SeeCosts, because)).into_iter().collect());
    let saved = store.save_shared(&account, &id, project, changed, followers).await?;
    Ok(project_response(saved))
}

/// Whether a code request touches a secure code type depends on the code records the project already stores, so
/// the reason is computed from the document the loading transaction read (Store::load_secure_checked) and returned
/// for the saving transaction to require again (ADMINISTRATION-002 part 2).
async fn stage_codes_request(
    store: &Store, account: &Account, id: &str, request: structure_codes::Request,
) -> Result<(structure_codes::Preview, bool, Option<String>, Option<i64>), Failure> {
    // The enterprise dictionary is read only when the request copies an enterprise type from it.
    let dictionary = if request.changes.iter().any(|change| matches!(change, structure_codes::Change::UseEnterpriseCodeType { .. })) {
        Some(store.enterprise_codes_saved().await?)
    } else { None };
    let (loaded, because) = store.load_secure_checked(id, account, |document| {
        sam_commands::privilege_checks::secure_code_reason(document, &request)
.or_else(|| dictionary.as_ref().and_then(|saved| structure_codes::enterprise_secure_reason(saved, &request)))
    }).await?;
    let current = loaded.project;
    if current.revision != request.expected_revision {
        return Err(Failure::Conflict(current.revision));
    }
    tokio::task::spawn_blocking(move || {
        let session = structure_codes::stage_with(current, &request, dictionary.as_ref()).map_err(Failure::Invalid)?;
        let changed = session.dirty();
        let source_revision = dictionary.as_ref().map(|saved| saved.revision);
        let preview = structure_codes::preview_with_dictionary(&session, source_revision).map_err(Failure::Invalid)?;
        Ok((preview, changed, because, source_revision))
    }).await.map_err(Failure::internal)?
}

async fn preview_codes(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let account = account.requiring(&command_privileges::codes_request());
    let (mut preview, _, _, _) = stage_codes_request(&store, &account, &id, request).await?;
    let followers = store.shared_followers(&account, &id, &preview.project.state).await?;
    sam_commands::enterprise_sharing::bind(preview.project.revision, &preview.project.state, &mut preview.codes_report, &mut preview.preview_sha256, &followers).map_err(Failure::Invalid)?;
    Ok(project_response(preview))
}

async fn save_codes(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let PreviewCommit { request, preview_sha256 }: PreviewCommit<structure_codes::Request> =
        sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let account = account.requiring(&command_privileges::codes_request());
    let (mut preview, changed, because, source_revision) = stage_codes_request(&store, &account, &id, request).await?;
    let followers = store.shared_followers(&account, &id, &preview.project.state).await?;
    sam_commands::enterprise_sharing::bind(preview.project.revision, &preview.project.state, &mut preview.codes_report, &mut preview.preview_sha256, &followers).map_err(Failure::Invalid)?;
    check_preview(&preview_sha256, &preview.preview_sha256)?;
    let project = preview.project;
    let account = account.requiring_items(because.map(|because| (sam_domain::privileges::AccessItem::EditSecureCodes, because)).into_iter().collect());
    let saved = match source_revision {
        Some(_) if !followers.is_empty() => return Err(Failure::Invalid(
            "This copies an enterprise code type and also changes code data other projects share. Copy the enterprise type on its own Commit first. Nothing was saved.".into(),
)),
        Some(source) => store.save_enterprise_code_copy(&account, &id, project, changed, source).await?,
        None => store.save_shared(&account, &id, project, changed, followers).await?,
    };
    Ok(project_response(saved))
}

async fn stage_activity_codes_request(
    store: &Store, account: &Account, id: &str, request: &activity_code_definitions::Request,
) -> Result<(activity_code_definitions::Preview, bool, Option<String>), Failure> {
    // A secure activity code type needs edit_secure_codes (see stage_codes_request for the same two-step check).
    let (loaded, because) = store.load_secure_checked(id, account, |document| sam_commands::privilege_checks::secure_activity_code_reason(document, request)).await?;
    let current = loaded.project;
    if current.revision != request.expected_revision {
        return Err(Failure::Conflict(current.revision));
    }
    store.check_company_code_copies(account, id, request).await?;
    let request = request.clone();
    tokio::task::spawn_blocking(move || {
        let staged = activity_code_definitions::stage_with_verified_company_sources(current, &request).map_err(Failure::Invalid)?;
        let changed = staged.session.dirty();
        let preview = activity_code_definitions::preview(&staged).map_err(Failure::Invalid)?;
        Ok((preview, changed, because))
    }).await.map_err(Failure::internal)?
}

async fn preview_activity_codes(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let account = account.requiring(&command_privileges::codes_request());
    let (mut preview, _, _) = stage_activity_codes_request(&store, &account, &id, &request).await?;
    let followers = store.shared_followers(&account, &id, &preview.project.state).await?;
    sam_commands::enterprise_sharing::bind(preview.project.revision, &preview.project.state, &mut preview.definitions_report, &mut preview.preview_sha256, &followers).map_err(Failure::Invalid)?;
    Ok(project_response(preview))
}

async fn save_activity_codes(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let PreviewCommit { request, preview_sha256 }: PreviewCommit<activity_code_definitions::Request> =
        sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let account = account.requiring(&command_privileges::codes_request());
    let (mut preview, changed, because) = stage_activity_codes_request(&store, &account, &id, &request).await?;
    let followers = store.shared_followers(&account, &id, &preview.project.state).await?;
    sam_commands::enterprise_sharing::bind(preview.project.revision, &preview.project.state, &mut preview.definitions_report, &mut preview.preview_sha256, &followers).map_err(Failure::Invalid)?;
    check_preview(&preview_sha256, &preview.preview_sha256)?;
    let project = preview.project;
    let account = account.requiring_items(because.map(|because| (sam_domain::privileges::AccessItem::EditSecureCodes, because)).into_iter().collect());
    let saved = if followers.is_empty() {
        store.save_activity_code_review(&id, &account, &request, project.state, changed).await?
    } else if request.company_sources().next().is_some() {
        return Err(Failure::Invalid(
            "This copies a company activity code and also changes code data other projects share. Copy the company code on its own Commit first. Nothing was saved.".into(),
));
    } else {
        store.save_shared(&account, &id, project, changed, followers).await?
    };
    Ok(project_response(saved))
}

async fn stage_activity_udfs_request(
    store: &Store, account: &Account, id: &str, request: activity_udf_definitions::Request,
) -> Result<(activity_udf_definitions::Preview, bool, Option<String>), Failure> {
    // Activity field values travel this route too (UDF-3); a Cost field value needs see_costs.
    let (loaded, because) = store
.load_item_checked(id, account, sam_domain::privileges::AccessItem::SeeCosts, |document| {
            sam_commands::privilege_checks::activity_cost_value_reason(document, &request)
        })
.await?;
    let current = loaded.project;
    if current.revision != request.expected_revision {
        return Err(Failure::Conflict(current.revision));
    }
    tokio::task::spawn_blocking(move || {
        let staged = activity_udf_definitions::stage(current, &request).map_err(Failure::Invalid)?;
        let changed = staged.session.dirty();
        let preview = activity_udf_definitions::preview(&staged).map_err(Failure::Invalid)?;
        Ok((preview, changed, because))
    }).await.map_err(Failure::internal)?
}

async fn preview_activity_udfs(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let account = account.requiring(&command_privileges::codes_request());
    let (preview, _, _) = stage_activity_udfs_request(&store, &account, &id, request).await?;
    Ok(project_response(preview))
}

async fn save_activity_udfs(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let PreviewCommit { request, preview_sha256 }: PreviewCommit<activity_udf_definitions::Request> =
        sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let account = account.requiring(&command_privileges::codes_request());
    let (preview, changed, because) = stage_activity_udfs_request(&store, &account, &id, request).await?;
    check_preview(&preview_sha256, &preview.preview_sha256)?;
    let project = preview.project;
    let account = account.requiring_items(because.map(|because| (sam_domain::privileges::AccessItem::SeeCosts, because)).into_iter().collect());
    let saved = store.save_checked(&id, &account, project.revision, project.state, changed).await?;
    Ok(project_response(saved))
}

/// The privileges of a global change depend on the rules the project already stores, so they are computed from the
/// document the loading transaction read (Store::load_checked) and returned for the saving transaction to require again.
async fn stage_global_change_request(
    store: &Store, account: &Account, id: &str, request: &global_change::Request,
) -> Result<(global_change::Preview, bool, command_privileges::Needs, Option<String>, Option<String>), Failure> {
    let (loaded, needs) = store.load_checked(id, account, |document| command_privileges::global_change_request(request, document)).await?;
    let pins = request.pinned_specifications();
    if !pins.is_empty() {
        store.read_planner_profiles(account).await?.check_specifications(&pins)
.map_err(|_| Failure::PreviewMismatch)?;
    }
    // GC-3: a rule naming expense costs shows their amounts in the preview, so it needs see_costs, checked on the
    // loaded document and again when the save requires the same reason.
    let cost = sam_commands::privilege_checks::global_change_cost_reason(&loaded.project.state.document, request);
    if cost.is_some() {
        let reason = cost.clone();
        store.load_item_checked(id, account, sam_domain::privileges::AccessItem::SeeCosts, move |_| reason).await?;
    }
    let current = loaded.project;
    if current.revision != request.expected_revision {
        return Err(Failure::Conflict(current.revision));
    }
    let secure = codes::secure_snapshot(&current.state.document);
    let request = request.clone();
    let (preview, changed, because) = tokio::task::spawn_blocking(move || {
        let (session, operations) = global_change::stage(current, &request).map_err(Failure::Invalid)?;
        let changed = session.dirty();
        let because = codes::secure_reason(secure, session.document());
        let preview = global_change::preview(&session, operations).map_err(Failure::Invalid)?;
        Ok::<_, Failure>((preview, changed, because))
    }).await.map_err(Failure::internal)??;
    // A rule that assigns or clears a value of a secure activity code type needs edit_secure_codes (CODES-DICT-2).
    codes::require_secure(store, account, id, &because).await?;
    Ok((preview, changed, needs, because, cost))
}

async fn preview_global_change(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let (preview, _, _, _, _) = stage_global_change_request(&store, &account, &id, &request).await?;
    Ok(project_response(preview))
}

async fn save_global_change(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let PreviewCommit { request, preview_sha256 }: PreviewCommit<global_change::Request> =
        sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let (preview, changed, needs, because, cost) = stage_global_change_request(&store, &account, &id, &request).await?;
    check_preview(&preview_sha256, &preview.preview_sha256)?;
    let project = preview.project;
    let account = codes::with_secure(&account.requiring(&needs), because)
.requiring_items(cost.map(|because| (sam_domain::privileges::AccessItem::SeeCosts, because)).into_iter().collect());
    let saved = store.save_with_specifications(&id, &account, project, changed, &request.pinned_specifications()).await?;
    Ok(project_response(saved))
}

async fn stage_reflection_request(
    store: &Store, account: &Account, id: &str, request: reflections::Request,
) -> Result<(reflections::Preview, bool, Option<String>), Failure> {
    let current = store.load(id, account, ProjectAccess::Write).await?.project;
    if current.revision != request.expected_revision {
        return Err(Failure::Conflict(current.revision));
    }
    let secure = codes::secure_snapshot(&current.state.document);
    let (preview, changed, because) = tokio::task::spawn_blocking(move || {
        let session = reflections::stage(current, &request).map_err(Failure::Invalid)?;
        let changed = session.dirty();
        let because = codes::secure_reason(secure, session.document());
        let preview = reflections::preview(&session).map_err(Failure::Invalid)?;
        Ok::<_, Failure>((preview, changed, because))
    }).await.map_err(Failure::internal)??;
    // An edit or a merge that assigns or clears a value of a secure activity code type needs edit_secure_codes (CODES-DICT-2).
    codes::require_secure(store, account, id, &because).await?;
    Ok((preview, changed, because))
}

async fn preview_reflection(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let account = account.requiring(&command_privileges::reflection_request(&request)?);
    let (preview, _, _) = stage_reflection_request(&store, &account, &id, request).await?;
    Ok(project_response(preview))
}

async fn save_reflection(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let PreviewCommit { request, preview_sha256 }: PreviewCommit<reflections::Request> =
        sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let account = account.requiring(&command_privileges::reflection_request(&request)?);
    let (preview, changed, because) = stage_reflection_request(&store, &account, &id, request).await?;
    check_preview(&preview_sha256, &preview.preview_sha256)?;
    let project = preview.project;
    let account = codes::with_secure(&account, because);
    let saved = store.save_checked(&id, &account, project.revision, project.state, changed).await?;
    Ok(project_response(saved))
}

async fn stage_summary_request(
    store: &Store, account: &Account, id: &str, request: summaries::Request,
) -> Result<(summaries::Preview, bool), Failure> {
    let current = store.load(id, account, ProjectAccess::Write).await?.project;
    if current.revision != request.expected_revision {
        return Err(Failure::Conflict(current.revision));
    }
    tokio::task::spawn_blocking(move || {
        let session = summaries::stage(current, &request).map_err(Failure::Invalid)?;
        let changed = session.dirty();
        let preview = summaries::preview(&session).map_err(Failure::Invalid)?;
        Ok((preview, changed))
    }).await.map_err(Failure::internal)?
}

async fn preview_summary(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let account = account.requiring(&command_privileges::summary_request(&request));
    let (preview, _) = stage_summary_request(&store, &account, &id, request).await?;
    Ok(project_response(preview))
}

async fn save_summary(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let PreviewCommit { request, preview_sha256 }: PreviewCommit<summaries::Request> =
        sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let account = account.requiring(&command_privileges::summary_request(&request));
    let (preview, changed) = stage_summary_request(&store, &account, &id, request).await?;
    check_preview(&preview_sha256, &preview.preview_sha256)?;
    let project = preview.project;
    let saved = store.save_checked(&id, &account, project.revision, project.state, changed).await?;
    Ok(project_response(saved))
}

async fn stage_thresholds_request(
    store: &Store, account: &Account, id: &str, request: thresholds::Request,
) -> Result<(thresholds::Preview, bool), Failure> {
    let current = store.load(id, account, ProjectAccess::Write).await?.project;
    if current.revision != request.expected_revision {
        return Err(Failure::Conflict(current.revision));
    }
    tokio::task::spawn_blocking(move || {
        let session = thresholds::stage(current, &request).map_err(Failure::Invalid)?;
        let changed = session.dirty();
        let preview = thresholds::preview(&session).map_err(Failure::Invalid)?;
        Ok((preview, changed))
    }).await.map_err(Failure::internal)?
}

async fn preview_thresholds(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let account = account.requiring(&command_privileges::thresholds_request(&request));
    let (preview, _) = stage_thresholds_request(&store, &account, &id, request).await?;
    Ok(project_response(preview))
}

async fn save_thresholds(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let PreviewCommit { request, preview_sha256 }: PreviewCommit<thresholds::Request> =
        sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let account = account.requiring(&command_privileges::thresholds_request(&request));
    let (preview, changed) = stage_thresholds_request(&store, &account, &id, request).await?;
    check_preview(&preview_sha256, &preview.preview_sha256)?;
    let project = preview.project;
    let saved = store.save_checked(&id, &account, project.revision, project.state, changed).await?;
    Ok(project_response(saved))
}

async fn stage_top_down_request(
    store: &Store, account: &Account, id: &str, request: top_down_network::Request,
) -> Result<(top_down_network::Preview, bool), Failure> {
    let current = store.load(id, account, ProjectAccess::Write).await?.project;
    if current.revision != request.expected_revision {
        return Err(Failure::Conflict(current.revision));
    }
    tokio::task::spawn_blocking(move || {
        let session = top_down_network::stage(current, &request).map_err(Failure::Invalid)?;
        let changed = session.dirty();
        let preview = top_down_network::preview(&session).map_err(Failure::Invalid)?;
        Ok((preview, changed))
    }).await.map_err(Failure::internal)?
}

async fn preview_top_down(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let account = account.requiring(&command_privileges::top_down_request(&request));
    let (preview, _) = stage_top_down_request(&store, &account, &id, request).await?;
    Ok(project_response(preview))
}

async fn save_top_down(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let PreviewCommit { request, preview_sha256 }: PreviewCommit<top_down_network::Request> =
        sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let account = account.requiring(&command_privileges::top_down_request(&request));
    let (preview, changed) = stage_top_down_request(&store, &account, &id, request).await?;
    check_preview(&preview_sha256, &preview.preview_sha256)?;
    let project = preview.project;
    let saved = store.save_checked(&id, &account, project.revision, project.state, changed).await?;
    Ok(project_response(saved))
}

async fn stage_risks_request(
    store: &Store, account: &Account, id: &str, request: risk_network::Request,
) -> Result<(risk_network::Preview, bool), Failure> {
    let current = store.load(id, account, ProjectAccess::Write).await?.project;
    if current.revision != request.expected_revision {
        return Err(Failure::Conflict(current.revision));
    }
    tokio::task::spawn_blocking(move || {
        let session = risk_network::stage(current, &request).map_err(Failure::Invalid)?;
        let changed = session.dirty();
        let preview = risk_network::preview(&session).map_err(Failure::Invalid)?;
        Ok((preview, changed))
    }).await.map_err(Failure::internal)?
}

async fn preview_risks(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let account = account.requiring(&command_privileges::risks_request(&request));
    let (preview, _) = stage_risks_request(&store, &account, &id, request).await?;
    Ok(project_response(preview))
}

async fn save_risks(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let PreviewCommit { request, preview_sha256 }: PreviewCommit<risk_network::Request> =
        sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let account = account.requiring(&command_privileges::risks_request(&request));
    let (preview, changed) = stage_risks_request(&store, &account, &id, request).await?;
    check_preview(&preview_sha256, &preview.preview_sha256)?;
    let project = preview.project;
    let saved = store.save_checked(&id, &account, project.revision, project.state, changed).await?;
    Ok(project_response(saved))
}

async fn stage_controls_network_request(
    store: &Store, account: &Account, id: &str, request: controls_network::Request,
) -> Result<(controls_network::Preview, bool), Failure> {
    let current = store.load(id, account, ProjectAccess::Write).await?.project;
    if current.revision != request.expected_revision {
        return Err(Failure::Conflict(current.revision));
    }
    tokio::task::spawn_blocking(move || {
        let session = controls_network::stage(current, &request).map_err(Failure::Invalid)?;

        let changed = session.dirty();
        let preview = controls_network::preview(&session, request.comparison_slot).map_err(Failure::Invalid)?;
        Ok((preview, changed))
    }).await.map_err(Failure::internal)?
}

async fn preview_controls_network(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let account = account.requiring(&command_privileges::controls_request(&request));
    let (preview, _) = stage_controls_network_request(&store, &account, &id, request).await?;
    Ok(project_response(preview))
}

async fn save_controls_network(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let PreviewCommit { request, preview_sha256 }: PreviewCommit<controls_network::Request> =
        sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let account = account.requiring(&command_privileges::controls_request(&request));
    let (preview, changed) = stage_controls_network_request(&store, &account, &id, request).await?;
    check_preview(&preview_sha256, &preview.preview_sha256)?;
    let project = preview.project;
    let saved = store.save_checked(&id, &account, project.revision, project.state, changed).await?;
    Ok(project_response(saved))
}

async fn stage_project_record_request(
    store: &Store, account: &Account, id: &str, request: project_record::Request,
) -> Result<(project_record::Preview, bool), Failure> {
    let current = store.load(id, account, ProjectAccess::Write).await?.project;
    if current.revision != request.expected_revision {
        return Err(Failure::Conflict(current.revision));
    }
    tokio::task::spawn_blocking(move || {
        let session = project_record::stage(current, &request).map_err(Failure::Invalid)?;
        let changed = session.dirty();
        let preview = project_record::preview(&session).map_err(Failure::Invalid)?;
        Ok((preview, changed))
    }).await.map_err(Failure::internal)?
}

async fn preview_project_record(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let account = account.requiring(&command_privileges::project_record_request(&request));
    let (preview, _) = stage_project_record_request(&store, &account, &id, request).await?;
    Ok(project_response(preview))
}

async fn save_project_record(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let PreviewCommit { request, preview_sha256 }: PreviewCommit<project_record::Request> =
        sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let account = account.requiring(&command_privileges::project_record_request(&request));
    let (preview, changed) = stage_project_record_request(&store, &account, &id, request).await?;
    check_preview(&preview_sha256, &preview.preview_sha256)?;
    let project = preview.project;
    let saved = store.save_checked(&id, &account, project.revision, project.state, changed).await?;
    Ok(project_response(saved))
}

async fn stage_cost_network_request(
    store: &Store, account: &Account, id: &str, request: cost_network::Request,
) -> Result<(cost_network::Preview, bool), Failure> {
    let current = store.load(id, account, ProjectAccess::Write).await?.project;
    if current.revision != request.expected_revision {
        return Err(Failure::Conflict(current.revision));
    }
    tokio::task::spawn_blocking(move || {
        let session = cost_network::stage(current, &request).map_err(Failure::Invalid)?;

        let changed = session.dirty();
        let preview = cost_network::preview(&session).map_err(Failure::Invalid)?;
        Ok((preview, changed))
    }).await.map_err(Failure::internal)?
}

async fn preview_cost_network(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let account = account.requiring(&command_privileges::resource_request(&request)).touching(command_privileges::resource_scope(&request.changes));
    let (preview, _) = stage_cost_network_request(&store, &account, &id, request).await?;
    Ok(project_response(preview))
}

async fn save_cost_network(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let PreviewCommit { request, preview_sha256 }: PreviewCommit<cost_network::Request> =
        sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let account = account.requiring(&command_privileges::resource_request(&request)).touching(command_privileges::resource_scope(&request.changes));
    let (preview, changed) = stage_cost_network_request(&store, &account, &id, request).await?;
    check_preview(&preview_sha256, &preview.preview_sha256)?;
    let project = preview.project;
    let saved = store.save_checked(&id, &account, project.revision, project.state, changed).await?;
    Ok(project_response(saved))
}

async fn stage_resource_network_request(
    store: &Store, account: &Account, id: &str, request: resource_network::Request,
) -> Result<(resource_network::Preview, bool, Account), Failure> {
    let current = store.load(id, account, ProjectAccess::Write).await?.project;
    if current.revision != request.expected_revision {
        return Err(Failure::Conflict(current.revision));
    }
    let (preview, changed, resources) = tokio::task::spawn_blocking(move || {
        let before = request.changes.iter().any(|c| matches!(c, resource_network::Change::AssignedActivityProgress { .. }))
.then(|| current.state.document.clone());
        let session = resource_network::stage(current, &request).map_err(Failure::Invalid)?;

        let changed = session.dirty();
        let preview = resource_network::preview(&session).map_err(Failure::Invalid)?;
        let resources = before.map(|before| command_privileges::activity_network_result(&before, session.document()).1).unwrap_or_default();
        Ok::<_, Failure>((preview, changed, resources))
    }).await.map_err(Failure::internal)??;
    let has_resource_changes = !resources.is_empty();
    let account = account.touching(resources);
    if has_resource_changes {
        let checked = store.load(id, &account, ProjectAccess::Write).await?.project;
        if checked.revision != preview.project.revision { return Err(Failure::Conflict(checked.revision)); }
    }
    Ok((preview, changed, account))
}

async fn preview_resource_network(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let account = account.requiring(&command_privileges::resource_request(&request)).touching(command_privileges::resource_scope(&request.changes));
    let (mut preview, _, account) = stage_resource_network_request(&store, &account, &id, request).await?;
    let followers = store.shared_followers(&account, &id, &preview.project.state).await?;
    preview.bind_followers(&followers).map_err(Failure::Invalid)?;
    Ok(project_response(preview))
}

async fn save_resource_network(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let PreviewCommit { request, preview_sha256 }: PreviewCommit<resource_network::Request> =
        sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let account = account.requiring(&command_privileges::resource_request(&request)).touching(command_privileges::resource_scope(&request.changes));
    let (mut preview, changed, account) = stage_resource_network_request(&store, &account, &id, request).await?;
    let followers = store.shared_followers(&account, &id, &preview.project.state).await?;
    preview.bind_followers(&followers).map_err(Failure::Invalid)?;
    check_preview(&preview_sha256, &preview.preview_sha256)?;
    let project = preview.project;
    let saved = store.save_shared(&account, &id, project, changed, followers).await?;
    Ok(project_response(saved))
}

async fn stage_resource_availability_request(
    store: &Store, account: &Account, id: &str, request: resource_network::Request,
) -> Result<(resource_network::Preview, bool), Failure> {
    let current = store.load(id, account, ProjectAccess::Write).await?.project;
    if current.revision != request.expected_revision {
        return Err(Failure::Conflict(current.revision));
    }
    tokio::task::spawn_blocking(move || {
        let session = resource_network::stage(current, &request).map_err(Failure::Invalid)?;

        let changed = session.dirty();
        let preview = resource_network::preview_with_availability(&session, true).map_err(Failure::Invalid)?;
        Ok((preview, changed))
    }).await.map_err(Failure::internal)?
}

async fn preview_resource_availability(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let account = account.requiring(&command_privileges::resource_request(&request)).touching(command_privileges::resource_scope(&request.changes));
    let (preview, _) = stage_resource_availability_request(&store, &account, &id, request).await?;
    Ok(project_response(preview))
}

async fn save_resource_availability(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let PreviewCommit { request, preview_sha256 }: PreviewCommit<resource_network::Request> =
        sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let account = account.requiring(&command_privileges::resource_request(&request)).touching(command_privileges::resource_scope(&request.changes));
    let (preview, changed) = stage_resource_availability_request(&store, &account, &id, request).await?;
    check_preview(&preview_sha256, &preview.preview_sha256)?;
    let project = preview.project;
    let saved = store.save_checked(&id, &account, project.revision, project.state, changed).await?;
    Ok(project_response(saved))
}

async fn stage_resource_distribution_request(
    store: &Store, account: &Account, id: &str, request: resource_network::Request,
) -> Result<(resource_network::Preview, bool), Failure> {
    let current = store.load(id, account, ProjectAccess::Write).await?.project;
    if current.revision != request.expected_revision {
        return Err(Failure::Conflict(current.revision));
    }
    tokio::task::spawn_blocking(move || {
        let session = resource_network::stage_distribution(current, &request).map_err(Failure::Invalid)?;

        let changed = session.dirty();
        let preview = resource_network::preview_distribution(&session).map_err(Failure::Invalid)?;
        Ok((preview, changed))
    }).await.map_err(Failure::internal)?
}

async fn preview_resource_distribution(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let account = account.requiring(&command_privileges::resource_request(&request)).touching(command_privileges::resource_scope(&request.changes));
    let (preview, _) = stage_resource_distribution_request(&store, &account, &id, request).await?;
    Ok(project_response(preview))
}

async fn save_resource_distribution(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let PreviewCommit { request, preview_sha256 }: PreviewCommit<resource_network::Request> =
        sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let account = account.requiring(&command_privileges::resource_request(&request)).touching(command_privileges::resource_scope(&request.changes));
    let (preview, changed) = stage_resource_distribution_request(&store, &account, &id, request).await?;
    check_preview(&preview_sha256, &preview.preview_sha256)?;
    let project = preview.project;
    let saved = store.save_checked(&id, &account, project.revision, project.state, changed).await?;
    Ok(project_response(saved))
}

/// What a staged change is for: a Preview somebody reads first, the Commit of one, or a save at once, which has no Preview and
/// so needs no fingerprint of the whole project.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Staging { Preview, Commit, Now }

async fn stage_activity_network_request(
    store: &Store, account: &Account, id: &str, request: activity_network::Request, purpose: Staging, at: Option<String>,
) -> Result<(SchedulePreview, bool, Account), Failure> {
    let current = store.load(id, account, ProjectAccess::Write).await?.project;
    if current.revision != request.expected_revision {
        if purpose == Staging::Commit && !request.schedule
            && matches!(request.changes.as_slice(), [activity_network::Change::ConvertToCompatRules])
            && request.expected_revision.checked_add(1) == Some(current.revision)
            && sam_commands::compat_conversion::is_converted(&current.state.document)
            && current.state.compat_conversion_v2.as_ref().and_then(|report| report.source_revision) == Some(request.expected_revision)
        {
            let preview_sha256 = preview_identity([(request.expected_revision, &current.state)]).map_err(Failure::Invalid)?;
            // An already-applied conversion saves nothing, so no further privilege applies.
            return Ok((SchedulePreview { project: current, preview_sha256 }, false, account.clone()));
        }
        return Err(Failure::Conflict(current.revision));
    }
    // N19: a constraint description change is recorded against the signed-in account, never a name in the request.
    let actor = sam_commands::constraint_descriptions::Actor { name: account.id.clone(), at };
    let (preview, changed, because, needs, resources) = tokio::task::spawn_blocking(move || {
        let before = current.state.document.clone();
        let session = sam_commands::constraint_descriptions::as_actor(actor, || activity_network::stage(current, &request))
.map_err(Failure::Invalid)?;
        sam_commands::require_shared_activity_documents(session.document()).map_err(Failure::Invalid)?;
        let preview_sha256 = if purpose == Staging::Now { String::new() } else { preview_identity([(session.revision(), session.state())]).map_err(Failure::Invalid)? };
        let changed = session.dirty();
        let after = session.document();
        let because = if before.activity_code_assignments != after.activity_code_assignments {
            codes::secure_reason(codes::secure_snapshot(&before), after)
        } else { None };
        let (needs, resources) = command_privileges::activity_network_result(&before, after);
        let project = ProjectRevision { revision: session.revision(), state: session.into_state() };
        Ok::<_, Failure>((SchedulePreview { project, preview_sha256 }, changed, because, needs, resources))
    }).await.map_err(Failure::internal)??;
    // A save at once checks all of this again where it saves, in the same transaction.
    let additional_checks = purpose != Staging::Now && (!needs.is_empty() || !resources.is_empty() || because.is_some());
    let account = codes::with_secure(&account.requiring(&needs).touching(resources), because);
    if additional_checks {
        let checked = store.load(id, &account, ProjectAccess::Write).await?.project;
        if checked.revision != preview.project.revision { return Err(Failure::Conflict(checked.revision)); }
    }
    Ok((preview, changed, account))
}

async fn preview_activity_network(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let request: activity_network::Request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let account = account.requiring(&command_privileges::activity_network(&request))
.touching(sam_commands::privilege_checks::touched_resources(&request.changes));
    // One copy of a large project at a time, however many people look at a change.
    let turn = store.steps.turn(&id).await;
    store.still_at(&account, &id, request.expected_revision).await?;
    let (preview, _, _) = stage_activity_network_request(&store, &account, &id, request, Staging::Preview, None).await?;
    drop(turn);
    Ok(project_response(preview))
}

/// Saves a change at once, as an app does in a live project: the same checks as Preview and Commit,
/// worked out once instead of twice. The answer is the project as saved, or as it was when there was nothing to change.
async fn save_activity_network_now(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let request: activity_network::Request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let account = account.requiring(&command_privileges::activity_network(&request))
.touching(sam_commands::privilege_checks::touched_resources(&request.changes));
    let schedule = Calculates::of(&request);
    let _turn = store.steps.turn(&id).await;
    store.still_at(&account, &id, request.expected_revision).await?;
    let done = Done::of(&store, &id, &request);
    let (staged, changed, account) = stage_activity_network_request(&store, &account, &id, request, Staging::Now, Some(done.at.clone())).await?;
    save_and_answer(&store, &id, &account, staged.project, changed, schedule, done).await
}

/// Whether a request leaves dates its own Schedule just calculated.
#[derive(Clone, Copy)]
struct Calculates { always: bool, when_automatic: bool }
impl Calculates {
    fn of(request: &activity_network::Request) -> Self {
        Self { always: request.schedule, when_automatic: request.changes.iter().any(activity_network::affects_dates) }
    }
}

/// The changes of a save, kept for the others in a live project (live_steps.rs). None where nobody else has it open.
struct Done { at: String, kept: Option<(Vec<activity_network::Change>, bool)> }
impl Done {
    fn of(store: &Store, id: &str, request: &activity_network::Request) -> Self {
        Self { at: sam_commands::constraint_descriptions::now(), kept: store.live.shared(id).then(|| (request.changes.clone(), request.schedule)) }
    }
}

/// Saves `project` and answers it as saved. The project is written out once, for the database and for the answer, away from
/// the threads that answer everybody else.
async fn save_and_answer(
    store: &Store, id: &str, account: &Account, project: ProjectRevision, changed: bool, schedule: Calculates, done: Done,
) -> Result<Response, Failure> {
    let expected = project.revision;
    // The number `save_text` gives a changed project.
    let head = format!("{{\"revision\":{},\"state\":", if changed { expected.saturating_add(1) } else { expected });
    let start = head.len();
    let (state, answer) = tokio::task::spawn_blocking(move || {
        let mut answer = head.into_bytes();
        serde_json::to_writer(&mut answer, &project.state)?;
        answer.push(b'}');
        Ok::<_, serde_json::Error>((project.state, Bytes::from(answer)))
    }).await.map_err(Failure::internal)??;
    let text = answer.slice(start..answer.len() - 1);
    let (revision, saved_at) = store.save_text(id, account, expected, &state, changed, &[], Some(&text)).await?;
    if let Some(saved_at) = saved_at {
        let calculated = schedule.always || (schedule.when_automatic && state.document.settings.automatic_scheduling);
        // Opening the project answers exactly this when it holds nothing that is checked again on opening: no leveling, no
        // dates but those calculated a moment ago, and nothing of another project.
        let others = done.kept.is_some();
        let (opens_as_saved, sum) = tokio::task::spawn_blocking(move || {
            // The next change starts from these dates.
            if calculated { sam_commands::remember_calculated(&state, &text); }
            let alone = sam_commands::lan::project_read_scope(&state).is_ok_and(|scope| scope.is_empty());
            let opens_as_saved = (calculated || state.calculation.is_none()) && state.accepted_leveling.is_none() && state.prior_options_schedule_v1.is_none() && alone;
            // Who may open a project linked with others depends on those too, so its steps are not handed out.
            (opens_as_saved, (others && alone).then(|| sam_domain::sha256(&text)))
        }).await.map_err(Failure::internal)?;
        if let (Some((changes, schedule)), Some(sum)) = (done.kept, sum) {
            let step = sam_commands::live_steps::Step { from: expected, to: revision, by: account.id.clone(), at: done.at, changes, schedule };
            store.steps.keep(&store.live, id, step, sum, saved_at);
        }
        if opens_as_saved { store.answers.saved(&store.live, id, Answer { revision, saved_at, body: answer.clone() }); }
    }
    Ok(json_response(answer))
}

async fn save_activity_network(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let PreviewCommit { request, preview_sha256 }: PreviewCommit<activity_network::Request> =
        sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let account = account.requiring(&command_privileges::activity_network(&request))
.touching(sam_commands::privilege_checks::touched_resources(&request.changes));
    let schedule = Calculates::of(&request);
    let _turn = store.steps.turn(&id).await;
    // A conversion that is asked for twice is answered from what the first one saved.
    if !matches!(request.changes.as_slice(), [activity_network::Change::ConvertToCompatRules]) { store.still_at(&account, &id, request.expected_revision).await?; }
    let done = Done::of(&store, &id, &request);
    let (preview, changed, account) = stage_activity_network_request(&store, &account, &id, request, Staging::Commit, Some(done.at.clone())).await?;
    check_preview(&preview_sha256, &preview.preview_sha256)?;
    save_and_answer(&store, &id, &account, preview.project, changed, schedule, done).await
}

pub(crate) async fn stage_calendars_request(
    store: &Store, account: &Account, id: &str, request: calendars::Request,
) -> Result<(SchedulePreview, bool), Failure> {
    let current = store.load(id, account, ProjectAccess::Write).await?.project;
    if current.revision != request.expected_revision {
        return Err(Failure::Conflict(current.revision));
    }
    let source = match request.copy_source().filter(|pin| pin.project_id != id) {
        Some(pin) => {
            let source = store.load(&pin.project_id, account, ProjectAccess::FullRead).await?.project;
            if source.revision != pin.expected_revision {
                return Err(Failure::Conflict(source.revision).for_group_member(&pin.project_id));
            }
            Some(source)
        }
        None => None,
    };
    tokio::task::spawn_blocking(move || {
        let session = calendars::stage_with_source(current, &request, source.as_ref()).map_err(Failure::Invalid)?;
        let preview_sha256 = calendars::review_identity(session.revision(), session.state(), &request).map_err(Failure::Invalid)?;
        let changed = session.dirty();
        let project = ProjectRevision { revision: session.revision(), state: session.state().clone() };
        Ok((SchedulePreview { project, preview_sha256 }, changed))
    }).await.map_err(Failure::internal)?
}

#[derive(Deserialize)]
struct CalendarUsageQuery {
    calendar_id: String,
}

#[derive(Deserialize)]
struct CompanyCalendarUsageQuery {
    namespace: String,
    calendar_id: String,
}

async fn calendar_used_by(
    State(store): State<Store>, account: Account, Path(id): Path<String>,
    Query(query): Query<CalendarUsageQuery>,
) -> Result<Response, Failure> {
    let loaded = store.load(&id, &account, ProjectAccess::FullRead).await?;
    let usage = Store::calendar_usage(&loaded, &query.calendar_id)?;
    Ok(project_response(usage))
}

async fn company_calendar_used_by(
    State(store): State<Store>, account: Account, Query(query): Query<CompanyCalendarUsageQuery>,
) -> Result<Response, Failure> {
    Ok(project_response(store.company_calendar_usage(&account, &query.namespace, &query.calendar_id).await?))
}

async fn calendar_conversion(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let request: calendars::ConversionRequest = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let current = store.load(&id, &account, ProjectAccess::FullRead).await?.project;
    if current.revision != request.expected_revision { return Err(Failure::Conflict(current.revision)); }
    Ok(project_response(calendars::convert(&current,&request).map_err(Failure::Invalid)?))
}

async fn preview_calendars(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let account = account.requiring(&command_privileges::calendar_request(&request));
    let (preview, _) = stage_calendars_request(&store, &account, &id, request).await?;
    Ok(project_response(preview))
}

async fn save_calendars(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let PreviewCommit { request, preview_sha256 }: PreviewCommit<calendars::Request> =
        sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let account = account.requiring(&command_privileges::calendar_request(&request));
    let (preview, changed) = stage_calendars_request(&store, &account, &id, request.clone()).await?;
    check_preview(&preview_sha256, &preview.preview_sha256)?;
    let project = preview.project;
    let saved = if let Some(source) = request.copy_source().filter(|pin| pin.project_id != id) {
        store.save_calendar_copy(&id, &account, project, changed, source).await?
    } else {
        store.save_checked(&id, &account, project.revision, project.state, changed).await?
    };
    Ok(project_response(saved))
}

async fn save_edit(
    State(store): State<Store>,
    account: Account,
    Path(id): Path<String>,
    body: Result<Json<PreviewCommit<EditScheduleRequest>>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(PreviewCommit { request, preview_sha256 }) =
        body.map_err(|_| Failure::Invalid("A shared schedule commit requires a preview identity. Run Schedule again using an updated client.".into()))?;
    commit_schedule(&store, &account, &id, request.into(), &preview_sha256).await
}

async fn preview_edit(
    State(store): State<Store>,
    account: Account,
    Path(id): Path<String>,
    body: Result<Json<EditScheduleRequest>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(request) = body.map_err(|error| Failure::Invalid(error.body_text()))?;
    let staged = stage_schedule(&store, &account, &id, request.into()).await?;
    Ok(project_response(staged.preview.preview_sha256))
}

async fn preview_project_schedule(
    State(store): State<Store>,
    account: Account,
    Path(id): Path<String>,
    Json(request): Json<ScheduleRequest>,
) -> Result<Response, Failure> {
    let staged = stage_schedule(&store, &account, &id, request).await?;
    Ok(project_response(staged.preview))
}

async fn save_project_schedule(
    State(store): State<Store>,
    account: Account,
    Path(id): Path<String>,
    Json(PreviewCommit { request, preview_sha256 }): Json<PreviewCommit<ScheduleRequest>>,
) -> Result<Response, Failure> {
    commit_schedule(&store, &account, &id, request, &preview_sha256).await
}

struct StagedSchedule {
    preview: SchedulePreview,
    peer_revisions: BTreeMap<String, i64>,
    /// False when the calculation left the saved project exactly as it was: no revision is saved.
    changed: bool,
}

async fn commit_schedule(
    store: &Store, account: &Account, id: &str, request: ScheduleRequest, preview_sha256: &str,
) -> Result<Response, Failure> {
    // The calculation (and a duration edit that rides on it) needs more than the route's own privilege.
    let account = &account.requiring(&command_privileges::schedule_request(&request));
    let staged = stage_schedule(store, account, id, request).await?;
    check_preview(preview_sha256, &staged.preview.preview_sha256)?;
    let project = staged.preview.project;
    let saved = store.save_schedule(id, account, project.revision, project.state, &staged.peer_revisions, staged.changed).await?;
    Ok(project_response(saved))
}

async fn stage_schedule(
    store: &Store, account: &Account, id: &str, request: ScheduleRequest,
) -> Result<StagedSchedule, Failure> {
    let expected = request.expected_revision;
    let account = &account.requiring(&command_privileges::schedule_request(&request));
    let (current, peers) = store.load_schedule(id, account, expected, request.options.as_ref()).await?;
    tokio::task::spawn_blocking(move || {
        let peer_revisions = peers.iter().map(|(id, peer)| (id.clone(), peer.revision)).collect();
        let before = serde_json::to_vec(&current.state).map_err(|error| Failure::Invalid(error.to_string()))?;
        let state = schedule_project(current, request, peers).map_err(Failure::Invalid)?;
        let changed = serde_json::to_vec(&state).map_err(|error| Failure::Invalid(error.to_string()))? != before;
        let preview_sha256 = preview_identity([(expected, &state)]).map_err(Failure::Invalid)?;
        let preview = SchedulePreview { project: ProjectRevision { revision: expected, state }, preview_sha256 };
        Ok(StagedSchedule { preview, peer_revisions, changed })
    }).await.map_err(Failure::internal)?
}

async fn save_group_schedule(
    State(store): State<Store>,
    account: Account,
    body: Result<Json<PreviewCommit<project_group::Request>>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(PreviewCommit { request, preview_sha256 }) =
        body.map_err(|_| Failure::Invalid("A shared group commit requires a preview identity. Run Schedule again using an updated client.".into()))?;
    let (staged, identity) = stage_group(&store, &account, request).await?;
    check_preview(&preview_sha256, &identity)?;
    Ok(project_response(store.save_group(&account, staged).await?))
}

async fn preview_group_schedule(
    State(store): State<Store>,
    account: Account,
    body: Result<Json<project_group::Request>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(request) = body.map_err(|error| Failure::Invalid(error.body_text()))?;
    let (_, identity) = stage_group(&store, &account, request).await?;
    Ok(project_response(identity))
}

async fn stage_group_conversion(
    store: &Store, account: &Account, request: sam_commands::compat_conversion::Request, retry: bool,
) -> Result<(sam_commands::compat_conversion::Preview, StagedGroup), Failure> {
    let members = request.ordered().map_err(Failure::Invalid)?;
    let ids: Vec<_> = members.iter().map(|member| member.id.as_str()).collect();
    let loaded = store.load_group(&ids, account, ProjectAccess::Write).await?;
    for (member, head) in members.iter().zip(&loaded) {
        if member.revision != head.project.revision
            && (!retry || member.revision.checked_add(1) != Some(head.project.revision))
        {
            return Err(Failure::Conflict(head.project.revision).for_group_member(&member.id));
        }
    }
    let heads = loaded.into_iter().map(|loaded| loaded.project).collect();
    tokio::task::spawn_blocking(move || {
        sam_commands::compat_conversion::stage_group(&request, heads, retry).map_err(Failure::Invalid)
    }).await.map_err(Failure::internal)?
}

async fn preview_group_conversion(
    State(store): State<Store>, account: Account, body: Bytes,
) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let (preview, _) = stage_group_conversion(&store, &account, request, false).await?;
    Ok(project_response(preview))
}

async fn commit_group_conversion(
    State(store): State<Store>, account: Account, body: Bytes,
) -> Result<Response, Failure> {
    let PreviewCommit { request, preview_sha256 } = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(save_conversion(&store, &account, request, &preview_sha256).await?))
}

async fn save_conversion(
    store: &Store, account: &Account, request: sam_commands::compat_conversion::Request, preview_sha256: &str,
) -> Result<Vec<project_group::SavedProject>, Failure> {
    let (preview, staged) = stage_group_conversion(store, account, request, true).await?;
    check_preview(preview_sha256, &preview.preview_sha256)?;
    store.save_group(account, staged).await
}

/// Shared options-only save (SCHEDULE-014 options persistence): the options source's settings, or the
/// defaults, reach every member in one transaction from the heads the caller saw. No schedule is
/// calculated and no result is changed; a stale head, a missing Editor grant or a refused option
/// (a converted project keeps to its admission table) publishes nothing.
async fn save_group_options(
    State(store): State<Store>,
    account: Account,
    body: Result<Json<PreviewCommit<project_group::SharedOptionsRequest>>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(PreviewCommit { request, preview_sha256 }) = body.map_err(|error| Failure::Invalid(error.body_text()))?;
    let (preview, staged) = stage_group_options(&store, &account, request).await?;
    check_preview(&preview_sha256, &preview.preview_sha256)?;
    Ok(project_response(store.save_group(&account, staged).await?))
}

async fn preview_group_options(
    State(store): State<Store>,
    account: Account,
    body: Result<Json<project_group::SharedOptionsRequest>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(request) = body.map_err(|error| Failure::Invalid(error.body_text()))?;
    let (preview, _) = stage_group_options(&store, &account, request).await?;
    Ok(project_response(preview))
}

async fn stage_group_options(
    store: &Store, account: &Account, mut request: project_group::SharedOptionsRequest,
) -> Result<(project_group::OptionsPreview, StagedGroup), Failure> {
    request.projects.sort_by(|left, right| left.id.cmp(&right.id));
    let ids = group_ids(request.projects.iter().map(|member| member.id.as_str()))?;
    let current = store.load_group(&ids, account, ProjectAccess::Write).await?;
    tokio::task::spawn_blocking(move || {
        let mut sessions = Vec::with_capacity(current.len());
        for (member, loaded) in request.projects.iter().zip(current) {
            let project = loaded.project;
            if member.revision != project.revision {
                return Err(Failure::Conflict(project.revision).for_group_member(&member.id));
            }
            sessions.push(Session::from_persisted_state(project.state, project.revision)
.map_err(|error| Failure::internal(std::io::Error::other(error)))?);
        }
        let members: Vec<_> = sessions.iter_mut().collect();
        let states = project_group::stage_options(&members, &request.options_from, request.choice)
.map_err(Failure::Invalid)?;
        let preview = project_group::review_options(&members, &request.options_from, request.choice, &states)
.map_err(Failure::Invalid)?;
        let staged = request.projects.into_iter().zip(states).map(|(member, (state, changed))| (member, state, changed)).collect();
        Ok((preview, staged))
    }).await.map_err(Failure::internal)?
}

type StagedGroup = Vec<(project_group::ExpectedProject, sam_domain::workspace::ProjectState, bool)>;

async fn save_leveling_options(
    State(store): State<Store>,
    account: Account,
    body: Result<Json<leveling_group::OptionsRequest>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(mut request) = body.map_err(|error| Failure::Invalid(error.body_text()))?;
    request.projects.sort_by(|left, right| left.id.cmp(&right.id));
    let projects = load_leveling_heads(&store, &account, &request.projects).await?;
    let (options, staged) = tokio::task::spawn_blocking(move || {
        let heads: Vec<_> = projects.iter().map(|p| (p.revision, &p.state)).collect();
        let (options, states) = leveling_group::stage_options(&request, &heads).map_err(Failure::Invalid)?;
        let staged = request.projects.into_iter().zip(states).zip(projects)
.map(|((member, state), base)| {
                let changed = state.leveling_options != base.state.leveling_options;
                (member, state, changed)
            }).collect();
        Ok::<_, Failure>((options, staged))
    }).await.map_err(Failure::internal)??;
    let saved = store.save_group(&account, staged).await?;
    Ok(project_response(leveling_group::OptionsReceipt {
        options,
        projects: saved.into_iter().map(|p| project_group::ExpectedProject { id: p.id, revision: p.revision }).collect(),
    }))
}

async fn preview_group_leveling(
    State(store): State<Store>,
    account: Account,
    body: Result<Json<GroupLevelingRequest>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(request) = body.map_err(|error| Failure::Invalid(error.body_text()))?;
    let (review, _) = stage_group_leveling(&store, &account, request, None).await?;
    Ok(project_response(review))
}

async fn accept_group_leveling(
    State(store): State<Store>,
    account: Account,
    body: Result<Json<PreviewCommit<GroupLevelingRequest>>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(PreviewCommit { request, preview_sha256 }) =
        body.map_err(|error| Failure::Invalid(error.body_text()))?;
    let (_, staged) = stage_group_leveling(&store, &account, request, Some(preview_sha256)).await?;
    Ok(project_response(store.save_group(&account, staged).await?))
}

async fn stage_group_leveling(
    store: &Store, account: &Account, mut request: GroupLevelingRequest, confirmation: Option<String>,
) -> Result<(GroupLevelingReview, StagedGroup), Failure> {
    request.projects.sort_by(|left, right| left.project_id.cmp(&right.project_id));
    let members: Vec<_> = request.projects.iter().map(|p| project_group::ExpectedProject {
        id: p.project_id.clone(), revision: p.revision,
    }).collect();
    let projects = load_leveling_heads(store, account, &members).await?;
    tokio::task::spawn_blocking(move || {
        let heads: Vec<_> = projects.iter().map(|p| (p.revision, &p.state)).collect();
        let proposal = leveling_group::prepare_from_heads(request, &heads).map_err(Failure::Invalid)?;
        let review = GroupLevelingReview::from_proposal(&proposal);
        let staged = if let Some(expected) = confirmation {
            let current = review.confirmation().map_err(Failure::Invalid)?;
            check_preview(&expected, &current.preview_sha256)?;
            let states = leveling_group::accepted_states(&proposal, &heads).map_err(Failure::Invalid)?;
            members.into_iter().zip(states).map(|(member, state)| (member, state, true)).collect()
        } else {
            Vec::new()
        };
        Ok((review, staged))
    }).await.map_err(Failure::internal)?
}

async fn load_leveling_heads(
    store: &Store, account: &Account, members: &[project_group::ExpectedProject],
) -> Result<Vec<ProjectRevision>, Failure> {
    let ids = group_ids(members.iter().map(|p| p.id.as_str()))?;
    let loaded = store.load_group(&ids, account, ProjectAccess::Write).await?;
    members.iter().zip(loaded).map(|(member, loaded)| {
        let project = loaded.project;
        if project.revision != member.revision {
            return Err(Failure::Conflict(project.revision).for_group_member(&member.id));
        }
        Ok(project)
    }).collect()
}

async fn stage_group(
    store: &Store, account: &Account, mut request: project_group::Request,
) -> Result<(StagedGroup, String), Failure> {
    // Touch project heads in a consistent order across overlapping requests.
    request.projects.sort_by(|left, right| left.id.cmp(&right.id));
    let ids = group_ids(request.projects.iter().map(|member| member.id.as_str()))?;
    let current = store.load_group(&ids, account, ProjectAccess::Write).await?;
    tokio::task::spawn_blocking(move || {
        let mut sessions = Vec::with_capacity(current.len());
        for (member, loaded) in request.projects.iter().zip(current) {
            let project = loaded.project;
            if member.revision != project.revision {
                return Err(Failure::Conflict(project.revision).for_group_member(&member.id));
            }
            sessions.push(Session::from_persisted_state(project.state, project.revision)
.map_err(|error| Failure::internal(std::io::Error::other(error)))?);
        }
        let mut members: Vec<_> = sessions.iter_mut().collect();
        // Reviewed route (LEV-3A-2): the preview identity binds the commit to this exact result, so a
        // group with leveling during Schedule selected may hold resource hours.
        project_group::schedule_reviewed(&mut members, &request.options_from, request.data_date.as_deref())
.map_err(Failure::Invalid)?;
        let identity = preview_identity(sessions.iter().map(|session| (session.revision(), session.state())))
.map_err(Failure::Invalid)?;
        let staged = request.projects.into_iter().zip(sessions.iter())
.map(|(member, session)| (member, session.state().clone(), session.dirty()))
.collect();
        Ok((staged, identity))
    }).await.map_err(Failure::internal)?
}

async fn list_layouts(State(store): State<Store>, account: Account, Path(id): Path<String>) -> Result<Response, Failure> {
    let listing = store.layouts_list(&id, &account).await?;
    let details: Vec<_> = listing.records.iter().map(sam_commands::baseline_fields::shared_view_row).collect();
    let mut response = serde_json::to_value(listing)?;
    response["detail_fields"] = serde_json::to_value(details)?;
    Ok(project_response(response))
}

async fn preview_layouts(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.layouts_preview(&id, &account, request).await?))
}

async fn commit_layouts(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let PreviewCommit { request, preview_sha256 }: PreviewCommit<sam_commands::shared_layouts::Request> =
        sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.layouts_commit(&id, &account, request, &preview_sha256).await?))
}

async fn save_own_layout(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.layouts_save_own(&id, &account, request).await?))
}

#[derive(Deserialize)]
struct SharedRecordQuery {
    kind: Option<String>,
    name: Option<String>,
}

fn record_kind(text: Option<&str>) -> Result<Option<sam_commands::shared_records::Kind>, Failure> {
    match text {
        None => Ok(None),
        Some(text) => sam_commands::shared_records::Kind::parse(text).map(Some).ok_or_else(|| Failure::Invalid(format!(
            "\"{text}\" is not a kind of record. The kinds are health-marks, time-impact, submission and pack-settings."
))),
    }
}

/// The records of a project (optionally one kind), without their attached files.
async fn list_shared_records(
    State(store): State<Store>, account: Account, Path(id): Path<String>, Query(query): Query<SharedRecordQuery>,
) -> Result<Response, Failure> {
    let kind = record_kind(query.kind.as_deref())?;
    Ok(project_response(store.shared_records_list(&id, &account, kind).await?))
}

/// One record with its attached file (`record` is null when there is not one).
async fn read_shared_record(
    State(store): State<Store>, account: Account, Path(id): Path<String>, Query(query): Query<SharedRecordQuery>,
) -> Result<Response, Failure> {
    let kind = record_kind(query.kind.as_deref())?.ok_or_else(|| Failure::Invalid("Name the kind of record to read.".into()))?;
    let name = query.name.ok_or_else(|| Failure::Invalid("Name the record to read.".into()))?;
    let record = store.shared_records_read(&id, &account, kind, &name).await?;
    Ok(project_response(sam_commands::shared_records::Read { record }))
}

async fn write_shared_record(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let request: sam_commands::shared_records::WriteRequest = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.shared_records_write(&id, &account, request).await?))
}

async fn delete_shared_record(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let request: sam_commands::shared_records::DeleteRequest = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.shared_records_delete(&id, &account, request).await?))
}

async fn list_reports(State(store): State<Store>, account: Account, Path(id): Path<String>) -> Result<Response, Failure> {
    Ok(project_response(store.reports_list(&id, &account).await?))
}

async fn commit_report(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let request: sam_commands::shared_reports::Request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.reports_commit(&id, &account, request).await?))
}

async fn preview_report(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.reports_preview(&id, &account, request).await?))
}

async fn commit_reviewed_report(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let approval: PreviewCommit<sam_commands::shared_reports::Request> =
        sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.save_report_review(&id, &account, approval.request, Some(&approval.preview_sha256)).await?))
}

async fn run_report(
    State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes,
) -> Result<Response, Failure> {
    let request: sam_commands::shared_reports::RunRequest = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.reports_run(&id, &account, &request.name).await?))
}

fn check_preview(expected: &str, calculated: &str) -> Result<(), Failure> {
    if expected != calculated {
        return Err(Failure::PreviewMismatch);
    }
    Ok(())
}

async fn open_group(
    State(store): State<Store>,
    account: Account,
    body: Result<Json<OpenGroupRequest>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(request) = body.map_err(|error| Failure::Invalid(error.body_text()))?;
    let ids = group_ids(request.projects.iter().map(String::as_str))?;
    let current = store.load_group(&ids, &account, ProjectAccess::FullRead).await?;
    let baseline_match = store.baseline_match_mode(&account).await?;
    let projects = tokio::task::spawn_blocking(move || {
        current.into_iter().map(|loaded| {
            let ProjectRevision { revision, state } = loaded.project;
            let session = Session::from_persisted_state(state, revision)
.map_err(|error| Failure::internal(std::io::Error::other(error)))?;
            Ok(GroupProject {
                project: ProjectRevision { revision, state: session.state().clone() },
                editable: loaded.held.can_change_anything(),
                baseline_match,
            })
        }).collect::<Result<Vec<_>, Failure>>()
    }).await.map_err(Failure::internal)??;
    Ok(project_response(projects))
}

fn group_ids<'a>(ids: impl Iterator<Item = &'a str>) -> Result<Vec<&'a str>, Failure> {
    let ids: Vec<_> = ids.collect();
    if ids.len() < 2 {
        return Err(Failure::Invalid("Open at least two projects to work with a group.".into()));
    }
    let unique: std::collections::BTreeSet<_> = ids.iter().collect();
    if unique.len() != ids.len() || ids.contains(&"") {
        return Err(Failure::Invalid("Supply a distinct project ID for every member.".into()));
    }
    Ok(ids)
}

async fn admin_jobs(State(store): State<Store>, account: Account) -> Result<Response, Failure> {
    Ok(project_response(store.list_jobs(&account).await?))
}
async fn admin_job_preview(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.preview_job(&account, &request).await?))
}
async fn admin_job_commit(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let commit = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.commit_job(&account, &commit).await?))
}
async fn admin_job_run(State(store): State<Store>, account: Account, Path(id): Path<String>) -> Result<Response, Failure> {
    Ok(project_response(store.run_job_now(&account, &id).await?))
}
#[derive(Deserialize)]
struct RunFilter {
    job: Option<String>,
    limit: Option<i64>,
}
async fn admin_job_runs(State(store): State<Store>, account: Account, Query(filter): Query<RunFilter>) -> Result<Response, Failure> {
    Ok(project_response(store.list_runs(&account, filter.job.as_deref(), filter.limit.unwrap_or(50)).await?))
}
async fn admin_job_run_inspect(State(store): State<Store>, account: Account, Path(run): Path<i64>) -> Result<Response, Failure> {
    Ok(project_response(store.inspect_run(&account, run).await?))
}
async fn admin_job_run_cancel(State(store): State<Store>, account: Account, Path(run): Path<i64>) -> Result<Response, Failure> {
    Ok(project_response(store.cancel_run(&account, run).await?))
}
async fn admin_job_run_retry(State(store): State<Store>, account: Account, Path(run): Path<i64>) -> Result<Response, Failure> {
    Ok(project_response(store.retry_run(&account, run).await?))
}

async fn admin_accounts(State(store): State<Store>, account: Account) -> Result<Response, Failure> {
    Ok(project_response(store.list_accounts(&account).await?))
}
async fn admin_account_preview(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let request = password_body(&body)?;
    Ok(project_response(store.preview_account(&account, &request).await?))
}
/// The editor count against SAM_MAX_EDITORS (an administrator).
async fn admin_seats(State(store): State<Store>, account: Account) -> Result<Response, Failure> {
    Ok(project_response(store.seat_summary(&account).await?))
}

async fn admin_account_commit(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let commit = password_body(&body)?;
    Ok(project_response(store.commit_account(&account, &commit).await?))
}

fn password_body<T: serde::de::DeserializeOwned>(body: &Bytes) -> Result<T, Failure> {
    sam_domain::strict_json::parse(body).map_err(|_| Failure::Invalid("The password request has an invalid format.".into()))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PasswordLogin {
    username: String,
    password: String,
}

async fn password_login(State(store): State<Store>, crate::client_address::ClientAddress(address): crate::client_address::ClientAddress, body: Bytes) -> Result<Response, Failure> {
    let PasswordLogin { username, password } = password_body(&body)?;
    Ok(project_response(store.limited_by_address(address, store.password_login(&username, password)).await?))
}

/// LDAP sign-in: the same body as a SAM password sign-in; refused while LDAP is off.
async fn ldap_login(State(store): State<Store>, crate::client_address::ClientAddress(address): crate::client_address::ClientAddress, body: Bytes) -> Result<Response, Failure> {
    let PasswordLogin { username, password } = password_body(&body)?;
    Ok(project_response(store.limited_by_address(address, store.ldap_login(&username, password)).await?))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CloudLogin {
    pass: String,
    /// The secret of the project link the person came with, if any (sharing.rs).
    #[serde(default)]
    link: Option<String>,
}

/// Sign-in with a pass from Sam&Sain Cloud (cloud_sign_in.rs); refused while SAM_CLOUD_SIGNIN_KEYS is not set.
async fn cloud_login(State(store): State<Store>, body: Bytes) -> Result<Response, Failure> {
    let CloudLogin { pass, link } = sam_domain::strict_json::parse(&body).map_err(|_| Failure::Invalid("The sign-in request has an invalid format.".into()))?;
    Ok(project_response(store.cloud_login(&pass, link.as_deref()).await?))
}

/// A project's link (sharing.rs).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectLink {
    token: String,
}

fn link_body(body: &Bytes) -> Result<String, Failure> {
    Ok(sam_domain::strict_json::parse::<ProjectLink>(body).map_err(|_| Failure::Invalid("The link request has an invalid format.".into()))?.token)
}

async fn link_login(State(store): State<Store>, body: Bytes) -> Result<Response, Failure> {
    Ok(project_response(store.link_login(&link_body(&body)?).await?))
}

async fn link_open(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    Ok(project_response(store.open_link(&account, &link_body(&body)?).await?))
}

async fn sharing_read(State(store): State<Store>, account: Account, Path(id): Path<String>) -> Result<Response, Failure> {
    Ok(project_response(store.read_sharing(&account, &id).await?))
}

async fn sharing_change(State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes) -> Result<Response, Failure> {
    let change: sam_domain::sharing::Change = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.change_sharing(&account, &id, &change).await?))
}

async fn progress_links_read(State(store): State<Store>, account: Account, Path(id): Path<String>) -> Result<Response, Failure> {
    Ok(project_response(store.progress_links(&account, &id).await?))
}

async fn progress_links_change(State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes) -> Result<Response, Failure> {
    let change: sam_commands::lan::ProgressLinkChange = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.change_progress_links(&account, &id, change).await?))
}

async fn progress_link_answers(State(store): State<Store>, account: Account, Path((id, link)): Path<(String, i64)>) -> Result<Response, Failure> {
    Ok(project_response(store.progress_link_answers(&account, &id, link).await?))
}

/// The day the week ends at, and the company's time zone.
#[derive(serde::Deserialize)]
struct WeekQuery { today: chrono::NaiveDate, zone: String }

async fn admin_week(State(store): State<Store>, account: Account, Query(query): Query<WeekQuery>) -> Result<Response, Failure> {
    Ok(project_response(store.week(&account, query.today, &query.zone).await?))
}

#[derive(serde::Deserialize)]
struct NightQuery { today: chrono::NaiveDate, zone: String, days: Option<i32> }

async fn admin_night(State(store): State<Store>, account: Account, Query(query): Query<NightQuery>) -> Result<Response, Failure> {
    Ok(project_response(store.night(&account, query.today, &query.zone, query.days.unwrap_or(1)).await?))
}

async fn company_home(State(store): State<Store>, account: Account) -> Result<Response, Failure> {
    Ok(project_response(store.company_home(&account).await?))
}

#[derive(serde::Deserialize)]
struct Zone { zone: String }

async fn right_now(State(store): State<Store>, account: Account, Query(Zone { zone }): Query<Zone>) -> Result<Response, Failure> {
    Ok(project_response(store.right_now(&account, &zone).await?))
}

#[derive(serde::Deserialize)]
struct PoolQuery { today: chrono::NaiveDate }

async fn pool_of_everything(State(store): State<Store>, account: Account, Query(PoolQuery { today }): Query<PoolQuery>) -> Result<Response, Failure> {
    Ok(project_response(store.pool_of_everything(&account, today).await?))
}

async fn standards_read(State(store): State<Store>, account: Account) -> Result<Response, Failure> {
    Ok(project_response(store.standards(&account).await?))
}

async fn calendar_from(State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes) -> Result<Response, Failure> {
    let wanted: crate::standards::Use = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.use_calendar(&account, &id, wanted).await?))
}

async fn owner_link_read(State(store): State<Store>, account: Account, Path(id): Path<String>) -> Result<Response, Failure> {
    Ok(project_response(store.owner_link(&account, &id).await?))
}

async fn owner_link_change(State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes) -> Result<Response, Failure> {
    let change: crate::outside::OwnerChange = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.change_owner_link(&account, &id, &change).await?))
}

async fn table_link_read(State(store): State<Store>, account: Account) -> Result<Response, Failure> {
    Ok(project_response(store.table_link(&account, None).await?))
}

async fn table_link_change(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let change: crate::outside::TableChange = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.table_link(&account, Some(&change)).await?))
}

async fn updates_read(State(store): State<Store>, account: Account) -> Result<Response, Failure> {
    Ok(project_response(store.updates(&account).await?))
}

async fn updates_change(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let change: crate::updates::Change = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.change_updates(&account, &change).await?))
}

async fn admin_update_news(State(store): State<Store>, account: Account) -> Result<Response, Failure> {
    Ok(project_response(store.update_news(&account).await?))
}

async fn organization_read(State(store): State<Store>, account: Account) -> Result<Response, Failure> {
    Ok(project_response(store.organization(&account).await?))
}

async fn organization_change(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let change: crate::organization::Change = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.change_organization(&account, &change).await?))
}

async fn project_trend(State(store): State<Store>, account: Account, Path(id): Path<String>) -> Result<Response, Failure> {
    Ok(project_response(store.project_trend(&account, &id).await?))
}

async fn exercises_read(State(store): State<Store>, account: Account) -> Result<Response, Failure> {
    Ok(project_response(store.read_exercises(&account).await?))
}

async fn exercises_change(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let change: sam_commands::exercises::Change = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.change_exercises(&account, &change).await?))
}

async fn exercise_results(State(store): State<Store>, account: Account, Path(id): Path<i64>) -> Result<Response, Failure> {
    Ok(project_response(store.exercise_results(&account, id).await?))
}

async fn exercise_groups(State(store): State<Store>, account: Account, Path(id): Path<i64>) -> Result<Response, Failure> {
    Ok(project_response(store.exercise_groups(&account, id).await?))
}

async fn exercise_work(State(store): State<Store>, account: Account, Path((id, project)): Path<(i64, String)>) -> Result<Response, Failure> {
    Ok(project_response(store.exercise_work(&account, id, &project).await?))
}

async fn admin_shares(State(store): State<Store>, account: Account) -> Result<Response, Failure> {
    Ok(project_response(store.shares_with_guests(&account).await?))
}

async fn sign_in_methods() -> Result<Response, Failure> {
    Ok(project_response(crate::cloud_sign_in::methods()?))
}

async fn ldap_read(State(store): State<Store>, account: Account) -> Result<Response, Failure> {
    Ok(project_response(store.read_ldap(&account).await?))
}

async fn ldap_preview(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let request: crate::ldap::Request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.preview_ldap(&account, &request).await?))
}

async fn ldap_commit(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let commit: crate::ldap::Commit = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.commit_ldap(&account, &commit).await?))
}

async fn password_logout(State(store): State<Store>, account: Account) -> Result<Response, Failure> {
    store.password_logout(&account).await?;
    Ok(project_response(serde_json::json!({"signed_out": true})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AdminPasswordPreview {
    request: crate::accounts::AccountRequest,
    password: String,
}

async fn admin_password_preview(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let AdminPasswordPreview { request, password } = password_body(&body)?;
    Ok(project_response(store.preview_password(&account, request, password, crate::accounts::AccountScope::Administration).await?))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OwnPasswordPreview {
    current_password: String,
    password: String,
}

async fn own_password_preview(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let OwnPasswordPreview { current_password, password } = password_body(&body)?;
    Ok(project_response(store.preview_own_password(&account, current_password, password).await?))
}

async fn own_password_commit(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let commit = password_body(&body)?;
    Ok(project_response(store.commit_account_in(&account, &commit, crate::accounts::AccountScope::OwnPassword).await?))
}

async fn admin_profiles(State(store): State<Store>, account: Account) -> Result<Response, Failure> {
    Ok(project_response(store.list_profiles(&account).await?))
}
async fn admin_profile_preview(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.preview_profile(&account, &request).await?))
}
async fn admin_profile_commit(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let commit = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.commit_profile(&account, &commit).await?))
}
async fn currencies_read(State(store): State<Store>, account: Account) -> Result<Response, Failure> {
    Ok(project_response(store.read_currencies(&account).await?))
}
async fn admin_currencies_preview(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.preview_currencies(&account, &request).await?))
}
async fn admin_currencies_commit(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let commit = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.commit_currencies(&account, &commit).await?))
}
async fn timesheet_approvals_read(State(store): State<Store>, account: Account) -> Result<Response, Failure> {
    Ok(project_response(store.read_timesheet_approvals(&account).await?))
}

async fn timesheet_approval_preview(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.preview_timesheet_approval(&account, &request).await?))
}

async fn timesheet_approval_commit(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let approval = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.commit_timesheet_approval(&account, &approval).await?))
}

async fn exchange_templates_read(State(store): State<Store>, account: Account) -> Result<Response, Failure> {
    Ok(project_response(store.read_exchange_templates(&account).await?))
}

async fn exchange_template_preview(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.preview_exchange_template(&account, &request).await?))
}

async fn exchange_template_commit(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let approval = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.commit_exchange_template(&account, &approval).await?))
}

async fn global_security_read(State(store): State<Store>, account: Account) -> Result<Response, Failure> {
    Ok(project_response(store.read_global_security(&account).await?))
}
async fn global_security_preview(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let change = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.preview_global_security(&account, &change).await?))
}
async fn global_security_commit(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let change = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.commit_global_security(&account, &change).await?))
}
async fn obs_read(State(store): State<Store>, account: Account) -> Result<Response, Failure> {
    Ok(project_response(store.read_obs(&account).await?))
}
async fn obs_import_preview(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.preview_obs_import(&account, &request).await?))
}
async fn obs_import_commit(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.commit_obs_import(&account, &request).await?))
}
async fn project_import_preview(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    file_import_preview(store, account, body, false).await
}
async fn project_import_commit(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    file_import_commit(store, account, body, false).await
}
async fn xlsx_import_preview(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    file_import_preview(store, account, body, true).await
}
async fn xlsx_import_commit(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    file_import_commit(store, account, body, true).await
}
async fn file_import_preview(store: Store, account: Account, body: Bytes, xlsx: bool) -> Result<Response, Failure> {
    let request: sam_commands::obs_import::FileRequest = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    if request.is_xlsx() != xlsx {
        return Err(Failure::Invalid("Use the import route for the workbook or project file format.".into()));
    }
    Ok(project_response(store.preview_project_import(&account, &request).await?))
}
async fn file_import_commit(store: Store, account: Account, body: Bytes, xlsx: bool) -> Result<Response, Failure> {
    let request: PreviewCommit<sam_commands::obs_import::FileRequest> = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    if request.request.is_xlsx() != xlsx {
        return Err(Failure::Invalid("Use the import route for the workbook or project file format.".into()));
    }
    Ok(project_response(store.commit_project_import(&account, &request).await?))
}
async fn obs_commit(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let change = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.commit_obs(&account, &change).await?))
}
async fn portfolios_read(State(store): State<Store>, account: Account) -> Result<Response, Failure> {
    Ok(project_response(store.read_portfolios(&account).await?))
}
async fn portfolios_commit(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let change = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.commit_portfolios(&account, &change).await?))
}
async fn admin_categories_read(State(store): State<Store>, account: Account) -> Result<Response, Failure> {
    Ok(project_response(store.read_admin_categories(&account).await?))
}
async fn admin_categories_preview(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.preview_admin_categories(&account, &request).await?))
}
async fn admin_categories_commit(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let commit = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.commit_admin_categories(&account, &commit).await?))
}
async fn funding_dictionary_read(State(store): State<Store>, account: Account) -> Result<Response, Failure> {
    Ok(project_response(store.read_finance_dictionary(&account).await?))
}
async fn admin_funding_dictionary_preview(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.preview_finance_dictionary(&account, &request).await?))
}
async fn admin_funding_dictionary_commit(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let commit = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.commit_finance_dictionary(&account, &commit).await?))
}
/// The stored XER export of the project's current head, for a reader of the whole project; 204 when there is none.
async fn export_base(State(store): State<Store>, account: Account, Path(id): Path<String>) -> Result<Response, Failure> {
    let Some(base) = store.load_export_base(&id, &account).await? else {
        let mut response = StatusCode::NO_CONTENT.into_response();
        no_store(response.headers_mut());
        return Ok(response);
    };
    let body = sam_commands::xer_export::encode_base_wire(&base).map_err(Failure::Invalid)?;
    let mut response = body.into_response();
    response.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("application/vnd.sam.export-base"));
    no_store(response.headers_mut());
    Ok(response)
}
async fn lock_status(State(store): State<Store>, account: Account, Path(id): Path<String>) -> Result<Response, Failure> {
    Ok(project_response(store.lock_status(&account, &id).await?))
}
async fn revision_history(State(store): State<Store>, account: Account, Path(id): Path<String>) -> Result<Response, Failure> {
    Ok(project_response(store.revision_history(&account, &id).await?))
}
/// What a version changed since the one before it, or since `since`, for versions that follow each other.
#[derive(serde::Deserialize)]
struct Since { since: Option<i64> }
/// What was done since a version: the steps, or `null` when the project has to be read whole.
async fn project_steps(State(store): State<Store>, account: Account, Path(id): Path<String>, Query(Since { since }): Query<Since>) -> Result<Response, Failure> {
    Ok(project_response(store.steps_since(&account, &id, since.unwrap_or(0)).await?))
}
async fn revision_changes(State(store): State<Store>, account: Account, Path((id, revision)): Path<(String, i64)>, Query(Since { since }): Query<Since>) -> Result<Response, Failure> {
    Ok(project_response(store.revision_changes(&account, &id, revision, since).await?))
}
async fn revision_state(State(store): State<Store>, account: Account, Path((id, revision)): Path<(String, i64)>) -> Result<Response, Failure> {
    Ok(project_response(store.revision_state(&account, &id, revision).await?))
}

async fn revision_restore_preview(State(store): State<Store>, account: Account, Path((id, revision)): Path<(String, i64)>, body: Bytes) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.preview_restore(&account, &id, revision, request).await?))
}
async fn revision_restore(State(store): State<Store>, account: Account, Path((id, revision)): Path<(String, i64)>, body: Bytes) -> Result<Response, Failure> {
    let approval = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.commit_restore(&account, &id, revision, approval).await?))
}
async fn lock_exclusive(State(store): State<Store>, account: Account, Path(id): Path<String>) -> Result<Response, Failure> {
    Ok(project_response(store.take_exclusive(&account, &id).await?))
}
async fn lock_check_out_preview(State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.preview_checkout(&account, &id, request).await?))
}
async fn lock_check_out(State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes) -> Result<Response, Failure> {
    let approval = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.commit_checkout(&account, &id, approval).await?))
}
async fn lock_release(State(store): State<Store>, account: Account, Path(id): Path<String>) -> Result<Response, Failure> {
    Ok(project_response(store.release_lock(&account, &id, false).await?))
}
async fn lock_break(State(store): State<Store>, account: Account, Path(id): Path<String>) -> Result<Response, Failure> {
    Ok(project_response(store.release_lock(&account, &id, true).await?))
}
async fn offline_status(State(store): State<Store>, account: Account, Path(id): Path<String>) -> Result<Response, Failure> {
    Ok(project_response(store.offline_status(&account, &id).await?))
}
async fn offline_start(State(store): State<Store>, account: Account, Path(id): Path<String>) -> Result<Response, Failure> {
    Ok(project_response(store.offline_start(&account, &id).await?))
}
async fn offline_cancel(State(store): State<Store>, account: Account, Path(id): Path<String>) -> Result<Response, Failure> {
    Ok(project_response(store.offline_cancel(&account, &id).await?))
}
async fn offline_reconnect(State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.offline_reconnect(&account, &id, request).await?))
}
/// Record merge Preview: the user's edit merged onto the project now; writes nothing.
async fn record_merge_preview(State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.record_merge_preview(&account, &id, request).await?))
}
/// Record merge Commit: the reviewed merge saved as the next revision, or nothing.
async fn record_merge_commit(State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes) -> Result<Response, Failure> {
    let commit = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.record_merge_commit(&account, &id, commit).await?))
}
async fn undo_own_change(State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.undo_own_change(&account, &id, request).await?))
}
async fn admin_offline(State(store): State<Store>, account: Account) -> Result<Response, Failure> {
    Ok(project_response(store.admin_offline_list(&account).await?))
}
async fn admin_offline_set(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.admin_offline_set(&account, request).await?))
}
/// The route's project must be the one the body names, so the privilege check at the door covers the project acted on.
fn same_project(path: &str, body: &str) -> Result<(), Failure> {
    if path != body {
        return Err(Failure::Invalid("The request names a different project than the address.".into()));
    }
    Ok(())
}
async fn project_copy_preview(State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes) -> Result<Response, Failure> {
    let request: sam_commands::project_copy::CopyRequest = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    same_project(&id, &request.source)?;
    Ok(project_response(store.preview_project_copy(&account, &request).await?))
}
async fn project_copy_commit(State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes) -> Result<Response, Failure> {
    let commit: PreviewCommit<sam_commands::project_copy::CopyRequest> = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    same_project(&id, &commit.request.source)?;
    Ok(project_response(store.commit_project_copy(&account, commit).await?))
}
async fn reflection_project_preview(State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes) -> Result<Response, Failure> {
    let request: sam_commands::reflection_project::Request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    same_project(&id, &request.source)?;
    Ok(project_response(store.preview_reflection_project(&account, &request).await?))
}
async fn reflection_project_commit(State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes) -> Result<Response, Failure> {
    let commit: PreviewCommit<sam_commands::reflection_project::Request> = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    same_project(&id, &commit.request.source)?;
    Ok(project_response(store.commit_reflection_project(&account, commit).await?))
}
/// Project Details > General: a new Project ID. The Preview lists every project that follows; the Commit
/// recomputes it and re-keys the project in one transaction.
async fn project_rename_preview(State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes) -> Result<Response, Failure> {
    let request: sam_commands::project_rename::Request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.preview_project_rename(&account, &id, &request).await?))
}
async fn project_rename_commit(State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes) -> Result<Response, Failure> {
    let commit: PreviewCommit<sam_commands::project_rename::Request> = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.commit_project_rename(&account, &id, commit).await?))
}
async fn project_delete_preview(State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes) -> Result<Response, Failure> {
    let request: sam_commands::project_copy::DeleteRequest = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    same_project(&id, &request.project)?;
    Ok(project_response(store.preview_project_delete(&account, &request).await?))
}
async fn project_delete_commit(State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes) -> Result<Response, Failure> {
    let commit: PreviewCommit<sam_commands::project_copy::DeleteRequest> = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    same_project(&id, &commit.request.project)?;
    Ok(project_response(store.commit_project_delete(&account, commit).await?))
}
async fn lock_check_in_preview(State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.preview_checkin(&account, &id, request).await?))
}
async fn lock_check_in(State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.commit_checkin(&account, &id, request).await?))
}

async fn layout_scopes_read(State(store): State<Store>, account: Account) -> Result<Response, Failure> {
    Ok(project_response(store.layout_scopes_read(&account).await?))
}
/// The layouts the account sees (all users' and its own) as a SAM PLF file.
async fn layout_scopes_plf(State(store): State<Store>, account: Account) -> Result<Response, Failure> {
    let bytes = store.layout_scopes_plf(&account).await?;
    let mut response = Response::new(Body::from(bytes));
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json"));
    headers.insert(header::CONTENT_DISPOSITION, HeaderValue::from_static("attachment; filename=\"layouts.plf\""));
    no_store(headers);
    Ok(response)
}
async fn admin_layout_scopes_preview(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.layout_scopes_preview(&account, &request).await?))
}
async fn admin_layout_scopes_commit(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let commit = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.layout_scopes_commit(&account, &commit).await?))
}
#[derive(Deserialize)]
struct DiscussionQuery {
    activity: String,
    filter: Option<String>,
    sort: Option<String>,
}
async fn discussion_read(State(store): State<Store>, account: Account, Path(id): Path<String>, Query(q): Query<DiscussionQuery>) -> Result<Response, Failure> {
    Ok(project_response(store.read_discussion(&account, &id, &q.activity, q.filter.as_deref().unwrap_or("all"), q.sort.as_deref().unwrap_or("newest")).await?))
}
async fn discussion_post(State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.post_comment(&account, &id, &request).await?))
}
async fn discussion_mark_read(State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.mark_discussion_read(&account, &id, &request).await?))
}
async fn discussion_summary(State(store): State<Store>, account: Account, Path(id): Path<String>) -> Result<Response, Failure> {
    Ok(project_response(store.discussion_summary(&account, &id).await?))
}
async fn activity_owner_set(State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.set_activity_owner(&account, &id, &request).await?))
}

async fn preferences_read(State(store): State<Store>, account: Account) -> Result<Response, Failure> {
    Ok(project_response(store.read_admin_preferences(&account).await?))
}
async fn new_project_preview(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.preview_new_project(&account, &request).await?))
}

async fn new_project_commit(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let approval = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.commit_new_project(&account, &approval).await?))
}

async fn planner_profiles_read(State(store): State<Store>, account: Account) -> Result<Response, Failure> {
    Ok(project_response(store.read_planner_profiles(&account).await?))
}

async fn planner_profiles_preview(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.preview_planner_profiles(&account, &request).await?))
}

async fn planner_profiles_commit(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let approval = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.commit_planner_profiles(&account, &approval).await?))
}
async fn admin_preferences_read(State(store): State<Store>, account: Account) -> Result<Response, Failure> {
    Ok(project_response(store.read_admin_preferences(&account).await?))
}
async fn admin_preferences_preview(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.preview_admin_preferences(&account, &request).await?))
}
async fn admin_preferences_commit(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let commit = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.commit_admin_preferences(&account, &commit).await?))
}
async fn enterprise_codes_read(State(store): State<Store>, account: Account) -> Result<Response, Failure> {
    Ok(project_response(store.read_enterprise_codes(&account).await?))
}

async fn cpp_templates_read(State(store): State<Store>, account: Account) -> Result<Response, Failure> {
    Ok(Json(store.cpp_templates(&account).await?).into_response())
}

async fn cpp_templates_preview(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(Json(store.preview_cpp_templates(&account, &request).await?).into_response())
}

async fn cpp_templates_commit(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(Json(store.commit_cpp_templates(&account, &request).await?).into_response())
}

async fn cpp_export_plan(
    store: &Store, id: &str, account: &Account, request: &sam_commands::cpp_export::Request,
) -> Result<sam_commands::cpp_export::Planned, Failure> {
    let loaded = store.load(id, account, ProjectAccess::FullRead).await?;
    if !loaded.held.visibility().is_full() {
        return Err(Failure::Forbidden);
    }
    if loaded.project.revision != request.expected_revision {
        return Err(Failure::Conflict(loaded.project.revision));
    }
    let request = request.clone();
    tokio::task::spawn_blocking(move || {
        let session = Session::from_persisted_state(loaded.project.state, loaded.project.revision).map_err(Failure::Invalid)?;
        session.plan_cpp(&request).map_err(Failure::Invalid)
    }).await.map_err(Failure::internal)?
}

async fn cpp_export_preview(
    State(store): State<Store>, Path(id): Path<String>, account: Account, body: Bytes,
) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(Json(cpp_export_plan(&store, &id, &account, &request).await?.preview).into_response())
}

async fn cpp_export_read(
    State(store): State<Store>, Path(id): Path<String>, account: Account, body: Bytes,
) -> Result<Response, Failure> {
    let approval: PreviewCommit<sam_commands::cpp_export::Request> =
        sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let planned = cpp_export_plan(&store, &id, &account, &approval.request).await?;
    let bytes = planned.approved_bytes(&approval.preview_sha256).map_err(|_| Failure::PreviewMismatch)?;
    Ok(([(header::CONTENT_TYPE, "application/zip")], bytes.to_vec()).into_response())
}
async fn admin_enterprise_codes_preview(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.preview_enterprise_codes(&account, &request).await?))
}
async fn admin_enterprise_codes_commit(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let commit = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.commit_enterprise_codes(&account, &commit).await?))
}
#[derive(Deserialize)]
struct CompanyCodesNamespace {
    namespace: String,
}
async fn admin_company_activity_codes_read(
    State(store): State<Store>, account: Account, Query(CompanyCodesNamespace { namespace }): Query<CompanyCodesNamespace>,
) -> Result<Response, Failure> {
    Ok(project_response(store.read_company_activity_codes(&account, &namespace).await?))
}
async fn admin_company_activity_codes_preview(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.preview_company_activity_codes(&account, &request).await?))
}
async fn admin_company_activity_codes_commit(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let commit = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.commit_company_activity_codes(&account, &commit).await?))
}
async fn admin_company_calendars_read(
    State(store): State<Store>, account: Account, Query(CompanyCodesNamespace { namespace }): Query<CompanyCodesNamespace>,
) -> Result<Response, Failure> {
    Ok(project_response(store.company_calendars(Some(&account), &namespace).await?))
}
async fn admin_company_calendars_preview(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    Ok(project_response(store.preview_company_calendar(Some(&account), &body).await?))
}
/// The commit carries the reviewed request bytes and the Preview's approval hash.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CompanyCalendarCommit {
    request: serde_json::Value,
    approval: String,
}
async fn admin_company_calendars_commit(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let commit: CompanyCalendarCommit = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    let reviewed = serde_json::to_vec(&commit.request).map_err(Failure::internal)?;
    Ok(project_response(store.commit_company_calendar(Some(&account), &reviewed, &commit.approval).await?))
}
/// An answer that is JSON already.
fn json_response(body: Bytes) -> Response {
    let mut response = ([(header::CONTENT_TYPE, HeaderValue::from_static("application/json"))], body).into_response();
    no_store(response.headers_mut());
    response
}

fn project_response(revision: impl Serialize) -> Response {
    let mut response = Json(revision).into_response();
    no_store(response.headers_mut());
    response
}

fn no_store(headers: &mut HeaderMap) {
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
}

pub(crate) fn credential(headers: &HeaderMap) -> Option<[u8; 32]> {
    let mut values = headers.get_all(header::AUTHORIZATION).iter();
    let (scheme, value) = values.next()?.to_str().ok()?.split_once(' ')?;
    if values.next().is_some() || !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    token_digest(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_duplicate_authorization_headers() {
        let mut headers = HeaderMap::new();
        let value = HeaderValue::from_str(&format!("Bearer {}", "a7".repeat(32))).unwrap();
        headers.insert(header::AUTHORIZATION, value.clone());
        assert!(credential(&headers).is_some());
        headers.append(header::AUTHORIZATION, value);
        assert!(credential(&headers).is_none());
    }

    #[tokio::test]
    async fn group_conversion_rechecks_schedule_permission_before_publishing_any_member() {
        use sam_commands::{compat_conversion, project_group::ExpectedProject};
        let Some(store) = Store::connect_test_database().await else { return };
        let pid = std::process::id();
        let ids = [format!("E2A{pid}"), format!("E2B{pid}")];
        let writer = format!("e2-writer-{pid}");
        let digest = token_digest(&format!("{:064x}", (0xe203_u64 << 32) | u64::from(pid))).unwrap();
        store.provision_account(&writer, digest).await.unwrap();
        for id in &ids {
            let mut doc = sam_commands::new_document(id, id, "2027-01-04 08:00").unwrap();
            doc.native_compat = None;
            doc.settings = sam_commands::default_settings(id);
            store.seed(Session::new(doc).unwrap().state().clone()).await.unwrap();
            store.set_profile(id, &writer, "Editor").await.unwrap();
        }
        let request = || compat_conversion::Request {
            projects: ids.iter().map(|id| ExpectedProject { id: id.clone(), revision: 1 }).collect(),
        };
        let account = store.account(digest).await.unwrap()
.needing(crate::authz::Need::Project(crate::authz::Privilege::Schedule));
        let (preview, _) = stage_group_conversion(&store, &account, request(), false).await.unwrap();
        assert!(matches!(save_conversion(&store, &account, request(), "different-result").await, Err(Failure::PreviewMismatch)));
        store.set_profile(&ids[1], &writer, "Viewer").await.unwrap();
        assert!(save_conversion(&store, &account, request(), &preview.preview_sha256).await.is_err());
        for id in &ids {
            let project = store.load(id, &account, ProjectAccess::VisibleRead).await.unwrap().project;
            assert_eq!(project.revision, 1);
            assert!(compat_conversion::is_legacy(&project.state.document));
        }
        store.set_profile(&ids[1], &writer, "Editor").await.unwrap();
        for _ in 0..2 {
            let saved = save_conversion(&store, &account, request(), &preview.preview_sha256).await.unwrap();
            assert!(saved.iter().all(|head| head.revision == 2));
        }
        let client = store.pool().get().await.unwrap();
        for id in &ids {
            let n: i64 = client.query_one(
                "SELECT COUNT(*) FROM sam_project_revisions WHERE project_id = $1", &[id]
).await.unwrap().get(0);
            assert_eq!(n, 2);
        }
    }

    #[tokio::test]
    async fn group_options_require_the_review_and_recheck_permissions_for_every_member() {
        let Some(store) = Store::connect_test_database().await else { return };
        let pid = std::process::id();
        let ids = [format!("A1OA{pid}"), format!("A1OB{pid}")];
        let writer = format!("a1-options-{pid}");
        let digest = token_digest(&format!("{:064x}", (0xa106_u64 << 32) | u64::from(pid))).unwrap();
        store.provision_account(&writer, digest).await.unwrap();
        for id in &ids {
            let mut doc = sam_commands::new_document(id, id, "2027-01-04 08:00").unwrap();
            if id == &ids[0] { doc.settings.progress_mode = "progress_override".into(); }
            store.seed(Session::new(doc).unwrap().state().clone()).await.unwrap();
            store.set_profile(id, &writer, "Editor").await.unwrap();
        }
        let request = || project_group::SharedOptionsRequest {
            projects: ids.iter().map(|id| project_group::ExpectedProject { id: id.clone(), revision: 1 }).collect(),
            options_from: ids[0].clone(), choice: project_group::SavedOptions::Selected,
        };
        let account = store.account(digest).await.unwrap().needing(crate::authz::Need::Project(crate::authz::Privilege::Schedule));
        let (preview, staged) = stage_group_options(&store, &account, request()).await.unwrap();
        let mismatch = PreviewCommit { request: request(), preview_sha256: "other".into() };
        assert!(matches!(save_group_options(State(store.clone()), account.clone(), Ok(Json(mismatch))).await,
            Err(Failure::PreviewMismatch)));
        store.set_profile(&ids[1], &writer, "Viewer").await.unwrap();
        assert!(store.save_group(&account, staged).await.is_err());
        for id in &ids {
            assert_eq!(store.load(id, &account, ProjectAccess::VisibleRead).await.unwrap().project.revision, 1);
        }
        store.set_profile(&ids[1], &writer, "Editor").await.unwrap();
        let approved = PreviewCommit { request: request(), preview_sha256: preview.preview_sha256 };
        save_group_options(State(store.clone()), account.clone(), Ok(Json(approved.clone()))).await.unwrap();
        assert!(save_group_options(State(store.clone()), account.clone(), Ok(Json(approved))).await.is_err());
        let saved = store.load(&ids[1], &account, ProjectAccess::VisibleRead).await.unwrap().project;
        assert_eq!(saved.revision, 2);
        assert_eq!(saved.state.document.settings.progress_mode, "progress_override");
    }

    #[tokio::test]
    async fn native_migration_create_requires_the_exact_preview_identity() {
        let Some(store) = Store::connect_test_database().await else { return };
        let pid = std::process::id();
        let id = format!("E1N{pid}");
        let draft = Session::new(sam_commands::new_document(&id, "New project", "2027-01-04 08:00").unwrap()).unwrap();
        let bytes = serde_json::to_vec(&serde_json::json!({
            "source_namespace": format!("e1-test-{pid}"),
            "batch_id": "create",
            "projects": [{"action": "create", "source_id": "one", "state": draft.state(), "grants": []}],
        })).unwrap();
        let preview = serde_json::to_value(store.preview_migration(&bytes).await.unwrap()).unwrap();
        let approved = preview["preview_sha256"].as_str().unwrap();
        assert!(store.apply_migration(&bytes, None).await.is_err());
        assert!(matches!(store.commit_migration(&bytes, "different-result").await, Err(Failure::PreviewMismatch)));
        let client = store.pool().get().await.unwrap();
        let count = || async {
            client.query_one("SELECT COUNT(*) FROM sam_project_revisions WHERE project_id = $1", &[&id])
.await.unwrap().get::<_, i64>(0)
        };
        assert_eq!(count().await, 0);
        store.commit_migration(&bytes, approved).await.unwrap();
        assert_eq!(count().await, 1);
    }

    #[tokio::test]
    async fn e3_schedule_families_and_group_pin_the_common_calculation() {
        let Some(store) = Store::connect_test_database().await else { return };
        let pid = std::process::id();
        let a = format!("E3A{pid}");
        let b = format!("E3B{pid}");
        let user = format!("e3-editor-{pid}");
        let digest = token_digest(&format!("{:064x}", (0xe304_u64 << 32) | u64::from(pid))).unwrap();
        store.provision_account(&user, digest).await.unwrap();
        for id in [&a, &b] {
            let mut doc = sam_commands::new_document(id, id, "2027-01-04 08:00").unwrap();
            doc.input.project.must_finish_by = Some("2027-01-04 12:00".into());
            let mut session = Session::new(doc).unwrap();
            session.execute(sam_commands::Command::UpsertActivity {
                previous_id: None, id: "A".into(), name: "A".into(), wbs: "ROOT".into(), duration_hours: 8,
            }).unwrap();
            store.seed(session.state().clone()).await.unwrap();
            store.set_profile(id, &user, "Editor").await.unwrap();
        }

        let account = store.account(digest).await.unwrap().needing(crate::authz::Need::Project(crate::authz::Privilege::Schedule));
        let plain = ScheduleRequest { expected_revision: 1, edit: None, data_date: None, options: None };
        let edit = EditScheduleRequest { expected_revision: 1, activity_id: "A".into(), duration_hours: sam_domain::schedule::Hours::from_whole(8) };
        let preview = stage_schedule(&store, &account, &a, plain.clone()).await.unwrap().preview;
        let other = stage_schedule(&store, &account, &a, edit.into()).await.unwrap().preview;
        assert_eq!(preview.preview_sha256, other.preview_sha256);
        let calc = preview.project.state.calculation.as_ref().unwrap();
        assert_eq!(calc.activities[0].values["total_float_hr_cnt"], "-4");

        let group = project_group::Request {
            projects: [&a, &b].into_iter().map(|id| project_group::ExpectedProject { id: id.clone(), revision: 1 }).collect(),
            options_from: a.clone(),
            data_date: None,
        };
        let (_, identity) = stage_group(&store, &account, group.clone()).await.unwrap();
        assert!(matches!(save_group_schedule(State(store.clone()), account.clone(),
            Ok(Json(PreviewCommit { request: group.clone(), preview_sha256: "wrong".into() }))).await,
            Err(Failure::PreviewMismatch)));
        store.set_profile(&b, &user, "Viewer").await.unwrap();
        assert!(save_group_schedule(State(store.clone()), account.clone(),
            Ok(Json(PreviewCommit { request: group.clone(), preview_sha256: identity.clone() }))).await.is_err());
        for id in [&a, &b] {
            let loaded = store.load(id, &account, ProjectAccess::VisibleRead).await.unwrap().project;
            assert_eq!(loaded.revision, 1);
            assert!(loaded.state.calculation.is_none());
        }
        store.set_profile(&b, &user, "Editor").await.unwrap();
        commit_schedule(&store, &account, &a, plain, &preview.preview_sha256).await.unwrap();
        assert!(save_group_schedule(State(store.clone()), account.clone(),
            Ok(Json(PreviewCommit { request: group, preview_sha256: identity }))).await.is_err());
        let untouched = store.load(&b, &account, ProjectAccess::VisibleRead).await.unwrap().project;
        assert_eq!(untouched.revision, 1);
        assert!(untouched.state.calculation.is_none());
    }

    #[tokio::test]
    async fn a_shared_range_cannot_commit_after_its_resource_privilege_is_lost() {
        use sam_commands::spreadsheet_range::{self, Line, Measure, Rectangle};
        use sam_domain::usage_grid::{Request, Timescale};
        let Some(store) = Store::connect_test_database().await else { return };
        let process = std::process::id();
        let id = format!("N2RANGE{process}");
        let writer = format!("n2-range-{process}");
        let digest = token_digest(&format!("{:064x}", (0x4e32_u64 << 32) | u64::from(process))).unwrap();
        store.provision_account(&writer, digest).await.unwrap();

        let doc = sam_commands::new_document(&id, "Shared range fixture", "2030-01-07 08:00").unwrap();
        let mut session = Session::new(doc).unwrap();
        session.allow_direct_family_editing();
        for value in [
            serde_json::json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Work","wbs":"ROOT","duration_hours":16}),
            serde_json::json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}),
            serde_json::json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"16","remaining_units_hours":"16"}),
        ] {
            // Resource-owned setup goes through the reviewed resource stage (test-support/reviewed_seed.rs).
            crate::write_safety_tests::reviewed_seed::run(&mut session, value);
        }
        store.seed(session.state().clone()).await.unwrap();
        store.set_profile(&id, &writer, "Editor").await.unwrap();
        let account = store.account(digest).await.unwrap().needing(crate::authz::Need::Project(crate::authz::Privilege::EditResources));
        let current = store.load(&id, &account, ProjectAccess::Write).await.unwrap().project;
        let session = Session::from_persisted_state(current.state, current.revision).unwrap();
        let scale = Request::new(Timescale::Day);
        let grid = sam_commands::usage_grid::report(session.document(), &scale).unwrap();
        let row = grid.rows.iter().position(|row| row.activity_id.as_deref() == Some("A")).unwrap();
        let rows = [Line { row, measure: Measure::Remaining }];
        let plan = spreadsheet_range::paste(&session, &scale, &grid, Rectangle { rows: &rows, first: 0, width: 2 }, false, "7\t9").unwrap();
        let request = plan.request;
        let account = account.requiring(&command_privileges::resource_request(&request)).touching(command_privileges::resource_scope(&request.changes));
        let (preview, changed) = stage_resource_distribution_request(&store, &account, &id, request.clone()).await.unwrap();
        assert!(matches!(check_preview(&"0".repeat(64), &preview.preview_sha256), Err(Failure::PreviewMismatch)));
        store.set_profile(&id, &writer, "Viewer").await.unwrap();
        assert!(matches!(store.save_checked(&id, &account, preview.project.revision, preview.project.state.clone(), changed).await,
            Err(Failure::PrivilegeRequired { .. })));
        assert_eq!(store.load(&id, &account, ProjectAccess::FullRead).await.unwrap().project.revision, 1);
        store.set_profile(&id, &writer, "Editor").await.unwrap();
        let saved = store.save_checked(&id, &account, preview.project.revision, preview.project.state.clone(), changed).await.unwrap();
        assert_eq!(saved.revision, 2);
        assert_eq!(serde_json::to_value(saved.state).unwrap(), serde_json::to_value(preview.project.state).unwrap());
        assert!(matches!(stage_resource_distribution_request(&store, &account, &id, request).await, Err(Failure::Conflict(2))));
        assert_eq!(store.load(&id, &account, ProjectAccess::FullRead).await.unwrap().project.revision, 2);
    }

    #[tokio::test]
    async fn mandatory_longest_path_commit_pins_result_revision_and_schedule_permission() {
        let Some(store) = Store::connect_test_database().await else { return };
        let process = std::process::id();
        let project = format!("E4LP{process}");
        let writer = format!("e4-writer-{process}");
        let digest = token_digest(&format!("{:064x}", (0xe401_u64 << 32) | u64::from(process))).unwrap();
        store.provision_account(&writer, digest).await.unwrap();

        let document = sam_commands::new_document(&project, "E4 Schedule", "2027-01-04 08:00").unwrap();
        let mut session = Session::new(document).unwrap();
        for activity in ["A", "B"] {
            session.execute(sam_commands::Command::UpsertActivity {
                previous_id: None, id: activity.into(), name: activity.into(), wbs: "ROOT".into(),
                duration_hours: 8,
            }).unwrap();
        }
        session.execute(sam_commands::Command::Link { predecessor: "A".into(), successor: "B".into() }).unwrap();
        let mut document = session.document().clone();
        document.settings.calculation_rules = Some("source_22_12".into());
        document.settings.origin = sam_commands::compat_conversion::RESOURCE_COPY_ORIGIN.into();
        document.settings.critical_method = "longest_path".into();
        document.input.activities.iter_mut().find(|a| a.id == "B").unwrap().constraints =
            vec![serde_json::json!({"kind":"sam_mandatory_finish_v1","date":"2027-01-08 11:00"})];
        let session = Session::new(document).unwrap();
        store.seed(session.state().clone()).await.unwrap();
        let with_schedule_route = |account: Account| {
            account.needing(crate::authz::Need::Project(crate::authz::Privilege::Schedule))
        };
        store.set_profile(&project, &writer, "Editor").await.unwrap();
        let account = with_schedule_route(store.account(digest).await.unwrap());
        let request = ScheduleRequest { expected_revision: 1, edit: None, data_date: None, options: None };
        let preview = stage_schedule(&store, &account, &project, request.clone()).await.unwrap().preview;
        let calculated = &preview.project.state.calculation.as_ref().unwrap().activities;
        let member = |id| calculated.iter().find(|row| row.key.activity == id).unwrap()
.values["sam_longest_path_v1"].as_str();
        assert_eq!((member("A"), member("B")), ("N", "Y"));

        assert!(matches!(
            commit_schedule(&store, &account, &project, request.clone(), &"0".repeat(64)).await,
            Err(Failure::PreviewMismatch)
));
        store.set_profile(&project, &writer, "Viewer").await.unwrap();
        let viewer = with_schedule_route(store.account(digest).await.unwrap());
        assert!(matches!(
            commit_schedule(&store, &viewer, &project, request.clone(), &preview.preview_sha256).await,
            Err(Failure::Forbidden | Failure::PrivilegeRequired { .. } | Failure::CommandPrivilegeRequired { .. })
));
        let reopened = store.load(&project, &viewer, ProjectAccess::VisibleRead).await.unwrap().project;
        assert_eq!(reopened.revision, 1);
        assert!(reopened.state.calculation.is_none());

        store.set_profile(&project, &writer, "Editor").await.unwrap();
        let account = with_schedule_route(store.account(digest).await.unwrap());
        commit_schedule(&store, &account, &project, request.clone(), &preview.preview_sha256).await.unwrap();
        let reopened = store.load(&project, &account, ProjectAccess::FullRead).await.unwrap().project;
        assert_eq!(reopened.revision, 2);
        assert_eq!(preview_identity([(1, &reopened.state)]).unwrap(), preview.preview_sha256);
        assert!(matches!(
            commit_schedule(&store, &account, &project, request, &preview.preview_sha256).await,
            Err(Failure::Conflict(2))
));
        let client = store.pool().get().await.unwrap();
        let count: i64 = client.query_one(
            "SELECT COUNT(*) FROM sam_project_revisions WHERE project_id = $1", &[&project]
).await.unwrap().get(0);
        assert_eq!(count, 2);
    }

    /// N32/N33: the open defers large text only for a client that offers the deferred media type and an account whose
    /// Large text data fields option is on; each deferred object then reads whole through the detail route, and no
    #[tokio::test]
    async fn open_defers_large_text_only_when_offered_and_the_account_option_is_on() {
        use sam_commands::project_payload::{self, Content, DeferredRevision, PROJECT_DEFERRED_MEDIA_TYPE};
        use sam_domain::user_preferences::{Change, Preferences};
        let Some(store) = Store::connect_test_database().await else { return };
        let process = std::process::id();
        let id = format!("N32OPEN{process}");
        let reader = format!("n32-open-{process}");
        let digest = token_digest(&format!("{:064x}", (0x3332_u64 << 32) | u64::from(process))).unwrap();
        store.provision_account(&reader, digest).await.unwrap();
        let mut session = Session::new(sam_commands::new_document(&id, "Large text fixture", "2030-01-07 08:00").unwrap()).unwrap();
        session.allow_direct_family_editing();
        for value in [
            serde_json::json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Work","wbs":"ROOT","duration_hours":16}),
            serde_json::json!({"command":"save_note","replace":false,"note":{"activity_id":"A","topic_id":"T","topic":"Topic","text":"Pour the slab"}}),
        ] {
            crate::write_safety_tests::reviewed_seed::run(&mut session, value);
        }
        store.seed(session.state().clone()).await.unwrap();
        store.set_profile(&id, &reader, "Editor").await.unwrap();
        let account = store.account(digest).await.unwrap();
        let offer = || {
            let mut headers = HeaderMap::new();
            headers.insert(header::ACCEPT, HeaderValue::from_static(PROJECT_DEFERRED_MEDIA_TYPE));
            headers
        };
        let open = |headers: HeaderMap| open_project(State(store.clone()), account.clone(), Path(id.clone()), headers);
        let deferred_type = |response: &Response| response.headers().get(header::CONTENT_TYPE)
.is_some_and(|value| value.as_bytes() == PROJECT_DEFERRED_MEDIA_TYPE.as_bytes());

        // Option off: even an offering client gets the ordinary full read.
        assert!(!deferred_type(&open(offer()).await.unwrap()));
        let mut settings = Preferences::default().settings;
        settings.application.defer_large_text = true;
        let change = Change { expected_revision: 0, settings };
        let shown = store.preview_user_preferences(&account, &change).await.unwrap();
        store.save_user_preferences(&account, &change, Some(&shown.preview_sha256)).await.unwrap();
        // Option on: a client that does not offer the media type (an older desktop) is never sent placeholders.
        assert!(!deferred_type(&open(HeaderMap::new()).await.unwrap()));
        let deferred = open(offer()).await.unwrap();
        assert!(deferred_type(&deferred));
        let body = to_bytes(deferred.into_body(), usize::MAX).await.unwrap();
        assert!(!String::from_utf8_lossy(&body).contains("Pour the slab"), "the withheld text is not sent");
        let read: DeferredRevision = serde_json::from_slice(&body).unwrap();
        let request = read.large_text.request(&project_payload::Object::Notebook { activity_id: "A".into() }).unwrap();
        let detail = project_detail(State(store.clone()), account.clone(), Path(id.clone()), Bytes::from(serde_json::to_vec(&request).unwrap()))
.await.unwrap();
        let payload: project_payload::Payload = serde_json::from_slice(&to_bytes(detail.into_body(), usize::MAX).await.unwrap()).unwrap();
        read.large_text.accepts(&payload).unwrap();
        assert!(matches!(payload.content, Content::Notebook(rows) if rows.len() == 1 && rows[0].text == "Pour the slab"));
        assert_eq!(store.load(&id, &account, ProjectAccess::FullRead).await.unwrap().project.revision, 1, "reads save nothing");
    }
}

#[cfg(test)]
mod body_policy_contract {
    use super::*;
    use tower::ServiceExt;
    #[tokio::test]
    async fn preview_reserves_commit_and_every_route_returns_sam_413() {
        let app = Router::new()
.route("/test-preview", post(|| async { StatusCode::NO_CONTENT }))
.route("/test", post(|| async { StatusCode::NO_CONTENT }))
.layer(middleware::from_fn(|request, next| authenticated_body_policy(request, next, Arc::new(Semaphore::new(2)), REQUEST_BODY_TIMEOUT)));
        let max = sam_domain::request_policy::MAX_REQUEST_BYTES;
        let preview = sam_domain::request_policy::limit_for_path("/test-preview");
        for (path, size, expected) in [
            ("/test-preview", preview, StatusCode::NO_CONTENT),
            ("/test-preview", preview + 1, StatusCode::PAYLOAD_TOO_LARGE),
            ("/test", max, StatusCode::NO_CONTENT),
            ("/test", max + 1, StatusCode::PAYLOAD_TOO_LARGE),
        ] {
            let response = app.clone().oneshot(Request::builder().method("POST").uri(path)
.body(Body::from(vec![b' '; size])).unwrap()).await.unwrap();
            assert_eq!(response.status(), expected, "{path} {size}");
            if expected == StatusCode::PAYLOAD_TOO_LARGE {
                let body = to_bytes(response.into_body(), 4096).await.unwrap();
                let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
                assert_eq!(value["error"], "request_too_large");
                assert!(value["message"].as_str().unwrap().contains("encoded JSON bytes"));
            }
        }
    }
    struct PendingBody;
    impl http_body::Body for PendingBody {
        type Data = Bytes;
        type Error = std::convert::Infallible;
        fn poll_frame(self: std::pin::Pin<&mut Self>, _: &mut std::task::Context<'_>) -> std::task::Poll<Option<Result<http_body::Frame<Bytes>, Self::Error>>> { std::task::Poll::Pending }
    }
    #[tokio::test]
    async fn declared_length_capacity_and_timeout_refuse_without_waiting_for_body() {
        let slots=Arc::new(Semaphore::new(2));let held=slots.clone().acquire_many_owned(2).await.unwrap();
        let shared=slots.clone();
        let app=Router::new().route("/test-preview",post(||async{StatusCode::NO_CONTENT}))
.layer(middleware::from_fn(move |request,next|authenticated_body_policy(request,next,shared.clone(),Duration::from_millis(20))));
        let oversized=Request::builder().method("POST").uri("/test-preview")
.header(header::CONTENT_LENGTH, sam_domain::request_policy::MAX_REQUEST_BYTES.to_string())
.body(Body::new(PendingBody)).unwrap();
        let result=tokio::time::timeout(Duration::from_secs(1),app.clone().oneshot(oversized)).await.unwrap().unwrap();
        assert_eq!(result.status(),StatusCode::PAYLOAD_TOO_LARGE);
        let busy=Request::builder().method("POST").uri("/test-preview").body(Body::new(PendingBody)).unwrap();
        assert_eq!(app.clone().oneshot(busy).await.unwrap().status(),StatusCode::SERVICE_UNAVAILABLE);
        drop(held);
        // A request that finds both places taken waits its turn and is then served.
        let turns=Arc::new(Semaphore::new(2));let both=turns.clone().acquire_many_owned(2).await.unwrap();let line=turns.clone();
        let queued=Router::new().route("/test-preview",post(||async{StatusCode::NO_CONTENT}))
.layer(middleware::from_fn(move |request,next|authenticated_body_policy(request,next,line.clone(),Duration::from_secs(5))));
        let waiting=tokio::spawn(queued.oneshot(Request::builder().method("POST").uri("/test-preview").body(Body::from("{}")).unwrap()));
        tokio::time::sleep(Duration::from_millis(50)).await; assert!(!waiting.is_finished()); drop(both);
        assert_eq!(waiting.await.unwrap().unwrap().status(),StatusCode::NO_CONTENT);
        let slow=Request::builder().method("POST").uri("/test-preview").body(Body::new(PendingBody)).unwrap();
        assert_eq!(app.clone().oneshot(slow).await.unwrap().status(),StatusCode::REQUEST_TIMEOUT);
        assert_eq!(slots.available_permits(),2);
    }

}

// ADM-IDENTITY (identity/mod.rs): consent notice, personal information, account change log, LDIF provisioning.
#[derive(Deserialize)]
struct AuditQuery { account: Option<String>, before: Option<i64> }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Acknowledge { version: i64 }

async fn consent_read(State(store): State<Store>, account: Account) -> Result<Response, Failure> {
    Ok(project_response(store.consent_status(&account).await?))
}
async fn consent_acknowledge(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let Acknowledge { version } = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.acknowledge_consent(&account, version).await?))
}
async fn user_preferences_read(State(store): State<Store>, account: Account) -> Result<Response, Failure> {
    Ok(project_response(store.read_user_preferences(&account).await?))
}
async fn user_preferences_save(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let change = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.save_user_preferences(&account, &change, None).await?))
}
async fn user_preferences_preview(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let change = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.preview_user_preferences(&account, &change).await?))
}
async fn user_preferences_commit(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let approval: PreviewCommit<sam_domain::user_preferences::Change> = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.save_user_preferences(&account, &approval.request, Some(&approval.preview_sha256)).await?))
}
async fn mail_read(State(store): State<Store>, account: Account) -> Result<Response, Failure> {
    Ok(project_response(store.read_mail_settings(&account).await?))
}
async fn mail_save(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let change = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.save_mail_settings(&account, &change).await?))
}
/// Records a test message in the local mail capture; nothing is sent.
async fn mail_test(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.capture_test_message(&account, &request).await?))
}
async fn mail_captured(State(store): State<Store>, account: Account) -> Result<Response, Failure> {
    Ok(project_response(store.list_captured_messages(&account).await?))
}
async fn personal_info_read(State(store): State<Store>, account: Account) -> Result<Response, Failure> {
    Ok(project_response(store.personal_info(&account).await?))
}
async fn admin_consent_read(State(store): State<Store>, account: Account) -> Result<Response, Failure> {
    Ok(project_response(store.admin_consent(&account).await?))
}
async fn admin_consent_preview(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.preview_consent(&account, &request).await?))
}
async fn admin_consent_commit(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let commit = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.commit_consent(&account, &commit).await?))
}
async fn admin_accounts_audit(State(store): State<Store>, account: Account, Query(AuditQuery { account: subject, before }): Query<AuditQuery>) -> Result<Response, Failure> {
    Ok(project_response(store.account_audit(&account, subject.as_deref(), before).await?))
}
async fn admin_ldif_preview(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.preview_ldif(&account, &request).await?))
}
async fn admin_ldif_commit(State(store): State<Store>, account: Account, body: Bytes) -> Result<Response, Failure> {
    let commit = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.commit_ldif(&account, &commit).await?))
}

/// Issue Notify (CONTROLS-017): records the notification in the local mail capture and the issue history; nothing is sent.
async fn issue_notify_send(State(store): State<Store>, account: Account, Path(id): Path<String>, body: Bytes) -> Result<Response, Failure> {
    let request = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    Ok(project_response(store.notify_issue(&account, &id, &request).await?))
}
async fn issue_notify_members(State(store): State<Store>, account: Account, Path(id): Path<String>) -> Result<Response, Failure> {
    Ok(project_response(store.notify_members(&account, &id).await?))
}
#[derive(Deserialize)]
struct IssueNotifyQuery {
    issue: String,
}
async fn issue_notify_history(State(store): State<Store>, account: Account, Path(id): Path<String>, Query(q): Query<IssueNotifyQuery>) -> Result<Response, Failure> {
    Ok(project_response(store.issue_notifications(&account, &id, &q.issue).await?))
}
