//! Reviewed writes of business data into a database beside the expected result users.
//!
//! One engine for every dialect. `evaluate` reads and checks everything and lists each row it
//! would insert, update or delete. `preview` runs it in a transaction that is always rolled back.
//! `commit` runs it again in one write transaction, compares its digest with the reviewed
//! Preview, applies the rows, reads them back and only then commits. Any difference, stale row,
//! checkout, open session or lost permission ends in a rollback with zero writes.
//!
//! open-session rule and the permission decision.
//!
//! and role rows an user adds (RSRC, RSRCRATE, RSRCROLE, ROLES, ROLERATE, ROLELIMIT) (`CORE_TABLES`) go through the
//! same engine only when the caller's `CoreGate` allows them: the workspace or server setting is on and the database
//! is one an administrator marked as a test database. Their keys come from NEXTKEY, their parents must exist in the
//! same project, and a few documented code values are checked. Every one of these rules is unverified until a capture
//! of writing the same rows on a disposable database.
//!
//! D3/D4 (gap audit item 12): the same engine also writes security and settings rows, the
//! tables in `ADMIN_TABLES`, each with its documented key and the only columns a change may set.
//! Those rows need the writing user to hold the Admin Superuser profile, except a user's own
//! settings rows. Stored credentials are never read, shown or written. The database login is the
//! real authority: the user named in a plan is checked and stamped, not authenticated (SAM
//! never reads passwords).

use crate::compat_business::{PROFILES, Profile};
pub mod dictionaries;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub type Row = BTreeMap<String, Option<String>>;

pub const MAX_CHANGES: usize = 5_000;
/// Columns the writer stamps itself. A reviewed change may not set them.
const MANAGED: [&str; 6] = [
    "create_date",
    "create_user",
    "update_date",
    "update_user",
    "delete_date",
    "delete_session_id",
];
/// Business tables that stay read-only: the database-computed summaries and Job Services state.
const NOT_WRITABLE: &[&str] = &[
    "SUMTASK",
    "SUMTASKSPREAD",
    "SUMTRSRC",
    "SUMPROJCOST",
    "TASKSUM",
    "TASKSUMFIN",
    "TRSRCSUM",
    "TRSRCSUMFN",
    "JOBSVC",
    "JOBRPT",
    "JOBLOG",
];
/// Tables whose single key column is allocated from NEXTKEY.
const ALLOCATED: &[&str] = &[
    "RPT", "RPTBATCH", "RPTGROUP", "FILTPROP", "GCHANGE", "PROCGROUP", "PROCITEM",
    "UDFCODE", "RSRCCURV", "RFOLIO", "RLFOLIO", "TRAKVIEW", "BASETYPE",
    // D7 and P4 (EPPM workspace, view, reject comment and delegate rows; gated route only).
    "DASHBOARD", "VIEWPREF", "DISCUSSION", "TSDELEGATE",
];
/// Parents before dependent rows. Deletes run in the reverse order.
const RANK: &[&str] = &[
    "RPTGROUP", "RPT", "RPTBATCH", "RPTLIST", "FILTPROP", "GCHANGE", "PROCGROUP", "PROCITEM",
    "UDFCODE", "RSRCCURV", "RFOLIO", "RLFOLIO", "ROLFOLIO", "RSRFOLIO", "TRAKVIEW", "BASETYPE",
    "RISKTYPE", "RISKCTRL", "PROJPROP", "RSRCPROP",
    // r11 dbdocs: dictionaries before the rows that point at them; a document before its assignments, an issue before its history,
    // a threshold before an issue it raised.
    "DOCCATG", "DOCSTAT", "MEMOTYPE", "ACCOUNT", "COSTTYPE", "THRSPARM", "FUNDSRC",
    // D2 core tables: roles before resources, resources and their rates before assignments, WBS
    // before activities, activities before their links and assignments.
    "ROLES", "ROLERATE", "ROLELIMIT", "RSRC", "RSRCRATE", "RSRCROLE",
    "PROJECT",
    "ACTVTYPE", "ACTVCODE", "PROJWBS", "WBSMEMO", "TASK", "TASKPRED", "TASKRSRC", "TASKMEMO", "TASKPROC", "PROJCOST", "TASKACTV",
    "WBSSTEP", "WBSBUDG", "BUDGCHNG", "TASKNOTE", "TASKFDBK", "PROJRISK", "TASKRISK", "DOCUMENT", "TASKDOC", "PROJFUND", "PROJTHRS", "PROJISSU", "ISSUHIST",
    // D7 parents before their share, link and data rows.
    "DASHBOARD", "VIEWPREF", "WORKSPACE", "DASHUSER", "VWPREFDASH", "VWPREFDATA", "VWPREFUSER", "USERWKSP",
    "TASKWKSP", "PROJWSRPT",
    // r11 dbcal: calendars first, field and code types before their values, values before assignments.
    "CALENDAR", "UDFTYPE", "UDFVALUE", "PCATTYPE", "PCATVAL", "PROJPCAT", "RCATTYPE", "RCATVAL", "RSRCRCAT",
    "ROLECATTYPE", "ROLECATVAL", "ROLERCAT",
];

/// A D2 core scheduling table. Keys and columns from the 22.12 schema (ppmSchema.xml) and
/// the XER export; each key is allocated from NEXTKEY as `TABLE.column` (unverified, as for the D5 tables).
#[derive(Debug, Serialize)]
pub struct CoreTable {
    pub name: &'static str,
    pub key: &'static str,
    /// Columns that must name an existing, not deleted parent row: (column, parent table, parent key). A value of
    /// `@new:N` names a row this plan inserts and is checked by that insert instead.
    pub parents: &'static [(&'static str, &'static str, &'static str)],
    /// Columns an insert must give.
    pub required: &'static [&'static str],
}

pub const CORE_TABLES: &[CoreTable] = &[
    CoreTable {
        name: "PROJWBS", key: "wbs_id",
        parents: &[("proj_id", "PROJECT", "proj_id"), ("parent_wbs_id", "PROJWBS", "wbs_id"), ("obs_id", "OBS", "obs_id")],
        required: &["proj_id", "wbs_short_name", "wbs_name"],
    },
    CoreTable {
        name: "TASK", key: "task_id",
        parents: &[("proj_id", "PROJECT", "proj_id"), ("wbs_id", "PROJWBS", "wbs_id"), ("clndr_id", "CALENDAR", "clndr_id")],
        required: &["proj_id", "wbs_id", "task_code", "task_name"],
    },
    CoreTable {
        name: "TASKPRED", key: "task_pred_id",
        parents: &[("task_id", "TASK", "task_id"), ("pred_task_id", "TASK", "task_id"), ("proj_id", "PROJECT", "proj_id"), ("pred_proj_id", "PROJECT", "proj_id")],
        required: &["task_id", "pred_task_id", "proj_id", "pred_proj_id", "pred_type"],
    },
    CoreTable {
        name: "TASKRSRC", key: "taskrsrc_id",
        parents: &[("task_id", "TASK", "task_id"), ("proj_id", "PROJECT", "proj_id"), ("rsrc_id", "RSRC", "rsrc_id"), ("wbs_id", "PROJWBS", "wbs_id")],
        required: &["task_id", "proj_id"],
    },
    // An activity notebook entry: The standard notes table, one row per activity and topic.
    CoreTable {
        name: "TASKMEMO", key: "memo_id",
        parents: &[("task_id", "TASK", "task_id"), ("proj_id", "PROJECT", "proj_id"), ("memo_type_id", "MEMOTYPE", "memo_type_id")],
        required: &["task_id", "proj_id", "memo_type_id", "task_memo"],
    },
    // r11 dbmatrix: the other activity and WBS data an user adds (steps, expenses, activity code assignments,
    // WBS notes, activity code types and values). Keys and columns from the 22.12 release SQLite database (tables read in
    // value for are refused by name until a live write shows them (PROOF-STEPS in evidence run11-dbmatrix).
    CoreTable {
        name: "TASKPROC", key: "proc_id",
        parents: &[("task_id", "TASK", "task_id"), ("proj_id", "PROJECT", "proj_id")],
        required: &["task_id", "proj_id", "proc_name"],
    },
    CoreTable {
        name: "PROJCOST", key: "cost_item_id",
        parents: &[("task_id", "TASK", "task_id"), ("proj_id", "PROJECT", "proj_id"), ("acct_id", "ACCOUNT", "acct_id")],
        required: &["proj_id", "task_id", "cost_name"],
    },
    CoreTable {
        name: "WBSMEMO", key: "wbs_memo_id",
        parents: &[("wbs_id", "PROJWBS", "wbs_id"), ("proj_id", "PROJECT", "proj_id"), ("memo_type_id", "MEMOTYPE", "memo_type_id")],
        required: &["wbs_id", "proj_id", "memo_type_id", "wbs_memo"],
    },
    CoreTable {
        name: "TASKACTV", key: "task_id actv_code_type_id",
        parents: &[("task_id", "TASK", "task_id"), ("actv_code_type_id", "ACTVTYPE", "actv_code_type_id"), ("actv_code_id", "ACTVCODE", "actv_code_id"), ("proj_id", "PROJECT", "proj_id")],
        required: &["task_id", "actv_code_type_id", "actv_code_id", "proj_id"],
    },
    CoreTable {
        name: "ACTVTYPE", key: "actv_code_type_id",
        parents: &[("proj_id", "PROJECT", "proj_id")],
        required: &["actv_code_type", "actv_code_type_scope"],
    },
    CoreTable {
        name: "ACTVCODE", key: "actv_code_id",
        parents: &[("actv_code_type_id", "ACTVTYPE", "actv_code_type_id"), ("parent_actv_code_id", "ACTVCODE", "actv_code_id")],
        required: &["actv_code_type_id", "actv_code_name", "short_name"],
    },
    // roles with a proficiency) and in the Roles window (a role, its prices and its limits). Keys, NOT NULL columns and
    // defaults from ppmSchema.xml 22.12 (the 26.4 PMDB keys agree); global data, so no project.
    CoreTable {
        name: "RSRC", key: "rsrc_id",
        parents: &[
            ("parent_rsrc_id", "RSRC", "rsrc_id"), ("clndr_id", "CALENDAR", "clndr_id"), ("role_id", "ROLES", "role_id"),
            ("curr_id", "CURRTYPE", "curr_id"), ("shift_id", "SHIFT", "shift_id"), ("unit_id", "UMEASURE", "unit_id"),
            ("user_id", "USERS", "user_id"), ("ts_approve_user_id", "USERS", "user_id"),
        ],
        required: &["rsrc_short_name", "rsrc_name"],
    },
    CoreTable {
        name: "RSRCRATE", key: "rsrc_rate_id",
        parents: &[("rsrc_id", "RSRC", "rsrc_id"), ("shift_period_id", "SHIFTPER", "shift_period_id")],
        required: &["rsrc_id"],
    },
    CoreTable {
        name: "RSRCROLE", key: "rsrc_id role_id",
        parents: &[("rsrc_id", "RSRC", "rsrc_id"), ("role_id", "ROLES", "role_id")],
        required: &["rsrc_id", "role_id"],
    },
    CoreTable {
        name: "ROLES", key: "role_id",
        parents: &[("parent_role_id", "ROLES", "role_id")],
        required: &["role_short_name", "role_name"],
    },
    CoreTable {
        name: "ROLERATE", key: "role_rate_id",
        parents: &[("role_id", "ROLES", "role_id")],
        required: &["role_id"],
    },
    CoreTable {
        name: "ROLELIMIT", key: "rolelimit_id",
        parents: &[("role_id", "ROLES", "role_id")],
        required: &["role_id"],
    },
    // r11 dbproj: a project, an EPS node (PROJECT.project_flag N) and a baseline (a project copy whose orig_proj_id names the
    // project it copies). The standard behaviour keeps a project's place in the EPS only in its root WBS element's parent (see `projects`).
    // Keys, columns and defaults from the 22.12 release and 25.12 SQLite databases and the 25.12 release's own new project (PS-0.xer).
    CoreTable {
        name: "PROJECT", key: "proj_id",
        parents: &[
            ("acct_id", "ACCOUNT", "acct_id"), ("clndr_id", "CALENDAR", "clndr_id"), ("base_type_id", "BASETYPE", "base_type_id"),
            ("orig_proj_id", "PROJECT", "proj_id"), ("sum_base_proj_id", "PROJECT", "proj_id"), ("source_proj_id", "PROJECT", "proj_id"),
            ("location_id", "LOCATION", "location_id"), ("fintmpl_id", "FINTMPL", "fintmpl_id"), ("checkout_user_id", "USERS", "user_id"),
        ],
        required: &["proj_short_name"],
    },
    // r11 dbdocs: issues, risks, work products and documents, thresholds and funding. Keys and columns from the 22.12 release and
    // 25.12 SQLite databases (evidence h2-dynver-db-20261122\orig); defaults and relations from the 22.12 sample's own rows
    // (evidence run11-dbdocs NOTES.md). The project notebook is WBSMEMO on the project's root WBS element (the standard behaviour has no PROJMEMO
    CoreTable {
        name: "PROJISSU", key: "issue_id",
        parents: &[
            ("proj_id", "PROJECT", "proj_id"), ("wbs_id", "PROJWBS", "wbs_id"), ("task_id", "TASK", "task_id"), ("rsrc_id", "RSRC", "rsrc_id"),
            ("obs_id", "OBS", "obs_id"), ("thresh_id", "PROJTHRS", "thresh_id"), ("thresh_parm_id", "THRSPARM", "thresh_parm_id"),
        ],
        required: &["proj_id", "wbs_id", "issue_name"],
    },
    // The issue's history text: one row per issue, keyed by the issue.
    CoreTable {
        name: "ISSUHIST", key: "issue_id",
        parents: &[("issue_id", "PROJISSU", "issue_id"), ("proj_id", "PROJECT", "proj_id")],
        required: &["issue_id", "proj_id"],
    },
    CoreTable {
        name: "PROJRISK", key: "risk_id",
        parents: &[("proj_id", "PROJECT", "proj_id"), ("risk_type_id", "RISKTYPE", "risk_type_id"), ("rsrc_id", "RSRC", "rsrc_id")],
        required: &["proj_id", "risk_name"],
    },
    CoreTable {
        name: "TASKRISK", key: "task_id risk_id",
        parents: &[("task_id", "TASK", "task_id"), ("risk_id", "PROJRISK", "risk_id"), ("proj_id", "PROJECT", "proj_id")],
        required: &["task_id", "risk_id", "proj_id"],
    },
    CoreTable {
        name: "RISKTYPE", key: "risk_type_id",
        parents: &[("parent_risk_type_id", "RISKTYPE", "risk_type_id")],
        required: &["risk_type"],
    },
    CoreTable {
        name: "DOCUMENT", key: "doc_id",
        parents: &[
            ("proj_id", "PROJECT", "proj_id"), ("parent_doc_id", "DOCUMENT", "doc_id"), ("doc_status_id", "DOCSTAT", "doc_status_id"),
            ("doc_catg_id", "DOCCATG", "doc_catg_id"),
        ],
        required: &["proj_id", "doc_name"],
    },
    CoreTable {
        name: "TASKDOC", key: "taskdoc_id",
        parents: &[("doc_id", "DOCUMENT", "doc_id"), ("proj_id", "PROJECT", "proj_id"), ("wbs_id", "PROJWBS", "wbs_id"), ("task_id", "TASK", "task_id")],
        required: &["doc_id", "proj_id"],
    },
    CoreTable {
        name: "DOCCATG", key: "doc_catg_id",
        parents: &[],
        required: &["doc_catg_name"],
    },
    CoreTable {
        name: "DOCSTAT", key: "doc_status_id",
        parents: &[],
        required: &["doc_status_code"],
    },
    CoreTable {
        name: "THRSPARM", key: "thresh_parm_id",
        parents: &[],
        required: &["thresh_parm_type", "thresh_parm_name", "thresh_field_name"],
    },
    CoreTable {
        name: "PROJTHRS", key: "thresh_id",
        parents: &[
            ("proj_id", "PROJECT", "proj_id"), ("wbs_id", "PROJWBS", "wbs_id"), ("thresh_parm_id", "THRSPARM", "thresh_parm_id"),
            ("obs_id", "OBS", "obs_id"),
        ],
        required: &["proj_id", "wbs_id", "thresh_parm_id"],
    },
    CoreTable {
        name: "FUNDSRC", key: "fund_id",
        parents: &[("parent_fund_id", "FUNDSRC", "fund_id")],
        required: &["fund_name"],
    },
    CoreTable {
        name: "PROJFUND", key: "proj_fund_id",
        parents: &[("fund_id", "FUNDSRC", "fund_id"), ("proj_id", "PROJECT", "proj_id")],
        required: &["fund_id", "proj_id"],
    },
    // Activity notes and feedback (one row per activity), WBS milestone steps, WBS budget rows and budget changes.
    CoreTable {
        name: "TASKNOTE", key: "task_id",
        parents: &[("task_id", "TASK", "task_id"), ("proj_id", "PROJECT", "proj_id")],
        required: &["task_id", "proj_id", "task_notes"],
    },
    CoreTable {
        name: "TASKFDBK", key: "task_id",
        parents: &[("task_id", "TASK", "task_id"), ("proj_id", "PROJECT", "proj_id")],
        required: &["task_id", "proj_id", "task_fdbk"],
    },
    CoreTable {
        name: "WBSSTEP", key: "wbs_step_id",
        parents: &[("wbs_id", "PROJWBS", "wbs_id"), ("proj_id", "PROJECT", "proj_id")],
        required: &["wbs_id", "proj_id", "step_name"],
    },
    CoreTable {
        name: "WBSBUDG", key: "wbs_budg_id",
        parents: &[("wbs_id", "PROJWBS", "wbs_id"), ("proj_id", "PROJECT", "proj_id")],
        required: &["wbs_id", "proj_id", "start_date"],
    },
    CoreTable {
        name: "BUDGCHNG", key: "budg_chng_id",
        parents: &[("wbs_id", "PROJWBS", "wbs_id"), ("proj_id", "PROJECT", "proj_id")],
        required: &["wbs_id", "proj_id", "chng_cost"],
    },
    // Global dictionaries the rows above (and notes and expenses) point at.
    CoreTable {
        name: "MEMOTYPE", key: "memo_type_id",
        parents: &[],
        required: &["memo_type"],
    },
    CoreTable {
        name: "ACCOUNT", key: "acct_id",
        parents: &[("parent_acct_id", "ACCOUNT", "acct_id")],
        required: &["acct_short_name", "acct_name"],
    },
    CoreTable {
        name: "COSTTYPE", key: "cost_type_id",
        parents: &[],
        required: &["cost_type"],
    },
    // r11 dbcal (`dictionaries.rs`): calendars, user-defined fields and the project, resource and role code dictionaries.
    // Keys and columns from the 22.12 release and 25.12 SQLite databases; composite keys are given in the change's key.
    CoreTable {
        name: "CALENDAR", key: "clndr_id",
        parents: &[("proj_id", "PROJECT", "proj_id"), ("base_clndr_id", "CALENDAR", "clndr_id")],
        required: &["clndr_name"],
    },
    CoreTable { name: "UDFTYPE", key: "udf_type_id", parents: &[], required: &["table_name", "udf_type_label", "logical_data_type"] },
    CoreTable {
        name: "UDFVALUE", key: "udf_type_id fk_id",
        parents: &[("udf_type_id", "UDFTYPE", "udf_type_id"), ("udf_code_id", "UDFCODE", "udf_code_id"), ("proj_id", "PROJECT", "proj_id")],
        required: &["udf_type_id", "fk_id"],
    },
    CoreTable { name: "PCATTYPE", key: "proj_catg_type_id", parents: &[], required: &["proj_catg_type"] },
    CoreTable {
        name: "PCATVAL", key: "proj_catg_id",
        parents: &[("proj_catg_type_id", "PCATTYPE", "proj_catg_type_id"), ("parent_proj_catg_id", "PCATVAL", "proj_catg_id")],
        required: &["proj_catg_type_id", "proj_catg_short_name"],
    },
    CoreTable {
        name: "PROJPCAT", key: "proj_id proj_catg_type_id",
        parents: &[("proj_id", "PROJECT", "proj_id"), ("proj_catg_type_id", "PCATTYPE", "proj_catg_type_id"), ("proj_catg_id", "PCATVAL", "proj_catg_id")],
        required: &["proj_id", "proj_catg_type_id", "proj_catg_id"],
    },
    CoreTable { name: "RCATTYPE", key: "rsrc_catg_type_id", parents: &[], required: &["rsrc_catg_type"] },
    CoreTable {
        name: "RCATVAL", key: "rsrc_catg_id",
        parents: &[("rsrc_catg_type_id", "RCATTYPE", "rsrc_catg_type_id"), ("parent_rsrc_catg_id", "RCATVAL", "rsrc_catg_id")],
        required: &["rsrc_catg_type_id", "rsrc_catg_short_name"],
    },
    CoreTable {
        name: "RSRCRCAT", key: "rsrc_id rsrc_catg_type_id",
        parents: &[("rsrc_id", "RSRC", "rsrc_id"), ("rsrc_catg_type_id", "RCATTYPE", "rsrc_catg_type_id"), ("rsrc_catg_id", "RCATVAL", "rsrc_catg_id")],
        required: &["rsrc_id", "rsrc_catg_type_id", "rsrc_catg_id"],
    },
    CoreTable { name: "ROLECATTYPE", key: "role_catg_type_id", parents: &[], required: &["role_catg_type"] },
    CoreTable {
        name: "ROLECATVAL", key: "role_catg_id",
        parents: &[("role_catg_type_id", "ROLECATTYPE", "role_catg_type_id"), ("parent_role_catg_id", "ROLECATVAL", "role_catg_id")],
        required: &["role_catg_type_id", "role_catg_short_name"],
    },
    CoreTable {
        name: "ROLERCAT", key: "role_id role_catg_type_id",
        parents: &[("role_id", "ROLES", "role_id"), ("role_catg_type_id", "ROLECATTYPE", "role_catg_type_id"), ("role_catg_id", "ROLECATVAL", "role_catg_id")],
        required: &["role_id", "role_catg_type_id", "role_catg_id"],
    },
];

