//! Presentation-only mutations and deterministic, provenance-bearing activity reports.
use crate::{Result, Session, current, error, json, write_new};
use sam_domain::{
    activity_codes::{ActivityCode, CodeAssignment},
    layouts::{group_total_by, ActivityColumn, ActivityGrouping, ActivityLayout, ActivityLayouts, GroupBy},
    sha256,
};
use serde::Serialize;
use std::{collections::BTreeMap, path::Path};

/// Compare decimal text without converting an exact stored float to binary float.
fn decimal_parts(s: &str) -> Option<(bool, &str, &str)> {
    let (negative, body) = if let Some(v) = s.strip_prefix('-') { (true, v) } else if let Some(v) = s.strip_prefix('+') { (false, v) } else { (false, s) };
    let (whole, fraction) = body.split_once('.').unwrap_or((body, ""));
    if whole.is_empty() || !whole.bytes().all(|b| b.is_ascii_digit()) || !fraction.bytes().all(|b| b.is_ascii_digit()) { return None; }
    let whole = whole.trim_start_matches('0');
    let whole = if whole.is_empty() { "0" } else { whole };
    let fraction = fraction.trim_end_matches('0');
    Some((negative && (whole != "0" || !fraction.is_empty()), whole, fraction))
}
fn decimal_cmp(a: (bool, &str, &str), b: (bool, &str, &str)) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    if a.0 != b.0 { return if a.0 { Ordering::Less } else { Ordering::Greater }; }
    let magnitude = a.1.len().cmp(&b.1.len()).then_with(|| a.1.cmp(b.1)).then_with(|| {
        let len = a.2.len().max(b.2.len());
        (0..len).map(|i| a.2.as_bytes().get(i).copied().unwrap_or(b'0'))
.cmp((0..len).map(|i| b.2.as_bytes().get(i).copied().unwrap_or(b'0')))
    });
    if a.0 { magnitude.reverse() } else { magnitude }
}
#[cfg(test)]
mod decimal_sort_tests {
    use super::{decimal_cmp, decimal_parts};
    #[test]
    fn compares_signed_float_text_without_precision_loss() {
        let cmp = |a: &str, b: &str| decimal_cmp(decimal_parts(a).unwrap(), decimal_parts(b).unwrap());
        assert!(cmp("-10.01", "-9.999") < std::cmp::Ordering::Equal);
        assert!(cmp("9007199254740993.001", "9007199254740993.0009") > std::cmp::Ordering::Equal);
        assert_eq!(cmp("-0.000", "+000.0"), std::cmp::Ordering::Equal);
        assert!(decimal_parts("NaN").is_none());
    }
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ReportCellBasis {
    Input,
    Actual,
    IndependentCpm,
    /// A date, float or duration the imported file stores, shown before SAM's own first Schedule (never SAM's calculation).
    FileStored,
    /// A date or float of the last Schedule kept on the screens after an edit, or placed for an activity no Schedule has
    /// placed yet (r28 walk D2, r29 D1; `ProjectState::last_schedule_v1`): shown until the next Schedule, never SAM's
    /// current calculation, so the CSV export leaves it blank.
    LastSchedule,
    SavedPerformance,
    NotCalculated,
    NotApplicable,
}
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct ReportCell {
    pub value: Option<String>,
    pub basis: ReportCellBasis,
}
#[derive(Clone, Debug, Serialize)]
pub struct ActivityReportRow {
    pub activity_id: String,
    pub wbs_id: String,
    /// Same order as layout.columns. Missing values remain null, never zero.
    pub cells: Vec<ReportCell>,
    /// Same order as `custom_column_labels` (activity code, activity field, project code and
    /// resource code columns, version 5). Absent when the layout shows none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub custom_cells: Vec<ReportCell>,
    /// Highlight mode (version 5): the row passes the applied filter. Absent otherwise.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub highlighted: bool,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub estimates: BTreeMap<ActivityColumn, String>,
}
#[derive(Clone, Debug, Serialize)]
pub struct ReportGroup {
    pub wbs_id: String,
    pub wbs_name: String,
    /// Root-to-leaf identity, including this WBS. No aggregate dates or float.
    pub path: Vec<String>,
}
/// One group heading of a multi-level grouped report. The group's rows are
/// `rows[first_row..first_row + count]`; its sub-groups follow it with a higher level.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct ReportGroupRow {
    /// 0 for the first group level.
    pub level: usize,
    /// What the level groups by, for example Status or WBS.
    pub by: String,
    /// The group's value in words; "No value" when the activities have none.
    pub label: String,
    /// The raw identity of the value at each level down to this one; empty text for no value.
    pub key: Vec<String>,
    pub count: usize,
    pub first_row: usize,
    /// One entry per layout column, same order as layout.columns: the column's total for the
    /// group by the rule in `group_total_rules`, or null when it has none or all values are blank.
    pub totals: Vec<Option<String>>,
    /// One entry per custom column (LAYOUTS-3): the sum of a number, integer or cost field's values
    /// in the group, null for other fields or when every value is blank.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub custom_totals: Vec<Option<String>>,
    /// The level's heading band colour (version 5), when it has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub band: Option<String>,
}
/// One band's summary values: per layout column and per custom column (None where the column has no summary).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BandTotals {
    pub totals: Vec<Option<String>>,
    pub custom_totals: Vec<Option<String>>,
}

/// The dates summarises a band from: its earliest Start and latest Finish, its latest Late Finish, and the
/// earliest remaining start and latest finish of its unfinished activities.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BandDates {
    pub start: Option<String>,
    pub finish: Option<String>,
    pub late_finish: Option<String>,
    pub remaining_start: Option<String>,
    pub remaining_finish: Option<String>,
    pub unfinished: bool,
}
impl BandDates {
    /// Fold one activity's Start, Finish, Late Finish, Early Start and Early Finish (stored YYYY-MM-DD HH:MM).
    pub fn add(&mut self, start: Option<String>, finish: Option<String>, late_finish: Option<String>, early: Option<(Option<String>, Option<String>)>) {
        fn lower(slot: &mut Option<String>, v: Option<String>) {
            if let Some(v) = v.filter(|v| !v.is_empty())
                && slot.as_ref().is_none_or(|s| v < *s)
            {
                *slot = Some(v);
            }
        }
        fn higher(slot: &mut Option<String>, v: Option<String>) {
            if let Some(v) = v.filter(|v| !v.is_empty())
                && slot.as_ref().is_none_or(|s| v > *s)
            {
                *slot = Some(v);
            }
        }
        lower(&mut self.start, start);
        higher(&mut self.finish, finish);
        higher(&mut self.late_finish, late_finish);
        if let Some((es, ef)) = early {
            self.unfinished = true;
            lower(&mut self.remaining_start, es);
            higher(&mut self.remaining_finish, ef);
        }
    }
}

/// print: a "General" band of activities summing 27 days prints Original Duration 29.00, its span, and Total Float
/// 1.00, its Late Finish 10-Jul-26 less its Finish 09-Jul-26, where the lowest activity float is 0.00):
/// Original Duration, the working time from the band's earliest Start to its latest Finish; Remaining Duration, from
/// the earliest remaining start to the latest finish of its unfinished activities (0 when none is unfinished); Total
/// Float, its latest Late Finish less its latest Finish (blank when no activity has a late date); Free Float blank.
/// Other columns return None (their summary rule applies). The rule word is the second value.
pub fn compat_band_total(
    column: ActivityColumn,
    dates: &BandDates,
    calendar: &sam_domain::schedule::Calendar,
) -> Option<(Option<String>, &'static str)> {
    let span = |a: &Option<String>, b: &Option<String>| -> Option<i64> {
        let (a, b) = (a.as_deref()?, b.as_deref()?);
        sam_exchange::near::working_minutes_between(calendar, a.get(..16)?, b.get(..16)?).ok()
    };
    Some(match column {
        ActivityColumn::OriginalDurationHours => (span(&dates.start, &dates.finish).map(|m| sam_domain::work_time::format_minutes(m.max(0))), "span"),
        ActivityColumn::RemainingDurationHours if !dates.unfinished => (Some("0".into()), "remaining"),
        ActivityColumn::RemainingDurationHours => (
            span(&dates.remaining_start, &dates.remaining_finish).map(|m| sam_domain::work_time::format_minutes(m.max(0))),
            "remaining",
),
        ActivityColumn::TotalFloatHours => (span(&dates.finish, &dates.late_finish).map(sam_domain::work_time::format_minutes), "float"),
        ActivityColumn::FreeFloatHours => (None, "float"),
        _ => return None,
    })
}

