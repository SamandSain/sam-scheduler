//! DD-11 account detail fields.

use super::catalog::{Selection, field};
use super::{Field, Metric::*, Rule::Current as now, Subject::*, Unit};

pub(super) const DD11_FIELDS: [Field; 19] = [
    field!(
        "dd11.actual_name",
        "Actual Name",
        &[User],
        Text,
        Current,
        now(ActualName),
        unverified_description
),
    field!(
        "dd11.checked_out_by",
        "Checked Out By",
        &[ProjectLock],
        Text,
        Current,
        now(CheckedOutBy),
        unverified_description
),
    field!(
        "dd11.company_short_name",
        "Company Short Name",
        &[IntegrationSettings],
        Text,
        Current,
        now(CompanyShortName),
        unverified_description
),
    field!(
        "dd11.deployment",
        "Deployment field",
        &[IntegrationSettings],
        Text,
        Current,
        now(Deployment),
        unverified_description
),
    field!(
        "dd11.export_obs",
        "Export OBS field",
        &[IntegrationSettings],
        Text,
        Current,
        now(ExportObs),
        unverified_description
),
    field!(
        "dd11.import_to",
        "Import to field",
        &[Exchange],
        Text,
        Current,
        now(ImportTo),
        unverified_description
),
    field!(
        "dd11.global_security_profile",
        "Global Security Profile",
        &[User],
        Text,
        Current,
        now(GlobalSecurityProfile),
        unverified_description
),
    field!(
        "dd11.integration_api_server_url",
        "Integration API Server URL",
        &[IntegrationSettings],
        Text,
        Current,
        now(IntegrationApiServerUrl),
        unverified_description
),
    field!(
        "dd11.ip_address",
        "IP Address",
        &[UserConnection],
        Text,
        Current,
        now(IpAddress),
        unverified_description
),
    field!(
        "dd11.module_access",
        "Module Access",
        &[User],
        TextList,
        Current,
        now(ModuleAccess),
        unverified_description
),
    field!(
        "dd11.office_phone",
        "Office Phone",
        &[Resource],
        Text,
        Current,
        now(OfficePhone),
        unverified_description
),
    field!(
        "dd11.other_phone",
        "Other Phone",
        &[Resource],
        TextList,
        Current,
        now(OtherPhone),
        unverified_description
),
    field!(
        "dd11.pending_user",
        "Pending User",
        &[Workflow],
        Text,
        Current,
        now(PendingUser),
        unverified_description
),
    field!(
        "dd11.personal_name",
        "Personal Name",
        &[User],
        Text,
        Current,
        now(PersonalName),
        unverified_description
),
    field!(
        "dd11.project_security_profile",
        "Project Security Profile",
        &[ProjectMembership],
        Text,
        Current,
        now(ProjectSecurityProfile),
        unverified_description
),
    field!(
        "dd11.source_destination_deployment",
        "Source/Destination Deployment field",
        &[IntegrationSettings],
        Text,
        Current,
        now(SourceDestinationDeployment),
        unverified_description
),
    field!(
        "dd11.user_interface_view",
        "User Interface View",
        &[User],
        Text,
        Current,
        now(UserInterfaceView),
        unverified_description
),
    field!(
        "dd11.user_interface_view_for_new_users",
        "User Interface View For New Users",
        &[SystemPreferences],
        Text,
        Current,
        now(UserInterfaceViewForNewUsers),
        unverified_description
),
    field!(
        "dd11.user_status",
        "User Status",
        &[DirectoryUser],
        Text,
        Current,
        now(UserStatus),
        unverified_description
),
];

use super::{Cell, Row, Values, row};
use sam_domain::baselines::BaselineSlot;

/// Projects the exact local grant from an authorized account view.
/// The scoped row identity is the project ID inside the enclosing account.
pub fn project_security_profile_row(project: &str, profile: &str) -> Row {
    let mut values = Values::default();
    values.put(ProjectSecurityProfile, Some(Cell::Text(profile.into())));
    let mut row = row(ProjectMembership, project, None, None, Some(values));
    row.resolve_fields(BaselineSlot::Project, None, false);
    row
}

pub fn checkout_row(project: &str, holder: &str) -> Row {
    let mut values = Values::default();
    values.put(CheckedOutBy, Some(Cell::Text(holder.into())));
    let mut row = row(ProjectLock, project, None, None, Some(values));
    row.resolve_fields(BaselineSlot::Project, None, false);
    row
}

/// Only identity metadata from the existing account and global-profile directories.
pub fn user_row(id: &str, personal_name: Option<&str>, global_profile: &str) -> Row {
    let mut values = Values::default();
    values.put(
        PersonalName,
        personal_name.map(|name| Cell::Text(name.into())),
);
    values.put(
        GlobalSecurityProfile,
        Some(Cell::Text(global_profile.into())),
);
    let mut row = row(User, id, None, None, Some(values));
    row.resolve_fields(BaselineSlot::Project, None, false);
    row
}