/// Columns itself writes on a new row although the schema lets them be NULL (or gives a database default that differs
/// from the standard), so a row SAM adds reads in like one added. Evidence: the public XER corpus of real the standard behaviour exports
/// the schema default N, def_qty_per_hr 1 1,965, cost_qty_type QT_Hour 1,960, auto_compute_act_flag N 1,920, a guid on
/// 1,949; every resource-role row proficiency 3) and ppmSchema.xml 22.12 (ROLERATE max_qty_per_hr default 1). A guid is
/// written for every core table that has one: The standard behaviour gives every activity, WBS element, assignment and resource a guid.
const COMPAT_WRITES: &[(&str, &[&str])] = &[
    ("RSRC", &["rsrc_type", "active_flag", "auto_compute_act_flag", "ot_flag", "def_cost_qty_link_flag", "def_qty_per_hr", "cost_qty_type"]),
    // dates come from sam-commands (complete_new_activities), which can do calendar arithmetic.
    (
        "TASK",
        &[
            "wbs_id", "task_name", "task_type", "duration_type", "complete_pct_type", "priority_type", "est_wt", "phys_complete_pct", "act_work_qty",
            "remain_work_qty", "target_work_qty", "target_equip_qty", "act_equip_qty", "remain_equip_qty", "act_this_per_work_qty",
            "act_this_per_equip_qty",
        ],
),
    (
        "PROJWBS",
        &[
            "parent_wbs_id", "wbs_name", "obs_id", "seq_num", "est_wt", "proj_node_flag", "sum_data_flag", "status_code", "ev_user_pct", "ev_etc_user_value",
            "orig_cost", "indep_remain_total_cost", "ev_compute_type", "ev_etc_compute_type",
        ],
),
    // Resource): ppmSchema gives most of these a database default or none (rsrc_type defaults to RT_Labor, cost_qty_link_flag
    // to N), so a row with only its required columns would differ from the standard.
    (
        "TASKRSRC",
        &[
            "cost_qty_link_flag", "rollup_dates_flag", "rate_type", "rsrc_type", "cost_per_qty_source_type", "ts_pend_act_end_flag",
            "target_qty_per_hr", "remain_qty_per_hr", "cost_per_qty", "target_qty", "remain_qty", "target_cost", "remain_cost",
            "act_reg_qty", "act_ot_qty", "act_reg_cost", "act_ot_cost", "act_this_per_cost", "act_this_per_qty",
            "target_lag_drtn_hr_cnt", "relag_drtn_hr_cnt", "target_start_date", "target_end_date", "restart_date", "reend_date",
        ],
),
    // A new step and a new expense: an unfinished step of weight 1, an expense
    // with no cost yet.
    ("TASKPROC", &["seq_num", "complete_flag", "proc_wt", "complete_pct"]),
    ("PROJCOST", &["act_cost", "remain_cost", "target_cost", "auto_compute_act_flag"]),
    ("RSRCRATE", &["start_date", "max_qty_per_hr", "cost_per_qty"]),
    ("RSRCROLE", &["skill_level"]),
    ("ROLES", &["def_cost_qty_link_flag", "cost_qty_type"]),
    ("ROLERATE", &["start_date", "max_qty_per_hr", "cost_per_qty"]),
    ("ROLELIMIT", &["start_date"]),
    // r11 dbdocs: an issue is
    // Open at Normal priority, dated and raised by its writer; a document is local, not a deliverable, dated and numbered; a
    // document assignment names its WBS element; a threshold is enabled at Normal priority on a WBS element; a funding row
    // starts at no cost and no weight; a step or budget row starts unfinished or at no cost.
    ("PROJISSU", &["priority_type", "status_code", "add_date", "add_by_name"]),
    ("PROJRISK", &["status_code", "risk_to_type"]),
    ("DOCUMENT", &["deliv_flag", "doc_mgmt_type", "doc_date", "doc_seq_num"]),
    ("TASKDOC", &["wp_flag", "wbs_id"]),
    ("PROJTHRS", &["status_code", "priority_type", "thresh_type"]),
    ("PROJFUND", &["fund_cost", "fund_wt"]),
    ("FUNDSRC", &["seq_num"]),
    ("DOCCATG", &["seq_num"]),
    ("DOCSTAT", &["seq_num"]),
    ("RISKTYPE", &["seq_num"]),
    ("COSTTYPE", &["seq_num"]),
    // r11 dbproj: a new project or EPS node as the 25.12 release writes it.
    (
        "PROJECT",
        &[
            "fy_start_month_num", "rsrc_self_add_flag", "allow_complete_flag", "rsrc_multi_assign_flag", "checkout_flag", "project_flag",
            "step_complete_flag", "cost_qty_recalc_flag", "batch_sum_flag", "name_sep_char", "def_complete_pct_type", "clndr_id",
            "task_code_base", "task_code_step", "priority_num", "wbs_max_sum_level", "strgy_priority_num", "critical_drtn_hr_cnt",
            "def_cost_per_qty", "last_recalc_date", "plan_start_date", "add_date", "def_duration_type", "task_code_prefix", "def_qty_type",
            "add_by_name", "def_rate_type", "add_act_remain_flag", "act_this_per_link_flag", "def_task_type", "act_pct_link_flag",
            "critical_path_type", "task_code_prefix_flag", "def_rollup_dates_flag", "use_project_baseline_flag", "rem_target_link_flag",
            "reset_planned_flag", "allow_neg_act_flag", "sum_assign_level", "fintmpl_id",
        ],
),
    ("MEMOTYPE", &["seq_num", "eps_flag", "proj_flag", "wbs_flag", "task_flag"]),
    ("ACCOUNT", &["acct_seq_num"]),
    ("WBSSTEP", &["seq_num", "complete_flag", "step_wt"]),
    ("WBSBUDG", &["spend_cost", "benefit_cost"]),
    // r11 dbcal: a new calendar is a global, 8-hour, Monday to Friday
    // calendar; a new field is named user_field_<id>; a new code type is last in its sequence, 20 characters long, not secure.
    ("CALENDAR", &["default_flag", "clndr_type", "day_hr_cnt", "week_hr_cnt", "month_hr_cnt", "year_hr_cnt", "rsrc_private", "last_chng_date", "clndr_data"]),
    ("UDFTYPE", &["udf_type_name", "super_flag"]),
    ("UDFVALUE", &["proj_id"]),
    ("PCATTYPE", &["seq_num", "super_flag", "proj_catg_short_len"]),
    ("PCATVAL", &["seq_num"]),
    ("RCATTYPE", &["seq_num", "super_flag", "rsrc_catg_short_len"]),
    ("RCATVAL", &["seq_num"]),
    ("ROLECATTYPE", &["seq_num", "super_flag", "role_catg_short_len"]),
    ("ROLECATVAL", &["seq_num"]),
];

fn compat_writes(table: &str, column: &str) -> bool {
    column == "guid" || COMPAT_WRITES.iter().any(|(t, columns)| *t == table && columns.contains(&column))
}

/// memo columns: notebook and note text the standard behaviour keeps as HTML in a binary column (BLOB on the database, a binary type on SQL
/// Server, BLOB on SQLite). These are the only binary columns SAM writes; every other binary payload stays refused.
/// A row carries the memo as its HTML text everywhere (Preview, base row, stored comparison); the dialect turns the
/// text into bytes on a write and the bytes back into text on a read.
pub const MEMO_COLUMNS: &[(&str, &str)] = &[
    ("TASKMEMO", "task_memo"),
    ("WBSMEMO", "wbs_memo"),
    // r11 dbcal: The standard CalendarData text, which SAM already reads from this column.
    ("CALENDAR", "clndr_data"),
    ("PROJMEMO", "proj_memo"),
    ("TASKNOTE", "task_notes"),
    ("TASKFDBK", "task_fdbk"),
    ("RSRC", "rsrc_notes"),
    // r11 dbdocs: the text columns of issues, risks, documents, funding sources and cost accounts (HTML kept in a binary column).
    ("PROJISSU", "issue_notes"),
    ("ISSUHIST", "issue_history"),
    ("PROJRISK", "risk_descr"),
    ("DOCUMENT", "doc_content"),
    ("FUNDSRC", "fund_descr"),
    ("ACCOUNT", "acct_descr"),
];

/// Core tables whose key is the parent's key (one row per parent), so SAM never allocates it from NEXTKEY: the caller gives it.
const GIVEN_KEY: &[&str] = &["ISSUHIST", "TASKNOTE", "TASKFDBK"];

pub fn memo_column(table: &str, column: &str) -> bool {
    MEMO_COLUMNS.iter().any(|(t, c)| t.eq_ignore_ascii_case(table) && c.eq_ignore_ascii_case(column))
}

/// The bytes the standard behaviour holds for a memo: the HTML text as UTF-8 (the encoding SAM already reads the standard text BLOBs in, such as
/// CALENDAR.clndr_data). Unverified against a standard-written memo (reference cases); a NUL character is refused.
pub fn memo_bytes(table: &str, column: &str, text: &str) -> Result<Vec<u8>, String> {
    if text.contains('\0') {
        return Err(format!("{table}.{column}: a memo cannot hold a NUL character"));
    }
    Ok(text.as_bytes().to_vec())
}

/// The text of a stored memo. UTF-8 (a leading byte-order mark is dropped) or UTF-16 with a byte-order mark; any other
/// bytes are refused rather than guessed.
pub fn memo_text(table: &str, column: &str, bytes: &[u8]) -> Result<String, String> {
    let bad = || format!("{table}.{column}: the stored memo is not text in an encoding SAM reads");
    let utf16 = |rest: &[u8], big: bool| -> Result<String, String> {
        if rest.len() % 2 != 0 {
            return Err(bad());
        }
        let units: Vec<u16> = rest.chunks_exact(2).map(|p| if big { u16::from_be_bytes([p[0], p[1]]) } else { u16::from_le_bytes([p[0], p[1]]) }).collect();
        String::from_utf16(&units).map_err(|_| bad())
    };
    match bytes {
        [0xFF, 0xFE, rest @ ..] => utf16(rest, false),
        [0xFE, 0xFF, rest @ ..] => utf16(rest, true),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8(rest.to_vec()).map_err(|_| bad()),
        _ => String::from_utf8(bytes.to_vec()).map_err(|_| bad()),
    }
}

pub fn core_table(table: &str) -> Option<&'static CoreTable> {
    CORE_TABLES.iter().find(|core| core.name == table)
}

/// What the caller decided about D2 core-table writes for this database. The writer never
/// reads the setting itself: the command layer reads the workspace's or server's setting and the database's test
/// fingerprint and passes the answer, and both Preview and Commit refuse core rows when it is not `allowed`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CoreGate {
    pub allowed: bool,
    /// The marked test database's fingerprint, bound into the Preview's digest.
    pub database: String,
}

impl CoreGate {
    /// Core tables refused: the default for every caller that does not check the setting.
    pub fn off() -> Self {
        Self::default()
    }
}