#[derive(Clone, Debug, Serialize)]
pub struct ReportCalculation {
    pub input_sha256: String,
    pub settings_sha256: String,
    pub engine_source_sha256: String,
    pub profile: String,
}
#[derive(Clone, Debug, Serialize)]
pub struct ActivityReport {
    pub schema: &'static str,
    pub scope: &'static str,
    pub project_id: String,
    pub project_name: String,
    /// Base saved revision. working_copy=true explicitly discloses unsaved state.
    pub revision: i64,
    pub working_copy: bool,
    /// SHA256 of compact typed Session state, not raw database payload bytes.
    pub state_sha256: String,
    pub report_source_sha256: String,
    pub document_sha256: String,
    pub source_xer_sha256: Option<String>,
    pub data_date: String,
    pub layout_name: Option<String>,
    /// True when the report uses a transient layout rather than persisted selection.
    pub layout_preview: bool,
    /// Transient literal search, ANDed with layout.filter; never saved into it.
    pub quick_find: String,
    pub layout: ActivityLayout,
    pub calculation: Option<ReportCalculation>,
    pub accepted_leveling_present: bool,
    pub notices: Vec<String>,
    pub groups: Vec<ReportGroup>,
    /// Group headings in display order (multi-level grouping only).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub group_rows: Vec<ReportGroupRow>,
    /// Per layout column: sum, lowest, earliest, latest, the standard span, remaining or float, or null.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub group_total_rules: Vec<Option<&'static str>>,
    /// The WBS bands of the layout's WBS grouping (printlane): by WBS ID, each layout column's band summary over every
    /// activity under the WBS (nested WBS included), by the same rules as group headings' totals, and the custom
    /// columns' sums. The screen's WBS rows and the printout read them. Not part of the report's JSON.
    #[serde(skip)]
    pub wbs_bands: BTreeMap<String, BandTotals>,
    /// Group and Sort > Show Grand Totals (r17): the totals of every row, for the band over them all.
    #[serde(skip)]
    pub grand_totals: Option<BandTotals>,
    pub rows: Vec<ActivityReportRow>,
    /// The heading of each custom column, in the order of `layout.custom_columns`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub custom_column_labels: Vec<String>,
    pub total_activity_count: usize,
    pub matched_activity_count: usize,
    /// With a highlighting filter (version 5): how many rows it highlights. Every row that passes
    /// the literal filter and Find stays in `rows`; `matched_activity_count` is then their number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub highlighted_activity_count: Option<usize>,
}
/// A stored token as words: not_started becomes Not Started.
fn words(token: &str) -> String {
    token
.split('_')
.map(|w| match w {
            "wbs" => "WBS".to_owned(),
            "of" => "of".to_owned(),
            _ => {
                let mut c = w.chars();
                c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
            }
        })
.collect::<Vec<String>>()
.join(" ")
}
/// The activity codes of a project: code ID to (value ID to value name).
fn code_names(d: &sam_domain::workspace::ProjectDocument) -> BTreeMap<String, BTreeMap<String, String>> {
    // An imported project holds the code types its file has (resource_copy::view_document).
    code_names_of(&crate::resource_copy::view_document(d))
}
/// `code_names` for a document already shown through `view_document`.
fn code_names_of(shown: &sam_domain::workspace::ProjectDocument) -> BTreeMap<String, BTreeMap<String, String>> {
    shown.activity_code_directory
.iter()
.filter(|v| ActivityCode::recognized(v))
.filter_map(|v| ActivityCode::read(v).ok())
.map(|c| (c.id, c.values.into_iter().map(|v| (v.id, v.name)).collect()))
.collect()
}
/// A group level's code must exist in the project, at save and at report time.
fn check_group_codes(layout: &ActivityLayout, d: &sam_domain::workspace::ProjectDocument) -> Result<()> {
    let shown = crate::resource_copy::view_document(d);
    check_group_codes_shown(layout, &shown, &crate::layout_fields::FieldData::from_shown(&shown))
}
/// `check_group_codes` on a document already shown through `view_document`, with its field data.
fn check_group_codes_shown(layout: &ActivityLayout, shown: &sam_domain::workspace::ProjectDocument, data: &crate::layout_fields::FieldData) -> Result<()> {
    let codes = code_names_of(shown);
    for level in layout.group_by.iter().filter(|l| l.by == GroupBy::Code) {
        if let Some(code) = &level.code {
            if !codes.contains_key(code) {
                return Err(format!("The layout groups by activity code \"{code}\", which this project does not have. Choose a code the project holds.").into());
            }
        }
    }
    crate::layout_fields::check_fields_with(layout, data)
}
/// A rule that names a WBS or a status must name one the project has, at save and on a preview:
/// an unknown value is refused rather than compared as text and matching nothing.
fn check_rule_references(layout: &ActivityLayout, d: &sam_domain::workspace::ProjectDocument) -> Result<()> {
    use sam_domain::layouts::FilterOperator::{Equals, IsNotWithin, IsWithin, NotEquals};
    for (name, filter) in &layout.filters {
        for rule in filter.all_rules() {
            if rule.field.is_some() || !matches!(rule.operator, Equals | NotEquals | IsWithin | IsNotWithin) {
                continue;
            }
            let value = rule.value.to_lowercase();
            match rule.column {
                ActivityColumn::Wbs if !d.input.wbs.iter().any(|w| w.id.to_lowercase() == value) => {
                    return Err(format!("Filter \"{name}\": \"{}\" is not a WBS of this project. Choose an existing WBS ID.", rule.value).into());
                }
                ActivityColumn::Status if !matches!(rule.operator, IsWithin | IsNotWithin) && !["not_started", "in_progress", "completed"].contains(&value.as_str()) => {
                    return Err(format!("Filter \"{name}\": \"{}\" is not a status. Use not_started, in_progress or completed.", rule.value).into());
                }
                _ => {}
            }
        }
    }
    Ok(())
}
/// Every reference a layout makes into a project (activity codes, WBS and status values) must
/// exist there. Shared layouts use the same checks as a layout saved in a project.
pub(crate) fn check_references(layout: &ActivityLayout, d: &sam_domain::workspace::ProjectDocument) -> Result<()> {
    check_group_codes(layout, d)?;
    check_rule_references(layout, d)
}
#[derive(Clone, Debug, Serialize)]
pub enum LayoutChange {
    Save { name: String, layout: Box<ActivityLayout>, replace: bool },
    Import { file: sam_domain::plf::PlfFile, replace: bool },
    Delete { name: String },
}

#[derive(Clone, Debug, Serialize)]
pub struct LayoutReview {
    pub revision: i64,
    pub changes: Vec<String>,
    pub preview_sha256: String,
}

impl Session {
    pub fn layout_change_needs_review(&self, change: &LayoutChange) -> bool {
        let before = &self.state.activity_layouts.saved;
        // N23 curtains and N12 estimate fields are saved only through the reviewed layout change.
        let reviewed = |layout: &ActivityLayout| layout.uses_visualizer_curtains() || layout.uses_estimates();
        let touches = |name: &str| before.get(name).is_some_and(reviewed);
        match change {
            LayoutChange::Save { name, layout, .. } => touches(name) || reviewed(layout),
            LayoutChange::Import { file, .. } => file.layouts.iter().any(|entry| touches(&entry.name) || reviewed(&entry.layout)),
            LayoutChange::Delete { name } => touches(name),
        }
    }

    pub fn preview_layout_change(&self, change: &LayoutChange) -> Result<LayoutReview> {
        self.plan_layout_change(change).map(|(preview, _)| preview)
    }

    pub fn apply_layout_change(&mut self, change: &LayoutChange, approved: Option<&str>) -> Result<usize> {
        self.require_whole()?;
        let (preview, layouts) = self.plan_layout_change(change)?;
        if (self.layout_change_needs_review(change) || approved.is_some()) && approved != Some(&preview.preview_sha256) {
            return Err("That approval code does not fit this layout change on what is saved now. Nothing was saved. Run the command again without the code for a new Preview.".into());
        }
        if layouts != self.state.activity_layouts {
            let mut next = self.state.clone();
            next.activity_layouts = layouts;
            self.replace(next);
        }
        Ok(preview.changes.len())
    }

    fn plan_layout_change(&self, change: &LayoutChange) -> Result<(LayoutReview, ActivityLayouts)> {
        let before = &self.state.activity_layouts;
        let mut after = before.clone();
        let mut changes = Vec::new();
        let mut put = |name: &str, layout: &ActivityLayout, replace: bool| -> Result<()> {
            if before.saved.contains_key(name) && !replace {
                return Err(format!("Layout {name:?} already exists. Choose Replace existing.").into());
            }
            layout.validate()?;
            check_group_codes(layout, self.document())?;
            check_rule_references(layout, self.document())?;
            let action = if before.saved.contains_key(name) { "Replace" } else { "Create" };
            // An ordinary Activities layout is described as one; the Visualizer words are only for a layout that sets the
            // Visualizer.
            if layout.visualizer == sam_domain::layouts::VisualizerSettings::default() {
                changes.push(format!("{action} {name:?} · Activities layout · {} column(s)", layout.columns.len()));
            } else {
                let mode = if layout.visualizer.gantt_view { "Visualizer Gantt" } else { "Visualizer Timescaled Logic Diagram" };
                changes.push(format!("{action} {name:?} · {mode} · {} column(s) · {} curtain(s)", layout.columns.len(), layout.visualizer.curtains.len()));
            }
            after.saved.insert(name.into(), layout.migrated());
            Ok(())
        };
        match change {
            LayoutChange::Save { name, layout, replace } => {
                if *replace && !before.saved.contains_key(name) {
                    return Err("Cannot replace an unknown layout; choose create".into());
                }
                put(name, layout, *replace)?;
                // Saving a layout also makes it the active one; the preview's one line says so (no extra line, so the
                // count of changes stays one per layout).
                if before.active.as_ref() != Some(name) {
                    if let Some(line) = changes.last_mut() { line.push_str(" · becomes the active layout"); }
                }
                after.active = Some(name.clone());
            }
            LayoutChange::Import { file, replace } => {
                file.validate()?;
                for entry in &file.layouts { put(&entry.name, &entry.layout, *replace)?; }
            }
            LayoutChange::Delete { name } => {
                if after.saved.remove(name).is_none() {
                    let have = after.saved.keys().map(|n| format!("{n:?}")).collect::<Vec<_>>().join(", ");
                    return Err(format!("Unknown saved layout {name:?}. {}", if have.is_empty() { "The project has no saved layouts.".to_owned() } else { format!("The saved layouts are: {have}.") }));
                }
                if after.active.as_ref() == Some(name) { after.active = None; }
                changes.push(format!("Delete {name:?}"));
            }
        }
        after.validate()?;
        let revision = self.revision();
        let project = &self.document().input.project.id;
        let preview_sha256 = sha256(&json(&("sam-activities-layout-v1", project, revision, change, before, &after))?);
        Ok((LayoutReview { revision, changes, preview_sha256 }, after))
    }

