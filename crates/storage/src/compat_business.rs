//! the database 22.12 Professional business data profile shared by both read-only providers.

use crate::compat_source::{Mapping, Scope};

pub struct Profile {
    pub(crate) mapping: Mapping,
    pub feature: &'static str,
    pub label: &'static str,
    pub columns: &'static str,
    pub note: &'static str,
    pub preview_only: bool,
}

impl Profile {
    pub fn name(&self) -> &'static str {
        self.mapping.name
    }

    pub fn key(&self) -> &'static str {
        self.mapping.order
    }

    pub fn scope(&self) -> &'static str {
        match self.mapping.scope {
            Scope::Business(S::Global | S::Admin) => "database",
            Scope::Business(S::Shared | S::ReportBatchMembers | S::ReportFilter | S::JobReport) => {
                "project and database"
            }
            _ => "project",
        }
    }
}

const fn profile(
    name: &'static str,
    feature: &'static str,
    label: &'static str,
    scope: BusinessScope,
    key: &'static str,
    columns: &'static str,
    note: &'static str,
    preview_only: bool,
) -> Profile {
    Profile {
        mapping: Mapping { name, scope: Scope::Business(scope), order: key, required: "", extra: "" },
        feature,
        label,
        columns,
        note,
        preview_only,
    }
}

use BusinessScope as S;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum BusinessScope {
    Global,
    Project,
    Shared,
    ReportBatchMembers,
    ReportFilter,
    JobReport,
    Scenario,
    DocumentReview,
    DocumentReviewTask,
    Iteration,
    IterationGoal,
    Timesheet,
    TimesheetHours,
    WbsResource,
    Discussion,
    WorkflowUser,
    /// users, security and settings tables (plan D3, D4): read only through ReadScope::Admin.
    Admin,
}

