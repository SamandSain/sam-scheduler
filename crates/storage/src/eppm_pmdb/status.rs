//! P4 and UI-08 write rules: reviewing Team Member status updates (CHGTASK, CHGTRSRC), applying
//! an approved update to the activity and assignment (TASK, TASKRSRC), reject comments
//! (DISCUSSION, `is_rejected` Y) and timesheet approval delegates (TSDELEGATE). Admitted by the
//! reviewed writer only for an `Authority` whose `eppm_direct` is true (the gated EPPM route,
//! `sam_commands::eppm::status_review` and `sam_commands::eppm::workflows`).
//!
//! Who may: an assigned status reviewer of the activity's WBS (WBSREVIEWERS), a project
//! superuser of the activity's project (a USEROBS grant whose profile is a superuser on an OBS
//! responsible for the project) or an Admin Superuser; a delegate row only by the approver it
//! names. Unverified until an EPPM 25.12 capture: reviewer
//! inheritance from parent WBS elements, the OBS privilege numbers EPPM also accepts, which
//! columns changes when it applies an update, and NEXTKEY names of DISCUSSION and TSDELEGATE.

use crate::compat_write::{AdminTable, Operation};

const UPDATE: &[Operation] = &[Operation::Update];
const REVIEW: [&str; 7] = ["approval_date", "approval_user_name", "approval_user_id", "last_approved_date", "held_date", "rejected_by", "rejected_date"];

pub const STATUS_TABLES: &[AdminTable] = &[
    AdminTable {
        name: "CHGTASK",
        plan: "P4",
        key: "transaction_id task_id",
        columns: &[
            REVIEW[0], REVIEW[1], REVIEW[2], REVIEW[3], REVIEW[4], REVIEW[5], REVIEW[6],
            "ovr_act_start_date", "ovr_act_end_date", "ovr_remain_drtn", "ovr_complete_pct", "ovr_act_work_qty", "ovr_remain_work_qty",
            "ovr_act_equip_qty", "ovr_remain_equip_qty", "ovr_exp_end_date", "ovr_suspend_date", "ovr_resume_date", "ovr_cstr_date", "ovr_cstr_type",
        ],
        operations: UPDATE,
        own_rows: true,
        parents: &[],
    },
    AdminTable {
        name: "CHGTRSRC",
        plan: "P4",
        key: "transaction_id taskrsrc_id",
        columns: &[
            REVIEW[0], REVIEW[1], REVIEW[2], REVIEW[3], REVIEW[4], REVIEW[5], REVIEW[6],
            "ovr_act_start_date", "ovr_act_end_date", "ovr_act_reg_qty", "ovr_remain_qty", "ovr_remain_drtn", "ovr_reend_date",
        ],
        operations: UPDATE,
        own_rows: true,
        parents: &[],
    },
    AdminTable {
        name: "TASK",
        plan: "P4",
        key: "task_id",
        columns: &[
            "act_start_date", "act_end_date", "remain_drtn_hr_cnt", "phys_complete_pct", "act_work_qty", "remain_work_qty", "act_equip_qty",
            "remain_equip_qty", "expect_end_date", "suspend_date", "resume_date", "cstr_date", "cstr_type", "status_code",
        ],
        operations: UPDATE,
        own_rows: true,
        parents: &[],
    },
    AdminTable {
        name: "TASKRSRC",
        plan: "P4",
        key: "taskrsrc_id",
        columns: &["act_start_date", "act_end_date", "act_reg_qty", "remain_qty", "remain_drtn_hr_cnt", "reend_date"],
        operations: UPDATE,
        own_rows: true,
        parents: &[],
    },
    AdminTable {
        name: "DISCUSSION",
        plan: "P4",
        key: "discussion_id",
        columns: &["task_id", "proj_id", "user_id", "discussion_value", "discussion_date", "is_rejected"],
        operations: &[Operation::Insert],
        own_rows: true,
        parents: &[("task_id", "TASK", "task_id"), ("user_id", "USERS", "user_id")],
    },
    AdminTable {
        name: "TSDELEGATE",
        plan: "P4",
        key: "ts_delegate_id",
        columns: &["user_id", "ts_delegate_user_id", "proj_id", "active_flag"],
        operations: &[Operation::Insert, Operation::Update, Operation::Delete],
        own_rows: true,
        parents: &[("user_id", "USERS", "user_id"), ("ts_delegate_user_id", "USERS", "user_id"), ("proj_id", "PROJECT", "proj_id")],
    },
];