    /// Create is distinct from replacement: a name collision cannot silently overwrite.
    pub fn save_activity_layout(
        &mut self,
        name: &str,
        layout: ActivityLayout,
        replace: bool,
) -> Result<()> {
        let change = LayoutChange::Save { name: name.into(), layout: Box::new(layout), replace };
        self.apply_layout_change(&change, None).map(|_| ())
    }
    /// The project's saved Activities layouts as a SAM PLF layout file (LAYOUTS-3): the same
    /// format the shared server's layout scopes use, so a file moves between a standalone project
    /// and the server. Refuses a project with no saved layout.
    pub fn export_layouts_plf(&self) -> Result<Vec<u8>> {
        let layouts: Vec<sam_domain::plf::PlfLayout> = self
.state
.activity_layouts
.saved
.iter()
.map(|(name, layout)| sam_domain::plf::PlfLayout {
                view: sam_domain::plf::LayoutView::Activities,
                name: name.clone(),
                layout: layout.clone(),
            })
.collect();
        if layouts.is_empty() {
            return Err("This project has no saved layout to export. Save a named layout first.".into());
        }
        Ok(sam_domain::plf::PlfFile::new(layouts)?.to_bytes()?)
    }
    /// Read a SAM PLF layout file into the project's saved layouts as one change (one Undo step):
    /// every layout is checked against this project first, and a name the project already holds
    /// is refused unless `replace` is chosen. The selected layout does not change. Returns how many
    /// layouts were read.
    pub fn import_layouts_plf(&mut self, bytes: &[u8], replace: bool) -> Result<usize> {
        self.require_whole()?;
        let file = sam_domain::plf::PlfFile::from_bytes(bytes)?;
        self.apply_layout_change(&LayoutChange::Import { file, replace }, None)
    }
    /// Read a layout file (the standard layout text, INTERFACE-013) into the project's saved layouts as one
    /// change, under the layout's own name (or `name` when given). Returns the saved name and what SAM's
    /// Activities table cannot show of it.
    pub fn import_layout_compat(&mut self, text: &str, name: Option<&str>, replace: bool) -> Result<(String, Vec<String>)> {
        let facts = sam_domain::compat_layout::facts(text)?;
        let (layout, notes) = sam_domain::compat_layout::to_layout(&facts);
        let name = name.map(str::to_owned).filter(|n| !n.trim().is_empty()).unwrap_or_else(|| {
            if facts.name.trim().is_empty() { "source layout".to_string() } else { facts.name.trim().to_string() }
        });
        self.add_layout_from_compat(&name, layout, replace)?;
        Ok((name, notes))
    }

    /// Add one of the standard built-in Activities layouts to the project's saved layouts. Returns what SAM's table
    /// cannot show of it.
    pub fn add_compat_builtin_layout(&mut self, name: &str, replace: bool) -> Result<Vec<String>> {
        let (_, layout, notes) = sam_domain::compat_layout::builtin()
.into_iter()
.find(|(n, _, _)| n == name)
.ok_or_else(|| format!("There is no built-in layout named {name}"))?;
        self.add_layout_from_compat(name, layout, replace)?;
        Ok(notes)
    }

    fn add_layout_from_compat(&mut self, name: &str, layout: ActivityLayout, replace: bool) -> Result<()> {
        self.require_whole()?;
        sam_domain::plf::check_name(name)?;
        if self.state.activity_layouts.saved.get(name).is_some_and(ActivityLayout::uses_visualizer_curtains) {
            return Err("Use the reviewed SAM layout replacement to change this Visualizer layout.".into());
        }
        if self.state.activity_layouts.saved.contains_key(name) && !replace {
            return Err(format!("This project already has a layout named \"{name}\". Choose Replace existing or rename it.").into());
        }
        layout.validate()?;
        let mut next = self.state.clone();
        next.activity_layouts.saved.insert(name.to_owned(), layout.migrated());
        next.activity_layouts.active = Some(name.to_owned());
        next.activity_layouts.validate()?;
        if json(&next)? != json(&self.state)? {
            self.replace(next);
        }
        Ok(())
    }

    /// The layout shown now (the active saved one, or the classic layout) as a layout file's text.
    pub fn export_layout_compat(&self) -> Result<String> {
        let layouts = &self.state.activity_layouts;
        let name = layouts.active.clone().unwrap_or_else(|| "SAM Classic".into());
        let layout = layouts.current();
        if layout.uses_external_relationships() {
            return Err("Layout exchange has no verified mapping for Has External Relationships. Export a SAM layout file to keep those settings.".into());
        }
        if layout.uses_visualizer_curtains() {
            return Err("Use a SAM layout file to retain Visualizer modes and curtains.".into());
        }
        Ok(sam_domain::compat_layout::write(&name, &layout))
    }