fn check_core_value(table: &str, column: &str, value: Option<&str>) -> Result<(), String> {
    let Some(value) = value else { return Ok(()) };
    let one_of = |allowed: &[&str]| {
        if allowed.contains(&value) { Ok(()) } else { Err(format!("{table}.{column} takes one of {}", allowed.join(", "))) }
    };
    let limit = |max: usize| {
        if value.chars().count() > max { Err(format!("{table}.{column} holds at most {max} characters")) } else { Ok(()) }
    };
    let number = || match value.parse::<f64>() {
        Ok(n) if n.is_finite() => Ok(()),
        _ => Err(format!("{table}.{column} takes a number")),
    };
    match (table, column) {
        ("TASK", "task_type") => one_of(&["TT_Task", "TT_Rsrc", "TT_LOE", "TT_Mile", "TT_FinMile", "TT_WBS"]),
        ("TASK", "status_code") => one_of(&["TK_NotStart", "TK_Active", "TK_Complete"]),
        ("TASK", "duration_type") => one_of(&["DT_FixedDrtn", "DT_FixedQty", "DT_FixedDUR2", "DT_FixedRate"]),
        ("TASK", "complete_pct_type") => one_of(&["CP_Drtn", "CP_Units", "CP_Phys"]),
        ("TASK", "task_code") | ("PROJWBS", "wbs_short_name") => limit(40).and_then(|()| {
            if value.trim().is_empty() { Err(format!("{table}.{column} cannot be blank")) } else { Ok(()) }
        }),
        ("TASK", "task_name") => limit(120),
        // r11 dbcal: the calendar text is checked as a whole (`dictionaries::check`), which is longer than a text column's limit.
        ("CALENDAR", "clndr_data") => Ok(()),
        ("CALENDAR", "clndr_type") => one_of(&["CA_Base", "CA_Project", "CA_Rsrc"]),
        ("UDFVALUE", "udf_number") => number(),
        ("PROJWBS", "wbs_name") => limit(100),
        ("TASKPRED", "pred_type") => one_of(&["PR_FS", "PR_SS", "PR_FF", "PR_SF"]),
        ("TASKRSRC", "rate_type") => one_of(&["COST_PER_QTY", "COST_PER_QTY2", "COST_PER_QTY3", "COST_PER_QTY4", "COST_PER_QTY5"]),
        // Resources and roles.
        ("RSRC", "rsrc_type") => one_of(&["RT_Labor", "RT_Equip", "RT_Mat"]),
        ("RSRC" | "ROLES", "cost_qty_type") => one_of(&["QT_Hour", "QT_Day", "QT_Week", "QT_Month", "QT_Year"]),
        ("RSRC", "rsrc_short_name" | "rsrc_name") | ("ROLES", "role_short_name" | "role_name") => {
            let max = match column {
                "role_short_name" => 40,
                "role_name" => 100,
                _ => 255,
            };
            limit(max).and_then(|()| if value.trim().is_empty() { Err(format!("{table}.{column} cannot be blank")) } else { Ok(()) })
        }
        ("RSRCROLE", "skill_level") => match value.parse::<i64>() {
            Ok(1..=5) => Ok(()),
            _ => Err(format!("{table}.{column} takes a proficiency from 1 to 5")),
        },
        // r11 dbdocs: issues, risks, documents, thresholds, funding, steps, budgets (the 22.12 release and 25.12 code values: the sample
        // database rows and the risk columns SAM already reads).
        ("PROJISSU" | "PROJTHRS", "priority_type") => one_of(&["PT_Top", "PT_High", "PT_Normal", "PT_Low", "PT_Lowest"]),
        ("PROJISSU", "status_code") => one_of(&["IS_Open", "IS_Closed", "IS_On_Hold"]),
        ("PROJISSU", "issue_name") => limit(100).and_then(|()| if value.trim().is_empty() { Err(format!("{table}.{column} cannot be blank")) } else { Ok(()) }),
        ("PROJISSU", "add_by_name") => limit(255),
        ("PROJISSU", "issue_value" | "lo_parm_value" | "hi_parm_value") | ("PROJTHRS", "lo_parm_value" | "hi_parm_value") => number(),
        ("PROJRISK", "status_code") => one_of(&["RS_Propose", "RS_Open", "RS_Active", "RS_Reject", "RS_Manage", "RS_Impact"]),
        ("PROJRISK", "risk_to_type") => one_of(&["RT_Threat", "RT_Opport"]),
        ("PROJRISK", "response_type") => {
            one_of(&["RP_Avoid", "RP_Trans", "RP_Transfer", "RP_Reduce", "RP_Accept", "RP_Exploit", "RP_Facil", "RP_Enhance", "RP_Reject"])
        }
        ("PROJRISK", "pre_rsp_prblty" | "pre_rsp_schd_prblty" | "pre_rsp_cost_prblty" | "post_rsp_prblty" | "post_rsp_schd_prblty" | "post_rsp_cost_prblty") => {
            one_of(&["VL", "L", "M", "H", "VH"])
        }
        ("PROJRISK", "risk_name") => limit(200).and_then(|()| if value.trim().is_empty() { Err(format!("{table}.{column} cannot be blank")) } else { Ok(()) }),
        ("PROJRISK", "risk_code") => limit(40).and_then(|()| if value.trim().is_empty() { Err(format!("{table}.{column} cannot be blank")) } else { Ok(()) }),
        ("DOCUMENT", "doc_name") => limit(120).and_then(|()| if value.trim().is_empty() { Err(format!("{table}.{column} cannot be blank")) } else { Ok(()) }),
        ("DOCUMENT", "doc_short_name") => limit(32),
        ("DOCUMENT", "version_name") => limit(20),
        ("DOCUMENT", "doc_mgmt_type") => limit(10),
        ("DOCUMENT", "private_loc" | "public_loc") => limit(4000),
        ("DOCCATG", "doc_catg_name") => limit(100).and_then(|()| if value.trim().is_empty() { Err(format!("{table}.{column} cannot be blank")) } else { Ok(()) }),
        ("DOCSTAT", "doc_status_code") => limit(36).and_then(|()| if value.trim().is_empty() { Err(format!("{table}.{column} cannot be blank")) } else { Ok(()) }),
        ("RISKTYPE", "risk_type") => limit(40).and_then(|()| if value.trim().is_empty() { Err(format!("{table}.{column} cannot be blank")) } else { Ok(()) }),
        ("MEMOTYPE", "memo_type") => limit(40).and_then(|()| if value.trim().is_empty() { Err(format!("{table}.{column} cannot be blank")) } else { Ok(()) }),
        ("COSTTYPE", "cost_type") => limit(40).and_then(|()| if value.trim().is_empty() { Err(format!("{table}.{column} cannot be blank")) } else { Ok(()) }),
        ("ACCOUNT", "acct_short_name") => limit(40).and_then(|()| if value.trim().is_empty() { Err(format!("{table}.{column} cannot be blank")) } else { Ok(()) }),
        ("ACCOUNT", "acct_name") => limit(100),
        ("FUNDSRC", "fund_name") => limit(100).and_then(|()| if value.trim().is_empty() { Err(format!("{table}.{column} cannot be blank")) } else { Ok(()) }),
        ("THRSPARM", "thresh_parm_type") => one_of(&["TH_Money", "TH_Percent", "TH_Ratio", "TH_Drtn"]),
        ("PROJTHRS", "status_code") => one_of(&["TS_Enable", "TS_Disable"]),
        ("PROJTHRS", "thresh_type") => one_of(&["TM_WBS", "TM_Task"]),
        ("PROJTHRS", "window_start" | "window_end") => limit(50),
        ("BUDGCHNG", "status_code") => one_of(&["BC_Approved", "BC_Pending", "BC_Rejected"]),
        ("WBSSTEP", "step_name") => limit(120).and_then(|()| if value.trim().is_empty() { Err(format!("{table}.{column} cannot be blank")) } else { Ok(()) }),
        ("PROJFUND", "fund_wt") | ("WBSSTEP", "step_wt") => number(),
        (_, "doc_seq_num" | "acct_seq_num") => match value.parse::<i64>() {
            Ok(n) if n >= 0 => Ok(()),
            _ => Err(format!("{table}.{column} takes a whole number")),
        },
        // r11 dbproj: projects and EPS nodes (the 25.12 release code values, XER).
        ("PROJECT", "proj_short_name") => limit(40).and_then(|()| {
            if value.trim().is_empty() { Err(format!("{table}.{column} cannot be blank")) } else { Ok(()) }
        }),
        ("PROJECT", "name_sep_char") => limit(2),
        ("PROJECT", "def_task_type") => one_of(&["TT_Task", "TT_Rsrc", "TT_LOE", "TT_Mile", "TT_FinMile"]),
        ("PROJECT", "def_duration_type") => one_of(&["DT_FixedDrtn", "DT_FixedQty", "DT_FixedDUR2", "DT_FixedRate"]),
        ("PROJECT", "def_complete_pct_type") => one_of(&["CP_Drtn", "CP_Units", "CP_Phys"]),
        ("PROJECT", "critical_path_type") => one_of(&["CT_TotFloat", "CT_DrivPath"]),
        ("PROJECT", "def_rate_type") => one_of(&["COST_PER_QTY", "COST_PER_QTY2", "COST_PER_QTY3", "COST_PER_QTY4", "COST_PER_QTY5"]),
        ("PROJECT", "def_qty_type") => one_of(&["QT_Hour", "QT_Day", "QT_Week", "QT_Month", "QT_Year"]),
        ("PROJECT", "fy_start_month_num") => match value.parse::<i64>() {
            Ok(1..=12) => Ok(()),
            _ => Err(format!("{table}.{column} takes a month from 1 to 12")),
        },
        ("PROJECT", "priority_num" | "strgy_priority_num" | "task_code_base" | "task_code_step" | "wbs_max_sum_level") => match value.parse::<i64>() {
            Ok(n) if n >= 0 => Ok(()),
            _ => Err(format!("{table}.{column} takes a whole number")),
        },
        (_, "rsrc_seq_num" | "seq_num") => match value.parse::<i64>() {
            Ok(n) if n >= 0 => Ok(()),
            _ => Err(format!("{table}.{column} takes a whole number")),
        },
        (_, c) if (c.starts_with("cost_per_qty") && c != "cost_per_qty_source_type") || c == "ot_factor" => number(),
        (_, c) if c.ends_with("_flag") => one_of(&["Y", "N"]),
        (_, c) if c.ends_with("_hr_cnt") || c.ends_with("_qty") || c.ends_with("_cost") || c.ends_with("_pct") || c.ends_with("_qty_per_hr") => number(),
        (_, c) if c.ends_with("_date") => {
            const SHAPE: &[u8] = b"dddd-dd-dd dd:dd";
            let bytes = value.as_bytes();
            let shaped = bytes.len() >= SHAPE.len()
                && bytes.iter().zip(SHAPE).all(|(b, s)| if *s == b'd' { b.is_ascii_digit() } else { b == s });
            if shaped { Ok(()) } else { Err(format!("{table}.{column} takes a date YYYY-MM-DD HH:MM")) }
        }
        _ => limit(4000),
    }
}

/// D2 checks of one core row: the gate, required columns, code values, parents in the same project, no second
/// activity ID in a project and no second relationship between the same two activities. Values that name a row
/// this plan inserts (`@new:N`) are checked by that row.
fn check_core(schema: &mut Schema<'_>, core: &CoreTable, change: &Change, values: &Row) -> Result<(), String> {
    let table = core.name;
    // A composite key (RSRCROLE) is given in the change's key, which may also name a row this plan inserts.
    let original = |name: &str| change.values.get(name).or_else(|| change.key.get(name)).and_then(Option::as_deref);
    let is_new = |name: &str| original(name).is_some_and(|v| v.starts_with(NEW_KEY));
    if change.operation == Operation::Insert {
        if let Some(missing) = core.required.iter().find(|name| values.get(**name).and_then(Option::as_deref).is_none_or(str::is_empty)) {
            return Err(format!("{table}: an insert gives {missing}"));
        }
    }
    for (name, value) in values {
        check_core_value(table, name, value.as_deref())?;
    }
    // A project's (or EPS node's) root WBS element, as added now or as stored.
    let root_node = table == "PROJWBS"
        && (values.get("proj_node_flag").and_then(Option::as_deref) == Some("Y")
            || (change.operation != Operation::Insert
                && schema.select("PROJWBS", &change.key)?.first().is_some_and(|row| row.get("proj_node_flag").and_then(Option::as_deref) == Some("Y"))));
    for (column, parent, parent_key) in core.parents {
        let Some(Some(value)) = values.get(*column) else { continue };
        if is_new(*column) || value.is_empty() {
            continue;
        }
        let rows = schema.select(parent, &key([(*parent_key, value.as_str())]))?;
        let [row] = rows.as_slice() else {
            return Err(format!("{table}.{column} {value} names no {parent} row. Nothing was written."));
        };
        if !live(row) {
            return Err(format!("{table}.{column} {value} names a deleted {parent} row. Nothing was written."));
        }
        // A WBS element or activity a row names must be in the row's own project.
        // A project's root WBS element hangs under an EPS node of another project (`projects::check_plan` checks that place).
        let same_project = matches!((table, *parent), ("TASK", "PROJWBS") | ("TASKRSRC", "TASK") | ("TASKRSRC", "PROJWBS"))
            || (table == "PROJWBS" && *parent == "PROJWBS" && !root_node)
            || (table == "TASKPRED" && *column == "task_id")
            // r11 dbdocs: the rows of a project's activities, WBS elements, issues, risks and documents name parents of that project.
            || matches!(
                (table, *parent),
                ("TASKMEMO" | "TASKPROC" | "PROJCOST" | "TASKACTV" | "TASKNOTE" | "TASKFDBK" | "TASKDOC" | "TASKRISK" | "PROJISSU", "TASK")
                    | ("WBSMEMO" | "WBSSTEP" | "WBSBUDG" | "BUDGCHNG" | "TASKDOC" | "PROJISSU" | "PROJTHRS", "PROJWBS")
                    | ("TASKDOC" | "DOCUMENT", "DOCUMENT")
                    | ("TASKRISK", "PROJRISK")
                    | ("ISSUHIST", "PROJISSU")
                    | ("PROJISSU", "PROJTHRS")
);
        if same_project && let (Some(Some(own)), Some(Some(theirs))) = (values.get("proj_id"), row.get("proj_id")) && own != theirs {
            return Err(format!("{table}.{column} {value} belongs to project {theirs}, not {own}. Nothing was written."));
        }
    }
    if change.operation == Operation::Insert {
        let pair = |a: &str, b: &str| -> Option<Row> {
            match (values.get(a).cloned().flatten(), values.get(b).cloned().flatten()) {
                (Some(x), Some(y)) if !is_new(a) && !is_new(b) => Some(key([(a, x.as_str()), (b, y.as_str())])),
                _ => None,
            }
        };
        let single = |a: &str| -> Option<Row> {
            values.get(a).cloned().flatten().filter(|_| !is_new(a)).map(|x| key([(a, x.as_str())]))
        };
        let duplicate = match table {
            "TASK" => pair("proj_id", "task_code").map(|k| (k, "an activity with this ID in the project")),
            "TASKPRED" => pair("task_id", "pred_task_id").map(|k| (k, "a relationship between these two activities")),
            "PROJWBS" if !root_node => pair("parent_wbs_id", "wbs_short_name").map(|k| (k, "a WBS element with this code under the same parent")),
            // The standard behaviour keeps resource and role IDs unique across the database, and one price or limit row per effective date.
            "RSRC" => single("rsrc_short_name").map(|k| (k, "a resource with this ID")),
            "ROLES" => single("role_short_name").map(|k| (k, "a role with this ID")),
            "RSRCRATE" => pair("rsrc_id", "start_date").map(|k| (k, "a price row of this resource with this effective date")),
            "ROLERATE" => pair("role_id", "start_date").map(|k| (k, "a price row of this role with this effective date")),
            "ROLELIMIT" => pair("role_id", "start_date").map(|k| (k, "a limit row of this role with this effective date")),
            // r11 dbdocs: The standard behaviour keeps risk IDs unique in a project, cost account IDs unique, and one funding row per source and project.
            "PROJRISK" => pair("proj_id", "risk_code").map(|k| (k, "a risk with this ID in the project")),
            "ACCOUNT" => single("acct_short_name").map(|k| (k, "a cost account with this ID")),
            "PROJFUND" => pair("proj_id", "fund_id").map(|k| (k, "a funding row of this source in the project")),
            _ => None,
        };
        if let Some((by, what)) = duplicate {
            let live = schema.select(table, &by)?.into_iter().filter(|row| live(row)).count();
            if live > 0 {
                return Err(format!("{table}: there is already {what}. Nothing was written."));
            }
        }
        if table == "TASKPRED" && values.get("task_id") == values.get("pred_task_id") && !is_new("task_id") {
            return Err("TASKPRED: an activity cannot be its own predecessor. Nothing was written.".into());
        }
    }
    check_dbdocs(schema, table, change, values, &is_new)?;
    projects::check_row(schema, change, values)
}

