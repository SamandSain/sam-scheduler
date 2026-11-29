use super::*;
use sam_domain::{cpp::Mapping, workspace::XerSource};
use std::io::Read;

fn fixture() -> (
    ProjectDocument,
    CalculatedSchedule,
    Template,
    crate::XerDocument,
) {
    let activity = |id: &str, duration| {
        json!({
            "id": id, "wbs": "ROOT", "type": "task_dependent", "calendar": "5d",
            "duration_hours": duration, "status": "not_started", "duration_type": "fixed_duration_and_units",
            "percent_complete_type": "duration", "actual_start": null, "actual_finish": null,
            "constraints": [], "resources": [], "expected_finish": null
        })
    };
    let doc = serde_json::from_value(json!({
        "schema_version": 1, "name": "CPP",
        "input": {
            "case_id": "cpp", "origin": "test",
            "project": {"id": "P1", "planned_start": "2026-11-16 08:00", "data_date": "2026-11-16 08:00", "must_finish_by": null},
            "calendar": {"id": "5d", "working_weekdays": [1,2,3,4,5], "work_intervals": [["08:00","16:00"]],
                "exceptions": [{"kind":"sam_dated_override_v1","date":"2026-11-26","work_intervals":[]}],
                "hours_per_day":8,"hours_per_week":40,"hours_per_month":172,"hours_per_year":2000},
            "wbs": [{"id":"ROOT","parent":null}],
            "activities": [activity("A",8),activity("B",8),activity("C",8)],
            "relationships": [{"predecessor":"B","successor":"A","type":"FS","lag_hours":4},
                {"predecessor":"C","successor":"A","type":"FS","lag_hours":-2}]
        },
        "settings": {
            "origin":"test","ignore_external_relationships":false,"make_open_ended_critical":false,"use_expected_finish":false,
            "automatic_scheduling":false,"level_during_scheduling":false,"recalculate_assignment_costs":false,
            "progress_mode":"retained_logic","start_to_start_lag_from":"early_start","critical_method":"total_float",
            "critical_threshold_hours":0,"float_end_date":"","total_float_method":"finish","lag_calendar":"predecessor",
            "multiple_float_paths":false,"default_project":"P1","admin_use_assigned_calendar_conversions":false,
            "forecast_start_during_scheduling":false
        },
        "activity_names":{"A":"Install","B":"Design","C":"Inspect"},
        "wbs_names":{"ROOT":"Project"}
    })).unwrap();
    let activities: Vec<_> = ["A", "B", "C"]
.into_iter()
.map(|id| {
            json!({
                "key":{"project":"P1","activity":id},
                "values":{"early_start_date":"2026-11-16 08:00","early_end_date":"2026-11-16 16:00",
                    "late_start_date":"2026-11-16 08:00","late_end_date":"2026-11-16 16:00",
                    "total_float_hr_cnt":"0","free_float_hr_cnt":"0","sam_longest_path_v1":"Y"}
            })
        })
.collect();
    let calc = serde_json::from_value(json!({
        "input_sha256":"x","settings_sha256":"x","engine_source_sha256":"x","profile":"test","activities":activities
    })).unwrap();
    let mut template = Template::draft("2026-11-16".into());
    template.name = "CPP".into();
    template.parsid = "PARS-01".into();
    template.fields.insert(
        Field::Cam,
        Mapping::Constant {
            value: "Doe Jane".into(),
        },
);
    template.fields.insert(
        Field::Eoc,
        Mapping::AssignmentUdf {
            id: "xer:80".into(),
        },
);
    let source = concat!(
        "ERMHDR\t25.12\t2026-11-16\tProject\tSAM\n",
        "%T\tPROJECT\n%F\tproj_id\tproj_short_name\n%R\t1\tP1\n",
        "%T\tTASK\n%F\tproj_id\ttask_id\ttask_code\n%R\t1\t10\tA\n%R\t1\t11\tB\n%R\t1\t12\tC\n",
        "%T\tACTVTYPE\n%F\tactv_code_type_id\tactv_code_type\tactv_code_type_scope\tproj_id\n%R\t70\tWBS_ID\tAS_Project\t1\n",
        "%T\tACTVCODE\n%F\tactv_code_id\tactv_code_type_id\tparent_actv_code_id\tshort_name\tactv_code_name\n",
        "%R\t100\t70\t\tENG\tEngineering\n%R\t101\t70\t100\tInstall\tFirst\n",
        "%R\t102\t70\t\tOPS\tOperations\n%R\t103\t70\t102\tInstall\tSecond\n%R\t104\t70\t\tQC\tQuality\n",
        "%T\tTASKACTV\n%F\tproj_id\ttask_id\tactv_code_type_id\tactv_code_id\n",
        "%R\t1\t10\t70\t101\n%R\t1\t11\t70\t103\n%R\t1\t12\t70\t104\n",
        "%T\tRSRC\n%F\trsrc_id\trsrc_short_name\trsrc_name\trsrc_type\n%R\t20\tR1\tEngineer\tRT_Labor\n",
        "%T\tROLES\n%F\trole_id\trole_short_name\trole_name\n%R\t30\tL1\tDesign\n%R\t31\tL2\tQA\n",
        "%T\tTASKRSRC\n%F\tproj_id\ttask_id\ttaskrsrc_id\trsrc_id\trole_id\trsrc_type\t",
        "target_start_date\ttarget_end_date\ttarget_cost\tact_reg_cost\tact_ot_cost\tremain_cost\t",
        "target_qty\tact_reg_qty\tact_ot_qty\tremain_qty\ttarget_lag_drtn_hr_cnt\trelag_drtn_hr_cnt\tcost_per_qty\n",
        "%R\t1\t10\t40\t20\t\tRT_Labor\t2026-11-18 08:00\t2026-11-19 16:00\t10\t4\t1\t6\t4\t1\t1\t2\t2\t-4\t1\n",
        "%R\t1\t10\t41\t20\t\tRT_Labor\t2026-11-16 08:00\t2026-11-20 16:00\t12.5\t3\t0\t9.5\t7\t2\t1\t4\t1\t-2\t2\n",
        "%R\t1\t10\t42\t\t30\tRT_Labor\t2026-11-16 08:00\t2026-11-16 16:00\t25\t5\t0\t20\t7\t2\t0\t5\t0\t0\t1\n",
        "%R\t1\t10\t43\t\t30\tRT_Labor\t2026-11-16 08:00\t2026-11-17 16:00\t20\t5\t0\t15\t8\t1\t0\t7\t0\t0\t1\n",
        "%R\t1\t10\t44\t20\t30\tRT_Labor\t2026-11-16 08:00\t2026-11-18 16:00\t1\t1\t0\t0\t1\t1\t0\t0\t0\t0\t3\n",
        "%R\t1\t10\t45\t20\t30\tRT_Labor\t2026-11-17 08:00\t2026-11-19 16:00\t3\t1\t0\t2\t3\t1\t0\t2\t0\t0\t4\n",
        "%R\t1\t10\t46\t20\t31\tRT_Labor\t2026-11-17 08:00\t2026-11-19 16:00\t8\t5\t0\t3\t8\t5\t0\t3\t0\t0\t1\n",
        "%T\tUDFTYPE\n%F\tudf_type_id\tudf_type_label\ttable_name\tlogical_data_type\n%R\t80\tEOC\tTASKRSRC\tFT_TEXT\n",
        "%T\tUDFVALUE\n%F\tudf_type_id\tfk_id\tproj_id\tudf_text\n",
        "%R\t80\t40\t1\tlabor\n%R\t80\t41\t1\tlabor\n%R\t80\t42\t1\tlabor\n%R\t80\t43\t1\tlabor\n",
        "%R\t80\t44\t1\tlabor\n%R\t80\t45\t1\tlabor\n%R\t80\t46\t1\tlabor\n%E\n"
);
    let xer =
        crate::XerDocument::parse(source.as_bytes().to_vec(), crate::TextEncoding::Utf8).unwrap();
    (doc, calc, template, xer)
}

