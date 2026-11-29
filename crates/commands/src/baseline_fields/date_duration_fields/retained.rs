//! Project-scoped facts from the attached working XER. They never become a schedule result.
use super::{Cell, date_time};
use sam_domain::workspace::ProjectDocument;
use sam_exchange::{Table, TextEncoding, XerDocument, project_import};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(in crate::baseline_fields) struct Dates(BTreeMap<&'static str, String>);

impl Dates {
    pub(in crate::baseline_fields) fn get(&self, column: &str) -> Option<&str> {
        self.0.get(column).map(String::as_str)
    }

    pub(in crate::baseline_fields) fn cells(&self) -> BTreeMap<&'static str, Cell> {
        self.0
.iter()
.map(|(&key, value)| (key, Cell::DateTime(value.clone())))
.collect()
    }

    fn read(table: &Table, row: &[String], columns: &[&'static str]) -> Self {
        Self(
            columns
.iter()
.filter_map(|&name| {
                    let stamp = cell(table, row, name)?;
                    // Keep minute precision and retain nonzero seconds as source-only facts.
                    let stamp = stamp
.strip_suffix(":00")
.filter(|_| stamp.len() == 19)
.unwrap_or(stamp);
                    let stamp = date_time(stamp).or_else(|| {
                        let parsed =
                            chrono::NaiveDateTime::parse_from_str(stamp, "%Y-%m-%d %H:%M:%S")
.ok()?;
                        (parsed.format("%Y-%m-%d %H:%M:%S").to_string() == stamp).then_some(stamp)
                    })?;
                    Some((name, stamp.into()))
                })
.collect(),
)
    }
}

pub(super) struct Assignment {
    pub(super) id: String,
    pub(super) activity: String,
    pub(super) dates: Dates,
}

#[derive(Default)]
pub(in crate::baseline_fields) struct Retained {
    pub(in crate::baseline_fields) matches_inputs: bool,
    pub(in crate::baseline_fields) project: Dates,
    pub(in crate::baseline_fields) activities: BTreeMap<String, Dates>,
    pub(in crate::baseline_fields) wbs: BTreeMap<String, Dates>,
    pub(super) assignments: Vec<Assignment>,
}

fn cell<'a>(table: &Table, row: &'a [String], column: &str) -> Option<&'a str> {
    row.get(table.field(column).ok()?)
.map(String::as_str)
.filter(|s| !s.is_empty())
}

fn project_rows<'a>(table: &'a Table, project: &'a str) -> impl Iterator<Item = &'a Vec<String>> {
    table
.rows
.iter()
.filter(move |row| cell(table, row, "proj_id") == Some(project))
}

impl Retained {
    pub(in crate::baseline_fields) fn read(doc: &ProjectDocument) -> Option<Self> {
        let source = doc.source_xer.as_ref()?;
        if source.bytes.len() > project_import::MAX_SOURCE_BYTES
            || sam_domain::sha256(&source.bytes) != source.sha256
        {
            return None;
        }
        let encoding = TextEncoding::parse(&source.encoding).ok()?;
        let imported = project_import::preview_source(
            source.bytes.clone(),
            encoding,
            project_import::ImportContext::from_settings(&doc.settings),
)
.ok()?;
        if imported.document.input.project.id != doc.input.project.id {
            return None;
        }
        let mut original_input = imported.document.input;
        original_input.case_id.clone_from(&doc.input.case_id);
        let mut original_settings = imported.document.settings;
        original_settings.origin.clone_from(&doc.settings.origin);
        let matches_inputs = serde_json::to_value(&doc.input).ok()?
            == serde_json::to_value(&original_input).ok()?
            && serde_json::to_value(&doc.settings).ok()?
                == serde_json::to_value(&original_settings).ok()?
            && doc.interproject_relationships.is_empty()
            && doc
.project_record
.as_ref()
.and_then(|r| r.forecast_start.as_ref())
                == imported
.document
.project_record
.as_ref()
.and_then(|r| r.forecast_start.as_ref());

        let (xer, _) = XerDocument::parse_as_compat_loads(source.bytes.clone(), encoding).ok()?;
        let project = xer.table("PROJECT").ok()?;
        let [record] = project.rows.as_slice() else {
            return None;
        };
        let project_id = cell(project, record, "proj_id")?;
        let mut out = Self {
            matches_inputs,
            project: Dates::read(
                project,
                record,
                &[
                    "add_date",
                    "apply_actuals_date",
                    "scd_end_date",
                    "plan_start_date",
                    "plan_end_date",
                    "fcst_start_date",
                    "last_recalc_date",
                ],
),
..Self::default()
        };
        if let Ok(table) = xer.table("PROJWBS")
            && let Some(ids) = imported.report.identity_maps.get("PROJWBS")
        {
            for source in project_rows(table, project_id) {
                if let Some(id) = cell(table, source, "wbs_id").and_then(|id| ids.get(id))
                    && out
.wbs
.insert(
                            id.clone(),
                            Dates::read(table, source, &["anticip_start_date", "anticip_end_date"]),
)
.is_some()
                {
                    return None;
                }
            }
        }

        let task = xer.table("TASK").ok()?;
        let mut task_ids = BTreeMap::new();
        let mut consumed = BTreeSet::new();
        let codes: BTreeMap<_, _> = doc
.input
.activities
.iter()
.map(|a| {
                (
                    doc.activity_source_codes
.get(&a.id)
.unwrap_or(&a.id)
.as_str(),
                    a.id.as_str(),
)
            })
.collect();
        if codes.len() != doc.input.activities.len() {
            return None;
        }
        for source in project_rows(task, project_id) {
            let numeric = cell(task, source, "task_id")?;
            let code = cell(task, source, "task_code")?;
            if !consumed.insert(numeric) {
                return None;
            }
            let Some(&activity) = codes.get(code) else {
                continue;
            };
            task_ids.insert(numeric, activity);
            if out
.activities
.insert(
                    activity.into(),
                    Dates::read(
                        task,
                        source,
                        &[
                            "target_start_date",
                            "target_end_date",
                            "early_start_date",
                            "early_end_date",
                            "restart_date",
                            "reend_date",
                            "late_end_date",
                            "rem_late_start_date",
                            "rem_late_end_date",
                            "suspend_date",
                            "resume_date",
                            "create_date",
                            "update_date",
                        ],
),
)
.is_some()
            {
                return None;
            }
        }
        if let Ok(table) = xer.table("TASKRSRC") {
            let mut seen = BTreeSet::new();
            for source in project_rows(table, project_id) {
                let Some((id, &activity)) = cell(table, source, "taskrsrc_id")
.zip(cell(table, source, "task_id").and_then(|key| task_ids.get(key)))
                else {
                    continue;
                };
                if !seen.insert(id) {
                    return None;
                }
                let dates =
                    Dates::read(table, source, &["rem_late_start_date", "rem_late_end_date"]);
                out.assignments.push(Assignment {
                    id: id.into(),
                    activity: activity.into(),
                    dates,
                });
            }
        }
        Some(out)
    }
}
