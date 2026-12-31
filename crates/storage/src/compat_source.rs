//! Shared source boundary and fixed database mapping.

use crate::compat_business::{BusinessScope, PROFILES};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

/// Stored credentials in the users tables.
const CREDENTIAL_COLUMNS: &[&str] = &["passwd", "email_srv_passwd"];

pub(crate) const MAX_VALUE_BYTES: usize = 64 * 1024 * 1024;

#[derive(Serialize)]
pub struct Table {
    pub name: &'static str,
    pub fields: Vec<String>,
    pub rows: Vec<Vec<Option<String>>>,
    /// Coordinates in rows, zero based. These cells contain uppercase hex.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hex_cells: Vec<HexCell>,
}

#[derive(Serialize)]
pub struct HexCell {
    pub row: usize,
    pub column: usize,
    pub encoding: CellEncoding,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CellEncoding {
    Binary,
    SqliteNonUtf8Text,
}

impl Table {
    pub(crate) fn new(name: &'static str, fields: Vec<String>) -> Self {
        Self { name, fields, rows: Vec::new(), hex_cells: Vec::new() }
    }

    pub fn field(&self, name: &str) -> Option<usize> {
        self.fields.iter().position(|field| field == name)
    }

    pub fn cell_encoding(&self, row: usize, column: usize) -> Option<CellEncoding> {
        let index = self.hex_cells.binary_search_by_key(
            &(row, column), |cell| (cell.row, cell.column)
).ok()?;
        Some(self.hex_cells[index].encoding)
    }

