use sam_commands::compat_database::{self, Provider, ReadScope, Snapshot, SourceTable};

fn table(name: &'static str, fields: &'static str, rows: &[&[&str]]) -> SourceTable {
    SourceTable {
        name,
        fields: fields.split_whitespace().map(str::to_owned).collect(),
        rows: rows
.iter()
.map(|row| {
                row.iter()
.map(|cell| (!cell.is_empty()).then(|| (*cell).to_owned()))
.collect()
            })
.collect(),
        hex_cells: Vec::new(),
    }
}

struct Fixture;

impl Provider for Fixture {
    fn read_snapshot(&self, scope: ReadScope) -> Result<Snapshot, String> {
        let mut tables = vec![
            table(
                "PROJECT",
                "proj_id proj_short_name project_flag orig_proj_id clndr_id critical_path_type critical_drtn_hr_cnt plan_start_date last_recalc_date plan_end_date",
                &[
                    &[
                        "1",
                        "JOB",
                        "Y",
                        "",
                        "20",
                        "CT_TotFloat",
                        "0",
                        "2026-11-09 08:00:00",
                        "2026-11-09 08:00:00",
                        "",
                    ],
                    &["2", "PEER", "Y", "", "20", "CT_TotFloat", "0", "", "", ""],
                    &["3", "EPS", "N", "", "", "", "", "", "", ""],
                ],
),
            table(
                "PROJWBS",
                "proj_id wbs_id wbs_short_name wbs_name proj_node_flag parent_wbs_id",
                &[
                    &["1", "10", "ROOT", "Test Project", "Y", "30"],
                    &["1", "11", "WORK", "Work", "N", "10"],
                    &["3", "30", "EPS", "Construction", "N", ""],
                ],
),
        ];
        if let ReadScope::Project(1) = scope {
            let days: String = (1..=7)
.map(|day| {
                    if (2..=6).contains(&day) {
                        format!("(0||{day}()((0||0(s|08:00|f|12:00)())(0||1(s|13:00|f|17:00)())))")
                    } else {
                        format!("(0||{day}()())")
                    }
                })
.collect();
            let week = format!("(0||CalendarData()((0||DaysOfWeek()({days}))(0||Exceptions()())))");
            tables.extend([
                table("CALENDAR", "clndr_id clndr_name clndr_type base_clndr_id clndr_data day_hr_cnt week_hr_cnt month_hr_cnt year_hr_cnt",
                    &[
                        &["19","Shared","CA_Base","",&week,"8","40","160","1920"],
                        &["20","Work Week","CA_Project","19",&week,"8","40","160","1920"],
                    ]),
                table("TASK", "proj_id task_id task_code clndr_id duration_type task_type status_code complete_pct_type cstr_type cstr_date cstr_type2 cstr_date2 target_drtn_hr_cnt remain_drtn_hr_cnt act_start_date act_end_date task_name wbs_id expect_end_date target_end_date delete_date",
                    &[
                        &["1","31","A","20","DT_FixedDUR2","TT_Task","TK_NotStart","CP_Drtn","","","","","8.333333333333334","8.333333333333334","","","First","11","","2026-11-10 12:30:00",""],
                        &["1","34","B","20","DT_FixedDUR2","TT_Task","TK_NotStart","CP_Drtn","","","","","8","8","","","Second","11","","",""],
                        &["2","32","C","20","","","","","","","","","","","","","Peer","","","",""],
                        &["1","33","D","20","","","","","","","","","","","","","Deleted","","","","2026-11-10 12:30:00"],
                    ]),
                table("TASKPRED", "proj_id pred_proj_id task_pred_id pred_task_id task_id pred_type lag_hr_cnt",
                    &[
                        &["1","1","41","31","34","PR_FS","0.5"],
                        &["1","2","42","32","31","PR_SS","-1"],
                        &["1","2","43","88","31","PR_FS","0"],
                    ]),
                table("RSRC", "rsrc_id rsrc_short_name rsrc_name rsrc_type", &[&["52","LAB","Labor","RT_Labor"]]),
                table("RSRCRATE", "rsrc_rate_id rsrc_id start_date cost_per_qty", &[&["53","52","2026-01-01 00:00:00","12.125"]]),
                table("TASKRSRC", "taskrsrc_id proj_id task_id rsrc_id role_id target_qty", &[&["54","1","31","52","","8.5"]]),
                table("ACTVTYPE", "actv_code_type_id actv_code_type actv_code_type_scope proj_id", &[&["55","Phase","AS_Project","1"]]),
                table("ACTVCODE", "actv_code_id actv_code_type_id short_name actv_code_name parent_actv_code_id", &[&["56","55","D","Design",""]]),
                table("TASKACTV", "task_id actv_code_type_id actv_code_id proj_id", &[&["31","55","56","1"]]),
                table("UDFTYPE", "udf_type_id table_name udf_type_label logical_data_type", &[&["57","TASK","Comment","FT_TEXT"]]),
                table("UDFVALUE", "udf_type_id fk_id proj_id udf_text udf_date udf_number udf_code_id", &[&["57","31","1","line one\nline two","","",""]]),
            ]);
        }
        Ok(Snapshot {
            schema_profile: "test-fixture",
            schema_sha256: "synthetic".into(),
            unmapped_tables: vec!["PREFER".into()],
            unread_columns: Default::default(),
            tables,
            read_note: Some("SQL Server read isolation: Read Committed."),
        })
    }
}