/// r11 dbdocs: the relations the standard windows enforce on notes, document assignments and thresholds. A notebook topic is offered
/// only where its flags say (an activity topic on an activity, a project topic on the project's root WBS element, a WBS topic
/// on any other WBS element); a document assignment names a WBS element or an activity; a threshold watches what its
/// parameter is defined for (THRSPARM.wbs_flag, task_flag).
fn check_dbdocs(schema: &mut Schema<'_>, table: &str, change: &Change, values: &Row, is_new: &dyn Fn(&str) -> bool) -> Result<(), String> {
    let given = |name: &str| values.get(name).cloned().flatten().filter(|v| !v.is_empty());
    let live_row = |schema: &mut Schema<'_>, parent: &str, column: &str, id: &str| -> Result<Option<Row>, String> {
        Ok(schema.select(parent, &key([(column, id)]))?.into_iter().find(|row| live(row)))
    };
    let insert = change.operation == Operation::Insert;
    match table {
        "TASKMEMO" | "WBSMEMO" => {
            let Some(topic) = given("memo_type_id").filter(|_| !is_new("memo_type_id")) else { return Ok(()) };
            let Some(topic_row) = live_row(schema, "MEMOTYPE", "memo_type_id", &topic)? else { return Ok(()) };
            // A database whose topics carry no such flag column is not judged by it.
            let flag = |name: &str| !topic_row.contains_key(name) || topic_row.get(name).and_then(Option::as_deref) == Some("Y");
            if table == "TASKMEMO" {
                if !flag("task_flag") {
                    return Err(format!("TASKMEMO.memo_type_id {topic} is not a notebook topic for activities (MEMOTYPE.task_flag). Nothing was written."));
                }
            } else if let Some(wbs) = given("wbs_id").filter(|_| !is_new("wbs_id")) {
                let root = live_row(schema, "PROJWBS", "wbs_id", &wbs)?
.is_some_and(|row| row.get("proj_node_flag").and_then(Option::as_deref) == Some("Y"));
                // The root of an EPS node (r11 dbproj) takes the topics marked for EPS nodes.
                let eps = root && {
                    let proj = live_row(schema, "PROJWBS", "wbs_id", &wbs)?.and_then(|row| row.get("proj_id").cloned().flatten()).unwrap_or_default();
                    live_row(schema, "PROJECT", "proj_id", &proj)?.is_some_and(|row| row.get("project_flag").and_then(Option::as_deref) == Some("N"))
                };
                if root && eps && !flag("eps_flag") {
                    return Err(format!("WBSMEMO.memo_type_id {topic} is not a notebook topic for EPS nodes (MEMOTYPE.eps_flag), and WBS element {wbs} is the node's root. Nothing was written."));
                }
                if root && !eps && !flag("proj_flag") {
                    return Err(format!("WBSMEMO.memo_type_id {topic} is not a notebook topic for projects (MEMOTYPE.proj_flag), and WBS element {wbs} is the project's root. Nothing was written."));
                }
                if !root && !flag("wbs_flag") {
                    return Err(format!("WBSMEMO.memo_type_id {topic} is not a notebook topic for WBS elements (MEMOTYPE.wbs_flag). Nothing was written."));
                }
            }
        }
        "TASKDOC" if insert => {
            if given("wbs_id").is_none() && given("task_id").is_none() && !is_new("wbs_id") && !is_new("task_id") {
                return Err("TASKDOC: a document assignment names a WBS element or an activity (wbs_id or task_id). Nothing was written.".into());
            }
        }
        "PROJTHRS" => {
            let (Some(parm), Some(kind)) = (given("thresh_parm_id").filter(|_| !is_new("thresh_parm_id")), given("thresh_type")) else { return Ok(()) };
            if let Some(row) = live_row(schema, "THRSPARM", "thresh_parm_id", &parm)? {
                let column = if kind == "TM_WBS" { "wbs_flag" } else { "task_flag" };
                if row.get(column).and_then(Option::as_deref) != Some("Y") {
                    return Err(format!("PROJTHRS: threshold parameter {parm} is not defined for {} (THRSPARM.{column}). Nothing was written.", if kind == "TM_WBS" { "WBS elements" } else { "activities" }));
                }
            }
        }
        _ => {}
    }
    Ok(())
}
/// The values itself gives a new core row, so a plan (or a user's write) never has to supply internals.
/// Exactly the columns this database declares NOT NULL with no database default (read from the live schema:
/// `Column::required`) that the plan left out are filled. Sources, in order: a rule that follows the row's place in
/// the tree (a WBS element's OBS node comes from its parent, else the project's root WBS element; an activity's
/// calendar from its project); the values the 25.12 release writes for a new project; for a
/// WBS element, the same column of the project's root WBS row. A required column none of these covers is refused
/// together with the others, by name, before anything is written.
///
/// of a new resource, role, price, limit or resource role, and an assignment of a resource or activity this same plan adds
/// (`earlier`: the rows already evaluated) takes its values from that row as reviewed.
#[allow(clippy::too_many_arguments)]
fn fill_core_defaults(
    schema: &mut Schema<'_>,
    core: &CoreTable,
    change: &Change,
    plan: &Plan,
    key_value: &str,
    columns: &[Column],
    values: &mut Row,
    earlier: &[RowPlan],
) -> Result<(), String> {
    let table = core.name;
    let original = |name: &str| change.values.get(name).or_else(|| change.key.get(name)).and_then(Option::as_deref);
    let text = |values: &Row, name: &str| values.get(name).cloned().flatten().filter(|v| !v.is_empty());
    let existing = |values: &Row, name: &str| text(values, name).filter(|_| original(name).is_some_and(|v| !v.starts_with(NEW_KEY)));
    // The required columns the plan left out, and the nullable ones itself always writes on a new row (`COMPAT_WRITES`).
    let needed: Vec<&str> = columns
.iter()
.filter(|column| {
            (column.required || compat_writes(table, &column.name))
                && !core.key.split_whitespace().any(|part| part == column.name)
                && !matches!(column.name.as_str(), "create_date" | "create_user" | "update_date" | "update_user" | "delete_date" | "delete_session_id")
                && values.get(&column.name).and_then(Option::as_deref).is_none_or(str::is_empty)
        })
.map(|column| column.name.as_str())
.collect();
    if needed.is_empty() {
        return Ok(());
    }
    let required = |name: &str| columns.iter().any(|column| column.name == name && column.required);
    // A new resource or role goes last among its siblings (the same parent, or the top level), numbered as numbers them:
    // siblings from 1 in steps of 1 (corpus: 408 of 415 sibling groups start at 1, 1,045 of 1,514 steps are 1, the rest 0).
    let mut next_seq: Option<String> = None;
    // (the column that names the sibling group, None for a global list; the sequence column; the step; the first number).
    // r11 dbdocs: documents and WBS steps count 0, 100, 200 (the 22.12 sample's own rows: 0..700 in every project); a global
    // list (document categories and statuses, risk categories, expense categories, notebook topics) is one group.
    let tree: Option<(Option<&str>, &str, i64, i64)> = match table {
        "RSRC" => Some((Some("parent_rsrc_id"), "rsrc_seq_num", 1, 1)),
        "ROLES" => Some((Some("parent_role_id"), "seq_num", 1, 1)),
        "TASKPROC" => Some((Some("task_id"), "seq_num", 1, 1)),
        "FUNDSRC" => Some((Some("parent_fund_id"), "seq_num", 1, 1)),
        "RISKTYPE" => Some((Some("parent_risk_type_id"), "seq_num", 1, 1)),
        "ACCOUNT" => Some((Some("parent_acct_id"), "acct_seq_num", 1, 1)),
        "DOCUMENT" => Some((Some("parent_doc_id"), "doc_seq_num", 100, 0)),
        "WBSSTEP" => Some((Some("wbs_id"), "seq_num", 100, 0)),
        "DOCCATG" | "DOCSTAT" | "MEMOTYPE" | "COSTTYPE" => Some((None, "seq_num", 1, 1)),
        _ => None,
    };
    if let Some((parent_column, seq_column, step, first)) = tree
        && needed.contains(&seq_column)
    {
        let siblings = match parent_column {
            Some(parent_column) if original(parent_column).is_some_and(|v| v.starts_with(NEW_KEY)) => Vec::new(),
            Some(parent_column) => {
                let parent = text(values, parent_column);
                let mut found = schema.select(table, &[(parent_column.to_owned(), parent)].into_iter().collect())?;
                // Documents of the top level are per project.
                if table == "DOCUMENT" {
                    let own = text(values, "proj_id");
                    found.retain(|row| row.get("proj_id").cloned().flatten() == own);
                }
                found
            }
            // Every live row of the list.
            None => schema.select(table, &[("delete_date".to_owned(), None)].into_iter().collect())?,
        };
        let last = siblings
.iter()
.filter(|row| live(row))
.filter_map(|row| row.get(seq_column).cloned().flatten()?.trim().parse::<i64>().ok())
.max();
        next_seq = Some(last.map_or(first, |last| last + step).to_string());
    }
    // A new resource works on the default global calendar unless the plan names one (the standard behaviour: the global calendar marked Default is
    // the one new projects and resources take). Several marked rows: the lowest id; none: refused by name below.
    let mut default_calendar: Option<String> = None;
    let marks_default = schema.columns("CALENDAR").is_ok_and(|columns| columns.iter().any(|column| column.name == "default_flag"));
    if matches!(table, "RSRC" | "PROJECT") && needed.contains(&"clndr_id") && marks_default {
        default_calendar = schema
.select("CALENDAR", &key([("default_flag", "Y")]))?
.into_iter()
.filter(|row| live(row))
.filter(|row| row.get("clndr_type").cloned().flatten().is_none_or(|kind| kind.is_empty() || kind == "CA_Base"))
.filter_map(|row| row.get("clndr_id").cloned().flatten()?.trim().parse::<i64>().ok())
.min()
.map(|id| id.to_string());
    }
    // A new price or limit row takes effect at the write, to the minute (ROLERATE.start_date defaults to sysdate in ppmSchema
    // 22.12; the price rows in the 25.12 release's export ps3assign12.xer start 2026-11-23 12:54, a minute of the capture day, not a
    // Written with whole seconds, the way SQL Server (style 120) and the database read a date back.
    let effective = format!("{}:00", plan.stamp.chars().take(16).collect::<String>());
    let project = existing(values, "proj_id");
    let mut root: Option<Row> = None;
    let mut parent: Option<Row> = None;
    let mut siblings: Vec<Row> = Vec::new();
    let mut project_row: Option<Row> = None;
    if let Some(project) = &project {
        if table == "PROJWBS" {
            let all = schema.select("PROJWBS", &key([("proj_id", project.as_str())]))?;
            root = all
.iter()
.find(|row| live(row) && row.get("proj_node_flag").and_then(Option::as_deref) == Some("Y"))
.cloned();
            let parent_id = existing(values, "parent_wbs_id").or_else(|| root.as_ref().and_then(|r| r.get("wbs_id").cloned().flatten()));
            // Under a WBS element this plan adds, the new element is its first child (no stored siblings).
            let new_parent = original("parent_wbs_id").is_some_and(|v| v.starts_with(NEW_KEY));
            if let Some(id) = parent_id.as_ref().filter(|_| !new_parent) {
                parent = all.iter().find(|row| row.get("wbs_id").and_then(Option::as_deref) == Some(id.as_str())).cloned();
                siblings = all
.iter()
.filter(|row| live(row) && row.get("parent_wbs_id").and_then(Option::as_deref) == Some(id.as_str()))
.cloned()
.collect();
            }
        } else if table == "TASK" || table == "TASKRSRC" {
            project_row = schema.select("PROJECT", &key([("proj_id", project.as_str())]))?.into_iter().next();
            // A new activity with no WBS element goes under the project's root WBS element, as the standard Edit > Add does.
            if table == "TASK" && needed.contains(&"wbs_id") {
                root = schema
.select("PROJWBS", &key([("proj_id", project.as_str())]))?
.into_iter()
.find(|row| live(row) && row.get("proj_node_flag").and_then(Option::as_deref) == Some("Y"));
            }
        }
    }
    // The root WBS element of a project or EPS node this plan adds: it hangs under the EPS node it names, takes that node's OBS and
    // sequence.
    let mut new_root_of: Option<Row> = None;
    if table == "PROJWBS" && project.is_none() {
        if let Some(parent_id) = existing(values, "parent_wbs_id") {
            parent = schema.select("PROJWBS", &key([("wbs_id", parent_id.as_str())]))?.into_iter().next();
            siblings = schema.select("PROJWBS", &key([("parent_wbs_id", parent_id.as_str())]))?.into_iter().filter(|row| live(row)).collect();
        }
        new_root_of = text(values, "proj_id").and_then(|id| {
            earlier
.iter()
.filter(|row| row.table == "PROJECT" && row.operation == Operation::Insert)
.filter_map(|row| row.after.clone())
.find(|row| row.get("proj_id").and_then(Option::as_deref) == Some(id.as_str()))
        });
    }
    // The 25.12 release writes the day (00:00) of the new project's creation as its start, recalculation and add dates.
    let today = format!("{} 00:00:00", plan.stamp.chars().take(10).collect::<String>());
    // An assignment takes what copies onto it from its activity and its resource: the activity's planned dates, the
    // resource's type, its maximum units per hour and its current price (the rate row with the latest start date).
    let mut task_row: Option<Row> = None;
    let mut rsrc_row: Option<Row> = None;
    let mut rate_row: Option<Row> = None;
    let mut rate_unknown = false;
    // Rows this plan inserts before this one (an activity or resource added in the same plan, `@new:N`): read as reviewed.
    let planned = |table: &str, column: &str, id: &str| -> Vec<Row> {
        earlier
.iter()
.filter(|row| row.table == table && row.operation == Operation::Insert)
.filter_map(|row| row.after.clone())
.filter(|row| row.get(column).and_then(Option::as_deref) == Some(id))
.collect()
    };
    if table == "TASKDOC" {
        if let Some(task) = existing(values, "task_id") {
            task_row = schema.select("TASK", &key([("task_id", task.as_str())]))?.into_iter().next();
        }
    }
    if table == "TASKRSRC" {
        if let Some(task) = existing(values, "task_id") {
            task_row = schema.select("TASK", &key([("task_id", task.as_str())]))?.into_iter().next();
        } else if let Some(task) = text(values, "task_id") {
            task_row = planned("TASK", "task_id", &task).into_iter().next();
        }
        let new_rsrc = existing(values, "rsrc_id").is_none();
        if let Some(rsrc) = text(values, "rsrc_id") {
            rsrc_row = if new_rsrc {
                planned("RSRC", "rsrc_id", &rsrc).into_iter().next()
            } else {
                schema.select("RSRC", &key([("rsrc_id", rsrc.as_str())]))?.into_iter().next()
            };
            if schema.visible("RSRCRATE") {
                let mut rates: Vec<Row> = if new_rsrc {
                    Vec::new()
                } else {
                    schema.select("RSRCRATE", &key([("rsrc_id", rsrc.as_str())]))?
                };
                rates.extend(planned("RSRCRATE", "rsrc_id", &rsrc));
                let rates: Vec<Row> = rates.into_iter().filter(|row| live(row)).collect();
                // The price in effect when the activity starts (its planned start), else at the project's data date,
                // never a rate that starts later. Dates compare as YYYY-MM-DD HH:MM text.
                let at = |row: &Option<Row>, name: &str| {
                    row.as_ref().and_then(|r| r.get(name).cloned().flatten()).filter(|v| !v.is_empty()).map(|v| v.chars().take(16).collect::<String>())
                };
                let reference = at(&task_row, "target_start_date")
.or_else(|| at(&project_row, "last_recalc_date"))
.or_else(|| at(&project_row, "plan_start_date"));
                match reference {
                    Some(reference) => {
                        rate_row = rates
.into_iter()
.filter(|row| row.get("start_date").cloned().flatten().is_some_and(|d| d.chars().take(16).collect::<String>() <= reference))
.max_by_key(|row| row.get("start_date").cloned().flatten().unwrap_or_default());
                    }
                    // Rate rows exist but nothing says which one is in effect: the price columns are refused by name.
                    None => rate_unknown = !rates.is_empty(),
                }
            }
        }
    }
    let cell = |row: &Option<Row>, name: &str| row.as_ref().and_then(|r| r.get(name).cloned().flatten()).filter(|v| !v.is_empty());
    // A new activity's type: the plan's, else the project's default.
    let new_task_type = (table == "TASK").then(|| text(values, "task_type").or_else(|| cell(&project_row, "def_task_type"))).flatten();
    // An assignment's units per hour and price: the plan's own, else the standard. assigns a resource at its Default Units/Time
    // (RSRC.def_qty_per_hr, Resources > Details); a resource without one takes the units of its price row in effect (its Max
    // Units/Time). The price is the price row in effect. Rate rows that exist with nothing saying which is in effect: none,
    // so the required columns are refused by name.
    let (per_hr, price) = if table == "TASKRSRC" {
        let per_hr = text(values, "target_qty_per_hr").or_else(|| cell(&rsrc_row, "def_qty_per_hr")).or_else(|| {
            if rate_unknown { None } else { cell(&rate_row, "max_qty_per_hr").or_else(|| Some("0".into())) }
        });
        let price = text(values, "cost_per_qty")
.or_else(|| if rate_unknown { None } else { cell(&rate_row, "cost_per_qty").or_else(|| Some("0".into())) });
        (per_hr, price)
    } else {
        (None, None)
    };
    let assignment = (table == "TASKRSRC").then(|| {
        let number = |v: Option<String>| v.and_then(|v| v.trim().parse::<f64>().ok()).filter(|n| n.is_finite()).unwrap_or(0.0);
        let rate = number(per_hr.clone());
        let unit_price = number(price.clone());
        let original = number(cell(&task_row, "target_drtn_hr_cnt"));
        let remaining = cell(&task_row, "remain_drtn_hr_cnt").map_or(original, |v| number(Some(v)));
        let linked = text(values, "cost_qty_link_flag").is_none_or(|flag| flag == "Y");
        let target_qty = text(values, "target_qty").map_or(rate * original, |v| number(Some(v)));
        let remain_qty = text(values, "remain_qty").map_or(rate * remaining, |v| number(Some(v)));
        let cost = |qty: f64| if linked { qty * unit_price } else { 0.0 };
        AssignmentAmounts {
            target_qty: decimal_text(target_qty),
            remain_qty: decimal_text(remain_qty),
            target_cost: decimal_text(cost(target_qty)),
            remain_cost: decimal_text(cost(remain_qty)),
        }
    });
    let guid = {
        use base64::Engine as _;
        use std::hash::{Hash, Hasher};
        let mut bytes = Vec::with_capacity(16);
        for round in 0u8..2 {
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            (round, table, key_value, &plan.stamp, &plan.actor).hash(&mut hasher);
            bytes.extend_from_slice(&hasher.finish().to_be_bytes());
        }
        base64::engine::general_purpose::STANDARD_NO_PAD.encode(bytes)
    };
    let dictionary = if dictionaries::owns(table) { dictionaries::defaults(schema, earlier, plan, table, values, key_value)? } else { Row::new() };
    let mut refused = Vec::new();
    for name in needed {
        let fixed = |value: &str| Some(value.to_owned());
        let value: Option<String> = match (table, name) {
            (_, "guid") => Some(guid.clone()),
            ("PROJWBS", "obs_id") => cell(&parent, "obs_id").or_else(|| cell(&root, "obs_id")),
            ("PROJWBS", "parent_wbs_id") => cell(&root, "wbs_id"),
            ("PROJWBS", "proj_node_flag" | "sum_data_flag") => fixed("N"),
            ("PROJWBS", "status_code") => fixed("WS_Open"),
            // The 25.12 release gives a new element the highest sequence among its siblings plus 1, and a first child 1 (capops7 row 95, w1;
            // od-b-wbsadd-r2: seq_num 1 for a first child).
            ("PROJWBS", "seq_num") => {
                let last = siblings.iter().filter_map(|row| row.get("seq_num").cloned().flatten()?.trim().parse::<i64>().ok()).max().unwrap_or(0);
                Some((last + 1).to_string())
            }
            ("PROJWBS", "ev_user_pct") if new_root_of.is_some() => fixed("6"),
            ("PROJWBS", "ev_etc_user_value") if new_root_of.is_some() => fixed("0.88"),
            ("PROJWBS", "wbs_short_name") if new_root_of.is_some() => new_root_of.as_ref().and_then(|row| row.get("proj_short_name").cloned().flatten()),
            ("PROJWBS", "wbs_name") if new_root_of.is_some() => {
                let eps = new_root_of.as_ref().and_then(|row| row.get("project_flag").cloned().flatten()).as_deref() == Some("N");
                fixed(if eps { "(New EPS)" } else { "(New Project)" })
            }
            ("PROJWBS", "ev_user_pct" | "ev_etc_user_value") => fixed("0"),
            ("PROJWBS", "wbs_name") => fixed("(New WBS)"),
            ("PROJWBS", "est_wt") => fixed("1"),
            ("PROJWBS", "orig_cost" | "indep_remain_total_cost") => fixed("0.0000"),
            ("PROJWBS", "ev_compute_type") => fixed("EC_Cmp_pct"),
            ("PROJWBS", "ev_etc_compute_type") => fixed("EE_Rem_hr"),
            ("PROJWBS", other) => cell(&root, other),
            ("TASK", "clndr_id") => cell(&project_row, "clndr_id"),
            ("TASK", "wbs_id") => cell(&root, "wbs_id"),
            ("TASK", "task_name") => fixed("New Activity"),
            (
                "TASK",
                "phys_complete_pct" | "act_work_qty" | "remain_work_qty" | "target_work_qty" | "target_equip_qty" | "act_equip_qty"
                | "remain_equip_qty" | "act_this_per_work_qty" | "act_this_per_equip_qty" | "target_drtn_hr_cnt",
) => fixed("0"),
            ("TASK", "remain_drtn_hr_cnt") => Some(text(values, "target_drtn_hr_cnt").unwrap_or_else(|| "0".into())),
            ("TASK", "rev_fdbk_flag" | "lock_plan_flag" | "auto_compute_act_flag" | "driving_path_flag") => fixed("N"),
            ("TASK", "est_wt") => fixed("1"),
            // A new activity takes the project's defaults (Project Details > Defaults) as expected.
            ("TASK", "complete_pct_type") => cell(&project_row, "def_complete_pct_type").or_else(|| fixed("CP_Drtn")),
            ("TASK", "task_type") => cell(&project_row, "def_task_type").or_else(|| fixed("TT_Task")),
            // A new milestone is DT_FixedDrtn (Fixed Duration and Units) whatever the project's default (the 25.12 release Edit > Add, probe
            // cases rsi-start-ms / rsi-fin-ms: DT_FixedDrtn in a DT_FixedDUR2 project); other activities take the project's.
            ("TASK", "duration_type") if matches!(new_task_type.as_deref(), Some("TT_Mile" | "TT_FinMile")) => fixed("DT_FixedDrtn"),
            ("TASK", "duration_type") => cell(&project_row, "def_duration_type").or_else(|| fixed("DT_FixedDUR2")),
            ("TASK", "target_start_date" | "target_end_date") => cell(&project_row, "plan_start_date"),
            ("TASK", "status_code") => fixed("TK_NotStart"),
            ("TASK", "priority_type") => fixed("PT_Normal"),
            ("TASKPRED", "lag_hr_cnt") => fixed("0"),
            ("TASKRSRC", "cost_qty_link_flag") => fixed("Y"),
            ("TASKRSRC", "rollup_dates_flag") => cell(&project_row, "def_rollup_dates_flag").or_else(|| fixed("Y")),
            ("TASKRSRC", "rate_type") => cell(&project_row, "def_rate_type").or_else(|| fixed("COST_PER_QTY")),
            // Budgeted and remaining units are the units per hour over the activity's original and remaining duration, the
            // costs those units at the price (the 25.12 release behaviourActivity Details >
            // Resources: 1/h over 40 h and 8 h = 40 and 8 units, 3,400 and 680 at 85).
            ("TASKRSRC", "target_qty") => assignment.as_ref().map(|a| a.target_qty.clone()),
            ("TASKRSRC", "remain_qty") => assignment.as_ref().map(|a| a.remain_qty.clone()),
            ("TASKRSRC", "target_cost") => assignment.as_ref().map(|a| a.target_cost.clone()),
            ("TASKRSRC", "remain_cost") => assignment.as_ref().map(|a| a.remain_cost.clone()),
            (
                "TASKRSRC",
                "act_ot_qty" | "act_reg_qty" | "act_reg_cost" | "act_ot_cost" | "act_this_per_cost" | "act_this_per_qty" | "target_lag_drtn_hr_cnt"
                | "relag_drtn_hr_cnt",
) => fixed("0"),
            ("TASKRSRC", "target_qty_per_hr" | "remain_qty_per_hr") => per_hr.clone(),
            ("TASKRSRC", "cost_per_qty") => price.clone(),
            ("TASKRSRC", "ts_pend_act_end_flag") => fixed("N"),
            ("TASKRSRC", "rsrc_type") => cell(&rsrc_row, "rsrc_type"),
            ("TASKRSRC", "cost_per_qty_source_type") => {
                // A resource or role this plan adds (`@new:N`) counts as named.
                if text(values, "rsrc_id").is_some() { fixed("ST_Rsrc") } else if text(values, "role_id").is_some() { fixed("ST_Role") } else { None }
            }
            ("TASKRSRC", "target_start_date") => cell(&task_row, "target_start_date"),
            ("TASKRSRC", "target_end_date") => cell(&task_row, "target_end_date"),
            // The remaining dates follow the activity's remaining dates (the capture: restart 01-12 08:00 on a started activity).
            ("TASKRSRC", "restart_date") => cell(&task_row, "restart_date").or_else(|| cell(&task_row, "target_start_date")),
            ("TASKRSRC", "reend_date") => cell(&task_row, "reend_date").or_else(|| cell(&task_row, "target_end_date")),
            ("RSRC", "clndr_id") => default_calendar.clone(),
            ("RSRC", "rsrc_seq_num")
            | ("ROLES" | "TASKPROC" | "FUNDSRC" | "RISKTYPE" | "DOCCATG" | "DOCSTAT" | "MEMOTYPE" | "COSTTYPE" | "WBSSTEP", "seq_num")
            | ("ACCOUNT", "acct_seq_num")
            | ("DOCUMENT", "doc_seq_num") => next_seq.clone(),
            ("TASKPROC", "complete_flag") | ("PROJCOST", "auto_compute_act_flag") => fixed("N"),
            ("TASKPROC", "proc_wt") => fixed("1"),
            ("TASKPROC", "complete_pct") | ("PROJCOST", "act_cost" | "remain_cost" | "target_cost") => fixed("0"),
            // r11 dbproj: a new project or EPS node (the 25.12 release's NEWPROJ: PS-0.xer).
            ("PROJECT", "fy_start_month_num") => fixed("1"),
            ("PROJECT", "rsrc_self_add_flag" | "allow_complete_flag" | "rsrc_multi_assign_flag" | "batch_sum_flag" | "act_this_per_link_flag"
                | "act_pct_link_flag" | "task_code_prefix_flag" | "def_rollup_dates_flag" | "use_project_baseline_flag" | "rem_target_link_flag") => fixed("Y"),
            ("PROJECT", "checkout_flag" | "step_complete_flag" | "cost_qty_recalc_flag" | "add_act_remain_flag" | "reset_planned_flag" | "allow_neg_act_flag") => fixed("N"),
            ("PROJECT", "project_flag") => fixed("Y"),
            ("PROJECT", "name_sep_char") => fixed("."),
            ("PROJECT", "def_complete_pct_type") => fixed("CP_Drtn"),
            ("PROJECT", "clndr_id") => default_calendar.clone(),
            ("PROJECT", "task_code_base") => fixed("1000"),
            ("PROJECT", "task_code_step" | "priority_num") => fixed("10"),
            ("PROJECT", "wbs_max_sum_level") => fixed("2"),
            ("PROJECT", "strgy_priority_num") => fixed("500"),
            ("PROJECT", "critical_drtn_hr_cnt" | "def_cost_per_qty") => fixed("0"),
            ("PROJECT", "last_recalc_date" | "plan_start_date" | "add_date") => Some(today.clone()),
            ("PROJECT", "def_duration_type") => fixed("DT_FixedDUR2"),
            ("PROJECT", "task_code_prefix") => fixed("A"),
            ("PROJECT", "def_qty_type") => fixed("QT_Hour"),
            ("PROJECT", "add_by_name") => Some(plan.actor.clone()),
            ("PROJECT", "def_rate_type") => fixed("COST_PER_QTY"),
            ("PROJECT", "def_task_type") => fixed("TT_Task"),
            ("PROJECT", "critical_path_type") => fixed("CT_TotFloat"),
            ("PROJECT", "sum_assign_level") => fixed("SL_Taskrsrc"),
            ("PROJECT", "fintmpl_id") => fixed("1"),
            ("RSRC", "rsrc_type") => fixed("RT_Labor"),
            ("RSRC", "active_flag" | "timesheet_flag") => fixed("Y"),
            ("RSRC", "auto_compute_act_flag" | "ot_flag") => fixed("N"),
            ("RSRC" | "ROLES", "def_cost_qty_link_flag") => fixed("Y"),
            ("RSRC", "def_qty_per_hr") => fixed("1"),
            ("RSRC" | "ROLES", "cost_qty_type") => fixed("QT_Hour"),
            // The schema default: the base currency installs as currency 1.
            ("RSRC", "curr_id") => fixed("1"),
            ("RSRCRATE" | "ROLERATE" | "ROLELIMIT", "start_date") => Some(effective.clone()),
            ("RSRCRATE" | "ROLERATE", "max_qty_per_hr") => fixed("1"),
            ("RSRCRATE" | "ROLERATE", "cost_per_qty") => fixed("0"),
            ("RSRCROLE", "skill_level") => fixed("3"),
            // r11 dbdocs: issues, risks, documents, thresholds, funding, steps and budgets (COMPAT_WRITES; unverified against a capture).
            ("PROJISSU", "priority_type") => fixed("PT_Normal"),
            ("PROJISSU", "status_code") => fixed("IS_Open"),
            ("PROJISSU", "add_date") => Some(effective.clone()),
            ("PROJISSU", "add_by_name") => Some(plan.actor.clone()),
            ("PROJRISK", "status_code") => fixed("RS_Open"),
            ("PROJRISK", "risk_to_type") => fixed("RT_Threat"),
            ("DOCUMENT", "deliv_flag") => fixed("N"),
            ("DOCUMENT", "doc_mgmt_type") => fixed("DM_Local"),
            ("DOCUMENT", "doc_date") => Some(format!("{} 00:00:00", plan.stamp.chars().take(10).collect::<String>())),
            ("TASKDOC", "wp_flag") => fixed("N"),
            ("TASKDOC", "wbs_id") => cell(&task_row, "wbs_id"),
            ("PROJTHRS", "status_code") => fixed("TS_Enable"),
            ("PROJTHRS", "priority_type") => fixed("PT_Normal"),
            ("PROJTHRS", "thresh_type") => fixed("TM_WBS"),
            ("PROJFUND", "fund_cost" | "fund_wt") | ("WBSBUDG", "spend_cost" | "benefit_cost") => fixed("0"),
            ("WBSSTEP", "complete_flag") => fixed("N"),
            ("WBSSTEP", "step_wt") => fixed("1"),
            ("MEMOTYPE", "eps_flag" | "proj_flag" | "wbs_flag" | "task_flag") => fixed("Y"),
            _ if dictionaries::owns(table) => dictionary.get(name).cloned().flatten(),
            _ => None,
        };
        match value {
            Some(value) => {
                values.insert(name.to_owned(), Some(value));
            }
            // A nullable column the standard behaviour writes but SAM has no value for stays empty; only a required one is refused.
            None if required(name) => refused.push(name),
            None => {}
        }
    }
    if refused.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{table}: this enterprise database requires {} and SAM has no source value for it. Give it in the plan. Nothing was written.",
            refused.join(", ")
))
    }
}