    pub(crate) fn encode(
        &mut self,
        column: usize,
        bytes: &[u8],
        encoding: CellEncoding,
        remaining: usize,
) -> Option<String> {
        let len = bytes.len().checked_mul(2)?;
        if len + std::mem::size_of::<HexCell>() > remaining {
            return None;
        }
        let mut value = String::with_capacity(len);
        for byte in bytes {
            write!(value, "{byte:02X}").expect("writing to String");
        }
        self.hex_cells.push(HexCell { row: self.rows.len(), column, encoding });
        Some(value)
    }
}

#[derive(Serialize)]
pub struct Snapshot {
    pub schema_profile: &'static str,
    pub schema_sha256: String,
    pub unmapped_tables: Vec<String>,
    pub unread_columns: BTreeMap<&'static str, Vec<String>>,
    pub tables: Vec<Table>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read_note: Option<&'static str>,
}

#[derive(Clone, Copy)]
pub enum ReadScope {
    Inspect,
    Catalog,
    Project(i64),
    /// A project with everything an exchange file of it holds, every column of it, to be written as such a file (`commands` `take_out`).
    File(i64),
    /// Users, security and settings tables for the D3 and D4 readers. Never part of a project read.
    Admin,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scope {
    Projects,
    Wbs,
    Tasks,
    Links,
    Calendars,
    Project,
    Shared,
    All,
    Business(BusinessScope),
}

pub(crate) struct Mapping {
    pub(crate) name: &'static str,
    pub(crate) scope: Scope,
    pub(crate) order: &'static str,
    pub(crate) required: &'static str,
    pub(crate) extra: &'static str,
}

// Column lists from the 22.12 SQLite and SQL Server setups and the shared XER readers.
// Optional columns are selected only when present, and every unread column is disclosed.
pub(crate) const MAPPINGS: &[Mapping] = &[
    Mapping {
        name: "PROJECT",
        scope: Scope::Projects,
        order: "proj_id",
        required: "proj_id proj_short_name project_flag orig_proj_id clndr_id critical_path_type critical_drtn_hr_cnt plan_start_date last_recalc_date plan_end_date",
        extra: "task_code_prefix task_code_base task_code_step fcst_start_date add_act_remain_flag scd_end_date",
    },
    Mapping {
        name: "PROJWBS",
        scope: Scope::Wbs,
        order: "wbs_id",
        required: "proj_id wbs_id wbs_short_name wbs_name proj_node_flag parent_wbs_id",
        extra: "obs_id seq_num est_wt status_code",
    },
    Mapping {
        name: "TASK",
        scope: Scope::Tasks,
        order: "task_id",
        required: "proj_id task_id task_code clndr_id duration_type task_type status_code complete_pct_type cstr_type cstr_date cstr_type2 cstr_date2 target_drtn_hr_cnt remain_drtn_hr_cnt act_start_date act_end_date task_name wbs_id expect_end_date",
        extra: "est_wt phys_complete_pct auto_compute_act_flag external_early_start_date external_late_end_date resume_date suspend_date early_start_date early_end_date late_start_date late_end_date target_start_date target_end_date total_float_hr_cnt free_float_hr_cnt float_path float_path_order rsrc_id",
    },
    Mapping {
        name: "TASKPRED",
        scope: Scope::Links,
        order: "task_pred_id",
        required: "proj_id pred_proj_id task_pred_id pred_task_id task_id pred_type lag_hr_cnt",
        extra: "comments",
    },
    Mapping {
        name: "CALENDAR",
        scope: Scope::Calendars,
        order: "clndr_id",
        required: "clndr_id clndr_name proj_id base_clndr_id clndr_type clndr_data day_hr_cnt week_hr_cnt month_hr_cnt year_hr_cnt",
        extra: "default_flag rsrc_private last_chng_date",
    },
    Mapping {
        name: "RSRC",
        scope: Scope::All,
        order: "rsrc_id",
        required: "rsrc_id rsrc_short_name rsrc_name rsrc_type clndr_id",
        extra: "parent_rsrc_id rsrc_seq_num curr_id unit_id role_id shift_id def_qty_per_hr ot_factor active_flag",
    },
    Mapping {
        name: "RSRCRATE",
        scope: Scope::All,
        order: "rsrc_rate_id",
        required: "rsrc_rate_id rsrc_id start_date",
        extra: "shift_period_id cost_per_qty cost_per_qty2 cost_per_qty3 cost_per_qty4 cost_per_qty5 max_qty_per_hr",
    },
    Mapping {
        name: "ROLES",
        scope: Scope::All,
        order: "role_id",
        required: "",
        extra: "role_id role_short_name role_name parent_role_id seq_num",
    },
    Mapping {
        name: "ROLERATE",
        scope: Scope::All,
        order: "role_rate_id",
        required: "",
        extra: "role_rate_id role_id start_date cost_per_qty cost_per_qty2 cost_per_qty3 cost_per_qty4 cost_per_qty5",
    },
    Mapping {
        name: "RSRCROLE",
        scope: Scope::All,
        order: "rsrc_id role_id",
        required: "",
        extra: "rsrc_id role_id skill_level",
    },
    Mapping {
        name: "SHIFT",
        scope: Scope::All,
        order: "shift_id",
        required: "",
        extra: "shift_id shift_name",
    },
    Mapping {
        name: "SHIFTPER",
        scope: Scope::All,
        order: "shift_period_id",
        required: "",
        extra: "shift_period_id shift_id shift_start_hr_num",
    },
    Mapping {
        name: "CURRTYPE",
        scope: Scope::All,
        order: "curr_id",
        required: "",
        extra: "curr_id curr_short_name curr_name base_exch_rate",
    },
    Mapping {
        name: "UMEASURE",
        scope: Scope::All,
        order: "unit_id",
        required: "",
        extra: "unit_id unit_short_name unit_name",
    },
    Mapping {
        name: "TASKRSRC",
        scope: Scope::Project,
        order: "taskrsrc_id",
        required: "taskrsrc_id proj_id task_id rsrc_id role_id",
        extra: "rsrc_type rate_type cost_per_qty_source_type cost_qty_link_flag rollup_dates_flag target_qty remain_qty act_reg_qty act_ot_qty target_cost remain_cost act_reg_cost act_ot_cost cost_per_qty target_qty_per_hr remain_qty_per_hr target_lag_drtn_hr_cnt relag_drtn_hr_cnt target_start_date target_end_date act_start_date act_end_date restart_date reend_date rem_late_start_date rem_late_end_date acct_id curv_id",
    },
    Mapping {
        name: "ACTVTYPE",
        scope: Scope::All,
        order: "actv_code_type_id",
        required: "actv_code_type_id actv_code_type actv_code_type_scope proj_id",
        extra: "actv_short_len seq_num super_flag wbs_id",
    },
    Mapping {
        name: "ACTVCODE",
        scope: Scope::All,
        order: "actv_code_id",
        required: "actv_code_id actv_code_type_id short_name actv_code_name parent_actv_code_id",
        extra: "seq_num color",
    },
    Mapping {
        name: "TASKACTV",
        scope: Scope::Project,
        order: "task_id actv_code_type_id",
        required: "task_id actv_code_type_id actv_code_id proj_id",
        extra: "",
    },
    Mapping {
        name: "PCATTYPE",
        scope: Scope::All,
        order: "proj_catg_type_id",
        required: "",
        extra: "proj_catg_type_id proj_catg_short_len proj_catg_type seq_num super_flag",
    },
    Mapping {
        name: "PCATVAL",
        scope: Scope::All,
        order: "proj_catg_id",
        required: "",
        extra: "proj_catg_id proj_catg_type_id proj_catg_short_name proj_catg_name parent_proj_catg_id seq_num",
    },
    Mapping {
        name: "PROJPCAT",
        scope: Scope::Project,
        order: "proj_catg_type_id proj_catg_id",
        required: "",
        extra: "proj_id proj_catg_type_id proj_catg_id",
    },
    Mapping {
        name: "RCATTYPE",
        scope: Scope::All,
        order: "rsrc_catg_type_id",
        required: "",
        extra: "rsrc_catg_type_id rsrc_catg_short_len rsrc_catg_type seq_num super_flag",
    },
    Mapping {
        name: "RCATVAL",
        scope: Scope::All,
        order: "rsrc_catg_id",
        required: "",
        extra: "rsrc_catg_id rsrc_catg_type_id rsrc_catg_short_name rsrc_catg_name parent_rsrc_catg_id seq_num",
    },
    Mapping {
        name: "RSRCRCAT",
        scope: Scope::All,
        order: "rsrc_id rsrc_catg_type_id",
        required: "",
        extra: "rsrc_id rsrc_catg_type_id rsrc_catg_id",
    },
    Mapping {
        name: "ROLECATTYPE",
        scope: Scope::All,
        order: "role_catg_type_id",
        required: "",
        extra: "role_catg_type_id role_catg_short_len role_catg_type seq_num super_flag",
    },
    Mapping {
        name: "ROLECATVAL",
        scope: Scope::All,
        order: "role_catg_id",
        required: "",
        extra: "role_catg_id role_catg_type_id role_catg_short_name role_catg_name parent_role_catg_id seq_num",
    },
    Mapping {
        name: "ROLERCAT",
        scope: Scope::All,
        order: "role_id role_catg_type_id",
        required: "",
        extra: "role_id role_catg_type_id role_catg_id",
    },
    Mapping {
        name: "UDFTYPE",
        scope: Scope::All,
        order: "udf_type_id",
        required: "udf_type_id table_name udf_type_label logical_data_type",
        extra: "udf_type_name super_flag formula",
    },
    Mapping {
        name: "UDFVALUE",
        scope: Scope::Shared,
        order: "udf_type_id fk_id",
        required: "udf_type_id fk_id proj_id udf_text udf_date udf_number udf_code_id",
        extra: "table_name",
    },
];

pub(crate) const SIGNATURE: &[(&str, &str)] = &[
    ("NEXTKEY", "key_name key_seq_num"),
    ("SETTINGS", "namespace setting_name setting_value"),
];

pub(crate) fn mappings() -> impl Iterator<Item = &'static Mapping> {
    MAPPINGS.iter().chain(PROFILES.iter().map(|profile| &profile.mapping))
}

const fn file(name: &'static str, scope: Scope, order: &'static str) -> Mapping {
    Mapping { name, scope, order, required: "", extra: "" }
}

/// The tables an exchange file of a project holds beyond `mappings`. One the database does not have is left out.
const FILE_MAPPINGS: &[Mapping] = &[
    file("OBS", Scope::All, "obs_id"),
    file("PHASE", Scope::All, "phase_id"),
    file("FINTMPL", Scope::All, "fintmpl_id"),
    file("FINDATES", Scope::All, "fin_dates_id"),
    file("SCHEDOPTIONS", Scope::Project, "schedoptions_id"),
    file("BUDGCHNG", Scope::Project, "budg_chng_id"),
    file("WBSBUDG", Scope::Project, "wbs_budg_id"),
    file("ACCOUNT", Scope::All, "acct_id"),
    file("COSTTYPE", Scope::All, "cost_type_id"),
    file("ASGNMNTCATTYPE", Scope::All, "asgnmnt_catg_type_id"),
    file("ASGNMNTCATVAL", Scope::All, "asgnmnt_catg_id"),
    file("MEMOTYPE", Scope::All, "memo_type_id"),
    file("RSRCCURVDATA", Scope::All, "curv_id"),
    file("PROJEST", Scope::Project, "proj_est_id"),
    file("TASKFIN", Scope::Project, "fin_dates_id task_id"),
    file("PROJCOST", Scope::Project, "cost_item_id"),
    file("TASKPROC", Scope::Project, "proc_id"),
    file("WBSMEMO", Scope::Project, "wbs_memo_id"),
    file("TASKMEMO", Scope::Project, "memo_id"),
    file("ASGNMNTACAT", Scope::Project, "taskrsrc_id asgnmnt_catg_type_id"),
    file("TRSRCFIN", Scope::Project, "fin_dates_id taskrsrc_id"),
    file("WBSRSRC", Scope::Project, "wbsrsrc_id"),
    file("RISKTYPE", Scope::All, "risk_type_id"),
    file("TASKRISK", Scope::Project, "task_id risk_id"),
    file("THRSPARM", Scope::All, "thresh_parm_id"),
    file("PROJTHRS", Scope::Project, "thresh_id"),
    file("PROJISSU", Scope::Project, "issue_id"),
    file("FUNDSRC", Scope::All, "fund_id"),
    file("PROJFUND", Scope::Project, "proj_fund_id"),
    file("DOCCATG", Scope::All, "doc_catg_id"),
    file("DOCSTAT", Scope::All, "doc_status_id"),
    file("DOCUMENT", Scope::Project, "doc_id"),
    file("TASKDOC", Scope::Project, "taskdoc_id"),
];

/// The business tables an exchange file holds too.
const FILE_PROFILES: &[&str] = &["PROJRISK", "UDFCODE"];

/// Beside the list of projects: how many activities each has, and which projects relationships tie to each other. No tables of the database,
/// so that nobody waits for a million rows; under these names in the snapshot. `(name, its columns, what is asked)`.
pub(crate) const COUNTED: &[(&str, &[&str])] = &[("TASKCOUNT", &["proj_id", "activities"]), ("TASKTIES", &["proj_id", "pred_proj_id"])];

/// The question for one of `COUNTED`. `table` names a table as the database wants it, `text` makes a column text, `live` says which rows of a
/// table were not deleted.
pub(crate) fn counted_sql(name: &str, table: impl Fn(&str) -> String, text: impl Fn(&str) -> String, live: impl Fn(&str) -> &'static str) -> String {
    if name == "TASKCOUNT" {
        format!("SELECT {}, {} FROM (SELECT proj_id, COUNT(*) AS n FROM {} WHERE {} GROUP BY proj_id) c", text("proj_id"), text("n"), table("TASK"), live("TASK"))
    } else {
        format!("SELECT {}, {} FROM (SELECT DISTINCT proj_id, pred_proj_id FROM {} WHERE proj_id <> pred_proj_id AND {}) c", text("proj_id"), text("pred_proj_id"), table("TASKPRED"), live("TASKPRED"))
    }
}

/// The tables one read looks at.
pub(crate) fn mappings_for(scope: ReadScope) -> impl Iterator<Item = &'static Mapping> {
    mappings().chain(FILE_MAPPINGS.iter().filter(move |_| matches!(scope, ReadScope::File(_))))
}