fn attach(doc: &mut ProjectDocument, xer: &crate::XerDocument) {
    let bytes = crate::XerDocument::encode_tables(
        &xer.header,
        xer.tables
.iter()
.map(|table| (table, table.rows.iter().collect())),
        crate::TextEncoding::Utf8,
)
.unwrap();
    doc.source_xer = Some(XerSource {
        encoding: "utf8".into(),
        sha256: sam_domain::sha256(&bytes),
        bytes,
    });
}

fn rows(bytes: &[u8], dataset: &str) -> Vec<Value> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    assert_eq!(zip.len(), DATASETS.len());
    let mut file = zip.by_name(&format!("{dataset}.json")).unwrap();
    let mut body = String::new();
    file.read_to_string(&mut body).unwrap();
    serde_json::from_str(&body).unwrap()
}

fn input<'a>(document: &'a ProjectDocument, calculation: &'a CalculatedSchedule) -> Input<'a> {
    Input {
        document,
        calculation,
    }
}

#[test]
fn aggregates_each_duplicate_class_and_refuses_conflicting_source_eoc() {
    let (mut doc, calc, template, mut xer) = fixture();
    attach(&mut doc, &xer);
    let package = export(input(&doc, &calc), None, &template).unwrap();
    assert_eq!(
        (
            package.report.assignment_inputs,
            package.report.assignment_groups,
            package.report.combined_groups
),
        (7, 4, 3)
);
    let ds06 = rows(&package.bytes, DATASETS[2]);
    let resource = ds06
.iter()
.find(|r| r["resource_ID"] == "R1" && r["role_ID"].is_null())
.unwrap();
    assert_eq!(
        (
            resource["start_date"].as_str(),
            resource["finish_date"].as_str()
),
        (Some("2026-11-16"), Some("2026-11-20"))
);
    for (key, expected) in [
        ("budget_dollars", 22.5),
        ("actual_dollars", 8.),
        ("remaining_dollars", 15.5),
        ("budget_units", 11.),
        ("actual_units", 5.),
        ("remaining_units", 6.),
        ("lag_planned_days", 0.25),
        ("lag_remaining_days", -0.25),
    ] {
        assert_eq!(resource[key].as_f64(), Some(expected), "{key}");
    }
    let role = ds06.iter().find(|r| r["resource_ID"].is_null()).unwrap();
    for key in [
        "budget_dollars",
        "actual_dollars",
        "remaining_dollars",
        "budget_units",
        "actual_units",
        "remaining_units",
    ] {
        assert_eq!(role[key], 0, "{key}");
    }
    let pair = ds06
.iter()
.find(|r| r["resource_ID"] == "R1" && r["role_ID"] == "L1")
.unwrap();
    let other = ds06.iter().find(|r| r["role_ID"] == "L2").unwrap();
    assert_eq!(pair["budget_units"], 4);
    assert_eq!(other["budget_units"], 8);
    let ds05 = rows(&package.bytes, DATASETS[1]);
    assert_eq!(ds05.len(), 2);
    assert!(
        ds05.iter()
.all(|r| r["lag_planned_days"] == 0.5 && r["lag_remaining_days"] == 0.5)
);
    xer.tables
.iter_mut()
.find(|t| t.name == "UDFVALUE")
.unwrap()
.rows[1][3] = "ODC".into();
    attach(&mut doc, &xer);
    let error = export(input(&doc, &calc), None, &template).err().unwrap();
    assert!(
        error.contains("Invalid CPP Element of Cost mapping for duplicate assignments"),
        "{error}"
);
}