/// A new assignment's budgeted and remaining units and costs, as text for the row.
struct AssignmentAmounts {
    target_qty: String,
    remain_qty: String,
    target_cost: String,
    remain_cost: String,
}

/// A computed amount as expected: a whole number without a fraction, otherwise at most 4 decimals with trailing zeros
/// dropped (0.1 + 0.2 reads 0.3, never 0.30000000000000004).
fn decimal_text(value: f64) -> String {
    let rounded = (value * 10_000.0).round() / 10_000.0;
    if rounded == 0.0 {
        return "0".into();
    }
    let text = format!("{rounded:.4}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// A value `@new:N` refers to the key allocated for the Nth change of the plan.
const NEW_KEY: &str = "@new:";

/// A security (D3) or settings (D4) table the reviewed writer may change.
#[derive(Debug, Serialize)]
pub struct AdminTable {
    pub name: &'static str,
    /// "D3" (users and security) or "D4" (settings).
    pub plan: &'static str,
    /// Documented primary key (ppmSchema.xml 22.12), space separated.
    pub key: &'static str,
    /// The only columns a change may set. Key columns of an insert go in the change's key.
    pub columns: &'static [&'static str],
    pub operations: &'static [Operation],
    /// A user may change rows that name its own user_id; every other row needs an Admin Superuser.
    pub own_rows: bool,
    /// Columns that must name an existing, not deleted parent row: (column, parent table, parent key).
    pub parents: &'static [(&'static str, &'static str, &'static str)],
}

const UPDATE: &[Operation] = &[Operation::Update];
const ALL: &[Operation] = &[Operation::Insert, Operation::Update, Operation::Delete];

/// PREFER columns a reviewed change may set: units and display characters, code lengths and tree
/// depths, earned value defaults and report headers. Left out on purpose: identity and version
/// columns, license data, the base currency (curr_id), summary period types and the timesheet
/// settings, which belong to EPPM (Decided; the standard Admin Preferences may allow more).
const PREFER_COLUMNS: &[&str] = &[
    "hr_decimal_cnt", "day_hr_cnt", "week_hr_cnt", "month_hr_cnt", "year_hr_cnt", "def_target_drtn_hr_cnt",
    "week_start_day_num", "year_char", "month_char", "week_char", "day_char", "hour_char", "minute_char",
    "name_sep_char", "phase_label", "max_wbs_level_cnt", "max_obs_level_cnt", "max_rsrc_level_cnt",
    "max_acct_level_cnt", "max_actv_level_cnt", "max_eps_level_cnt", "max_pcat_level_cnt", "max_rcat_level_cnt",
    "max_role_level_cnt", "max_task_actv_type_cnt", "max_base_cnt", "task_code_len", "proj_short_len",
    "wbs_short_len", "rsrc_short_len", "acct_short_len", "role_short_len", "ev_compute_type", "ev_etc_compute_type",
    "ev_user_pct", "ev_etc_user_value", "ev_fix_cost_flag", "rpt_header_1", "rpt_header_2", "rpt_header_3",
    "rpt_footer_1", "rpt_footer_2", "rpt_footer_3",
];

/// The D3 and D4 tables. Left out on purpose:
/// UACCESS and OBSPROJ (appears to derive them from OBS assignments), USERDATA and
/// ADMIN_CONFIG (binary payloads whose layout is unknown), PCATUSER, PUBUSER, USERENG and the
/// consent table (EPPM or registration rows), and creating or deleting users and profiles
/// (password, licence and key allocation rules are not documented in the schema).
pub const ADMIN_TABLES: &[AdminTable] = &[
    AdminTable { name: "PREFER", plan: "D4", key: "prefer_id", columns: PREFER_COLUMNS, operations: UPDATE, own_rows: false, parents: &[] },
    AdminTable { name: "USERCOL", plan: "D4", key: "user_col_id", columns: &["user_col_label"], operations: UPDATE, own_rows: false, parents: &[] },
    AdminTable { name: "SETTINGS", plan: "D4", key: "namespace setting_name", columns: &["setting_value"], operations: UPDATE, own_rows: true, parents: &[] },
    AdminTable {
        name: "USERSET", plan: "D4", key: "namespace setting_name user_id", columns: &["setting_value"], operations: ALL,
        own_rows: true, parents: &[("user_id", "USERS", "user_id")],
    },
    AdminTable {
        name: "USERS", plan: "D3", key: "user_id",
        columns: &["prof_id", "all_rsrc_access_flag", "actual_name", "email_addr", "office_phone"], operations: UPDATE,
        own_rows: false, parents: &[("prof_id", "PROFILE", "prof_id")],
    },
    AdminTable { name: "PROFILE", plan: "D3", key: "prof_id", columns: &["prof_name", "prof_descr"], operations: UPDATE, own_rows: false, parents: &[] },
    AdminTable {
        name: "PROFPRIV", plan: "D3", key: "prof_id priv_num", columns: &["allow_flag"], operations: ALL, own_rows: false,
        parents: &[("prof_id", "PROFILE", "prof_id")],
    },
    AdminTable {
        name: "USEROBS", plan: "D3", key: "user_id obs_id", columns: &["prof_id"], operations: ALL, own_rows: false,
        parents: &[("user_id", "USERS", "user_id"), ("obs_id", "OBS", "obs_id"), ("prof_id", "PROFILE", "prof_id")],
    },
    AdminTable {
        name: "RSRCSEC", plan: "D3", key: "user_id rsrc_id", columns: &[], operations: &[Operation::Insert, Operation::Delete],
        own_rows: false, parents: &[("user_id", "USERS", "user_id"), ("rsrc_id", "RSRC", "rsrc_id")],
    },
];

pub fn admin_table(table: &str) -> Option<&'static AdminTable> {
    ADMIN_TABLES.iter().find(|admin| admin.name == table)
}

