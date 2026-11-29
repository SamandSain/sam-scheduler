//! Business objects SAM maps on every EPPM provider: the REST and SOAP field names and the PMDB
//! table and column each one reads, so a database read, a REST read and a SOAP read of the same
//! object compare field by field.
//!
//! The pairs are SAM's mapping from the published field lists (Web Services reference 26,
//! `eppm.objects`). A field absent here is still read and kept, never dropped.

use super::contract::ObjectRow;
use serde::Serialize;

#[derive(Clone, Copy, Debug, Serialize)]
pub struct BusinessObject {
    /// Service and business object name, as both REST and SOAP name it.
    pub name: &'static str,
    pub pmdb_table: &'static str,
    /// The PMDB key columns, in the order of `key_fields`.
    pub pmdb_key: &'static str,
    /// The API fields that name one object. `ObjectId` for most; Timesheet has a two-part key.
    pub key_fields: &'static [&'static str],
    /// The revision field compared at Commit, when the object has one.
    pub revision_field: Option<&'static str>,
    /// The project the object belongs to, when it belongs to one.
    pub project_field: Option<&'static str>,
    /// (API field, PMDB column).
    pub fields: &'static [(&'static str, &'static str)],
    /// SAM writes this object through the reviewed REST or SOAP route.
    pub writable: bool,
}

const LAST_UPDATE: (&str, &str) = ("LastUpdateDate", "update_date");