    pub fn select_activity_layout(&mut self, name: Option<&str>) -> Result<()> {
        self.require_whole()?;
        let mut next = self.state.clone();
        next.activity_layouts.active = name.map(str::to_owned);
        next.activity_layouts.validate()?;
        if next.activity_layouts != self.state.activity_layouts {
            self.replace(next);
        }
        Ok(())
    }
    pub fn delete_activity_layout(&mut self, name: &str) -> Result<()> {
        self.apply_layout_change(&LayoutChange::Delete { name: name.into() }, None).map(|_| ())
    }
    /// Reports inputs and ordinary CPM only. No baseline, leveling or standard-date substitution.
    pub fn activity_report(&self) -> Result<ActivityReport> {
        self.activity_report_for_layout(None)
    }
    /// Read-only projection for a transient desktop layout. No revision or Undo mutation.
    pub fn activity_report_for_layout(
        &self,
        preview: Option<&ActivityLayout>,
) -> Result<ActivityReport> {
        self.activity_report_for_view(preview, "")
    }
    pub fn activity_report_for_view(
        &self,
        preview: Option<&ActivityLayout>,
        quick_find: &str,
) -> Result<ActivityReport> {
        self.state.activity_layouts.validate()?;
        let d = self.document();
        let layout = preview
.cloned()
.unwrap_or_else(|| self.state.activity_layouts.current());
        layout.validate()?;
        // The project as the views show it (an imported file's codes and fields), read once for the checks and the report.
        let shown = crate::resource_copy::view_document(d);
        let fields = crate::layout_fields::FieldData::from_shown(&shown);
        check_group_codes_shown(&layout, &shown, &fields)?;
        if preview.is_some() {
            check_rule_references(&layout, d)?;
        }
        if quick_find.len() > 256 || quick_find.chars().any(char::is_control) {
            return Err("Find must be at most 256 bytes without control characters".into());
        }
        let calc = match &self.state.calculation {
            Some(c) if self.calculation_is_current()? => Some(c),
            Some(_) => {
                return Err("Calculation is stale; reopen or schedule before reporting".into());
            }
            None => None,
        };
        // An imported project that SAM has not scheduled yet reports the dates its file stores, marked as the file's.
        let from_file = calc.is_none() && self.state.file_dates_v1.is_some();
        let from_last = calc.is_none() && !from_file && self.state.last_schedule_v1.is_some();
        let shown_basis = if from_file { ReportCellBasis::FileStored } else if from_last { ReportCellBasis::LastSchedule } else { ReportCellBasis::IndependentCpm };
        let results: BTreeMap<_, _> = calc
.or(self.state.file_dates_v1.as_deref())
            // r28 walk D2: after an edit, the last Schedule's dates until the next one (display only).
.or(self.state.last_schedule_v1.as_deref())
.iter()
.flat_map(|c| c.activities.iter())
.map(|a| (a.key.activity.as_str(), &a.values))
.collect();
        let new_feedback = sam_domain::activity_details::new_feedback(d).unwrap_or_default();
        let external = crate::external_report::linked_activities(d);
        let named = layout.applied_filter();
        let named = named.as_deref();
        let baseline_matches: BTreeMap<_, _> = layout.columns.iter().copied()
.chain(layout.sort.iter().chain(&layout.sort_then)
.filter(|sort| sort.custom.is_none()).map(|sort| sort.field))
.chain(layout.group_by.iter().filter_map(|level| level.by.baseline_match_column()))
.chain(named.into_iter().flat_map(|filter| filter.all_rules().into_iter()
.filter(|rule| rule.field.is_none()).map(|rule| rule.column)))
.collect::<std::collections::BTreeSet<_>>().into_iter()
.filter_map(|column| {
                let field = crate::baseline_fields::match_field_for_column(column)?;
                let slot = field.selection.fixed_slot()?;
                Some((column, self.baseline_match_column(slot)))
            }).collect();
        let estimates = if layout.uses_estimates() {
            crate::baseline_fields::activity_estimates(self)
        } else {
            BTreeMap::new()
        };
        let est_weights = sam_domain::top_down::read(d).map(|store| store.activity_weights).unwrap_or_default();
        // The standard Budgeted Total Cost: the planned amounts of the activity's cost review lines
        // (resources, material, expenses) totalled as the Summary tab's Cost > Total > Budgeted, "<currency> <amount>";
        // unknown (None) when a line's amount is unknown or in another currency. Read only when the layout shows or
        // sorts by the column.
        let budgeted: BTreeMap<String, Option<String>> = if layout.columns.contains(&ActivityColumn::BudgetedTotalCost)
            || layout.sort.iter().chain(&layout.sort_then).any(|s| s.field == ActivityColumn::BudgetedTotalCost)
        {
            let mut lines: BTreeMap<String, Vec<Option<sam_domain::dated_costs::ExactMoney>>> = BTreeMap::new();
            let mut reviewed = false;
            if let Ok(report) = crate::cost_network::report(self) {
                reviewed = true;
                for l in &report.lines {
                    lines.entry(l.activity_id.clone()).or_default().push(l.planned.clone());
                }
            }
            // An imported file's assignments before SAM has typed them: the cost review reads them from the file at
            // view time (cost_network::report); when it cannot be made, the file's planned costs stand in.
            if !reviewed {
                for (id, planned) in crate::resource_copy::viewed_planned_costs(d) {
                    lines.entry(id).or_default().extend(planned);
                }
            }
            lines.into_iter().map(|(id, v)| (id, crate::activity_summary::text(&crate::activity_summary::total(&v)))).collect()
        } else {
            BTreeMap::new()
        };
        // The activities' resources as the resource views show them: an imported project's file assignments while SAM
        // rows 19 / 20: lists Res 1 / Res 2, Excavator where SAM's Resources column stayed empty).
        let uses_resources = [ActivityColumn::Resources, ActivityColumn::PrimaryResource].iter()
.any(|c| layout.columns.contains(c) || layout.sort.iter().chain(&layout.sort_then).any(|s| s.field == *c));
        // A project from Microsoft Project shows them as they stand there: "Crew[50%], Concrete[20 m3]".
        let resource_view = uses_resources.then_some(std::borrow::Cow::Borrowed(&*shown));
        let with_units = resource_view.as_deref().filter(|_| layout.table.task_list || crate::msp_exchange::came_from_project(self)).map(crate::typed_resources::Resources::of);
        // The activities with a note, for the Indicators column.
        let noted: std::collections::BTreeSet<String> = if layout.columns.contains(&ActivityColumn::Indicators) {
            d.activity_notes.iter().filter_map(|v| sam_domain::activity_notebook::read_record(v).ok()).filter(|n| !n.text.trim().is_empty()).map(|n| n.activity_id).collect()
        } else {
            Default::default()
        };
        let viewed: BTreeMap<&str, &sam_domain::schedule::Activity> = resource_view.as_deref()
.map(|v| v.input.activities.iter().map(|a| (a.id.as_str(), a)).collect())
.unwrap_or_default();
        // The standard Schedule % Complete: read only when the layout shows or sorts by it.
        let schedule_percents: BTreeMap<String, f64> = if layout.columns.contains(&ActivityColumn::SchedulePercentComplete)
            || layout.sort.iter().chain(&layout.sort_then).any(|s| s.field == ActivityColumn::SchedulePercentComplete)
        {
            crate::baseline_fields::schedule_percents(self)
        } else {
            BTreeMap::new()
        };
        // The IDs of each activity's predecessors and successors, in ID order and each once however many links there are. Read when a
        // column, a sort or a filter asks for them.
        let linked: std::cell::OnceCell<[BTreeMap<&str, std::collections::BTreeSet<(&str, String)>>; 2]> = std::cell::OnceCell::new();
        let ids_of = |id: &str, side: usize| -> String {
            let both = linked.get_or_init(|| {
                let mut both = [BTreeMap::new(), BTreeMap::new()];
                for r in &d.input.relationships {
                    both[0].entry(r.successor.as_str()).or_insert_with(std::collections::BTreeSet::new).insert((r.predecessor.as_str(), crate::typed_links::part(d, &r.predecessor, &r.relationship_type, r.lag_hours)));
                    both[1].entry(r.predecessor.as_str()).or_insert_with(std::collections::BTreeSet::new).insert((r.successor.as_str(), crate::typed_links::part(d, &r.successor, &r.relationship_type, r.lag_hours)));
                }
                both
            });
            let mut ids: Vec<_> = both[side].get(id).into_iter().flatten().collect();
            ids.sort_by(|x, y| sam_domain::layouts::compare_ids(x.0, y.0));
            ids.iter().map(|(_, text)| text.as_str()).collect::<Vec<_>>().join(", ")
        };
        // One definition of every cell, shared by the rows and by sorting on a catalog column.
        let cell_of = |a: &sam_domain::schedule::Activity, column: ActivityColumn| -> ReportCell {
            let input = |s: String| ReportCell {
                value: Some(s),
                basis: ReportCellBasis::Input,
            };
            let optional_input = |v: &Option<String>| ReportCell {
                value: v.clone(),
                basis: ReportCellBasis::Input,
            };
            let calculated = |key: &str| {
                let value = results
.get(a.id.as_str())
.and_then(|r| r.get(key))
.filter(|v| !v.is_empty())
.cloned();
                ReportCell {
                    basis: if value.is_some() {
                        shown_basis.clone()
                    } else {
                        ReportCellBasis::NotCalculated
                    },
                    value,
                }
            };
            let date = |actual: &Option<String>, key| match actual {
                Some(v) => ReportCell {
                    value: Some(v.clone()),
                    basis: ReportCellBasis::Actual,
                },
                None => calculated(key),
            };
            let completed_not_applicable = || ReportCell {
                value: None,
                basis: ReportCellBasis::NotApplicable,
            };
            match column {
                ActivityColumn::HasExternalRelationships => input(
                    crate::external_report::external_relationship_label(external.contains(a.id.as_str())).into()
),
                ActivityColumn::Id => input(a.id.clone()),
                ActivityColumn::Name => input(d.activity_names[&a.id].clone()),
                ActivityColumn::Wbs => input(a.wbs.clone()),
                ActivityColumn::Status => input(a.status.clone()),
                ActivityColumn::OriginalDurationHours => input(a.duration_hours.to_string()),
                ActivityColumn::Start => date(&a.actual_start, "early_start_date"),
                ActivityColumn::Finish => date(&a.actual_finish, "early_end_date"),
                ActivityColumn::TotalFloatHours if a.status == "completed" => {
                    completed_not_applicable()
                }
                ActivityColumn::TotalFloatHours => calculated("total_float_hr_cnt"),
                // Version 2 catalog.
                ActivityColumn::ActivityType => input(a.activity_type.clone()),
                ActivityColumn::Calendar => input(sam_domain::calendars::display_label(&d.input, &a.calendar)),
                ActivityColumn::DurationType => input(a.duration_type.clone()),
                ActivityColumn::LevelingPriority => input(a.leveling_priority.label().to_owned()),
                ActivityColumn::EstWeight => input(
                    est_weights.get(&a.id).cloned().unwrap_or_else(|| sam_domain::top_down::DEFAULT_WEIGHT.to_owned()),
),
                // The standard check box column, Yes or No.
                ActivityColumn::AutoComputeActuals => input(if a.auto_compute_actuals { "Yes" } else { "No" }.to_owned()),
                // The standard Longest Path column: Yes / No from the last Schedule; blank when it did not calculate the
                // longest path (sam_longest_path_v1 = not_calculated) or there is no Schedule.
                // The standard Critical: the Gantt chart's rule (gantt.rs Rows) by the project's critical method.
                ActivityColumn::Critical => {
                    let longest = d.settings.critical_method == "longest_path";
                    let cell = calculated(if longest { "sam_longest_path_v1" } else { "total_float_hr_cnt" });
                    match cell.value.as_deref() {
                        None => ReportCell { value: None, basis: ReportCellBasis::NotCalculated },
                        Some(v) if longest => ReportCell { value: Some(if v == "Y" { "Yes" } else { "No" }.into()), basis: cell.basis },
                        Some(v) => {
                            let critical = d.settings.critical_method == "total_float"
                                && sam_domain::work_time::parse_minutes(v).is_ok_and(|m| m <= i64::from(d.settings.critical_threshold_hours) * 60);
                            ReportCell { value: Some(if critical { "Yes" } else { "No" }.into()), basis: cell.basis }
                        }
                    }
                }
                // The standard Project Status: the project record's status, Planned when the project keeps none.
                ActivityColumn::ProjectStatus => input(
                    d.project_record.as_ref().map(|r| r.status).unwrap_or_default().label().to_owned(),
),
                // The standard Primary and Secondary Constraint: the constraint kind, blank when none.
                ActivityColumn::PrimaryConstraint | ActivityColumn::SecondaryConstraint => {
                    let slot = usize::from(column == ActivityColumn::SecondaryConstraint);
                    let kind = a.constraints.get(slot).and_then(|v| v.get("kind")).and_then(|k| k.as_str())
.and_then(|k| k.strip_prefix("sam_")).and_then(|k| k.strip_suffix("_v1")).map(str::to_owned);
                    optional_input(&kind)
                }
                ActivityColumn::PrimaryConstraintDate | ActivityColumn::SecondaryConstraintDate => {
                    let slot = usize::from(column == ActivityColumn::SecondaryConstraintDate);
                    optional_input(&a.constraints.get(slot).and_then(|v| v.get("date")).and_then(|d| d.as_str()).map(str::to_owned))
                }
                ActivityColumn::LongestPath => {
                    // The Longest Path request's own membership when the project asked for it; else the longest path flag
                    // every Schedule saves, as the reference marks Longest Path on every schedule whatever defines critical
                    //.
                    let mut cell = calculated("sam_longest_path_v1");
                    if cell.value.is_none() {
                        cell = calculated(sam_engine::compat::DRIVING_PATH_FLAG_KEY);
                    }
                    match cell.value.as_deref() {
                        Some("Y") => ReportCell { value: Some("Yes".into()), basis: cell.basis },
                        Some("N") => ReportCell { value: Some("No".into()), basis: cell.basis },
                        _ => ReportCell { value: None, basis: ReportCellBasis::NotCalculated },
                    }
                }
                // Unprogressed legacy activities hold no separate remaining duration: it equals
                // the original. A completed activity has none.
                ActivityColumn::RemainingDurationHours => match &a.remaining_duration_hours {
                    Some(v) => input(v.to_string()),
                    None if a.status == "completed" => completed_not_applicable(),
                    None => input(a.duration_hours.to_string()),
                },
                ActivityColumn::ActualStart => ReportCell {
                    value: a.actual_start.clone(),
                    basis: ReportCellBasis::Actual,
                },
                ActivityColumn::ActualFinish => ReportCell {
                    value: a.actual_finish.clone(),
                    basis: ReportCellBasis::Actual,
                },
                ActivityColumn::EarlyStart => calculated("early_start_date"),
                ActivityColumn::EarlyFinish => calculated("early_end_date"),
                ActivityColumn::LateStart => calculated("late_start_date"),
                ActivityColumn::LateFinish => calculated("late_end_date"),
                ActivityColumn::FreeFloatHours if a.status == "completed" => {
                    completed_not_applicable()
                }
                ActivityColumn::FreeFloatHours => calculated("free_float_hr_cnt"),
                ActivityColumn::ExpectedFinish => optional_input(&a.expected_finish),
                ActivityColumn::WbsName => input(d.wbs_names[&a.wbs].clone()),
                // Shared-server data (accounts): a standalone workspace has none, so the cell is blank.
                ActivityColumn::Owner | ActivityColumn::UnreadComments | ActivityColumn::CriticalPathNumber => completed_not_applicable(),
                // RESOURCES-017: the resource ID, blank when there is none (or the record is malformed).
                ActivityColumn::PrimaryResource => optional_input(
                    &sam_domain::primary_resource::primary_of(viewed.get(a.id.as_str()).copied().unwrap_or(a)).ok().flatten(),
),
                ActivityColumn::DurationPercentComplete => input(duration_percent(a)),
                ActivityColumn::Predecessors => input(ids_of(&a.id, 0)),
                ActivityColumn::Successors => input(ids_of(&a.id, 1)),
                // Microsoft Project's signs, in words: finished, each constraint, a note.
                ActivityColumn::Indicators => {
                    let mut signs: Vec<String> = Vec::new();
                    if a.status == "completed" { signs.push("Finished".into()); }
                    signs.extend(constraint_kinds(a).map(words));
                    if noted.contains(&a.id) { signs.push("Note".into()); }
                    input(signs.join(", "))
                }
                ActivityColumn::TaskMode => {
                    let held = constraint_kinds(a).any(|kind| matches!(kind, "mandatory_start" | "mandatory_finish"));
                    input(if held { "Manually Scheduled" } else { "Auto Scheduled" }.to_owned())
                }
                // Blank while the activity has no planned span or the project no valid data date.
                ActivityColumn::SchedulePercentComplete => match schedule_percents.get(&a.id) {
                    Some(share) => ReportCell {
                        value: Some(percent_of(*share)),
                        basis: shown_basis.clone(),
                    },
                    None => ReportCell { value: None, basis: ReportCellBasis::NotCalculated },
                },
                ActivityColumn::Resources => {
                    let (doc, a) = (resource_view.as_deref().unwrap_or(d), viewed.get(a.id.as_str()).copied().unwrap_or(a));
                    input(with_units.as_ref().map_or_else(|| resource_names(doc, a), |resources| resources.written(a)))
                }
                // An activity with no cost lines costs nothing (the standard behaviour prints $0.00); an unknown total stays blank.
                ActivityColumn::BudgetedTotalCost => match budgeted.get(&a.id) {
                    Some(Some(v)) => ReportCell { value: Some(v.clone()), basis: ReportCellBasis::Input },
                    Some(None) => ReportCell { value: None, basis: ReportCellBasis::NotCalculated },
                    None => input("0".into()),
                },
                // Count of resource feedback entries the manager has not marked read.
                ActivityColumn::NewFeedback => match new_feedback.get(&a.id) {
                    Some(n) => input(n.to_string()),
                    None => optional_input(&None),
                },
                ActivityColumn::BlProjectMatch | ActivityColumn::Bl1Match | ActivityColumn::Bl2Match | ActivityColumn::Bl3Match => {
                    let value = baseline_matches.get(&column)
.and_then(|rows| rows.get(&a.id)).copied().flatten().map(str::to_owned);
                    optional_input(&value)
                }
                ActivityColumn::EstimateTimeToComplete | ActivityColumn::EtcLaborUnits => {
                    let value = estimates.get(&a.id).and_then(|row| row.get(&column)).cloned();
                    let basis = if value.is_some() { ReportCellBasis::SavedPerformance } else { ReportCellBasis::NotCalculated };
                    ReportCell { value, basis }
                }
            }
        };
        let filter = layout.filter.to_lowercase();
        let find = quick_find.to_lowercase();
        // Each element's path from the root. Rows go by it, siblings in the order the WBS has them, then by Activity ID.
        let paths: BTreeMap<_, _> = d
.input
.wbs
.iter()
.map(|w| {
                let mut path = vec![w.id.clone()];
                let mut parent = w.parent.as_deref();
                while let Some(id) = parent {
                    path.push(id.into());
                    parent = d
.input
.wbs
.iter()
.find(|v| v.id == id)
.and_then(|v| v.parent.as_deref());
                }
                path.reverse();
                (w.id.clone(), path)
            })
.collect();
        let place: std::collections::HashMap<&str, usize> = d.input.wbs.iter().enumerate().map(|(i, w)| (w.id.as_str(), i)).collect();
        let places = |wbs: &str| -> Vec<usize> { paths[wbs].iter().map(|id| place.get(id.as_str()).copied().unwrap_or(usize::MAX)).collect() };
        // "Is within": a WBS is within another when the other is on its path from the root.
        let within = |value: &str, named: &str| {
            paths.iter().any(|(id, path)| {
                id.to_lowercase() == value.to_lowercase() && path.iter().any(|p| p.to_lowercase() == named.to_lowercase())
            })
        };
        let highlight_mode = named.is_some_and(|f| f.highlight);
        let passes = |a: &sam_domain::schedule::Activity| {
            named.is_none_or(|f| {
                f.matches_with(
                    &|r| match &r.field {
                        Some(field) => fields.rule_value(
                            a,
                            field,
                            matches!(
                                r.operator,
                                sam_domain::layouts::FilterOperator::IsWithin | sam_domain::layouts::FilterOperator::IsNotWithin
),
),
                        // The Calendar column shows the calendar's name since r35; a filter saved before
                        // then compared the internal ID ("Calendar 1001: STANDARD-5D"). A rule whose value
                        // names one of the project's calendar IDs keeps reading the ID, so it still matches.
                        None if r.column == ActivityColumn::Calendar
                            && d.input.calendars().any(|c| c.id.eq_ignore_ascii_case(r.value.trim())) =>
                        {
                            Some(a.calendar.clone())
                        }
                        None => cell_of(a, r.column).value,
                    },
                    &within,
)
            })
        };
        let mut highlighted_ids: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let mut activities: Vec<_> = d
.input
.activities
.iter()
.filter(|a| {
                let id = a.id.to_lowercase();
                let name = d.activity_names[&a.id].to_lowercase();
                let kept = (id.contains(&filter) || name.contains(&filter)) && (id.contains(&find) || name.contains(&find));
                if !kept {
                    return false;
                }
                if highlight_mode {
                    if passes(a) {
                        highlighted_ids.insert(a.id.clone());
                    }
                    true
                } else {
                    passes(a)
                }
            })
.collect();
        // Multi-level grouping: each activity's value at each level (order key, raw key, words).
        type Level = (u8, Vec<String>, String, String);
        let codes = code_names_of(&shown);
        let assigned: BTreeMap<(String, String), String> = d
.activity_code_assignments
.iter()
.filter(|v| CodeAssignment::recognized(v))
.filter_map(|v| CodeAssignment::read(v).ok())
.map(|r| ((r.activity_id, r.code_id), r.value_id))
.collect();
        let level_of = |a: &sam_domain::schedule::Activity, i: usize| -> Level {
            let level = &layout.group_by[i];
            let known = |raw: &str, label: String| (0, vec![raw.to_lowercase(), raw.to_owned()], raw.to_owned(), label);
            match level.by {
                GroupBy::Wbs => (0, places(&a.wbs).iter().map(|n| format!("{n:010}")).collect(), a.wbs.clone(), format!("{} ({})", d.wbs_names[&a.wbs], a.wbs)),
                GroupBy::Status => known(&a.status, words(&a.status)),
                GroupBy::Calendar => known(&a.calendar, sam_domain::calendars::display_label(&d.input, &a.calendar)),
                GroupBy::ActivityType => known(&a.activity_type, words(&a.activity_type)),
                GroupBy::HasExternalRelationships => {
                    let value = crate::external_report::external_relationship_label(external.contains(a.id.as_str()));
                    known(value, value.into())
                }
                GroupBy::EstimateTimeToComplete | GroupBy::EtcLaborUnits => {
                    level.by.estimate_column().and_then(|column| cell_of(a, column).value)
.map_or_else(|| (1, Vec::new(), String::new(), "No value".into()),
                            |v| known(&v, format!("{v} h")))
                }
                GroupBy::Udf | GroupBy::ProjectCode | GroupBy::ResourceCode | GroupBy::PrimaryResource => {
                    fields.level(a, level.by, level.code.as_deref().unwrap_or_default())
                }
                GroupBy::Code => {
                    let code = level.code.clone().unwrap_or_default();
                    match assigned.get(&(a.id.clone(), code.clone())) {
                        Some(value) => {
                            let name = codes.get(&code).and_then(|v| v.get(value)).cloned().unwrap_or_else(|| value.clone());
                            (0, vec![name.to_lowercase(), value.clone()], value.clone(), name)
                        }
                        None => (1, Vec::new(), String::new(), "No value".into()),
                    }
                }
                GroupBy::BlProjectMatch | GroupBy::Bl1Match | GroupBy::Bl2Match | GroupBy::Bl3Match => {
                    match cell_of(a, level.by.baseline_match_column().unwrap()).value {
                        Some(value) => known(&value, value.clone()),
                        None => (1, Vec::new(), String::new(), "No value".into()),
                    }
                }
            }
        };
        let group_keys: BTreeMap<&str, Vec<Level>> = if layout.group_by.is_empty() {
            BTreeMap::new()
        } else {
            activities
.iter()
.map(|a| (a.id.as_str(), (0..layout.group_by.len()).map(|i| level_of(a, i)).collect()))
.collect()
        };
        // Each WBS element's place in the order of its path, so the sort compares numbers, not lists of IDs.
        let path_rank: std::collections::HashMap<&str, usize> = {
            let mut order: Vec<(&String, Vec<usize>)> = paths.keys().map(|id| (id, places(id))).collect();
            order.sort_by(|x, y| x.1.cmp(&y.1));
            let mut rank = std::collections::HashMap::with_capacity(order.len());
            let mut n = 0;
            for (i, (id, path)) in order.iter().enumerate() {
                if i > 0 && order[i - 1].1 != *path { n += 1; }
                rank.insert(id.as_str(), n);
            }
            rank
        };
        activities.sort_by(|a, b| {
            let group = if layout.grouping == ActivityGrouping::Wbs {
                path_rank[a.wbs.as_str()].cmp(&path_rank[b.wbs.as_str()])
            } else if !layout.group_by.is_empty() {
                let (x, y) = (&group_keys[a.id.as_str()], &group_keys[b.id.as_str()]);
                x.iter().zip(y).enumerate().map(|(l, (p, q))| {
                    // "No value" stays last whichever way the level runs.
                    p.0.cmp(&q.0).then_with(|| {
                        let level = &layout.group_by[l];
                        // Group By Options > Sort bands alphabetically (r17): the bands by their headings' text.
                        let order = if level.sort_alphabetically {
                            p.3.to_lowercase().cmp(&q.3.to_lowercase()).then_with(|| p.1.cmp(&q.1))
                        } else if level.by.estimate_column().is_some() {
                            sam_domain::layouts::compare_exact_hours(&p.2, &q.2).unwrap_or_else(|| p.2.cmp(&q.2))
                        } else { p.1.cmp(&q.1) };
                        if level.descending { order.reverse() } else { order }
                    })
                }).find(|o| o.is_ne()).unwrap_or(std::cmp::Ordering::Equal)
            } else { std::cmp::Ordering::Equal };
            group.then_with(|| {
                let Some(first) = &layout.sort else { return sam_domain::layouts::compare_ids(&a.id, &b.id); };
                // Manager decision: stable multi-key sorting; ascending blanks last.
                for sort in std::iter::once(first).chain(layout.sort_then.iter()) {
                if let Some(field) = &sort.custom {
                    // A custom column (LAYOUTS-3): numbers as exact numbers, dates and text as text
                    // (dates are written YYYY-MM-DD HH:MM, so text order is date order); blanks last.
                    let ord = match (fields.cell(a, field), fields.cell(b, field)) {
                        (None, Some(_)) => return std::cmp::Ordering::Greater,
                        (Some(_), None) => return std::cmp::Ordering::Less,
                        (Some(x), Some(y)) => match field.compare {
                            sam_domain::layout_fields::FieldCompare::Number => {
                                match (sam_domain::layout_fields::exact_number(&x), sam_domain::layout_fields::exact_number(&y)) {
                                    (Some(p), Some(q)) => p.cmp(&q),
                                    _ => x.cmp(&y),
                                }
                            }
                            sam_domain::layout_fields::FieldCompare::Date => x.cmp(&y),
                            sam_domain::layout_fields::FieldCompare::Text => x.to_lowercase().cmp(&y.to_lowercase()).then_with(|| x.cmp(&y)),
                        },
                        (None, None) => std::cmp::Ordering::Equal,
                    };
                    let ord = if sort.descending { ord.reverse() } else { ord };
                    if ord != std::cmp::Ordering::Equal { return ord; }
                    continue;
                }
                let date = |a: &sam_domain::schedule::Activity, key: &str, actual: &Option<String>| {
                    actual.as_ref().or_else(|| results.get(a.id.as_str()).and_then(|r| r.get(key)).filter(|v| !v.is_empty())).cloned()
                };
                let ord = match sort.field {
                    ActivityColumn::Id => sam_domain::layouts::compare_ids(&a.id, &b.id),
                    ActivityColumn::Name => d.activity_names[&a.id].cmp(&d.activity_names[&b.id]),
                    ActivityColumn::Wbs => a.wbs.cmp(&b.wbs),
                    ActivityColumn::OriginalDurationHours => a.duration_hours.cmp(&b.duration_hours),
                    ActivityColumn::Status => a.status.cmp(&b.status),
                    // Leveling Priority sorts by the standard rank (Top, High, Normal, Low, Lowest), not alphabetically.
                    ActivityColumn::LevelingPriority => a.leveling_priority.rank().cmp(&b.leveling_priority.rank()),
                    ActivityColumn::AutoComputeActuals => a.auto_compute_actuals.cmp(&b.auto_compute_actuals),
                    ActivityColumn::Start | ActivityColumn::Finish => {
                        let (left, right) = if sort.field == ActivityColumn::Start {
                            (date(a, "early_start_date", &a.actual_start), date(b, "early_start_date", &b.actual_start))
                        } else {
                            (date(a, "early_end_date", &a.actual_finish), date(b, "early_end_date", &b.actual_finish))
                        };
                        match (left, right) {
                            (None, Some(_)) => return std::cmp::Ordering::Greater,
                            (Some(_), None) => return std::cmp::Ordering::Less,
                            (Some(x), Some(y)) => x.cmp(&y),
                            (None, None) => std::cmp::Ordering::Equal,
                        }
                    }
                    ActivityColumn::TotalFloatHours => {
                        let float = |a: &sam_domain::schedule::Activity| {
                            (a.status != "completed").then(|| results.get(a.id.as_str()).and_then(|r| r.get("total_float_hr_cnt")).and_then(|v| decimal_parts(v))).flatten()
                        };
                        match (float(a), float(b)) {
                            (None, Some(_)) => return std::cmp::Ordering::Greater,
                            (Some(_), None) => return std::cmp::Ordering::Less,
                            (Some(x), Some(y)) => decimal_cmp(x, y),
                            (None, None) => std::cmp::Ordering::Equal,
                        }
                    }
                    column @ (ActivityColumn::EstimateTimeToComplete | ActivityColumn::EtcLaborUnits) =>
                        match (cell_of(a, column).value, cell_of(b, column).value) {
                            (None, Some(_)) => return std::cmp::Ordering::Greater,
                            (Some(_), None) => return std::cmp::Ordering::Less,
                            (Some(x), Some(y)) => sam_domain::layouts::compare_exact_hours(&x, &y).unwrap_or_else(|| x.cmp(&y)),
                            (None, None) => std::cmp::Ordering::Equal,
                        },
                    other => match (cell_of(a, other).value, cell_of(b, other).value) {
                        (None, Some(_)) => return std::cmp::Ordering::Greater,
                        (Some(_), None) => return std::cmp::Ordering::Less,
                        (Some(x), Some(y)) => match (decimal_parts(&x), decimal_parts(&y)) {
                            (Some(p), Some(q)) => decimal_cmp(p, q),
                            _ => x.cmp(&y),
                        },
                        (None, None) => std::cmp::Ordering::Equal,
                    },
                };
                let ord = if sort.descending { ord.reverse() } else { ord };
                if ord != std::cmp::Ordering::Equal { return ord; }
                }
                std::cmp::Ordering::Equal
            })
        });
        // The WBS elements that already have a group (a list scan per activity made this grow with activities times WBS).
        let mut seen_wbs: std::collections::HashSet<&str> = std::collections::HashSet::new();
        let mut groups = Vec::new();
        let mut rows = Vec::new();
        let mut group_rows: Vec<ReportGroupRow> = Vec::new();
        let mut open: Vec<usize> = Vec::new();
        for a in activities {
            if !layout.group_by.is_empty() {
                let keys = &group_keys[a.id.as_str()];
                // The first level whose value differs from the open group starts new headings.
                let differs = (0..keys.len()).find(|&l| {
                    open.get(l).is_none_or(|&g| {
                        let k = &group_rows[g].key;
                        k.len() != l + 1 || k[..=l].iter().zip(&keys[..=l]).any(|(x, y)| *x != y.2)
                            || group_rows[g].label != keys[l].3
                    })
                });
                if let Some(from) = differs {
                    open.truncate(from);
                    for l in from..keys.len() {
                        group_rows.push(ReportGroupRow {
                            level: l,
                            by: layout.group_by[l].heading().into(),
                            label: keys[l].3.clone(),
                            key: keys[..=l].iter().map(|k| k.2.clone()).collect(),
                            count: 0,
                            first_row: rows.len(),
                            totals: Vec::new(),
                            custom_totals: Vec::new(),
                            band: layout.group_by[l].band_color.clone(),
                        });
                        open.push(group_rows.len() - 1);
                    }
                }
                for &g in &open {
                    group_rows[g].count += 1;
                }
            }
            if layout.grouping == ActivityGrouping::Wbs
                && seen_wbs.insert(a.wbs.as_str())
            {
                groups.push(ReportGroup {
                    wbs_id: a.wbs.clone(),
                    wbs_name: d.wbs_names[&a.wbs].clone(),
                    path: paths[&a.wbs].clone(),
                });
            }
            let cells = layout.columns.iter().map(|c| cell_of(a, *c)).collect();
            let custom_cells = layout
.custom_columns
.iter()
.map(|f| ReportCell { value: fields.cell(a, f), basis: ReportCellBasis::Input })
.collect();
            rows.push(ActivityReportRow {
                activity_id: a.id.clone(),
                wbs_id: a.wbs.clone(),
                cells,
                custom_cells,
                highlighted: highlight_mode && highlighted_ids.contains(&a.id),
                estimates: estimates.get(&a.id).cloned().unwrap_or_default(),
            });
        }
        // One source for every band's summary (group headings and WBS bands; the screen and the print read it):
        // The standard span and float rules for durations and floats unless the layout chose its own rule, the layout's rules
        // for the rest, and sums for number custom columns.
        let activity_of: BTreeMap<&str, &sam_domain::schedule::Activity> = d.input.activities.iter().map(|a| (a.id.as_str(), a)).collect();
        let band_totals = |members: &[&ActivityReportRow]| -> BandTotals {
            let mut dates = BandDates::default();
            for r in members {
                if let Some(a) = activity_of.get(r.activity_id.as_str()) {
                    let early = (a.status != "completed")
.then(|| (cell_of(a, ActivityColumn::EarlyStart).value, cell_of(a, ActivityColumn::EarlyFinish).value));
                    // Completed work has no late dates in the standard behaviour (float_paths.rs), so it adds none to a band's Total Float.
                    let late_finish = if a.status == "completed" { None } else { cell_of(a, ActivityColumn::LateFinish).value };
                    dates.add(cell_of(a, ActivityColumn::Start).value, cell_of(a, ActivityColumn::Finish).value, late_finish, early);
                }
            }
            let totals = layout
.columns
.iter()
.enumerate()
.map(|(i, c)| {
                    if !layout.summary_rules.contains_key(c)
                        && let Some((value, _)) = compat_band_total(*c, &dates, &d.input.calendar)
                    {
                        return value;
                    }
                    let rule = layout.summary_rule(*c)?;
                    group_total_by(rule, members.iter().map(|r| r.cells[i].value.as_deref()))
                })
.collect();
            let custom_totals = layout
.custom_columns
.iter()
.enumerate()
.map(|(i, f)| {
                    if f.compare != sam_domain::layout_fields::FieldCompare::Number {
                        return None;
                    }
                    group_total_by(sam_domain::layouts::GroupTotal::Sum, members.iter().map(|r| r.custom_cells.get(i).and_then(|c| c.value.as_deref())))
                })
.collect();
            BandTotals { totals, custom_totals }
        };
        for g in &mut group_rows {
            let members: Vec<&ActivityReportRow> = rows[g.first_row..g.first_row + g.count].iter().collect();
            // Group and Sort > Show Group Totals cleared (r17): no band shows totals.
            if layout.group_by[g.level].no_totals || layout.group_display.hide_group_totals {
                g.totals = vec![None; layout.columns.len()];
                g.custom_totals = vec![None; layout.custom_columns.len()];
                continue;
            }
            let band = band_totals(&members);
            g.totals = band.totals;
            g.custom_totals = band.custom_totals;
        }
        // The single WBS grouping's bands: every WBS on an activity's path, ancestors included.
        let mut wbs_bands = BTreeMap::new();
        if layout.grouping == ActivityGrouping::Wbs && layout.group_by.is_empty() && !layout.group_display.hide_group_totals {
            let mut members: BTreeMap<&str, Vec<&ActivityReportRow>> = BTreeMap::new();
            for r in &rows {
                for wbs in paths.get(&r.wbs_id).into_iter().flatten() {
                    members.entry(wbs.as_str()).or_default().push(r);
                }
            }
            wbs_bands = members.into_iter().map(|(wbs, list)| (wbs.to_owned(), band_totals(&list))).collect();
        }
        // Group and Sort > Show Grand Totals (r17): the whole list's totals, for the band over every row.
        let grand_totals = (layout.is_grouped() && layout.group_display.grand_totals && !layout.group_display.hide_group_totals)
.then(|| band_totals(&rows.iter().collect::<Vec<_>>()));
        // The dates an activity does not have are blank, as the reference shows and prints them: a finish milestone has no start, a
        // start milestone no finish (as Activity Details already says), and finished work no late dates. Sorting, filters and the
        // bands above still read the calculated ones.
        for row in &mut rows {
            let Some(a) = activity_of.get(row.activity_id.as_str()) else { continue };
            for (cell, column) in row.cells.iter_mut().zip(&layout.columns) {
                use ActivityColumn as C;
                let missing = match column {
                    C::Start | C::ActualStart | C::EarlyStart | C::LateStart if a.activity_type == "finish_milestone" => true,
                    C::Finish | C::ActualFinish | C::EarlyFinish | C::LateFinish if a.activity_type == "start_milestone" => true,
                    C::LateStart | C::LateFinish => a.status == "completed",
                    _ => false,
                };
                if missing { *cell = ReportCell { value: None, basis: ReportCellBasis::NotApplicable }; }
            }
        }
        let compat_rule = |c: &ActivityColumn| {
            (!layout.summary_rules.contains_key(c)).then(|| compat_band_total(*c, &BandDates::default(), &d.input.calendar).map(|(_, word)| word)).flatten()
        };
        let group_total_rules = if group_rows.is_empty() {
            Vec::new()
        } else {
            layout.columns.iter().map(|c| compat_rule(c).or_else(|| layout.summary_rule(*c).map(|t| t.label()))).collect()
        };
        let custom_column_labels: Vec<String> = layout.custom_columns.iter().map(|f| fields.label(f)).collect();
        Ok(ActivityReport {
            schema: "sam_activity_report_v1",
            scope: "Local Activities layout; inputs, explicit actuals and ordinary independent CPM. Accepted leveling and baseline comparison are excluded. No layout or calculation parity claim.",
            project_id: d.input.project.id.clone(),
            project_name: d.name.clone(),
            revision: self.revision(),
            working_copy: self.dirty(),
            state_sha256: sha256(&json(self.state())?),
            document_sha256: sha256(&json(d)?),
            report_source_sha256: sha256(
                concat!(
                    include_str!("layouts.rs"),
                    include_str!("../../domain/src/layouts.rs")
)
.as_bytes(),
),
            source_xer_sha256: d.source_xer.as_ref().map(|s| s.sha256.clone()),
            data_date: d.input.project.data_date.clone(),
            layout_name: if preview.is_some() {
                None
            } else {
                self.state.activity_layouts.active.clone()
            },
            layout_preview: preview.is_some(),
            quick_find: quick_find.into(),
            layout,
            calculation: calc.map(|c| ReportCalculation {
                input_sha256: c.input_sha256.clone(),
                settings_sha256: c.settings_sha256.clone(),
                engine_source_sha256: c.engine_source_sha256.clone(),
                profile: c.profile.clone(),
            }),
            accepted_leveling_present: self.state.accepted_leveling.is_some(),
            notices: self.notices.clone(),
            groups,
            group_rows,
            group_total_rules,
            wbs_bands,
            grand_totals,
            matched_activity_count: rows.len(),
            highlighted_activity_count: highlight_mode.then(|| highlighted_ids.len()),
            rows,
            custom_column_labels,
            total_activity_count: d.input.activities.len(),
        })
    }
    pub fn export_activity_report(&self, path: &Path) -> Result<()> {
        self.export_activity_report_for_layout(path, None)
    }
    /// CSV contains only table values. Use the JSON report for provenance and bases.
    pub fn export_activity_layout_csv(&self, path: &Path) -> Result<()> {
        self.export_activity_layout_csv_for_view(path, None, "")
    }
    /// Export the same transient layout and Find scope as the displayed report.
    pub fn export_activity_layout_csv_for_view(
        &self,
        path: &Path,
        preview: Option<&ActivityLayout>,
        quick_find: &str,
) -> Result<()> {
        let report = self.activity_report_for_view(preview, quick_find)?;
        // Quoting CSV does not prevent spreadsheet formula evaluation. Refuse
        // formula prefixes rather than silently changing the data; a signed number
        // or duration ("-5d") is no formula and is written, as the standard outputs write it
        // (one rule for every CSV SAM writes: reports::spreadsheet_risky).
        for activity in &report.rows {
            for (index, cell) in activity.cells.iter().chain(activity.custom_cells.iter()).enumerate() {
                if let Some(value) = &cell.value {
                    if crate::reports::spreadsheet_risky(value) {
                        let column = report
.layout
.columns
.get(index)
.map_or_else(|| report.custom_column_labels.get(index - report.layout.columns.len()).map_or("unknown", String::as_str), |c| c.label());
                        return Err(format!("CSV export refused a potentially spreadsheet-interpreted value in activity {:?}, column {} (a formula prefix; signed numbers are written). Use the JSON activity report for unchanged values and provenance.", activity.activity_id, column).into());
                    }
                }
            }
        }
        let mut output = String::new();
        fn row<'a>(output: &mut String, cells: impl Iterator<Item = &'a str>) {
            for (i, cell) in cells.enumerate() {
                if i > 0 {
                    output.push(',');
                }
                output.push('"');
                for c in cell.chars() {
                    if c == '"' {
                        output.push('"');
                    }
                    output.push(c);
                }
                output.push('"');
            }
            output.push_str("\r\n");
        }
        row(&mut output, report.layout.columns.iter().map(|c| report.layout.column_title(*c)).chain(report.custom_column_labels.iter().map(String::as_str)));
        for activity in &report.rows {
            row(
                &mut output,
                activity
.cells
.iter()
.chain(activity.custom_cells.iter())
                    // The data export carries SAM's own results only: the last Schedule's dates kept on the screens until
                    // the next Schedule stay blank (r29).
.map(|c| if c.basis == ReportCellBasis::LastSchedule { "" } else { c.value.as_deref().unwrap_or("") }),
);
        }
        write_new(path, output.as_bytes())
    }
    pub fn export_activity_report_for_layout(
        &self,
        path: &Path,
        preview: Option<&ActivityLayout>,
) -> Result<()> {
        self.export_activity_report_for_view(path, preview, "")
    }
    pub fn export_activity_report_for_view(
        &self,
        path: &Path,
        preview: Option<&ActivityLayout>,
        quick_find: &str,
) -> Result<()> {
        write_new(
            path,
            &serde_json::to_vec_pretty(&self.activity_report_for_view(preview, quick_find)?)
.map_err(error)?,
)
    }
}