/// The project a read takes out as a file: a column of a kind that is no text is left out there instead of refused.
pub(crate) fn project_file(scope: ReadScope) -> Option<i64> {
    match scope { ReadScope::File(id) => Some(id), _ => None }
}

/// The project a read is about.
pub(crate) fn project_of(scope: ReadScope) -> Option<i64> {
    match scope { ReadScope::Project(id) | ReadScope::File(id) => Some(id), _ => None }
}

/// The columns SAM's read-only D1 providers select from one table (upper-case name): the
/// fixed mapping's required and optional columns, or a business profile's retained column list.
/// sources to this list, so a source always names a column the providers actually read.
pub fn d1_columns(table: &str) -> Option<Vec<&'static str>> {
    if let Some(mapping) = MAPPINGS.iter().find(|mapping| mapping.name == table) {
        return Some(mapping.required.split_whitespace().chain(mapping.extra.split_whitespace()).collect());
    }
    PROFILES
.iter()
.find(|profile| profile.mapping.name == table)
.map(|profile| profile.columns.split_whitespace().collect())
}

impl Mapping {
    pub(crate) fn scope_columns_available(
        &self,
        has_columns: impl Fn(&str, &str) -> bool,
) -> bool {
        has_columns(self.name, self.order)
            && self.business().is_none_or(|scope| {
                has_columns(self.name, scope.local_columns())
                    && scope.dependencies().iter().all(|&(table, fields)| has_columns(table, fields))
            })
    }