pub const OBJECTS: &[BusinessObject] = &[
    BusinessObject {
        name: "Project",
        pmdb_table: "PROJECT",
        pmdb_key: "proj_id",
        key_fields: &["ObjectId"],
        revision_field: Some("LastUpdateDate"),
        project_field: Some("ObjectId"),
        fields: &[
            ("ObjectId", "proj_id"),
            ("Id", "proj_short_name"),
            ("DataDate", "last_recalc_date"),
            ("PlannedStartDate", "plan_start_date"),
            ("MustFinishByDate", "plan_end_date"),
            ("CriticalActivityFloatLimit", "critical_drtn_hr_cnt"),
            ("CheckOutStatus", "checkout_flag"),
            LAST_UPDATE,
        ],
        writable: true,
    },
    BusinessObject {
        name: "EPS",
        pmdb_table: "PROJWBS",
        pmdb_key: "wbs_id",
        key_fields: &["ObjectId"],
        revision_field: Some("LastUpdateDate"),
        project_field: None,
        fields: &[("ObjectId", "wbs_id"), ("Id", "wbs_short_name"), ("Name", "wbs_name"), ("ParentObjectId", "parent_wbs_id"), LAST_UPDATE],
        writable: false,
    },
    BusinessObject {
        name: "WBS",
        pmdb_table: "PROJWBS",
        pmdb_key: "wbs_id",
        key_fields: &["ObjectId"],
        revision_field: Some("LastUpdateDate"),
        project_field: Some("ProjectObjectId"),
        fields: &[
            ("ObjectId", "wbs_id"),
            ("ProjectObjectId", "proj_id"),
            ("Code", "wbs_short_name"),
            ("Name", "wbs_name"),
            ("ParentObjectId", "parent_wbs_id"),
            ("SequenceNumber", "seq_num"),
            ("OBSObjectId", "obs_id"),
            LAST_UPDATE,
        ],
        writable: true,
    },
    BusinessObject {
        name: "Activity",
        pmdb_table: "TASK",
        pmdb_key: "task_id",
        key_fields: &["ObjectId"],
        revision_field: Some("LastUpdateDate"),
        project_field: Some("ProjectObjectId"),
        fields: &[
            ("ObjectId", "task_id"),
            ("ProjectObjectId", "proj_id"),
            ("WBSObjectId", "wbs_id"),
            ("Id", "task_code"),
            ("Name", "task_name"),
            ("Type", "task_type"),
            ("Status", "status_code"),
            ("DurationType", "duration_type"),
            ("PercentCompleteType", "complete_pct_type"),
            ("CalendarObjectId", "clndr_id"),
            ("PlannedDuration", "target_drtn_hr_cnt"),
            ("RemainingDuration", "remain_drtn_hr_cnt"),
            ("PlannedStartDate", "target_start_date"),
            ("PlannedFinishDate", "target_end_date"),
            ("ActualStartDate", "act_start_date"),
            ("ActualFinishDate", "act_end_date"),
            ("ExpectedFinishDate", "expect_end_date"),
            ("PrimaryConstraintType", "cstr_type"),
            ("PrimaryConstraintDate", "cstr_date"),
            ("SecondaryConstraintType", "cstr_type2"),
            ("SecondaryConstraintDate", "cstr_date2"),
            ("PhysicalPercentComplete", "phys_complete_pct"),
            ("SuspendDate", "suspend_date"),
            ("ResumeDate", "resume_date"),
            LAST_UPDATE,
        ],
        writable: true,
    },
    BusinessObject {
        name: "Relationship",
        pmdb_table: "TASKPRED",
        pmdb_key: "task_pred_id",
        key_fields: &["ObjectId"],
        revision_field: Some("LastUpdateDate"),
        project_field: Some("SuccessorProjectObjectId"),
        fields: &[
            ("ObjectId", "task_pred_id"),
            ("SuccessorActivityObjectId", "task_id"),
            ("PredecessorActivityObjectId", "pred_task_id"),
            ("SuccessorProjectObjectId", "proj_id"),
            ("PredecessorProjectObjectId", "pred_proj_id"),
            ("Type", "pred_type"),
            ("Lag", "lag_hr_cnt"),
            LAST_UPDATE,
        ],
        writable: true,
    },
    BusinessObject {
        name: "Resource",
        pmdb_table: "RSRC",
        pmdb_key: "rsrc_id",
        key_fields: &["ObjectId"],
        revision_field: Some("LastUpdateDate"),
        project_field: None,
        fields: &[
            ("ObjectId", "rsrc_id"),
            ("Id", "rsrc_short_name"),
            ("Name", "rsrc_name"),
            ("ResourceType", "rsrc_type"),
            ("CalendarObjectId", "clndr_id"),
            ("UserObjectId", "user_id"),
            ("UseTimesheets", "timesheet_flag"),
            ("TimesheetApprovalManagerObjectId", "ts_approve_user_id"),
            LAST_UPDATE,
        ],
        writable: true,
    },
    BusinessObject {
        name: "ResourceAssignment",
        pmdb_table: "TASKRSRC",
        pmdb_key: "taskrsrc_id",
        key_fields: &["ObjectId"],
        revision_field: Some("LastUpdateDate"),
        project_field: Some("ProjectObjectId"),
        fields: &[
            ("ObjectId", "taskrsrc_id"),
            ("ActivityObjectId", "task_id"),
            ("ProjectObjectId", "proj_id"),
            ("ResourceObjectId", "rsrc_id"),
            ("RoleObjectId", "role_id"),
            ("PlannedUnits", "target_qty"),
            ("RemainingUnits", "remain_qty"),
            ("ActualRegularUnits", "act_reg_qty"),
            ("PlannedStartDate", "target_start_date"),
            ("PlannedFinishDate", "target_end_date"),
            LAST_UPDATE,
        ],
        writable: true,
    },
    BusinessObject {
        name: "Calendar",
        pmdb_table: "CALENDAR",
        pmdb_key: "clndr_id",
        key_fields: &["ObjectId"],
        revision_field: Some("LastUpdateDate"),
        project_field: Some("ProjectObjectId"),
        fields: &[
            ("ObjectId", "clndr_id"),
            ("Name", "clndr_name"),
            ("Type", "clndr_type"),
            ("ProjectObjectId", "proj_id"),
            ("HoursPerDay", "day_hr_cnt"),
            ("IsDefault", "default_flag"),
            LAST_UPDATE,
        ],
        writable: true,
    },
    BusinessObject {
        name: "Timesheet",
        pmdb_table: "TIMESHT",
        pmdb_key: "ts_id rsrc_id",
        key_fields: &["TimesheetPeriodObjectId", "ResourceObjectId"],
        revision_field: Some("LastUpdateDate"),
        project_field: None,
        fields: &[
            ("TimesheetPeriodObjectId", "ts_id"),
            ("ResourceObjectId", "rsrc_id"),
            ("Status", "status_code"),
            ("StatusDate", "status_date"),
            ("LastReceivedDate", "last_recv_date"),
            ("IsDaily", "daily_flag"),
            ("Notes", "ts_notes"),
            LAST_UPDATE,
        ],
        writable: true,
    },
    BusinessObject {
        name: "TimesheetPeriod",
        pmdb_table: "TSDATES",
        pmdb_key: "ts_id",
        key_fields: &["ObjectId"],
        revision_field: Some("LastUpdateDate"),
        project_field: None,
        fields: &[("ObjectId", "ts_id"), ("StartDate", "start_date"), ("EndDate", "end_date"), LAST_UPDATE],
        writable: false,
    },
    BusinessObject {
        name: "TimesheetDelegate",
        pmdb_table: "TSDELEGATE",
        pmdb_key: "ts_delegate_id",
        key_fields: &["ObjectId"],
        revision_field: Some("LastUpdateDate"),
        project_field: Some("ProjectObjectId"),
        fields: &[
            ("ObjectId", "ts_delegate_id"),
            ("ApproverUserObjectId", "user_id"),
            ("DelegateUserObjectId", "ts_delegate_user_id"),
            ("ProjectObjectId", "proj_id"),
            ("ActiveFlag", "active_flag"),
            LAST_UPDATE,
        ],
        writable: false,
    },
    BusinessObject {
        name: "TimesheetAudit",
        pmdb_table: "TSAUDIT",
        pmdb_key: "ts_audit_id",
        key_fields: &["ObjectId"],
        revision_field: None,
        project_field: Some("ProjectObjectId"),
        fields: &[
            ("ObjectId", "ts_audit_id"),
            ("AuditDate", "audit_date"),
            ("ResourceObjectId", "rsrc_id"),
            ("TimesheetPeriodObjectId", "ts_id"),
            ("TimesheetStatus", "ts_status_code"),
            ("ProjectObjectId", "proj_id"),
            ("ProjectHours", "reg_hrs"),
            ("ProjectOvertimeHours", "reg_ot_hrs"),
            ("OverheadHours", "oh_hrs"),
            ("OverheadOvertimeHours", "oh_ot_hrs"),
        ],
        writable: false,
    },
    BusinessObject {
        name: "User",
        pmdb_table: "USERS",
        pmdb_key: "user_id",
        key_fields: &["ObjectId"],
        revision_field: Some("LastUpdateDate"),
        project_field: None,
        fields: &[
            ("ObjectId", "user_id"),
            ("Name", "user_name"),
            ("PersonalName", "actual_name"),
            ("EmailAddress", "email_addr"),
            ("GlobalProfileObjectId", "prof_id"),
            ("AllResourceAccessFlag", "all_rsrc_access_flag"),
            LAST_UPDATE,
        ],
        writable: false,
    },
    BusinessObject {
        name: "UserOBS",
        pmdb_table: "USEROBS",
        pmdb_key: "user_id obs_id",
        key_fields: &["UserObjectId", "OBSObjectId"],
        revision_field: Some("LastUpdateDate"),
        project_field: None,
        fields: &[("UserObjectId", "user_id"), ("OBSObjectId", "obs_id"), ("ProjectProfileObjectId", "prof_id"), LAST_UPDATE],
        writable: false,
    },
    BusinessObject {
        name: "OBS",
        pmdb_table: "OBS",
        pmdb_key: "obs_id",
        key_fields: &["ObjectId"],
        revision_field: Some("LastUpdateDate"),
        project_field: None,
        fields: &[("ObjectId", "obs_id"), ("Name", "obs_name"), ("ParentObjectId", "parent_obs_id"), LAST_UPDATE],
        writable: false,
    },
];