/// Documented limits of a D3/D4 value (ppmSchema.xml 22.12 types, lengths and NOT NULL). Unverified:
/// whether the standard dialogs allow less (for example the week start day or code lengths).
fn check_admin_value(table: &str, column: &str, value: Option<&str>) -> Result<(), String> {
    let nullable = matches!(column, "actual_name" | "email_addr" | "office_phone" | "prof_descr" | "setting_value"
        | "ev_user_pct" | "ev_etc_user_value" | "ev_compute_type" | "ev_etc_compute_type"
        // D7 (EPPM workspace and view tables)
        | "user_id" | "table_name" | "fk_id" | "max_rows_per_portlet" | "view_pref_value")
        || column.starts_with("rpt_");
    let Some(value) = value else {
        return if nullable { Ok(()) } else { Err(format!("{table}.{column} cannot be empty")) };
    };
    let limit = |max: usize| {
        if value.chars().count() > max { Err(format!("{table}.{column} holds at most {max} characters")) } else { Ok(()) }
    };
    let whole = |low: i64, high: i64| match value.parse::<i64>() {
        Ok(n) if (low..=high).contains(&n) => Ok(()),
        _ => Err(format!("{table}.{column} takes a whole number from {low} to {high}")),
    };
    match column {
        _ if column.ends_with("_flag") => match value {
            "Y" | "N" => Ok(()),
            _ => Err(format!("{table}.{column} takes Y or N")),
        },
        "prof_id" | "max_base_cnt" | "hr_decimal_cnt" => whole(0, i64::from(i32::MAX)),
        "user_id" | "fk_id" | "max_rows_per_portlet" | "seq_num" | "proj_id" => whole(0, i64::from(i32::MAX)),
        "dashboard_name" | "view_pref_name" | "workspace_name" => limit(255).and_then(|()| {
            if value.trim().is_empty() { Err(format!("{table}.{column} cannot be blank")) } else { Ok(()) }
        }),
        "view_pref_value" => limit(4000),
        "view_pref_type" => limit(20),
        "table_name" => limit(30),
        "week_start_day_num" => whole(1, 7),
        "ev_user_pct" => whole(0, 100),
        "day_hr_cnt" | "week_hr_cnt" | "month_hr_cnt" | "year_hr_cnt" | "def_target_drtn_hr_cnt" | "ev_etc_user_value" => {
            match value.parse::<f64>() {
                Ok(n) if n.is_finite() && (n > 0.0 || column == "ev_etc_user_value") => Ok(()),
                _ => Err(format!("{table}.{column} takes a positive number")),
            }
        }
        _ if column.ends_with("_cnt") || column.ends_with("_len") => whole(1, i64::from(i32::MAX)),
        _ if column.ends_with("_char") => limit(if column == "name_sep_char" { 2 } else { 4 }).and_then(|()| {
            if value.is_empty() { Err(format!("{table}.{column} cannot be empty")) } else { Ok(()) }
        }),
        "phase_label" | "user_col_label" => limit(40).and_then(|()| {
            if value.trim().is_empty() { Err(format!("{table}.{column} cannot be blank")) } else { Ok(()) }
        }),
        "ev_compute_type" | "ev_etc_compute_type" => limit(20),
        "prof_name" => limit(100).and_then(|()| {
            if value.trim().is_empty() { Err(format!("{table}.{column} cannot be blank")) } else { Ok(()) }
        }),
        "setting_value" => limit(4000),
        "office_phone" => limit(32),
        "email_addr" => limit(120),
        _ => limit(255),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    Insert,
    Update,
    Delete,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Change {
    pub table: String,
    pub operation: Operation,
    /// Insert into a composite-key table, update and delete: the complete key.
    #[serde(default)]
    pub key: Row,
    /// Columns to set. Insert and update only.
    #[serde(default)]
    pub values: Row,
    /// The complete row as the user read it. Required for update and delete.
    #[serde(default)]
    pub base: Option<Row>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Plan {
    /// login name of the person committing. Stamped into update_user and create_user.
    pub actor: String,
    /// `YYYY-MM-DD HH:MM:SS`, supplied by the caller so a reviewed Preview is reproducible.
    pub stamp: String,
    pub changes: Vec<Change>,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Text,
    Numeric,
    Binary,
}

#[derive(Clone, Serialize)]
pub struct Column {
    pub name: String,
    pub kind: Kind,
    /// NOT NULL with no database default (read from the live schema): an insert must give it.
    pub required: bool,
}

pub enum Statement<'a> {
    Insert { table: &'a str, row: &'a Row },
    Update { table: &'a str, key: &'a Row, set: &'a Row },
    Delete { table: &'a str, key: &'a Row },
}

/// One dialect transaction. `select` returns every stored row matching the complete key.
pub trait Tx {
    /// Stored, readable columns. Empty when the table is not visible.
    fn columns(&mut self, table: &str) -> Result<Vec<Column>, String>;
    fn select(&mut self, table: &str, key: &Row) -> Result<Vec<Row>, String>;
    fn execute(&mut self, statement: &Statement<'_>) -> Result<u64, String>;
    /// The value as this database stores it, so the reviewed result is what reads back.
    /// the database stores an empty string as NULL; the other dialects keep the value.
    fn stored(&self, value: Option<String>) -> Option<String> {
        value
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Preview,
    Commit,
}

pub type Body<'a> = dyn FnMut(&mut dyn Tx) -> Result<Evaluation, String> + 'a;

/// Runs `body` in one transaction. A Preview transaction is always rolled back and refuses
/// `execute`. A Commit transaction commits only when `body` returns Ok.
pub trait Writer {
    fn transact(&self, mode: Mode, body: &mut Body<'_>) -> Result<Evaluation, String>;
}

/// Decides whether the actor may write and returns a fingerprint of every row the decision
/// used. Commit repeats it, so a permission change after the Preview stops the write.
pub trait Authority {
    fn authorize(&self, tx: &mut dyn Tx, actor: &str, projects: &BTreeSet<i64>)
    -> Result<String, String>;

    /// True only for the gated EPPM route: admits the EPPM workspace and view
    /// tables and the status-review and delegate tables (`crate::eppm_pmdb::direct_table`). Every
    /// other writer leaves it false.
    fn eppm_direct(&self) -> bool {
        false
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Authored,
    KeyAllocation,
}

#[derive(Clone, Debug, Serialize)]
pub struct RowPlan {
    pub table: String,
    pub operation: Operation,
    pub role: Role,
    /// A delete of a table with delete_date marks the row instead of removing it.
    pub soft_delete: bool,
    pub key: Row,
    pub before: Option<Row>,
    /// Insert: only the columns SAM sets. Other columns take the database default.
    pub after: Option<Row>,
}

#[derive(Debug, Serialize)]
pub struct Evaluation {
    pub actor: String,
    pub projects: Vec<i64>,
    pub access_sha256: String,
    pub schema_sha256: String,
    pub rows: Vec<RowPlan>,
    pub sha256: String,
}

/// Counted checks only: The standard privilege numbers are unverified, so the user must exist and the
/// rows that grant access are bound into the Preview. D3 replaces this with the real decision.
pub struct CompatUserAuthority;

impl Authority for CompatUserAuthority {
    fn authorize(&self, tx: &mut dyn Tx, actor: &str, _projects: &BTreeSet<i64>) -> Result<String, String> {
        let users = readable(tx.select("USERS", &key([("user_name", actor)]))?);
        let [user] = users.as_slice() else {
            return Err("The signed-in enterprise user is not exactly one USERS row. Nothing was written.".into());
        };
        let mut parts = vec![("USERS", users.clone())];
        for (table, column, source) in [("PROFPRIV", "prof_id", "prof_id"), ("UACCESS", "user_id", "user_id")] {
            if let Some(Some(value)) = user.get(source)
                && !tx.columns(table)?.is_empty()
            {
                parts.push((table, tx.select(table, &key([(column, value.as_str())]))?));
            }
        }
        digest(&parts)
    }
}

/// MVP decision: writing into a company's database
/// (SQL Server, the database, SQLite) is not part of the MVP. The code stays, off unless this environment variable is
/// set to 1 (scripted proofs only). Every database write, desktop and command line, passes `preview_gated` or `commit_gated`.
pub const ENABLE_ENV: &str = "SAM_ENABLE_DATABASE_WRITES";

static PROOFS_ENABLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// r19: the scripted-proof switch for a process that cannot set the environment variable (the unsafe-code ban forbids `set_var`):
/// contract tests that prove the writer call this once; nothing in the shipped programs does.
pub fn enable_for_scripted_proofs() {
    PROOFS_ENABLED.store(true, std::sync::atomic::Ordering::SeqCst);
}

pub fn writes_enabled() -> bool {
    if PROOFS_ENABLED.load(std::sync::atomic::Ordering::SeqCst) {
        return true;
    }
    // This crate's own tests exercise the writer behind the switch (r19 test pass: 40 of them failed on the switch itself);
    // every other build, the desktop's and the command line's tests included, keeps it off.
    cfg!(test) || sam_domain::legacy_names::env_var(ENABLE_ENV).is_some_and(|value| value == "1")
}

fn refuse_unless_enabled() -> Result<(), String> {
    if writes_enabled() {
        Ok(())
    } else {
        Err("Writing into an enterprise database is not part of this SAM release. SAM keeps its projects in its own database; use XER or XML to exchange projects. Nothing was written.".into())
    }
}

pub fn preview(writer: &dyn Writer, plan: &Plan, authority: &dyn Authority) -> Result<Evaluation, String> {
    preview_gated(writer, plan, authority, &CoreGate::off())
}

pub fn commit(
    writer: &dyn Writer,
    plan: &Plan,
    authority: &dyn Authority,
    reviewed_sha256: &str,
) -> Result<Evaluation, String> {
    commit_gated(writer, plan, authority, reviewed_sha256, &CoreGate::off())
}

/// Preview with the caller's D2 core-table decision.
pub fn preview_gated(writer: &dyn Writer, plan: &Plan, authority: &dyn Authority, gate: &CoreGate) -> Result<Evaluation, String> {
    refuse_unless_enabled()?;
    writer.transact(Mode::Preview, &mut |tx| evaluate_gated(tx, plan, authority, gate))
}

/// Commit with the caller's D2 core-table decision, read again for this Commit: a setting turned off or a database
/// no longer marked since the Preview writes nothing.
pub fn commit_gated(
    writer: &dyn Writer,
    plan: &Plan,
    authority: &dyn Authority,
    reviewed_sha256: &str,
    gate: &CoreGate,
) -> Result<Evaluation, String> {
    refuse_unless_enabled()?;
    writer.transact(Mode::Commit, &mut |tx| {
        let evaluation = evaluate_gated(tx, plan, authority, gate)?;
        if evaluation.sha256 != reviewed_sha256 {
            return Err("The reviewed Preview no longer matches the enterprise database. Nothing was written. Preview again.".into());
        }
        apply(tx, &evaluation)?;
        Ok(evaluation)
    })
}

fn key<const N: usize>(pairs: [(&str, &str); N]) -> Row {
    pairs.into_iter().map(|(k, v)| (k.to_owned(), Some(v.to_owned()))).collect()
}

fn digest<T: Serialize>(value: &T) -> Result<String, String> {
    serde_json::to_vec(value).map(|bytes| sam_domain::sha256(&bytes)).map_err(|error| error.to_string())
}

fn profile(table: &str) -> Result<&'static Profile, String> {
    PROFILES
.iter()
.find(|profile| {
            profile.name() == table && !profile.preview_only && !NOT_WRITABLE.contains(&table)
        })
.ok_or_else(|| format!("{table} is not a writable enterprise business table"))
}

/// What `evaluate` may change in one table: a business profile (D2/D5) or a D3/D4 admin table.
#[derive(Clone, Copy)]
struct Target {
    name: &'static str,
    key: &'static str,
    admin: Option<&'static AdminTable>,
}

fn target(table: &str, eppm_direct: bool) -> Result<Target, String> {
    target_for(table, eppm_direct, None)
}

/// The EPPM direct table of `table` for this operation. TASK and TASKRSRC are direct tables for status updates only; an
/// insert or delete of them is the core scheduling write (an activity or assignment), so it is not a direct write.
pub fn direct_for(table: &str, operation: Option<Operation>) -> Option<&'static AdminTable> {
    let view = crate::eppm_pmdb::direct_table(table)?;
    match operation {
        Some(op) if !view.operations.contains(&op) && core_table(table).is_some() => None,
        _ => Some(view),
    }
}

fn target_for(table: &str, eppm_direct: bool, operation: Option<Operation>) -> Result<Target, String> {
    if eppm_direct && let Some(view) = direct_for(table, operation) {
        return Ok(Target { name: view.name, key: view.key, admin: Some(view) });
    }
    if let Some(admin) = admin_table(table) {
        return Ok(Target { name: admin.name, key: admin.key, admin: Some(admin) });
    }
    if let Some(core) = core_table(table) {
        return Ok(Target { name: core.name, key: core.key, admin: None });
    }
    profile(table).map(|profile| Target { name: profile.name(), key: profile.key(), admin: None })
}

/// True for every table `evaluate` can change.
pub fn writable(table: &str) -> bool {
    target(table, false).is_ok()
}

/// A row as this writer reads it, credentials removed.
fn readable(mut rows: Vec<Row>) -> Vec<Row> {
    for row in &mut rows {
        row.retain(|name, _| !crate::compat_admin::PROTECTED_COLUMNS.iter().any(|protected| protected.eq_ignore_ascii_case(name)));
    }
    rows
}

/// One row of a writable table exactly as Commit will compare it, read in a Preview transaction
/// that is rolled back. A reviewed update or delete takes its base from here.
pub fn read_row(writer: &dyn Writer, table: &str, key: &Row) -> Result<Row, String> {
    let target = target(table, true)?;
    let evaluation = writer.transact(Mode::Preview, &mut |tx| {
        let mut schema = Schema { tx, tables: BTreeMap::new() };
        let row = schema.one(target.name, key, "Read")?;
        Ok(Evaluation {
            actor: String::new(),
            projects: Vec::new(),
            access_sha256: String::new(),
            schema_sha256: String::new(),
            rows: vec![RowPlan {
                table: target.name.to_owned(),
                operation: Operation::Update,
                role: Role::Authored,
                soft_delete: false,
                key: key.clone(),
                before: Some(row),
                after: None,
            }],
            sha256: String::new(),
        })
    })?;
    evaluation.rows.into_iter().next().and_then(|row| row.before).ok_or_else(|| format!("{table}: no row read"))
}

fn empty(row: &Row, column: &str) -> bool {
    row.get(column).and_then(Option::as_deref).is_none_or(str::is_empty)
}

/// A row the standard behaviour still shows: neither logical-delete marker is set. marks a deleted row with `delete_session_id` (its views
/// and the REFRDEL refresh triggers key on that column) and `delete_date`; either one set means deleted (r11 dbmatrix:
/// The 22.12 release SQLite database has an UPDATE OF DELETE_SESSION_ID trigger per table that writes REFRDEL).
fn live(row: &Row) -> bool {
    empty(row, "delete_date") && empty(row, "delete_session_id")
}

/// The `delete_session_id` SAM writes with a logical delete. The standard behaviour writes the id of the deleting session (a USESSION row);
/// SAM holds no session, and a negative id can never be one, so the row reads as deleted in the standard behaviour (not NULL) and any
/// clean-up that drops rows of sessions no longer present removes it. Unverified until the standard behaviour deletes beside SAM
/// (run11-dbmatrix PROOF-STEPS D-1).
pub const SAM_DELETE_SESSION_ID: &str = "-1";

struct Schema<'a> {
    tx: &'a mut dyn Tx,
    tables: BTreeMap<String, Vec<Column>>,
}

impl Schema<'_> {
    fn columns(&mut self, table: &str) -> Result<Vec<Column>, String> {
        if let Some(columns) = self.tables.get(table) {
            return Ok(columns.clone());
        }
        let mut columns = self.tx.columns(table)?;
        if columns.is_empty() {
            return Err(format!("{table} is not visible in this enterprise database"));
        }
        // Stored credentials are never part of a reviewed row (D3).
        columns.retain(|column| !crate::compat_admin::PROTECTED_COLUMNS.iter().any(|name| name.eq_ignore_ascii_case(&column.name)));
        self.tables.insert(table.to_owned(), columns.clone());
        Ok(columns)
    }

    /// Whether this database has the table. EPPM-only tables are absent from a database.
    fn visible(&mut self, table: &str) -> bool {
        self.columns(table).is_ok()
    }

    fn select(&mut self, table: &str, key: &Row) -> Result<Vec<Row>, String> {
        self.columns(table)?;
        self.tx.select(table, key).map(readable)
    }

    fn one(&mut self, table: &str, key: &Row, what: &str) -> Result<Row, String> {
        let mut rows = self.select(table, key)?;
        if rows.len() != 1 {
            return Err(format!("{what}: expected one {table} row, found {}", rows.len()));
        }
        Ok(rows.remove(0))
    }
}

struct Counter {
    before: Row,
    first: i64,
    used: i64,
}

fn validate(plan: &Plan) -> Result<(), String> {
    const SHAPE: &[u8; 19] = b"dddd-dd-dd dd:dd:dd";
    if plan.actor.trim().is_empty() || plan.actor.len() > 255 {
        return Err("Name the enterprise user who writes".into());
    }
    let shaped = plan.stamp.len() == SHAPE.len()
        && plan.stamp.bytes().zip(SHAPE).all(|(byte, shape)| if *shape == b'd' { byte.is_ascii_digit() } else { byte == *shape });
    if !shaped {
        return Err("The write time must read YYYY-MM-DD HH:MM:SS".into());
    }
    if plan.changes.is_empty() || plan.changes.len() > MAX_CHANGES {
        return Err(format!("A write holds 1 to {MAX_CHANGES} changes"));
    }
    Ok(())
}

pub fn evaluate(tx: &mut dyn Tx, plan: &Plan, authority: &dyn Authority) -> Result<Evaluation, String> {
    evaluate_gated(tx, plan, authority, &CoreGate::off())
}

pub fn evaluate_gated(tx: &mut dyn Tx, plan: &Plan, authority: &dyn Authority, gate: &CoreGate) -> Result<Evaluation, String> {
    validate(plan)?;
    // D2 core tables: refused before anything is read unless the caller allowed them.
    let core = plan.changes.iter().any(|change| core_table(&change.table).is_some());
    if core && !gate.allowed {
        return Err("Writing source activities, relationships, assignments, WBS, resources and roles (TASK, TASKPRED, TASKRSRC, PROJWBS, RSRC, RSRCRATE, RSRCROLE, ROLES, ROLERATE, ROLELIMIT, TASKMEMO, TASKPROC, PROJCOST, WBSMEMO, TASKACTV, ACTVTYPE, ACTVCODE, CALENDAR, UDFTYPE, UDFVALUE, PCATTYPE, PCATVAL, PROJPCAT, RCATTYPE, RCATVAL, RSRCRCAT, ROLECATTYPE, ROLECATVAL, ROLERCAT, issues, risks, documents, thresholds, funding and the other project data rows: PROJISSU, ISSUHIST, PROJRISK, TASKRISK, RISKTYPE, DOCUMENT, TASKDOC, DOCCATG, DOCSTAT, THRSPARM, PROJTHRS, FUNDSRC, PROJFUND, TASKNOTE, TASKFDBK, WBSSTEP, WBSBUDG, BUDGCHNG, MEMOTYPE, ACCOUNT, COSTTYPE, PROJECT) is off, or this enterprise database is not marked as a test database. An administrator turns it on in Admin Preferences and marks the database by its test fingerprint. Nothing was written.".into());
    }
    // D6: tables and columns maintains itself (the database-managed) are never written.
    crate::compat_admin::refuse_internal_write(
        plan.changes.iter().map(|change| change.table.as_str()),
        plan.changes.iter().flat_map(|change| change.values.keys().map(String::as_str)),
)?;
    let mut schema = Schema { tx, tables: BTreeMap::new() };
    let mut counters: BTreeMap<String, Counter> = BTreeMap::new();
    // The NEXTKEY row each table's keys come from. The standard SQLite databases name it in lower case as `table_column`
    //; SAM's earlier guess `TABLE.column`
    // is still tried first.
    let mut key_names: BTreeMap<String, String> = BTreeMap::new();
    let mut allocated: Vec<Option<String>> = Vec::with_capacity(plan.changes.len());
    for change in &plan.changes {
        let profile = target_for(&change.table, authority.eppm_direct(), Some(change.operation))?;
        // A core table with a composite key (RSRCROLE: rsrc_id role_id) takes its key from the change, not from NEXTKEY.
        let core_allocated = core_table(profile.name).is_some_and(|core| !core.key.contains(' ') && !GIVEN_KEY.contains(&core.name));
        if change.operation != Operation::Insert || !(ALLOCATED.contains(&profile.name) || core_allocated) {
            allocated.push(None);
            continue;
        }
        let mut name = format!("{}.{}", profile.name, profile.key);
        if !change.key.is_empty() || change.values.contains_key(profile.key) {
            return Err(format!("{}.{} is allocated by SAM from NEXTKEY; do not set it", profile.name, profile.key));
        }
        if !counters.contains_key(profile.name) {
            if schema.select("NEXTKEY", &key([("key_name", &name)]))?.is_empty() {
                let compat = format!("{}_{}", profile.name.to_lowercase(), profile.key);
                if !schema.select("NEXTKEY", &key([("key_name", &compat)]))?.is_empty() {
                    name = compat;
                }
            }
            key_names.insert(profile.name.to_owned(), name.clone());
            let before = schema.one("NEXTKEY", &key([("key_name", &name)]), "Key allocation")?;
            let first = before
.get("key_seq_num")
.and_then(Option::as_deref)
.and_then(|v| v.parse::<i64>().ok())
.ok_or("NEXTKEY.key_seq_num is not a whole number")?;
            counters.insert(profile.name.to_owned(), Counter { before, first, used: 0 });
        }
        let counter = counters.get_mut(profile.name).expect("inserted above");
        allocated.push(Some((counter.first + counter.used).to_string()));
        counter.used += 1;
    }
    let mut rows = Vec::new();
    let mut seen = BTreeSet::new();
    let mut projects = BTreeSet::new();
    for (index, change) in plan.changes.iter().enumerate() {
        let profile = target_for(&change.table, authority.eppm_direct(), Some(change.operation))?;
        let table = profile.name;
        let columns = schema.columns(table)?;
        let has = |name: &str| columns.iter().any(|column| column.name == name);
        let key_columns: Vec<&str> = profile.key.split_whitespace().collect();
        if let Some(missing) = key_columns.iter().find(|name| !has(name)) {
            return Err(format!("{table}.{missing} is not visible in this enterprise database"));
        }
        // D3/D4: only the listed operations and columns, each value within its documented limits.
        if let Some(admin) = profile.admin {
            if !admin.operations.contains(&change.operation) {
                return Err(format!("{table}: SAM does not {} these rows", match change.operation {
                    Operation::Insert => "add",
                    Operation::Update => "change",
                    Operation::Delete => "delete",
                }));
            }
            for (name, value) in &change.values {
                if admin.plan == "P4" {
                    crate::eppm_pmdb::status::check_value(table, name, value.as_deref())?;
                }
                if !admin.columns.contains(&name.as_str()) {
                    return Err(format!("{table}.{name} is not a column SAM changes here (it changes: {})",
                        if admin.columns.is_empty() { "none; add or delete the row".to_owned() } else { admin.columns.join(", ") }));
                }
                if admin.plan != "P4" {
                    check_admin_value(table, name, value.as_deref())?;
                }
            }
        }
        let mut values = Row::new();
        for (name, value) in &change.values {
            let Some(column) = columns.iter().find(|column| column.name == *name) else {
                // A column a later release added (release-markers.tsv) is not written to a database of an earlier one:
                // SAM writes only the release's own columns. Any other missing column is a refusal.
                if crate::eppm_pmdb::edition_only(table, name) {
                    continue;
                }
                return Err(format!("{table}.{name} is not a column of this enterprise database"));
            };
            if column.kind == Kind::Binary {
                if !memo_column(table, name) {
                    return Err(format!("{table}.{name} holds a binary payload that SAM does not write"));
                }
                if let Some(text) = value {
                    memo_bytes(table, name, text)?;
                }
            }
            if MANAGED.contains(&name.as_str()) || (change.operation != Operation::Insert && key_columns.contains(&name.as_str())) {
                return Err(format!("{table}.{name} is managed by the write and cannot be set"));
            }
            let value = match value.as_deref().and_then(|v| v.strip_prefix(NEW_KEY)) {
                Some(n) => {
                    let n: usize = n.parse().map_err(|_| format!("{table}.{name}: bad {NEW_KEY} reference"))?;
                    let key = allocated.get(n).and_then(Clone::clone).filter(|_| n < index);
                    Some(key.ok_or_else(|| format!("{table}.{name}: {NEW_KEY}{n} must name an earlier insert that SAM allocates"))?)
                }
                None => value.clone(),
            };
            values.insert(name.clone(), schema.tx.stored(value));
        }
        let row_key = match &allocated[index] {
            Some(value) => key([(key_columns[0], value)]),
            None => {
                let given: BTreeSet<&str> = change.key.keys().map(String::as_str).collect();
                if given != key_columns.iter().copied().collect() || change.key.values().any(Option::is_none) {
                    return Err(format!("{table}: give the complete key ({})", key_columns.join(", ")));
                }
                // A key value `@new:N` names a row this plan inserts earlier (a resource role of a new resource or role).
                let mut resolved = Row::new();
                for (name, value) in &change.key {
                    let value = match value.as_deref().and_then(|v| v.strip_prefix(NEW_KEY)) {
                        Some(n) if change.operation == Operation::Insert => {
                            let n: usize = n.parse().map_err(|_| format!("{table}.{name}: bad {NEW_KEY} reference"))?;
                            let key = allocated.get(n).and_then(Clone::clone).filter(|_| n < index);
                            Some(key.ok_or_else(|| format!("{table}.{name}: {NEW_KEY}{n} must name an earlier insert that SAM allocates"))?)
                        }
                        Some(_) => return Err(format!("{table}.{name}: {NEW_KEY} names a new row, which only an insert can use")),
                        None => value.clone(),
                    };
                    resolved.insert(name.clone(), value);
                }
                resolved
            }
        };
        // D2 core rows: required columns, code values, parents in the same project.
        if let Some(core_table) = core_table(table) {
            if change.operation == Operation::Insert {
                // A composite key's columns are the row's own values too (checked as parents, never filled).
                if allocated[index].is_none() {
                    for (name, value) in &row_key {
                        values.entry(name.clone()).or_insert_with(|| value.clone());
                    }
                }
                let key_value = allocated[index].clone().unwrap_or_default();
                fill_core_defaults(&mut schema, core_table, change, plan, &key_value, &columns, &mut values, &rows)?;
            }
            check_core(&mut schema, core_table, change, &values)?;
            if dictionaries::owns(table) {
                dictionaries::touch(table, change, &mut values, plan);
                dictionaries::check(&mut schema, change, &values, &rows, plan)?;
            }
        }
        if !seen.insert((table.to_owned(), row_key.clone())) {
            return Err(format!("{table}: the plan changes the same row twice"));
        }
        let stamp = |row: &mut Row, create: bool| {
            let mut put = |name: &str, value: &str| {
                if has(name) {
                    row.insert(name.into(), Some(value.into()));
                }
            };
            put("update_date", &plan.stamp);
            put("update_user", &plan.actor);
            if create {
                put("create_date", &plan.stamp);
                put("create_user", &plan.actor);
            }
        };
        let (before, after, soft_delete) = match change.operation {
            Operation::Insert => {
                if change.base.is_some() {
                    return Err(format!("{table}: an insert has no base row"));
                }
                if !schema.select(table, &row_key)?.is_empty() {
                    return Err(format!("{table}: a row with this key already exists"));
                }
                let mut after = values;
                after.extend(row_key.clone());
                stamp(&mut after, true);
                (None, Some(after), false)
            }
            Operation::Update | Operation::Delete => {
                let delete = change.operation == Operation::Delete;
                if delete == !values.is_empty() {
                    return Err(format!("{table}: {} needs {}", if delete { "a delete" } else { "an update" }, if delete { "no values" } else { "values" }));
                }
                let base = change.base.as_ref().ok_or_else(|| format!("{table}: give the row as it was read"))?;
                let current = schema.one(table, &row_key, "Stale or missing row")?;
                if has("delete_date") && !live(&current) {
                    return Err(format!("{table}: the row was deleted since it was read"));
                }
                if has("update_date") && !base.contains_key("update_date") {
                    return Err(format!("{table}: the base row lacks update_date"));
                }
                let changed = |(name, value): &(&String, &Option<String>)| {
                    current.get(*name).is_some_and(|now| *now != schema.tx.stored((*value).clone()))
                };
                if let Some(name) = base.iter().find(changed).map(|(name, _)| name) {
                    let who = current.get("update_user").and_then(Option::as_deref).unwrap_or("another user");
                    return Err(format!("{table}: {name} changed since it was read (last change by {who}). Reopen and review again."));
                }
                if let Some(name) = base.keys().find(|name| !current.contains_key(*name)) {
                    return Err(format!("{table}: the base row has an unknown column {name}"));
                }
                let mut after = current.clone();
                let soft = delete && has("delete_date");
                if soft {
                    after.insert("delete_date".into(), Some(plan.stamp.clone()));
                    if has("delete_session_id") {
                        after.insert("delete_session_id".into(), Some(SAM_DELETE_SESSION_ID.into()));
                    }
                } else {
                    after.extend(values);
                }
                stamp(&mut after, false);
                (Some(current), (!delete || soft).then_some(after), soft)
            }
        };
        for row in before.iter().chain(after.iter()) {
            if let Some(Some(id)) = row.get("proj_id") {
                projects.insert(id.parse::<i64>().map_err(|_| format!("{table}.proj_id is not a whole number"))?);
            }
        }
        rows.push(RowPlan {
            table: table.to_owned(),
            operation: change.operation,
            role: Role::Authored,
            soft_delete,
            key: row_key,
            before,
            after,
        });
    }
    for (table, counter) in &counters {
        let mut after = counter.before.clone();
        after.insert("key_seq_num".into(), Some((counter.first + counter.used).to_string()));
        rows.push(RowPlan {
            table: "NEXTKEY".into(),
            operation: Operation::Update,
            role: Role::KeyAllocation,
            soft_delete: false,
            key: key([("key_name", key_names.get(table).map_or("", String::as_str))]),
            before: Some(counter.before.clone()),
            after: Some(after),
        });
    }
    // r11 dbproj: a project this plan adds does not exist yet to be checked out or open; the structure and check-out rules of the
    let created: BTreeSet<i64> = rows
.iter()
.filter(|row| row.table == "PROJECT" && row.operation == Operation::Insert)
.filter_map(|row| row.key.get("proj_id").and_then(Option::as_deref)?.parse::<i64>().ok())
.collect();
    let released = projects::check_plan(&mut schema, &rows, &plan.actor)?;
    let existing: BTreeSet<i64> = projects.difference(&created).copied().collect();
    check_delete_dependents(&mut schema, &rows)?;
    check_projects(&mut schema, &existing, &released)?;
    let access_sha256 = authority.authorize(schema.tx, &plan.actor, &existing)?;
    // D3/D4: admin rows need an Admin Superuser (or the user's own settings row). The rows that decided it are
    // bound into the Preview, so a Commit after the profile or a parent row changed writes nothing.
    let access_sha256 = match admin_access(&mut schema, &plan.actor, &rows, authority.eppm_direct())? {
        Some(admin) => digest(&(&access_sha256, &admin))?,
        None => access_sha256,
    };
    let rank = |row: &RowPlan| RANK.iter().position(|name| *name == row.table).unwrap_or(0);
    let mut order: Vec<_> = rows.into_iter().enumerate().collect();
    order.sort_by_key(|(index, row)| match (row.role, row.operation) {
        (Role::KeyAllocation, _) => (0, 0, *index),
        (_, Operation::Delete) => (2, RANK.len() - rank(row), *index),
        _ => (1, rank(row), *index),
    });
    let rows: Vec<_> = order.into_iter().map(|(_, row)| row).collect();
    let projects: Vec<_> = projects.into_iter().collect();
    let schema_sha256 = digest(&schema.tables)?;
    // A plan with core rows binds the marked test database it was reviewed against.
    let sha256 = if core {
        digest(&(&plan.actor, &projects, &access_sha256, &schema_sha256, &rows, &gate.database))?
    } else {
        digest(&(&plan.actor, &projects, &access_sha256, &schema_sha256, &rows))?
    };
    Ok(Evaluation { actor: plan.actor.clone(), projects, access_sha256, schema_sha256, rows, sha256 })
}

/// D3/D4 permission and reference checks for the admin rows of a plan; None when it has none.
/// whose global profile grants the user, security or settings privileges make some of these
/// changes, but SAM maps no privilege number, so only the Admin Superuser profile
/// (PROFILE.superuser_flag Y) is accepted, plus a user's own settings rows.
fn admin_access(schema: &mut Schema<'_>, actor: &str, rows: &[RowPlan], eppm_direct: bool) -> Result<Option<String>, String> {
    let admin: Vec<(&RowPlan, &AdminTable)> =
        rows.iter()
.filter_map(|row| {
                let direct = if eppm_direct { direct_for(&row.table, Some(row.operation)) } else { None };
                direct.or_else(|| admin_table(&row.table)).map(|table| (row, table))
            })
.collect();
    if admin.is_empty() {
        return Ok(None);
    }
    let nothing = "Nothing was written.";
    let user = schema.one("USERS", &key([("user_name", actor)]), "The enterprise user who writes")?;
    if !live(&user) {
        return Err(format!("The enterprise user {actor} is deleted. {nothing}"));
    }
    let user_id = user.get("user_id").cloned().flatten().ok_or_else(|| format!("USERS.user_id is empty for {actor}. {nothing}"))?;
    let profile = match user.get("prof_id").and_then(Option::as_deref) {
        Some(id) => schema.select("PROFILE", &key([("prof_id", id)]))?,
        None => Vec::new(),
    };
    let superuser = matches!(profile.as_slice(),
        [one] if one.get("superuser_flag").and_then(Option::as_deref) == Some("Y") && live(one));
    let mut read: Vec<(String, Vec<Row>)> = vec![("USERS".into(), vec![user.clone()]), ("PROFILE".into(), profile)];
    for (row, table) in admin {
        let current = row.after.as_ref().or(row.before.as_ref());
        let value = |name: &str| {
            row.key.get(name).cloned().flatten().or_else(|| current.and_then(|found| found.get(name).cloned().flatten()))
        };
        let own = table.own_rows
            && if table.plan == "D7" {
                view_owner(schema, row, &value, &user_id, &mut read)?
            } else if table.plan == "P4" && table.name != "TSDELEGATE" {
                status_reviewer(schema, row, &value, &user_id, &mut read)?
            } else {
                value("user_id").as_deref() == Some(user_id.as_str())
            };
        if !superuser && !own {
            return Err(format!(
                "{}: only a Admin Superuser can change this row{}. {nothing}",
                row.table,
                if table.own_rows { " (a user may change only its own settings rows)" } else { "" }
));
        }
        if row.table == "USERS"
            && value("user_id").as_deref() == Some(user_id.as_str())
            && row.before.as_ref().and_then(|before| before.get("prof_id")) != row.after.as_ref().and_then(|after| after.get("prof_id"))
        {
            return Err(format!("Change your own enterprise security profile from another Admin Superuser account. {nothing}"));
        }
        if row.table == "PROFPRIV" {
            let id = value("prof_id").unwrap_or_default();
            let owner = schema.select("PROFILE", &key([("prof_id", id.as_str())]))?;
            if owner.iter().any(|found| found.get("superuser_flag").and_then(Option::as_deref) == Some("Y")) {
                return Err(format!("PROFPRIV: the Admin Superuser profile holds no individual privileges. {nothing}"));
            }
            read.push(("PROFILE".into(), owner));
        }
        let Some(after) = &row.after else { continue };
        for &(column, parent, parent_key) in table.parents {
            let Some(Some(id)) = after.get(column) else { continue };
            let found = schema.select(parent, &key([(parent_key, id.as_str())]))?;
            if !matches!(found.as_slice(), [one] if live(one)) {
                return Err(format!("{}.{column} names {parent} {id}, which does not exist or is deleted. {nothing}", row.table));
            }
            read.push((parent.to_owned(), found));
        }
    }
    digest(&read).map(Some)
}

/// D7 ownership: a user changes its own dashboards and
/// views (before and after the change), shares, links and sets data on the dashboards and views it
/// owns, and may leave any share or workspace. Every parent row read is bound into the Preview.
/// Unverified until an EPPM capture: EPPM's own sharing privileges.
fn view_owner(
    schema: &mut Schema<'_>,
    row: &RowPlan,
    value: &dyn Fn(&str) -> Option<String>,
    user_id: &str,
    read: &mut Vec<(String, Vec<Row>)>,
) -> Result<bool, String> {
    let mine = |found: Option<&Row>| found.and_then(|row| row.get("user_id")).and_then(Option::as_deref) == Some(user_id);
    match row.table.as_str() {
        "DASHBOARD" | "VIEWPREF" => Ok((row.before.is_none() || mine(row.before.as_ref())) && (row.after.is_none() || mine(row.after.as_ref()))),
        "DASHUSER" | "VWPREFUSER" | "USERWKSP" if row.operation == Operation::Delete && value("user_id").as_deref() == Some(user_id) => Ok(true),
        "USERWKSP" => Ok(false),
        table => {
            let (parent, parent_key) = if matches!(table, "VWPREFDATA" | "VWPREFUSER") { ("VIEWPREF", "view_pref_id") } else { ("DASHBOARD", "dashboard_id") };
            let Some(id) = value(parent_key) else { return Ok(false) };
            let found = schema.select(parent, &key([(parent_key, id.as_str())]))?;
            let owned = matches!(found.as_slice(), [one] if mine(Some(one)) && live(one));
            read.push((parent.to_owned(), found));
            Ok(owned)
        }
    }
}

/// P4 (EPPM status review): the reviewer is an assigned status reviewer of the activity's WBS
/// (WBSREVIEWERS.status_reviewer), or holds a superuser project profile through an OBS grant on an
/// OBS responsible for the activity's project. A reject comment must be the reviewer's own. Every
/// row read is bound into the Preview. Unverified until an EPPM capture: reviewer inheritance from
/// parent WBS elements and the OBS privilege numbers EPPM also accepts.
fn status_reviewer(
    schema: &mut Schema<'_>,
    row: &RowPlan,
    value: &dyn Fn(&str) -> Option<String>,
    user_id: &str,
    read: &mut Vec<(String, Vec<Row>)>,
) -> Result<bool, String> {
    if row.table == "DISCUSSION" && value("user_id").as_deref() != Some(user_id) {
        return Ok(false);
    }
    // Every P4 row names its activity: in its key (TASK) or in the row read (the others).
    let Some(task_id) = value("task_id") else { return Ok(false) };
    let task = schema.select("TASK", &key([("task_id", task_id.as_str())]))?;
    let (wbs, project) = match task.as_slice() {
        [one] => (one.get("wbs_id").cloned().flatten(), one.get("proj_id").cloned().flatten()),
        _ => (None, None),
    };
    read.push(("TASK".into(), task));
    // Status reviewers are an EPPM table: a Professional database has none, and there only the OBS rule below applies.
    if let Some(wbs) = wbs.filter(|_| schema.visible("WBSREVIEWERS")) {
        let reviewers = schema.select("WBSREVIEWERS", &key([("wbs_id", wbs.as_str())]))?;
        let assigned = reviewers.iter().any(|reviewer| reviewer.get("status_reviewer").and_then(Option::as_deref) == Some(user_id));
        read.push(("WBSREVIEWERS".into(), reviewers));
        if assigned {
            return Ok(true);
        }
    }
    let Some(project) = project else { return Ok(false) };
    // The OBS responsible for the project: OBSPROJ in EPPM; in a Professional database (no OBSPROJ) it is the OBS of the
    // project's root WBS element as expected.
    let responsible = if schema.visible("OBSPROJ") {
        schema.select("OBSPROJ", &key([("proj_id", project.as_str())]))?
    } else {
        let mut by_project = key([("proj_id", project.as_str())]);
        by_project.insert("proj_node_flag".into(), Some("Y".into()));
        schema.select("PROJWBS", &by_project)?
    };
    let grants = schema.select("USEROBS", &key([("user_id", user_id)]))?;
    let mut superuser = false;
    for grant in grants.iter().filter(|grant| live(grant)) {
        let on_project = responsible.iter().any(|obs| obs.get("obs_id") == grant.get("obs_id"));
        if !on_project {
            continue;
        }
        if let Some(Some(profile)) = grant.get("prof_id") {
            let found = schema.select("PROFILE", &key([("prof_id", profile.as_str())]))?;
            superuser |= found.iter().any(|row| row.get("superuser_flag").and_then(Option::as_deref) == Some("Y") && live(row));
            read.push(("PROFILE".into(), found));
        }
    }
    read.push(("OBSPROJ".into(), responsible));
    read.push(("USEROBS".into(), grants));
    Ok(superuser)
}

/// Rows that depend on a core row: (parent table, parent key column, child table, child column). The standard behaviour deletes an activity's,
/// WBS element's, resource's or role's dependents together with it; SAM deletes only the rows a plan names, so a delete
/// that would leave a live dependent behind (an orphan cannot place) is refused unless the same plan deletes that row
/// too (r11 dbmatrix). Child tables or columns a database lacks are skipped.
const DEPENDENTS: &[(&str, &str, &str, &str)] = &[
    ("TASK", "task_id", "TASKPRED", "task_id"),
    ("TASK", "task_id", "TASKPRED", "pred_task_id"),
    ("TASK", "task_id", "TASKRSRC", "task_id"),
    ("TASK", "task_id", "TASKMEMO", "task_id"),
    ("TASK", "task_id", "TASKACTV", "task_id"),
    ("TASK", "task_id", "TASKPROC", "task_id"),
    ("TASK", "task_id", "TASKDOC", "task_id"),
    ("TASK", "task_id", "TASKFDBK", "task_id"),
    ("TASK", "task_id", "TASKNOTE", "task_id"),
    ("TASK", "task_id", "PROJCOST", "task_id"),
    ("PROJWBS", "wbs_id", "PROJWBS", "parent_wbs_id"),
    ("PROJWBS", "wbs_id", "TASK", "wbs_id"),
    ("PROJWBS", "wbs_id", "WBSMEMO", "wbs_id"),
    ("RSRC", "rsrc_id", "TASKRSRC", "rsrc_id"),
    ("RSRC", "rsrc_id", "RSRCRATE", "rsrc_id"),
    ("RSRC", "rsrc_id", "RSRCROLE", "rsrc_id"),
    ("RSRC", "rsrc_id", "RSRC", "parent_rsrc_id"),
    ("ROLES", "role_id", "RSRCROLE", "role_id"),
    ("ROLES", "role_id", "ROLERATE", "role_id"),
    ("ROLES", "role_id", "ROLELIMIT", "role_id"),
    ("ROLES", "role_id", "ROLES", "parent_role_id"),
    ("ROLES", "role_id", "TASKRSRC", "role_id"),
    ("ROLES", "role_id", "RSRC", "role_id"),
    ("ACTVTYPE", "actv_code_type_id", "ACTVCODE", "actv_code_type_id"),
    ("ACTVTYPE", "actv_code_type_id", "TASKACTV", "actv_code_type_id"),
    ("ACTVCODE", "actv_code_id", "TASKACTV", "actv_code_id"),
    ("ACTVCODE", "actv_code_id", "ACTVCODE", "parent_actv_code_id"),
    // r11 dbdocs: a document goes with its assignments and sub-documents, an issue with its history, a risk with its activity
    // links, a threshold with the issues it raised, a funding source with its project rows, a dictionary row only when nothing
    // points at it.
    ("TASK", "task_id", "TASKRISK", "task_id"),
    ("TASK", "task_id", "PROJISSU", "task_id"),
    ("PROJWBS", "wbs_id", "WBSSTEP", "wbs_id"),
    ("PROJWBS", "wbs_id", "WBSBUDG", "wbs_id"),
    ("PROJWBS", "wbs_id", "BUDGCHNG", "wbs_id"),
    ("PROJWBS", "wbs_id", "TASKDOC", "wbs_id"),
    ("PROJWBS", "wbs_id", "PROJISSU", "wbs_id"),
    ("PROJWBS", "wbs_id", "PROJTHRS", "wbs_id"),
    ("DOCUMENT", "doc_id", "TASKDOC", "doc_id"),
    ("DOCUMENT", "doc_id", "DOCUMENT", "parent_doc_id"),
    ("DOCCATG", "doc_catg_id", "DOCUMENT", "doc_catg_id"),
    ("DOCSTAT", "doc_status_id", "DOCUMENT", "doc_status_id"),
    ("PROJISSU", "issue_id", "ISSUHIST", "issue_id"),
    ("PROJRISK", "risk_id", "TASKRISK", "risk_id"),
    ("RISKTYPE", "risk_type_id", "PROJRISK", "risk_type_id"),
    ("RISKTYPE", "risk_type_id", "RISKTYPE", "parent_risk_type_id"),
    ("PROJTHRS", "thresh_id", "PROJISSU", "thresh_id"),
    ("THRSPARM", "thresh_parm_id", "PROJTHRS", "thresh_parm_id"),
    ("THRSPARM", "thresh_parm_id", "PROJISSU", "thresh_parm_id"),
    ("FUNDSRC", "fund_id", "PROJFUND", "fund_id"),
    ("FUNDSRC", "fund_id", "FUNDSRC", "parent_fund_id"),
    ("MEMOTYPE", "memo_type_id", "TASKMEMO", "memo_type_id"),
    ("MEMOTYPE", "memo_type_id", "WBSMEMO", "memo_type_id"),
    ("ACCOUNT", "acct_id", "PROJCOST", "acct_id"),
    ("ACCOUNT", "acct_id", "ACCOUNT", "parent_acct_id"),
    ("RSRC", "rsrc_id", "PROJRISK", "rsrc_id"),
    ("RSRC", "rsrc_id", "PROJISSU", "rsrc_id"),
    // r11 dbproj: a project's rows go with it, a baseline with the projects that point at it.
    ("PROJECT", "proj_id", "PROJWBS", "proj_id"),
    ("PROJECT", "proj_id", "TASK", "proj_id"),
    ("PROJECT", "proj_id", "TASKPRED", "proj_id"),
    ("PROJECT", "proj_id", "TASKPRED", "pred_proj_id"),
    ("PROJECT", "proj_id", "TASKRSRC", "proj_id"),
    ("PROJECT", "proj_id", "TASKMEMO", "proj_id"),
    ("PROJECT", "proj_id", "WBSMEMO", "proj_id"),
    ("PROJECT", "proj_id", "WBSSTEP", "proj_id"),
    ("PROJECT", "proj_id", "WBSBUDG", "proj_id"),
    ("PROJECT", "proj_id", "BUDGCHNG", "proj_id"),
    ("PROJECT", "proj_id", "TASKPROC", "proj_id"),
    ("PROJECT", "proj_id", "TASKACTV", "proj_id"),
    ("PROJECT", "proj_id", "PROJCOST", "proj_id"),
    ("PROJECT", "proj_id", "ACTVTYPE", "proj_id"),
    ("PROJECT", "proj_id", "PROJPROP", "proj_id"),
    ("PROJECT", "proj_id", "PROJPCAT", "proj_id"),
    ("PROJECT", "proj_id", "UDFVALUE", "proj_id"),
    ("PROJECT", "proj_id", "DOCUMENT", "proj_id"),
    ("PROJECT", "proj_id", "TASKDOC", "proj_id"),
    ("PROJECT", "proj_id", "TASKNOTE", "proj_id"),
    ("PROJECT", "proj_id", "TASKFDBK", "proj_id"),
    ("PROJECT", "proj_id", "PROJISSU", "proj_id"),
    ("PROJECT", "proj_id", "ISSUHIST", "proj_id"),
    ("PROJECT", "proj_id", "PROJRISK", "proj_id"),
    ("PROJECT", "proj_id", "TASKRISK", "proj_id"),
    ("PROJECT", "proj_id", "PROJTHRS", "proj_id"),
    ("PROJECT", "proj_id", "PROJFUND", "proj_id"),
    ("PROJECT", "proj_id", "CALENDAR", "proj_id"),
    ("PROJECT", "proj_id", "PROJECT", "orig_proj_id"),
    ("PROJECT", "proj_id", "PROJECT", "sum_base_proj_id"),
];

/// r11 dbcal: the dependents of calendars, field types and code dictionaries (`dictionaries::DEPENDENTS`).
fn dependents() -> impl Iterator<Item = &'static (&'static str, &'static str, &'static str, &'static str)> {
    DEPENDENTS.iter().chain(dictionaries::DEPENDENTS.iter())
}

/// Refuses a delete of a core row while a live dependent row (`DEPENDENTS`) stays, and the delete of a project's root
/// WBS element. The plan's own deletes of the dependents count as gone.
fn check_delete_dependents(schema: &mut Schema<'_>, rows: &[RowPlan]) -> Result<(), String> {
    let gone: BTreeSet<(String, String, String)> = rows
.iter()
.filter(|row| row.operation == Operation::Delete)
.flat_map(|row| row.key.iter().map(move |(column, value)| (row.table.clone(), column.clone(), value.clone().unwrap_or_default())))
.collect();
    for row in rows.iter().filter(|row| row.operation == Operation::Delete && (core_table(&row.table).is_some() || dependents().any(|d| d.0 == row.table))) {
        let table = row.table.as_str();
        if table == "PROJWBS" && row.before.as_ref().is_some_and(|before| before.get("proj_node_flag").and_then(Option::as_deref) == Some("Y")) {
            let project = row.before.as_ref().and_then(|before| before.get("proj_id").cloned().flatten()).unwrap_or_default();
            if !gone.contains(&("PROJECT".to_owned(), "proj_id".to_owned(), project)) {
                return Err("PROJWBS: a project's root WBS element is deleted with its project, not on its own. Nothing was written.".into());
            }
        }
        for (parent, parent_key, child, column) in dependents().filter(|(parent, ..)| *parent == table) {
            let Some(Some(id)) = row.key.get(*parent_key) else { continue };
            if !schema.visible(child) || !schema.columns(child)?.iter().any(|c| c.name == *column) {
                continue;
            }
            let child_key = core_table(child)
.map(|core| core.key)
.or_else(|| (*child == "TASKACTV").then_some("task_id actv_code_id"))
.or_else(|| profile(child).ok().map(|p| p.key()));
            let mut left = 0;
            for found in schema.select(child, &key([(*column, id.as_str())]))?.iter().filter(|found| live(found)) {
                // A project that had a deleted baseline assigned is updated in the same plan to clear it: that reference is gone too.
                let cleared = child_key.is_some_and(|columns| {
                    rows.iter().any(|other| {
                        other.table == *child
                            && other.operation == Operation::Update
                            && other.after.as_ref().is_some_and(|after| after.get(*column).cloned().flatten().as_deref() != Some(id.as_str()))
                            && columns.split_whitespace().all(|name| other.key.get(name) == found.get(name))
                    })
                });
                let named = cleared || child_key.is_some_and(|columns| {
                    let columns: Vec<&str> = columns.split_whitespace().collect();
                    !columns.is_empty() && columns.iter().all(|name| {
                        found.get(*name).and_then(Option::as_deref).is_some_and(|value| gone.contains(&((*child).to_owned(), (*name).to_owned(), value.to_owned())))
                    })
                });
                if !named {
                    left += 1;
                }
            }
            if left > 0 {
                return Err(format!("{parent} {parent_key} {id} still has {left} live {child} row(s) ({child}.{column}). Delete them in the same plan, or rows would be left with no owner. Nothing was written."));
            }
        }
    }
    Ok(())
}

/// A project that release has checked out, or that any session has open, is refused.
fn check_projects(schema: &mut Schema<'_>, projects: &BTreeSet<i64>, released: &BTreeSet<i64>) -> Result<(), String> {
    for id in projects {
        let id = id.to_string();
        let by_project = key([("proj_id", &id)]);
        let project = schema.one("PROJECT", &by_project, "Project check")?;
        if !project.contains_key("checkout_flag") {
            return Err("PROJECT.checkout_flag is not visible, so checkout cannot be established. Nothing was written.".into());
        }
        if !live(&project) {
            return Err(format!("Project {id} is deleted"));
        }
        if project.get("checkout_flag").and_then(Option::as_deref) != Some("N") && !released.contains(&id.parse::<i64>().unwrap_or(-1)) {
            return Err(format!("Project {id} is checked out elsewhere. Nothing was written."));
        }
        // removes a session's USESSION row and its PROJSHAR rows when it signs out, and clears both for a dead session.
        // A PROJSHAR row whose session has no USESSION row is a leftover, not an open project;
        // a row whose session is there stays a refusal, and the message names who holds it.
        let sessions_visible = schema.visible("USESSION");
        let mut holders = Vec::new();
        for share in schema.select("PROJSHAR", &by_project)?.iter().filter(|share| live(share)) {
            let session = share.get("session_id").and_then(Option::as_deref).unwrap_or_default().to_owned();
            if !sessions_visible {
                holders.push(format!("session {session}"));
                continue;
            }
            let found = if session.is_empty() { Vec::new() } else { schema.select("USESSION", &key([("session_id", session.as_str())]))?.into_iter().filter(|row| live(row)).collect() };
            if let Some(row) = found.first() {
                let text = |name: &str| row.get(name).and_then(Option::as_deref).filter(|v| !v.is_empty());
                holders.push(format!("session {session} (enterprise user id {}, host {})", text("user_id").unwrap_or("?"), text("host_name").unwrap_or("?")));
            }
        }
        if !holders.is_empty() {
            return Err(format!("Project {id} is open in {} source session(s): {}. Nothing was written.", holders.len(), holders.join("; ")));
        }
    }
    Ok(())
}

/// Whether a stored column is what the review showed. The standard databases stamp `create_date` and `update_date` themselves
/// whatever a statement gives (a SQLite trigger on the real the 22.12 release sample database wrote the current time over the
/// exactly the reviewed value.
fn stored_as_reviewed(stored: &Row, name: &str, reviewed: &Option<String>) -> bool {
    if stored.get(name) == Some(reviewed) {
        return true;
    }
    // The audit user stamps are the standard too: The standard own trigger writes its session user ("NotPrmUser" outside the standard login
    // context) over the reviewed actor, so the user stamps match when the database
    // holds a name there, the same as the date stamps.
    if matches!(name, "create_date" | "update_date" | "create_user" | "update_user")
        && reviewed.is_some()
        && stored.get(name).is_some_and(|v| v.as_deref().is_some_and(|d| !d.is_empty()))
    {
        return true;
    }
    // A date reviewed in the documented shape YYYY-MM-DD HH:MM reads back with seconds (SQL Server style 120, the database
    // TO_CHAR... HH24:MI:SS) or a zero fraction: the same minute is the same value.
    if let (Some(Some(a)), Some(b)) = (stored.get(name), reviewed.as_deref())
        && let (Some(x), Some(y)) = (whole_date(a), whole_date(b))
    {
        return x == y;
    }
    // SQL Server renders a decimal column with its scale ("1.00" for a reviewed "1").
    match (stored.get(name).and_then(|v| v.as_deref()), reviewed.as_deref()) {
        (Some(a), Some(b)) => {
            let number = |t: &str| t.trim().parse::<f64>().ok().filter(|n| n.is_finite());
            (a.contains('.') || b.contains('.')) && !a.trim().is_empty() && !b.trim().is_empty() && a.trim().bytes().chain(b.trim().bytes()).all(|c| c.is_ascii_digit() || matches!(c, b'.' | b'-' | b'+')) && matches!((number(a), number(b)), (Some(x), Some(y)) if x == y)
        }
        _ => false,
    }
}

/// A date and time `YYYY-MM-DD HH:MM`, with optional `:SS` and an optional fraction, as `YYYY-MM-DD HH:MM:SS` when the
/// fraction is zero; None for anything else (so a non-date column never matches this way).
fn whole_date(text: &str) -> Option<String> {
    const SHAPE: &[u8] = b"dddd-dd-dd dd:dd";
    let bytes = text.trim().as_bytes();
    let shaped = |part: &[u8], shape: &[u8]| part.len() == shape.len() && part.iter().zip(shape).all(|(b, s)| if *s == b'd' { b.is_ascii_digit() } else { b == s });
    if bytes.len() < SHAPE.len() || !shaped(&bytes[..SHAPE.len()], SHAPE) {
        return None;
    }
    let rest = &bytes[SHAPE.len()..];
    let (seconds, fraction): (&[u8], &[u8]) = match rest {
        [] => (&b"00"[..], &b""[..]),
        [b':', s1, s2, tail @ ..] if s1.is_ascii_digit() && s2.is_ascii_digit() => (&rest[1..3], tail),
        _ => return None,
    };
    match fraction {
        [] => {}
        [b'.', digits @ ..] if !digits.is_empty() && digits.iter().all(|d| *d == b'0') => {}
        _ => return None,
    }
    let minute = std::str::from_utf8(&bytes[..SHAPE.len()]).ok()?;
    let seconds = std::str::from_utf8(seconds).ok()?;
    Some(format!("{minute}:{seconds}"))
}

/// Applies the rows of a reviewed evaluation, then reads each back. Any difference is an error;
/// the caller's transaction then rolls back.
pub fn apply(tx: &mut dyn Tx, evaluation: &Evaluation) -> Result<(), String> {
    for row in &evaluation.rows {
        let set: Row;
        let statement = match (row.operation, &row.before, &row.after) {
            (Operation::Insert, _, Some(after)) => Statement::Insert { table: &row.table, row: after },
            (Operation::Delete, _, None) => Statement::Delete { table: &row.table, key: &row.key },
            (_, Some(before), Some(after)) => {
                set = after.iter().filter(|(name, value)| before.get(*name) != Some(*value)).map(|(n, v)| (n.clone(), v.clone())).collect();
                Statement::Update { table: &row.table, key: &row.key, set: &set }
            }
            _ => return Err(format!("{}: the reviewed row is incomplete", row.table)),
        };
        let changed = tx.execute(&statement)?;
        if changed != 1 {
            return Err(format!("{}: the write did not change exactly one row (the server reported {changed})", row.table));
        }
    }
    for row in &evaluation.rows {
        let stored = tx.select(&row.table, &row.key)?;
        let matches = match &row.after {
            None => stored.is_empty(),
            Some(after) => matches!(stored.as_slice(), [one] if after.iter().all(|(name, value)| stored_as_reviewed(one, name, value))),
        };
        if !matches {
            // Name the columns that differ, so a database that stores a value another way (a default, a trigger, a type) is
            // diagnosed from the message.
            let mut differing = Vec::new();
            if let (Some(after), [one]) = (&row.after, stored.as_slice()) {
                for (name, value) in after {
                    if !stored_as_reviewed(one, name, value) {
                        differing.push(format!("{name}: reviewed {:?}, stored {:?}", value, one.get(name)));
                    }
                }
            }
            return Err(format!("{}: the stored row differs from the reviewed result{}", row.table,
                if differing.is_empty() { String::new() } else { format!(" ({})", differing.join("; ")) }));
        }
    }
    Ok(())
}

pub mod projects;

#[cfg(test)]
mod tests;