    pub(crate) fn business(&self) -> Option<BusinessScope> {
        match self.scope {
            Scope::Business(scope) => Some(scope),
            _ => None,
        }
    }

    pub(crate) fn source_fields(&self, available: &BTreeSet<String>, scope: ReadScope) -> Vec<String> {
        if self.business().is_some() || matches!(scope, ReadScope::File(_)) {
            // Credentials are never read: they are no login route for SAM and are disclosed as unread. Nor is a document itself that the
            // database keeps: an exchange file names it and leaves it out.
            return available
.iter()
.filter(|field| !CREDENTIAL_COLUMNS.contains(&field.as_str()) && !(self.name == "DOCUMENT" && *field == "doc_content"))
.cloned()
.collect();
        }
        self.required
.split_whitespace()
.chain(self.extra.split_whitespace())
.chain("delete_date delete_session_id create_date update_date".split_whitespace())
.filter(|field| available.contains(*field))
.map(str::to_owned)
.collect()
    }

    pub(crate) fn reads(&self, scope: ReadScope) -> bool {
        let admin = self.business() == Some(BusinessScope::Admin);
        match scope {
            ReadScope::Inspect => false,
            ReadScope::Catalog => matches!(self.scope, Scope::Projects | Scope::Wbs),
            ReadScope::Project(_) => !admin,
            ReadScope::File(_) => self.business().is_none() || FILE_PROFILES.contains(&self.name),
            ReadScope::Admin => admin,
        }
    }