#[cfg(test)]
mod external_relationship_field_tests {
    use super::*;
    use sam_domain::{
        layouts::{EXTERNAL_RELATIONSHIPS_FILTER_KEY, EXTERNAL_RELATIONSHIPS_FILTER_NAME, GroupLevel, external_relationships_filter},
        workspace::InterprojectRelationship,
    };
    mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }

    #[test]
    fn external_link_membership_matches_both_report_and_scoped_read() {
        let mut session = Session::new(crate::new_document("P", "Project", "2027-01-04 08:00").unwrap()).unwrap();
        for id in ["Inbound", "Outbound", "Internal"] {
            session.execute(serde_json::from_value(serde_json::json!({
                "command":"upsert_activity", "previous_id":null, "id":id,
                "name":id, "wbs":"ROOT", "duration_hours":8
            })).unwrap()).unwrap();
        }
        // Inject the importer's link projection as a fixture for the layout consumers.
        let doc = &mut session.state.document;
        let endpoint = |project: &str, activity: &str| serde_json::json!({
            "project":project, "activity":activity, "source_project_id":project, "source_activity_id":activity
        });
        let link = |id: &str, from: (&str, &str), to: (&str, &str)| -> InterprojectRelationship {
            serde_json::from_value(serde_json::json!({
                "source_id":id, "predecessor":endpoint(from.0, from.1),
                "successor":endpoint(to.0, to.1), "relationship_type":"FS", "lag_hours":0
            })).unwrap()
        };
        doc.interproject_relationships = vec![
            link("1", ("CLOSED", "Peer-1"), ("P", "Inbound")),
            link("2", ("P", "Outbound"), ("RESTRICTED", "Peer-2")),
        ];
        doc.input.relationships.push(sam_domain::schedule::Relationship {
            predecessor: "Internal".into(), successor: "Inbound".into(), relationship_type: "FS".into(),
            lag_hours: sam_domain::schedule::SignedHours::ZERO,
        });
        doc.settings.ignore_external_relationships = true;
        let mut layout = ActivityLayout {
            columns: vec![ActivityColumn::Id, ActivityColumn::HasExternalRelationships],
            grouping: ActivityGrouping::None,
            group_by: vec![GroupLevel::new(GroupBy::HasExternalRelationships, None)],
..ActivityLayout::default()
        }.migrated();
        let full = session.activity_report_for_layout(Some(&layout)).unwrap();
        let cells: BTreeMap<_, _> = full.rows.iter()
.map(|row| (row.activity_id.as_str(), row.cells[1].value.as_deref().unwrap())).collect();
        assert_eq!(cells, BTreeMap::from([("Inbound", "Yes"), ("Internal", "No"), ("Outbound", "Yes")]));
        assert_eq!(full.group_rows.len(), 2);
        let scoped = crate::lan::project_view(&session, false);
        for row in &scoped.project_view.activities {
            assert_eq!(row.has_external_relationships, Some(cells[row.id.as_str()] == "Yes"));
        }
        let json = serde_json::to_string(&scoped).unwrap();
        assert!(!json.contains("Peer-1") && !json.contains("Peer-2"));
        let mut custom = external_relationships_filter();
        custom.rules[0].value = "No".into();
        layout.filters.insert(EXTERNAL_RELATIONSHIPS_FILTER_NAME.into(), custom);
        layout.active_filter = Some(EXTERNAL_RELATIONSHIPS_FILTER_KEY.into());
        let filtered = session.activity_report_for_layout(Some(&layout)).unwrap();
        assert_eq!(filtered.rows.iter().map(|row| row.activity_id.as_str()).collect::<Vec<_>>(), ["Inbound", "Outbound"]);
        let temp = test_temp::TempDir::new();
        let path = temp.path().join("external-activities.csv");
        session.export_activity_layout_csv_for_view(&path, Some(&layout), "").unwrap();
        assert_eq!(std::fs::read_to_string(path).unwrap(),
            "\"Activity ID\",\"Has External Relationships\"\r\n\"Inbound\",\"Yes\"\r\n\"Outbound\",\"Yes\"\r\n");
        layout.active_filter = Some(EXTERNAL_RELATIONSHIPS_FILTER_NAME.into());
        assert_eq!(session.activity_report_for_layout(Some(&layout)).unwrap().rows[0].activity_id, "Internal");
    }
}