pub fn status_table(table: &str) -> Option<&'static AdminTable> {
    STATUS_TABLES.iter().find(|status| status.name == table)
}

/// The value limits of a P4 column (pmSchema.xml 26.4 types and lengths). Dates use the writer's
/// `YYYY-MM-DD HH:MM:SS` form.
pub fn check_value(table: &str, column: &str, value: Option<&str>) -> Result<(), String> {
    let Some(value) = value else {
        let required = matches!(
            (table, column),
            ("DISCUSSION", "discussion_value" | "is_rejected" | "user_id" | "task_id") | ("TSDELEGATE", "user_id" | "ts_delegate_user_id")
);
        return if required { Err(format!("{table}.{column} cannot be empty")) } else { Ok(()) };
    };
    let date = |value: &str| {
        const SHAPE: &[u8; 19] = b"dddd-dd-dd dd:dd:dd";
        let ok = value.len() == SHAPE.len() && value.bytes().zip(SHAPE).all(|(byte, shape)| if *shape == b'd' { byte.is_ascii_digit() } else { byte == *shape });
        if ok { Ok(()) } else { Err(format!("{table}.{column} takes a date as YYYY-MM-DD HH:MM:SS")) }
    };
    match column {
        _ if column.ends_with("_date") => date(value),
        _ if column.ends_with("_id") => match value.parse::<i64>() {
            Ok(n) if n >= 0 => Ok(()),
            _ => Err(format!("{table}.{column} takes a whole number")),
        },
        "active_flag" | "is_rejected" => match value {
            "Y" | "N" => Ok(()),
            _ => Err(format!("{table}.{column} takes Y or N")),
        },
        "cstr_type" | "ovr_cstr_type" => if value.chars().count() <= 12 { Ok(()) } else { Err(format!("{table}.{column} holds at most 12 characters")) },
        "status_code" => if value.chars().count() <= 20 { Ok(()) } else { Err(format!("{table}.{column} holds at most 20 characters")) },
        "approval_user_name" | "rejected_by" => if value.chars().count() <= 255 { Ok(()) } else { Err(format!("{table}.{column} holds at most 255 characters")) },
        "discussion_value" => {
            if value.trim().is_empty() || value.chars().count() > 4000 { Err(format!("{table}.{column} takes 1 to 4000 characters")) } else { Ok(()) }
        }
        _ => match value.parse::<f64>() {
            Ok(n) if n.is_finite() && n >= 0.0 => Ok(()),
            _ => Err(format!("{table}.{column} takes a number of zero or more")),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_follow_the_column_types() {
        assert!(check_value("CHGTASK", "approval_date", Some("2026-11-21 08:00:00")).is_ok());
        assert!(check_value("CHGTASK", "approval_date", Some("21/11/2026")).is_err());
        assert!(check_value("CHGTASK", "ovr_remain_drtn", Some("16")).is_ok());
        assert!(check_value("CHGTASK", "ovr_remain_drtn", Some("-1")).is_err());
        assert!(check_value("TSDELEGATE", "active_flag", Some("Y")).is_ok());
        assert!(check_value("TSDELEGATE", "ts_delegate_user_id", None).is_err());
        assert!(check_value("DISCUSSION", "discussion_value", Some(" ")).is_err());
        assert!(check_value("CHGTASK", "held_date", None).is_ok());
    }

    #[test]
    fn every_parent_column_is_settable() {
        for table in STATUS_TABLES {
            assert!(matches!(table.plan, "P4"));
            for (column, _, _) in table.parents {
                assert!(table.columns.contains(column) || table.key.split_whitespace().any(|key| key == *column), "{}.{column}", table.name);
            }
        }
    }
}