impl BusinessScope {
    pub(crate) fn dependencies(self) -> &'static [(&'static str, &'static str)] {
        match self {
            S::Global | S::Admin | S::Project | S::Shared => &[],
            S::ReportBatchMembers => &[("RPT", "rpt_id proj_id"), ("RPTBATCH", "rpt_batch_id proj_id")],
            S::ReportFilter | S::JobReport => &[("RPT", "rpt_id proj_id")],
            S::Scenario => &[("SCENPROJ", "scenario_id proj_id")],
            S::DocumentReview => &[("DOCUMENT", "doc_id proj_id")],
            S::DocumentReviewTask => &[("DOCREVIEW", "doc_review_id doc_id"), ("DOCUMENT", "doc_id proj_id")],
            S::Iteration => &[("RELEASE", "release_id proj_id")],
            S::IterationGoal => &[("ITERATION", "iteration_id release_id"), ("RELEASE", "release_id proj_id")],
            S::Timesheet => &[
                ("RSRCHOUR", "ts_id rsrc_id proj_id taskrsrc_id"),
                ("TASKRSRC", "taskrsrc_id proj_id"),
                ("TSAUDIT", "ts_id rsrc_id proj_id"),
            ],
            S::TimesheetHours => &[("TASKRSRC", "taskrsrc_id proj_id")],
            S::WbsResource => &[("WBSRSRC", "wbsrsrc_id proj_id")],
            S::Discussion => &[("DISCUSSION", "discussion_id task_id"), ("TASK", "task_id proj_id")],
            S::WorkflowUser => &[("WORKFLOW", "work_flow_id proj_id")],
        }
    }

    pub(crate) fn local_columns(self) -> &'static str {
        match self {
            S::Global | S::Admin => "",
            S::Project | S::Shared => "proj_id",
            S::ReportBatchMembers => "rpt_batch_id rpt_id",
            S::ReportFilter | S::JobReport => "rpt_id",
            S::Scenario => "scenario_id",
            S::DocumentReview => "doc_id",
            S::DocumentReviewTask => "doc_review_id",
            S::Iteration => "release_id",
            S::IterationGoal => "iteration_id",
            S::Timesheet => "ts_id rsrc_id",
            S::TimesheetHours => "proj_id taskrsrc_id",
            S::WbsResource => "wbsrsrc_id",
            S::Discussion => "discussion_id",
            S::WorkflowUser => "work_flow_id",
        }
    }

    pub(crate) fn filter(self, param: &str, table: impl Fn(&str) -> String) -> String {
        let parent = |name, key| {
            let parent = table(name);
            format!("EXISTS (SELECT 1 FROM {parent} b WHERE b.{key}=compat_row.{key} AND b.proj_id={param})")
        };
        let report = || {
            let report = table("RPT");
            format!("EXISTS (SELECT 1 FROM {report} b WHERE b.rpt_id=compat_row.rpt_id AND (b.proj_id IS NULL OR b.proj_id={param}))")
        };
        let assignment = |alias: &str| {
            let assignments = table("TASKRSRC");
            format!("({alias}.proj_id={param} OR ({alias}.proj_id IS NULL AND EXISTS (SELECT 1 FROM {assignments} a WHERE a.taskrsrc_id={alias}.taskrsrc_id AND a.proj_id={param})))")
        };
        match self {
            S::Global | S::Admin => "1=1".into(),
            S::Project => format!("compat_row.proj_id={param}"),
            S::Shared => format!("compat_row.proj_id IS NULL OR compat_row.proj_id={param}"),
            S::ReportBatchMembers => {
                let batch = table("RPTBATCH");
                format!("{} AND EXISTS (SELECT 1 FROM {batch} b WHERE b.rpt_batch_id=compat_row.rpt_batch_id AND (b.proj_id IS NULL OR b.proj_id={param}))", report())
            }
            S::ReportFilter => format!("compat_row.rpt_id IS NULL OR {}", report()),
            S::JobReport => report(),
            S::Scenario => parent("SCENPROJ", "scenario_id"),
            S::DocumentReview => parent("DOCUMENT", "doc_id"),
            S::DocumentReviewTask => {
                let review = table("DOCREVIEW");
                let document = table("DOCUMENT");
                format!("EXISTS (SELECT 1 FROM {review} v JOIN {document} d ON d.doc_id=v.doc_id WHERE v.doc_review_id=compat_row.doc_review_id AND d.proj_id={param})")
            }
            S::Iteration => parent("RELEASE", "release_id"),
            S::IterationGoal => {
                let iteration = table("ITERATION");
                let release = table("RELEASE");
                format!("EXISTS (SELECT 1 FROM {iteration} i JOIN {release} r ON r.release_id=i.release_id WHERE i.iteration_id=compat_row.iteration_id AND r.proj_id={param})")
            }
            S::Timesheet => {
                let hours = table("RSRCHOUR");
                let audit = table("TSAUDIT");
                format!("EXISTS (SELECT 1 FROM {hours} h WHERE h.ts_id=compat_row.ts_id AND h.rsrc_id=compat_row.rsrc_id AND {}) OR EXISTS (SELECT 1 FROM {audit} a WHERE a.ts_id=compat_row.ts_id AND a.rsrc_id=compat_row.rsrc_id AND a.proj_id={param})", assignment("h"))
            }
            S::TimesheetHours => assignment("compat_row"),
            S::WbsResource => parent("WBSRSRC", "wbsrsrc_id"),
            S::Discussion => {
                let discussion = table("DISCUSSION");
                let task = table("TASK");
                format!("EXISTS (SELECT 1 FROM {discussion} d JOIN {task} t ON t.task_id=d.task_id WHERE d.discussion_id=compat_row.discussion_id AND t.proj_id={param})")
            }
            S::WorkflowUser => parent("WORKFLOW", "work_flow_id"),
        }
    }
}