/// The kinds of an activity's constraints, first and second ("start_on_or_after").
fn constraint_kinds(a: &sam_domain::schedule::Activity) -> impl Iterator<Item = &str> {
    a.constraints.iter().filter_map(|v| v.get("kind")?.as_str()?.strip_prefix("sam_")?.strip_suffix("_v1"))
}

/// The share of an activity's own duration that is done, 0 to 1 (Duration % Complete as a number).
pub fn duration_done(a: &sam_domain::schedule::Activity) -> f64 {
    duration_percent(a).trim_end_matches('%').parse::<f64>().map_or(0., |p| p / 100.)
}

/// The standard Duration % Complete of an activity as the standard behaviour writes it ("83.33%", "100%", "0%"): (Original - Remaining) / Original,
/// 100% once finished, 0% for a zero-duration activity not finished.
pub fn duration_percent(a: &sam_domain::schedule::Activity) -> String {
    let original: f64 = a.duration_hours.to_string().parse().unwrap_or(0.);
    let remaining: f64 = a.remaining_duration_hours.as_ref().map_or(original, |r| r.to_string().parse().unwrap_or(original));
    percent_text(original, remaining, a.status == "completed")
}

fn percent_text(original: f64, remaining: f64, finished: bool) -> String {
    let share = if finished {
        1.
    } else if original <= 0. {
        0.
    } else {
        ((original - remaining) / original).clamp(0., 1.)
    };
    percent_of(share)
}