/// r19: writing into an enterprise database is switched off in this release ( MVP decision) unless SAM_ENABLE_DATABASE_WRITES is 1,
/// the scripted-proof switch; these contract tests are such proofs, so each sets it.
fn enable_database_writes() {
    sam_storage::compat_write::enable_for_scripted_proofs();
}

#[test]
fn database_preview_reuses_shared_project_and_related_table_projections() {
    enable_database_writes();
    let catalog = compat_database::list(&Fixture).unwrap();
    assert_eq!(catalog.read_note, compat_database::inspect(&Fixture).unwrap().read_note);
    assert_eq!(catalog.eps[0].source_wbs_id, "30");
    assert_eq!(catalog.projects[0].parent_eps_wbs_id.as_deref(), Some("30"));
    let preview = compat_database::open(&Fixture, 1).unwrap();
    assert_eq!(preview.source.read_note, catalog.read_note);
    assert_eq!(preview.deleted_rows["TASK"], 1);
    assert_eq!(preview.source.unmapped_tables, ["PREFER"]);
    let p = &preview.projection;
    assert_eq!(p.document.input.project.data_date, "2026-11-09 08:00");
    assert_eq!(p.document.input.activities[0].duration_hours.minutes(), 500);
    assert_eq!(p.document.input.wbs.len(), 2);
    assert_eq!(p.document.input.relationships.len(), 1);
    assert_eq!(
        p.document.interproject_relationships[0].predecessor.project,
        "PEER"
);
    assert_eq!(p.unavailable_relationship_ids, ["43"]);
    assert_eq!(
        p.document.input.calendar.base_calendar_id.as_deref(),
        Some("Calendar 19: Shared")
);
    assert!(matches!(
        &p.resources.rates[0].cost_per_qty,
        sam_exchange::resource_import::Cell::Value(rate) if rate.as_str() == "12.125"
));
    assert_eq!(p.resources.assignments.len(), 1);
    assert_eq!(
        p.activity_code_links.as_ref().unwrap().assignments[0].source_value_id,
        "56"
);
    let udf = serde_json::to_value(p.activity_udfs.as_ref().unwrap()).unwrap();
    assert_eq!(
        udf["values"][0]["source_cells"]["udf_text"],
        "line one\nline two"
);
    assert!(p.document.source_xer.is_none());
    assert!(!p.report.calculation_blockers.is_empty());
}




#[cfg(windows)]
fn required(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("Set {name} for the native comparison"))
}

#[cfg(windows)]
#[test]
#[ignore = "requires an owned SQL Server copy and a native equality fixture"]
fn sql_server_preview_matches_native_compat_fixture() {
    enable_database_writes();
    use sam_commands::compat_database::{Authentication, SqlServer};
    let server = required("SAM_TEST_COMPAT_SQL_SERVER");
    let database = required("SAM_TEST_COMPAT_SQL_DATABASE");
    let source_id = required("SAM_TEST_COMPAT_SQL_PROJECT_ID").parse().unwrap();
    let provider = SqlServer { server: &server, database: &database, authentication: Authentication::Windows, settings: Default::default() };
    assert_native_fixture(&provider, source_id, &required("SAM_TEST_COMPAT_SQL_EXPECTED_JSON"));
}



#[cfg(windows)]
fn assert_native_fixture(provider: &dyn Provider, source_id: i64, expected_path: &str) {
    use serde_json::{Value, json};
    let expected: Value = serde_json::from_slice(&std::fs::read(expected_path).unwrap()).unwrap();
    let inspection = compat_database::inspect(provider).unwrap();
    let catalog = compat_database::list(provider).unwrap();
    let preview = compat_database::open(provider, source_id).unwrap();
    assert_eq!(preview.source.schema_sha256, inspection.schema_sha256);
    assert_eq!(inspection.read_note, catalog.read_note);
    assert_eq!(inspection.read_note, preview.source.read_note);
    let activity = &preview.projection.document.input.activities;
    let selected_tables: Vec<_> = preview.source.tables.iter().filter(|table| {
        matches!(table.name, "CALENDAR" | "TASK" | "TASKPRED" | "RSRCRATE" | "TASKRSRC")
    }).collect();
    let observed = json!({
        "projects": catalog.projects,
        "eps": catalog.eps,
        "wbs": preview.projection.document.input.wbs,
        "activity_count": activity.len(),
        "source_tables": selected_tables,
        "deleted_rows": preview.deleted_rows,
        "unavailable_relationship_ids": preview.projection.unavailable_relationship_ids,
    });
    assert_eq!(observed, expected);
}