// Source keys and scalar columns from ppmSchema.xml and the SQLite/SQL Server 22.12 DDL.
// A field absent from this list remains in Source, including future stored columns.
pub const PROFILES: &[Profile] = &[
    profile(
        "RPT", "Reports", "Report definitions", S::Shared, "rpt_id",
        "rpt_id global_flag rpt_type rpt_name rpt_area rpt_group_id proj_id rpt_state last_run_date user_id",
        "Report layout, scope flag and state codes need a native report capture.",
        false,
),
    profile(
        "RPTBATCH", "Reports", "Report batches", S::Shared, "rpt_batch_id",
        "rpt_batch_id rpt_batch_name proj_id",
        "Native population and workflow behavior await end testing.",
        false,
),
    profile(
        "RPTGROUP", "Reports", "Report groups", S::Global, "rpt_group_id",
        "rpt_group_id rpt_group_seq_num rpt_group_name parent_group_id",
        "Native population and workflow behavior await end testing.",
        false,
),
    profile(
        "RPTLIST", "Reports", "Report batch members", S::ReportBatchMembers, "rpt_batch_id rpt_id",
        "rpt_batch_id rpt_id seq_num",
        "Native population and workflow behavior await end testing.",
        false,
),
    profile(
        "FILTPROP", "Activity Filters", "Saved filters", S::ReportFilter, "filter_id",
        "filter_id table_name filter_type filter_name user_id rpt_id",
        "Filter predicates and scope codes need a native saved-filter capture.",
        false,
),
    profile(
        "GCHANGE", "Global Change", "Global Change specifications", S::Global, "gchange_id",
        "gchange_id gchange_name user_id table_name",
        "Condition and action payloads and subject tokens need a native specification capture.",
        false,
),
    profile(
        "PROCGROUP", "Activity Step Templates", "Step templates", S::Global, "proc_group_id",
        "proc_group_id seq_num proc_group_name",
        "Native population and workflow behavior await end testing.",
        false,
),
    profile(
        "PROCITEM", "Activity Step Templates", "Template steps", S::Global, "proc_item_id",
        "proc_item_id proc_group_id seq_num proc_name proc_wt",
        "Step weight behavior and description encoding need a native template capture.",
        false,
),
    profile(
        "PROJRISK", "Risks", "Project risk register", S::Project, "risk_id",
        "risk_id proj_id add_date status_code risk_name risk_desc risk_type_id rsrc_id risk_to_type identified_by_id response_type response_text pre_rsp_prblty pre_rsp_schd_prblty pre_rsp_cost_prblty post_rsp_prblty post_rsp_schd_prblty post_rsp_cost_prblty risk_cause risk_effect notes risk_code",
        "Risk status, type, response and level codes, and the two description fields, need a native capture before assigning SAM risk categories or scores.",
        false,
),
    profile(
        "RISKCTRL", "Risks", "Risk controls", S::Project, "risk_id",
        "risk_id proj_id",
        "The control payload needs a native risk capture.",
        false,
),
    profile(
        "UDFCODE", "User Defined Fields", "Coded UDF values", S::Global, "udf_code_id",
        "udf_code_id udf_type_id seq_num short_name udf_code_name parent_udf_code_id",
        "Code hierarchy and permitted coded-value subjects need native comparison.",
        false,
),
    profile(
        "RSRCCURV", "Resource Curves", "Resource curve definitions", S::Global, "curv_id",
        "curv_id curv_name default_flag",
        "The 21-point payload encoding and normalization need a native resource curve capture.",
        false,
),
    profile(
        "RFOLIO", "Portfolios", "Resource portfolios", S::Global, "rfolio_id",
        "rfolio_id user_id rfolio_name rfolio_type rfolio_descr team_capacity_pct parent_rfolio_id",
        "Portfolio rules and capacity interpretation need a native capture.",
        false,
),
    profile(
        "RLFOLIO", "Portfolios", "Role portfolios", S::Global, "rlfolio_id",
        "rlfolio_id user_id rlfolio_name rlfolio_type rlfolio_descr",
        "Portfolio rule encoding needs a native capture.",
        false,
),
    profile(
        "ROLFOLIO", "Portfolios", "Role portfolio members", S::Global, "rlfolio_id role_id",
        "rlfolio_id role_id",
        "Native population and workflow behavior await end testing.",
        false,
),
    profile(
        "RSRFOLIO", "Portfolios", "Resource portfolio members", S::Global, "rfolio_id rsrc_id",
        "rfolio_id rsrc_id",
        "Native population and workflow behavior await end testing.",
        false,
),
    profile(
        "LOCATION", "Project and Resource Details", "Locations", S::Global, "location_id",
        "location_id location_name location_type address_line1 address_line2 address_line3 city_name municipality_name state_name state_code country_name country_code postal_code longitude latitude",
        "Geometry and assignment to project or resource records need a native capture.",
        true,
),
    profile(
        "POBS", "Organizational Breakdown Structure", "Performing OBS", S::Global, "pobs_id",
        "pobs_id seq_num pobs_name pobs_parent_id pobs_descr pobs_manager",
        "Performing OBS assignments and user visibility need a native capture.",
        true,
),
    profile(
        "SCENARIO", "Project Scenarios", "Scenarios", S::Scenario, "scenario_id",
        "scenario_id scenario_name user_id table_name fk_id scenario_type view_pref_id view_type",
        "The polymorphic owner and saved view need a native capture. Preview scopes scenarios through project membership.",
        true,
),
    profile(
        "SCENPROJ", "Project Scenarios", "Scenario projects", S::Project, "scenario_id proj_id",
        "scenario_id proj_id selected_flag",
        "Native population and workflow behavior await end testing.",
        true,
),
    profile(
        "SCENROLE", "Project Scenarios", "Scenario roles", S::Scenario, "scenario_id role_id",
        "scenario_id role_id selected_flag",
        "Native population and workflow behavior await end testing.",
        true,
),
    profile(
        "SCENUSER", "Project Scenarios", "Scenario users", S::Scenario, "scenario_id user_id",
        "scenario_id user_id",
        "Native population and workflow behavior await end testing.",
        true,
),
    profile(
        "TRAKVIEW", "Tracking Layouts", "Tracking views", S::Global, "track_view_id",
        "track_view_id display_type track_view_name web_view_flag user_id",
        "Layout payload and display types need a native Tracking capture.",
        false,
),
    profile(
        "RSRCANVIEW", "Tracking Layouts", "Resource analysis views", S::Global, "rsrcan_view_id",
        "rsrcan_view_id rsrcan_view_name user_id rsrcan_view_type",
        "View settings and type codes need a native capture.",
        true,
),
    profile(
        "RSRCANDASH", "Tracking Layouts", "Resource analysis dashboard membership", S::Global, "dashboard_id rsrcan_view_id",
        "dashboard_id rsrcan_view_id seq_num",
        "Native population and workflow behavior await end testing.",
        true,
),
    profile(
        "BASETYPE", "Baselines", "Baseline types", S::Global, "base_type_id",
        "base_type_id base_type_seq_num base_type",
        "Baseline type assignments and default selection need a native capture.",
        false,
),
    profile(
        "JOBSVC", "Job Services", "Jobs", S::Global, "job_id",
        "job_id parent_job_id seq_num audit_flag job_type job_name user_id last_run_date status_code recur_type submitted_date last_error_descr audit_file_path",
        "Status codes and recurrence or job payloads need native Job Services captures.",
        false,
),
    profile(
        "JOBRPT", "Job Services", "Job reports", S::JobReport, "job_id rpt_id",
        "job_id rpt_id table_name fk_id personal_portal_flag",
        "Report payload and target discriminator need a native job capture.",
        false,
),
    profile(
        "JOBLOG", "Job Services", "Job logs", S::Global, "job_id",
        "job_id",
        "Log encoding needs a native job capture.",
        false,
),
    profile(
        "PROJPROP", "Project and Resource Details", "Project properties", S::Project, "proj_id prop_name",
        "proj_id prop_name",
        "Property values and key meanings need native captures.",
        false,
),
    profile(
        "RSRCPROP", "Project and Resource Details", "Resource properties", S::Global, "rsrc_id prop_name",
        "rsrc_id prop_name",
        "Property values and key meanings need native captures.",
        false,
),
    profile(
        "DOCREVIEW", "Work Products and Documents", "Document reviews", S::DocumentReview, "doc_review_id",
        "doc_review_id doc_id user_id review_name review_descr review_type due_date status",
        "Native population and workflow behavior await end testing.",
        true,
),
    profile(
        "DOCREVIEWTASK", "Work Products and Documents", "Document review tasks", S::DocumentReviewTask, "review_task_id",
        "review_task_id doc_review_id user_id review_date comments priority status attachment_uuid",
        "Native population and workflow behavior await end testing.",
        true,
),
    profile(
        "RELITEMS", "Work Products and Documents", "Related items", S::Project, "item_type_id fk_id related_item_type_id related_fk_id",
        "item_type_id fk_id related_item_type_id related_fk_id proj_id",
        "Endpoint types and the meaning of each relationship need native captures.",
        true,
),
    profile(
        "REITTYPE", "Work Products and Documents", "Related item types", S::Global, "related_item_type_id",
        "related_item_type_id related_item table_name",
        "Native population and workflow behavior await end testing.",
        true,
),
    profile(
        "FACTVAL", "Size Factors", "Size factor values", S::Global, "fact_val_id",
        "fact_val_id fact_id fact_value fact_value_descr",
        "Native population and workflow behavior await end testing.",
        true,
),
    profile(
        "ITERATION", "Iterations", "Iterations", S::Iteration, "iteration_id",
        "iteration_id release_id iteration_name start_date end_date termination_date capacity_pct remain_qty",
        "Native population and workflow behavior await end testing.",
        true,
),
    profile(
        "ITERDAYS", "Iterations", "Iteration days", S::Project, "task_id day_number",
        "task_id day_number proj_id iteration_id act_work_qty remain_work_qty",
        "Native population and workflow behavior await end testing.",
        true,
),
    profile(
        "ITERGOAL", "Iterations", "Iteration goals", S::IterationGoal, "iter_goal_id",
        "iter_goal_id iteration_id goal_name goal_descr status_code rfolio_id",
        "Native population and workflow behavior await end testing.",
        true,
),
    profile(
        "TIMESHT", "Timesheets", "Timesheet headers", S::Timesheet, "ts_id rsrc_id",
        "ts_id rsrc_id daily_flag status_code user_id last_recv_date status_date",
        "Approval states, notes, and overhead-only sheet visibility need a native timesheet capture.",
        true,
),
    profile(
        "TSDATES", "Timesheets", "Timesheet periods", S::Global, "ts_id",
        "ts_id start_date end_date",
        "Native population and workflow behavior await end testing.",
        true,
),
    profile(
        "TSAUDIT", "Timesheets", "Timesheet audit", S::Project, "ts_audit_id",
        "ts_audit_id audit_date rsrc_id rsrc_short_name rsrc_name ts_status_code reg_hrs reg_ot_hrs pend_reg_hrs pend_reg_ot_hrs oh_hrs oh_ot_hrs pend_oh_hrs pend_oh_ot_hrs ts_id ts_start_date ts_end_date proj_id proj_short_name ts_task_status user_id user_name approving_as",
        "Audit totals and approval roles need a native capture.",
        true,
),
    profile(
        "TSDELEGATE", "Timesheets", "Timesheet delegates", S::Shared, "ts_delegate_id",
        "ts_delegate_id user_id ts_delegate_user_id proj_id active_flag",
        "Native population and workflow behavior await end testing.",
        true,
),
    profile(
        "RSRCHOUR", "Timesheets", "Timesheet hours", S::TimesheetHours, "rsrc_hr_id",
        "rsrc_hr_id rsrc_id ts_id task_ts_flag taskrsrc_id nonwork_type_id proj_id pend_hr_cnt hr_cnt pend_ot_hr_cnt ot_hr_cnt work_date status_code",
        "Pending and approved hours are shown separately. Placeholder and overhead behavior need a native capture.",
        true,
),
    profile(
        "SUMTASK", "Project Summaries", "WBS activity summaries", S::Project, "proj_id wbs_id",
        "proj_id wbs_id bcwp bcws eac eac_work_qty etc etc_work_qty perfm_work_qty sched_work_qty complete_cnt active_cnt notstarted_cnt base_complete_cnt base_active_cnt base_notstarted_cnt act_drtn_hr_cnt total_drtn_hr_cnt base_drtn_hr_cnt remain_drtn_hr_cnt total_float_hr_cnt act_end_date act_start_date base_end_date base_start_date reend_date restart_date act_this_per_work_cost act_this_per_work_qty act_this_per_equip_cost act_this_per_equip_qty act_this_per_mat_cost act_cost act_equip_cost act_expense_cost act_mat_cost act_work_cost act_equip_qty act_work_qty base_cost base_equip_cost base_expense_cost base_mat_cost base_work_cost base_equip_qty base_work_qty remain_cost remain_equip_cost remain_expense_cost remain_mat_cost remain_work_cost remain_equip_qty remain_work_qty target_cost target_equip_cost target_expense_cost target_mat_cost target_work_cost target_equip_qty target_work_qty total_cost total_equip_cost total_expense_cost total_mat_cost total_work_cost total_equip_qty total_work_qty target_start_date target_end_date target_drtn_hr_cnt",
        "Stored values need native comparison before use in a calculated summary.",
        false,
),
    profile(
        "SUMTASKSPREAD", "Project Summaries", "WBS activity spread summaries", S::Project, "proj_id wbs_id start_date end_date spread_type",
        "proj_id wbs_id start_date end_date spread_type act_cost act_equip_cost act_expense_cost act_mat_cost act_work_cost act_equip_qty act_work_qty base_cost base_equip_cost base_expense_cost base_mat_cost base_work_cost base_equip_qty base_work_qty late_remain_cost late_remain_equip_cost late_remain_expense_cost late_remain_mat_cost late_remain_work_cost late_remain_equip_qty late_remain_work_qty remain_cost remain_equip_cost remain_expense_cost remain_mat_cost remain_work_cost remain_equip_qty remain_work_qty target_cost target_equip_cost target_expense_cost target_mat_cost target_work_cost target_equip_qty target_work_qty total_cost total_equip_cost total_expense_cost total_mat_cost total_work_cost total_equip_qty total_work_qty bcwp bcws eac eac_work_qty etc etc_work_qty perfm_work_qty sched_work_qty fin_period_act_work_qty fin_period_act_work_cost fin_period_act_equip_qty fin_period_act_equip_cost fin_period_act_mat_cost fin_period_act_expense_cost fin_period_total_work_qty fin_period_total_work_cost fin_period_total_equip_qty fin_period_total_equip_cost fin_period_total_mat_cost fin_period_total_expense_cost fin_period_total_cost fin_period_act_cost fin_period_bcwp fin_period_perfm_work_qty fin_period_eac fin_period_eac_work_qty fin_period_bcws fin_period_sched_work_qty",
        "Spread type, date boundaries and financial buckets need a native summary capture.",
        false,
),
    profile(
        "SUMTRSRC", "Project Summaries", "WBS resource summaries", S::Shared, "sumtrsrc_id",
        "sumtrsrc_id proj_id wbs_id start_date end_date spread_type rsrc_id role_id act_start_date act_end_date remain_start_date remain_end_date overalloc_date staffed_act_qty unstaffed_act_qty staffed_act_cost unstaffed_act_cost staffed_act_ot_qty unstaffed_act_ot_qty staffed_act_ot_cost unstaffed_act_ot_cost staffed_act_reg_cost unstaffed_act_reg_cost staffed_act_reg_qty unstaffed_act_reg_qty staffed_late_remain_qty unstaffed_late_remain_qty staffed_late_remain_cost unstaffed_late_remain_cost staffed_remain_qty unstaffed_remain_qty staffed_remain_cost unstaffed_remain_cost staffed_target_qty unstaffed_target_qty staffed_target_cost unstaffed_target_cost staffed_total_qty unstaffed_total_qty staffed_total_cost unstaffed_total_cost fin_period_act_qty fin_period_act_cost fin_period_total_qty fin_period_total_cost",
        "Staffed and unstaffed values, global scope and spread boundaries need a native summary capture.",
        false,
),
    profile(
        "SUMPROJCOST", "Project Summaries", "WBS cost summaries", S::Project, "proj_id wbs_id cost_type_id start_date end_date spread_type",
        "proj_id wbs_id cost_type_id start_date end_date spread_type act_cost remain_cost target_cost total_cost",
        "Cost type and spread dimensions need a native summary capture.",
        false,
),
    profile(
        "TASKSUM", "Project Summaries", "Activity summaries", S::Project, "task_sum_id",
        "task_sum_id wbs_id proj_id complete_cnt active_cnt notstarted_cnt base_complete_cnt base_active_cnt base_notstarted_cnt act_drtn_hr_cnt act_equip_qty act_work_qty total_drtn_hr_cnt base_drtn_hr_cnt base_work_qty base_equip_qty etc_work_qty remain_drtn_hr_cnt remain_work_qty remain_equip_qty total_float_hr_cnt act_expense_cost act_work_cost act_equip_cost base_expense_cost base_work_cost base_equip_cost bcwp etc bcws remain_expense_cost remain_work_cost remain_equip_cost perfm_work_qty sched_work_qty act_end_date act_start_date base_end_date base_start_date reend_date restart_date act_this_per_work_cost act_this_per_work_qty act_this_per_equip_cost act_this_per_equip_qty base_mat_cost remain_mat_cost act_mat_cost act_this_per_mat_cost",
        "The spread payload and rollup behavior need a native summary capture.",
        false,
),
    profile(
        "TASKSUMFIN", "Project Summaries", "Activity financial summaries", S::Project, "task_sum_fin_id",
        "task_sum_fin_id fin_dates_id wbs_id proj_id task_sum_id act_work_qty act_work_cost act_equip_qty act_equip_cost act_mat_cost act_expense_cost total_work_qty total_work_cost total_equip_qty total_equip_cost total_mat_cost total_expense_cost total_cost act_cost bcwp perfm_work_qty etc etc_work_qty eac eac_work bcws acwp sched_work_qty base_cost base_work_qty base_work_cost base_mat_cost base_equip_cost base_equip_qty base_expense_cost remain_cost remain_work_qty remain_work_cost remain_mat_cost remain_equip_cost remain_equip_qty remain_expense_cost target_cost target_equip_cost target_equip_qty target_expense_cost target_mat_cost target_work_cost target_work_qty late_remain_work_qty late_remain_work_cost late_remain_equip_cost late_remain_equip_qty late_remain_cost late_remain_mat_cost late_remain_expense_cost",
        "Financial-period totals and publication behavior need a native summary capture.",
        false,
),
    profile(
        "TRSRCSUM", "Project Summaries", "Activity resource summaries", S::Shared, "taskrsrc_sum_id",
        "taskrsrc_sum_id proj_id rsrc_id role_id skill_level overalloc_date",
        "The spread payload, global totals and over-allocation need a native summary capture.",
        false,
),
    profile(
        "TRSRCSUMFN", "Project Summaries", "Activity resource financial summaries", S::Shared, "trsrc_sum_fin_id",
        "trsrc_sum_fin_id fin_dates_id proj_id rsrc_id role_id taskrsrc_sum_id act_qty act_cost act_ot_qty act_reg_qty act_ot_cost act_reg_cost total_qty total_cost remain_qty remain_cost target_qty target_cost staffed_remain_qty unstaffed_remain_qty staffed_remain_cost unstaffed_remain_cost staffed_late_remain_qty unstaffed_late_remain_qty staffed_late_remain_cost unstaffed_late_remain_cost late_remain_qty late_remain_cost",
        "Financial-period totals and global rows need a native summary capture.",
        false,
),
    profile(
        "WBSRSRC_QTY", "WBS Resource Planning", "WBS resource quantity buckets", S::WbsResource, "wbsrsrc_id week_start month_start",
        "wbsrsrc_id week_start month_start qty fin_dates_id1 fin_qty1 fin_dates_id2 fin_qty2",
        "Both financial-period references and quantities are retained. Native period overlap and assignment behavior need capture.",
        true,
),
    profile(
        "DISCUSSION_READ", "Activity Discussions", "Discussion read receipts", S::Discussion, "discussion_id user_id",
        "discussion_id user_id",
        "Native population and workflow behavior await end testing.",
        true,
),
    profile(
        "TMPLCATG", "Forms and Workflow", "Template categories", S::Global, "tmplcatg_catg_id",
        "tmplcatg_catg_id catg_name project_flag process_flag",
        "Native population and workflow behavior await end testing.",
        true,
),
    profile(
        "FORMCATG", "Forms and Workflow", "Form categories", S::Global, "form_catg_id",
        "form_catg_id form_catg_name",
        "Native population and workflow behavior await end testing.",
        true,
),
    profile(
        "FORMPROJ", "Forms and Workflow", "Project form templates", S::Project, "form_tmpl_id proj_id",
        "form_tmpl_id proj_id",
        "Native population and workflow behavior await end testing.",
        true,
),
    profile(
        "FORMTMPL", "Forms and Workflow", "Form templates", S::Global, "form_tmpl_id",
        "form_tmpl_id form_tmpl_name form_tmpl_desc form_catg_id",
        "The form definition payload needs a native capture.",
        true,
),
    profile(
        "WKFLTMPL", "Forms and Workflow", "Workflow templates", S::Global, "wkfl_tmpl_id",
        "wkfl_tmpl_id template_name project_flag wk_external_key tmplcatg_catg_id",
        "Workflow execution and external keys need a native capture.",
        true,
),
    profile(
        "WKFLUSER", "Forms and Workflow", "Workflow users", S::WorkflowUser, "work_flow_id user_id stage_num",
        "work_flow_id user_id stage_num comments",
        "Native population and workflow behavior await end testing.",
        true,
),
    profile(
        "WBRSCAT", "WBS Resource Planning", "WBS resource planning categories", S::Global, "wbrs_cat_id",
        "wbrs_cat_id wbrs_cat_name",
        "Native population and workflow behavior await end testing.",
        true,
),
    profile(
        "IMAGEDATA", "Images", "Image metadata", S::Global, "image_id",
        "image_id image_name image_extension default_flag image_purpose image_description",
        "The original image and thumbnail are kept as source data.",
        true,
),
    profile(
        "USERS", "Administration", "Enterprise users", S::Admin, "user_id",
        "user_id",
        "Read only for the D3 and D4 reviewed readers; credential columns are never read. The ordering key is unverified against a native capture.",
        true,
),
    profile(
        "PROFPRIV", "Administration", "Security profile privileges", S::Admin, "prof_id",
        "prof_id",
        "Read only for the D3 and D4 reviewed readers; credential columns are never read. The ordering key is unverified against a native capture.",
        true,
),
    profile(
        "OBSPROJ", "Administration", "OBS project access", S::Admin, "obs_id",
        "obs_id",
        "Read only for the D3 and D4 reviewed readers; credential columns are never read. The ordering key is unverified against a native capture.",
        true,
),
    profile(
        "UACCESS", "Administration", "User project access", S::Admin, "user_id",
        "user_id",
        "Read only for the D3 and D4 reviewed readers; credential columns are never read. The ordering key is unverified against a native capture.",
        true,
),
    profile(
        "RSRCSEC", "Administration", "User resource access", S::Admin, "user_id",
        "user_id",
        "Read only for the D3 and D4 reviewed readers; credential columns are never read. The ordering key is unverified against a native capture.",
        true,
),
    profile(
        "PCATUSER", "Administration", "User project code access", S::Admin, "user_id",
        "user_id",
        "Read only for the D3 and D4 reviewed readers; credential columns are never read. The ordering key is unverified against a native capture.",
        true,
),
    profile(
        "PUBUSER", "Administration", "Published user rows", S::Admin, "user_id",
        "user_id",
        "Read only for the D3 and D4 reviewed readers; credential columns are never read. The ordering key is unverified against a native capture.",
        true,
),
    profile(
        "USERENG", "Administration", "User engine rows", S::Admin, "user_id",
        "user_id",
        "Read only for the D3 and D4 reviewed readers; credential columns are never read. The ordering key is unverified against a native capture.",
        true,
),
    profile(
        "USER_ACCEPTANCE_CONSENTNORMAL", "Administration", "User consent rows", S::Admin, "user_id",
        "user_id",
        "Read only for the D3 and D4 reviewed readers; credential columns are never read. The ordering key is unverified against a native capture.",
        true,
),
    profile(
        "PREFER", "Administration", "Administrative preferences", S::Admin, "prefer_id",
        "prefer_id",
        "Read only for the D3 and D4 reviewed readers; credential columns are never read. The ordering key is unverified against a native capture.",
        true,
),
    profile(
        "SETTINGS", "Administration", "Settings", S::Admin, "namespace setting_name",
        "namespace setting_name",
        "Read only for the D3 and D4 reviewed readers; credential columns are never read. The ordering key is unverified against a native capture.",
        true,
),
    profile(
        "USERDATA", "Administration", "User data rows", S::Admin, "user_id",
        "user_id",
        "Read only for the D3 and D4 reviewed readers; credential columns are never read. The ordering key is unverified against a native capture.",
        true,
),
    profile(
        "USERCOL", "Administration", "User column labels", S::Admin, "user_col_id",
        "user_col_id",
        "Read only for the D3 and D4 reviewed readers; credential columns are never read. The ordering key is unverified against a native capture.",
        true,
),
    profile(
        "USERSET", "Administration", "User settings", S::Admin, "user_id",
        "user_id",
        "Read only for the D3 and D4 reviewed readers; credential columns are never read. The ordering key is unverified against a native capture.",
        true,
),
    profile(
        "ADMIN_CONFIG", "Administration", "Administrative configuration", S::Admin, "config_name",
        "config_name",
        "Read only for the D3 and D4 reviewed readers; credential columns are never read. The ordering key is unverified against a native capture.",
        true,
),
];