/// A share of 0..=1 as the standard behaviour writes a percent column: two decimals at most, no trailing zeros ("83.33%", "100%", "0%").
pub fn percent_of(share: f64) -> String {
    let text = format!("{:.2}", (share * 100.).clamp(0., 100.));
    format!("{}%", text.trim_end_matches('0').trim_end_matches('.'))
}

/// The standard Resources of an activity: its resources' names in assignment order, each once, joined with ", " (the ID when
pub fn resource_names(d: &sam_domain::workspace::ProjectDocument, a: &sam_domain::schedule::Activity) -> String {
    let mut names: Vec<String> = Vec::new();
    for value in &a.resources {
        if !sam_domain::assignments::ResourceAssignment::recognized(value) {
            continue;
        }
        let Ok(row) = sam_domain::assignments::ResourceAssignment::read(value) else { continue };
        let name = d.resource_directory.iter().find(|r| r.id == row.resource_id).map_or_else(|| row.resource_id.clone(), |r| r.name.clone());
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names.join(", ")
}

#[cfg(test)]
mod layout_column_tests {
    /// The standard Duration % Complete text: two decimals at most, no trailing zeros.
    #[test]
    fn duration_percent_reads_as_compat_prints_it() {
        assert_eq!(super::percent_text(96., 16., false), "83.33%");
        assert_eq!(super::percent_text(56., 16., false), "71.43%");
        assert_eq!(super::percent_text(96., 96., false), "0%");
        assert_eq!(super::percent_text(0., 0., false), "0%");
        assert_eq!(super::percent_text(96., 40., true), "100%");
    }

    /// The standard Schedule % Complete with no baseline assigned:
    /// the data date's place between the planned start and finish in working time; a milestone at the data date is
    #[test]
    fn schedule_percent_complete_measures_the_data_date_against_the_planned_span() {
        use super::*;
        let mut session = Session::new(crate::new_document("P", "Project", "2027-01-04 08:00").unwrap()).unwrap();
        for (id, hours) in [("Work", 40), ("Gate", 0), ("Next", 16)] {
            // r19: a task needs 1 hour or more; the zero-duration Gate is a milestone.
            let mut command = serde_json::json!({
                "command":"upsert_activity", "previous_id":null, "id":id,
                "name":id, "wbs":"ROOT", "duration_hours":hours
            });
            if hours == 0 {
                command = serde_json::json!({"command":"upsert_typed_activity", "previous_id":null, "id":id, "name":id, "wbs":"ROOT", "duration_hours":0, "activity_type":"start_milestone"});
            }
            session.execute(serde_json::from_value(command).unwrap()).unwrap();
        }
        let doc = &mut session.state.document;
        doc.input.relationships.push(sam_domain::schedule::Relationship {
            predecessor: "Work".into(), successor: "Next".into(), relationship_type: "FS".into(),
            lag_hours: sam_domain::schedule::SignedHours::ZERO,
        });
        let work = doc.input.activities.iter_mut().find(|a| a.id == "Work").unwrap();
        work.status = "in_progress".into();
        work.actual_start = Some("2027-01-04 08:00".into());
        work.remaining_duration_hours = Some(sam_domain::schedule::Hours::from_whole(24));
        session.schedule_at("2027-01-06 08:00").unwrap();
        let layout = ActivityLayout {
            columns: vec![ActivityColumn::Id, ActivityColumn::SchedulePercentComplete],
            grouping: ActivityGrouping::None,
..ActivityLayout::default()
        }.migrated();
        let report = session.activity_report_for_layout(Some(&layout)).unwrap();
        let cells: BTreeMap<_, _> = report.rows.iter()
.map(|row| (row.activity_id.as_str(), row.cells[1].value.as_deref())).collect();
        // Work: 16 of its 40 planned hours lie before the data date (actual start 4 Jan, current finish 8 Jan).
        assert_eq!(cells, BTreeMap::from([("Gate", Some("100%")), ("Next", Some("0%")), ("Work", Some("40%"))]));
        assert_eq!(super::percent_of(10. / 12.), "83.33%");
        assert_eq!(super::percent_of(1.), "100%");
    }
}