pub fn object(name: &str) -> Option<&'static BusinessObject> {
    OBJECTS.iter().find(|object| object.name.eq_ignore_ascii_case(name))
}

impl BusinessObject {
    pub fn column(&self, field: &str) -> Option<&'static str> {
        self.fields.iter().find(|(api, _)| *api == field).map(|(_, column)| *column)
    }

    pub fn field(&self, column: &str) -> Option<&'static str> {
        self.fields.iter().find(|(_, pmdb)| pmdb.eq_ignore_ascii_case(column)).map(|(api, _)| *api)
    }

    /// Every mapped field, for a read that must compare across providers.
    pub fn api_fields(&self) -> Vec<String> {
        self.fields.iter().map(|(api, _)| (*api).to_owned()).collect()
    }

    /// A PMDB row seen through the API field names: mapped columns renamed, others kept under
    /// their column name so nothing read is dropped.
    pub fn from_pmdb(&self, row: &ObjectRow) -> ObjectRow {
        row.iter().map(|(column, value)| (self.field(column).map_or_else(|| column.clone(), str::to_owned), value.clone())).collect()
    }

    /// The key of one object as a filter-ready list of (field, value).
    pub fn key_of<'a>(&self, row: &'a ObjectRow) -> Option<Vec<(&'static str, &'a str)>> {
        self.key_fields.iter().map(|field| row.get(*field).and_then(Option::as_deref).map(|value| (*field, value))).collect()
    }
}