#[test]
fn exports_full_or_leaf_paths_and_auto_map_keeps_manual_fields() {
    let (mut doc, calc, mut template, mut xer) = fixture();
    attach(&mut doc, &xer);
    auto_map(&doc, &mut template, false).unwrap();
    assert_eq!(template.fields[&Field::WbsId], Mapping::WbsId);
    template.fields.insert(
        Field::WbsId,
        Mapping::ActivityCode {
            id: "xer:70".into(),
            full_path: true,
        },
);
    let output = export(input(&doc, &calc), Some(input(&doc, &calc)), &template).unwrap();
    let schedule = rows(&output.bytes, DATASETS[0]);
    assert_eq!(schedule.len(), 6);
    assert_eq!(schedule[0]["WBS_ID"], "ENG.Install");
    assert_eq!(schedule[1]["WBS_ID"], "OPS.Install");
    assert_eq!(schedule[2]["WBS_ID"], "QC");
    assert_eq!(schedule[3]["schedule_type"], "BL");
    assert_eq!(schedule[0]["ES_date"], "2026-11-16");
    assert_eq!(rows(&output.bytes, DATASETS[3])[0]["EU_min_days"], 0);
    assert_eq!(
        rows(&output.bytes, DATASETS[4])[0]["std_01_Mon_shift_A_start_time"],
        "08:00"
);
    assert_eq!(
        rows(&output.bytes, DATASETS[5])[0]["exception_work_day"],
        "Y"
);
    template.fields.insert(
        Field::WbsId,
        Mapping::ActivityCode {
            id: "xer:70".into(),
            full_path: false,
        },
);
    let output = export(input(&doc, &calc), None, &template).unwrap();
    assert_eq!(rows(&output.bytes, DATASETS[0])[0]["WBS_ID"], "Install");
    xer.tables
.iter_mut()
.find(|t| t.name == "ACTVCODE")
.unwrap()
.rows[1][2] = "999".into();
    attach(&mut doc, &xer);
    assert!(
        export(input(&doc, &calc), None, &template)
.err()
.unwrap()
.contains("parent")
);
}