    pub(crate) fn project_parameter(&self, project: Option<i64>) -> Option<i64> {
        match self.scope {
            Scope::Projects
            | Scope::All
            | Scope::Business(BusinessScope::Global | BusinessScope::Admin) => None,
            _ => project,
        }
    }

    /// A dialect supplies only its fixed placeholder, qualified table names and calendar query.
    pub(crate) fn filter(
        &self,
        project: Option<i64>,
        param: &str,
        table: impl Fn(&str) -> String,
        calendar_filter: &str,
) -> String {
        match self.scope {
            Scope::Wbs => {
                let root_or_eps = format!(
                    "proj_node_flag='Y' OR proj_id IN (SELECT proj_id FROM {} WHERE project_flag='N')",
                    table("PROJECT")
);
                match project {
                    Some(_) => format!("proj_id={param} OR {root_or_eps}"),
                    None => root_or_eps,
                }
            }
            Scope::Tasks => {
                let links = table("TASKPRED");
                format!(
                    "proj_id={param} OR task_id IN (SELECT task_id FROM {links} WHERE pred_proj_id={param}) OR task_id IN (SELECT pred_task_id FROM {links} WHERE proj_id={param})"
)
            }
            Scope::Links => format!("proj_id={param} OR pred_proj_id={param}"),
            Scope::Calendars => calendar_filter.into(),
            Scope::Project => format!("proj_id={param}"),
            Scope::Shared => format!("proj_id IS NULL OR proj_id={param}"),
            Scope::Projects | Scope::All => "1=1".into(),
            Scope::Business(scope) => scope.filter(param, table),
        }
    }
}

pub(crate) fn count_hex_cell(remaining: &mut usize) {
    *remaining -= std::mem::size_of::<HexCell>();
}

pub(crate) fn count_cell(value: &Option<String>, remaining: &mut usize) -> Option<()> {
    *remaining = remaining.checked_sub(
        std::mem::size_of::<Option<String>>() + value.as_ref().map_or(0, String::len),
)?;
    Some(())
}