/// Field-by-field comparison of one object read through two providers. Values are compared as
/// exact text after trimming; a field one side lacks is listed, never treated as equal.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct FieldDifference {
    pub field: String,
    pub left: Option<String>,
    pub right: Option<String>,
}

pub fn compare(left: &ObjectRow, right: &ObjectRow, fields: &[String]) -> Vec<FieldDifference> {
    fields
.iter()
.filter_map(|field| {
            let a = left.get(field).cloned().flatten().map(|v| v.trim().to_owned());
            let b = right.get(field).cloned().flatten().map(|v| v.trim().to_owned());
            (a != b || !left.contains_key(field) || !right.contains_key(field)).then(|| FieldDifference { field: field.clone(), left: a, right: b })
        })
.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_object_maps_its_key_and_lists_unique_fields() {
        for object in OBJECTS {
            let keys: Vec<&str> = object.pmdb_key.split_whitespace().collect();
            assert_eq!(keys.len(), object.key_fields.len(), "{}", object.name);
            for (field, column) in object.key_fields.iter().zip(keys) {
                assert_eq!(object.column(field), Some(column), "{}.{field}", object.name);
            }
            let mut names: Vec<_> = object.fields.iter().map(|(api, _)| api).collect();
            names.sort();
            names.dedup();
            assert_eq!(names.len(), object.fields.len(), "{}", object.name);
        }
    }

    #[test]
    fn pmdb_rows_keep_unmapped_columns() {
        let activity = object("activity").unwrap();
        let row: ObjectRow = [("task_id".to_owned(), Some("7".to_owned())), ("float_path".to_owned(), Some("1".to_owned()))].into();
        let seen = activity.from_pmdb(&row);
        assert_eq!(seen["ObjectId"].as_deref(), Some("7"));
        assert_eq!(seen["float_path"].as_deref(), Some("1"));
    }

    #[test]
    fn comparison_lists_missing_fields() {
        let left: ObjectRow = [("Name".to_owned(), Some("A ".to_owned()))].into();
        let right: ObjectRow = [("Name".to_owned(), Some("A".to_owned()))].into();
        assert!(compare(&left, &right, &["Name".into()]).is_empty());
        assert_eq!(compare(&left, &right, &["Id".into()]).len(), 1);
    }
}
