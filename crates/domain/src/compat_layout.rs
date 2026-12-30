//! The standard layout format (INTERFACE-013). The standard behaviour keeps a layout as text of nested nodes,
//! `(FLAGS||Name(key|value|key|value…)(children…))`, in VIEWPROP.VIEW_DATA, and a.plf layout file carries
//! the same text. The node names were read from the 22.12 release's built-in layouts (the empty-database seed,
//! (WBS by join_path PROJWBS, or a source_field), SortBys (source_field, ASC/DESC) and Levels (each group
//! level's back_color as a Windows BGR number).
//!
//! `read` turns such text into a SAM Activities layout, naming what SAM's table cannot show; `write` turns a
//! SAM layout into the same text. The built-in Activities layouts are kept as facts in
//! data/compat_builtin_activity_layouts.json (names, columns, widths, groups, sorts; no text) and offered as
//! `builtin`.
use crate::layouts::{ActivityColumn, ActivityGrouping, ActivityLayout, ActivitySort, BarKind, BarSetting, GroupBy, GroupLevel};
use serde::Deserialize;
use std::collections::BTreeMap;

/// One node of the standard layout text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub flags: String,
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Node>,
}
impl Node {
    pub fn attr(&self, key: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }
    pub fn find(&self, name: &str) -> Option<&Node> {
        if self.name == name {
            return Some(self);
        }
        self.children.iter().find_map(|c| c.find(name))
    }
}

pub const MAX_LAYOUT_TEXT: usize = 8 << 20;

/// Parse layout text into its root nodes.
pub fn parse(text: &str) -> Result<Vec<Node>, String> {
    if text.len() > MAX_LAYOUT_TEXT {
        return Err("The layout file is too large to be a source layout.".into());
    }
    let b = text.as_bytes();
    let mut i = text.find('(').ok_or("This is not a source layout: no layout text was found.")?;
    let mut roots = Vec::new();
    fn node(t: &str, b: &[u8], i: &mut usize, depth: usize) -> Result<Node, String> {
        if depth > 200 {
            return Err("The source layout nests too deeply.".into());
        }
        let bad = |at: usize| format!("The source layout text is not well formed near character {at}.");
        if b.get(*i) != Some(&b'(') {
            return Err(bad(*i));
        }
        *i += 1;
        let bars = t[*i..].find("||").ok_or_else(|| bad(*i))? + *i;
        let flags = t[*i..bars].to_string();
        *i = bars + 2;
        let open = t[*i..].find('(').ok_or_else(|| bad(*i))? + *i;
        let name = t[*i..open].to_string();
        *i = open + 1;
        let close = t[*i..].find(')').ok_or_else(|| bad(*i))? + *i;
        let raw = &t[*i..close];
        *i = close + 1;
        let parts: Vec<&str> = if raw.is_empty() { vec![] } else { raw.split('|').collect() };
        let attrs = parts.chunks(2).map(|c| (c[0].to_string(), c.get(1).copied().unwrap_or_default().to_string())).collect();
        if b.get(*i) != Some(&b'(') {
            return Err(bad(*i));
        }
        *i += 1;
        let mut children = Vec::new();
        while b.get(*i) == Some(&b'(') {
            children.push(node(t, b, i, depth + 1)?);
        }
        if b.get(*i) != Some(&b')') {
            return Err(bad(*i));
        }
        *i += 1;
        if b.get(*i) != Some(&b')') {
            return Err(bad(*i));
        }
        *i += 1;
        Ok(Node { flags, name, attrs, children })
    }
    while b.get(i) == Some(&b'(') {
        roots.push(node(text, b, &mut i, 0)?);
        while b.get(i).is_some_and(|c| c.is_ascii_whitespace()) {
            i += 1;
        }
    }
    if roots.is_empty() {
        return Err("This is not a source layout.".into());
    }
    Ok(roots)
}

/// The facts SAM keeps of one Activities layout.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Facts {
    pub name: String,
    /// (field, width)
    pub columns: Vec<(String, u16)>,
    pub group_by: Vec<GroupFact>,
    /// (field, "asc"/"desc")
    pub sorts: Vec<(String, String)>,
    /// Gantt bars SAM draws: kind, shown, colour.
    #[serde(default)]
    pub bars: Vec<BarFact>,
    /// Print and page settings, and what of the standard the page setup cannot hold.
    #[serde(default)]
    pub page: Option<crate::page_setup::PageSetup>,
    #[serde(default)]
    pub page_notes: Vec<String>,
    /// facts leave it off, so their bars keep SAM's order.
    #[serde(default)]
    pub ordered: bool,
    /// differ from the standard defaults.
    #[serde(default)]
    pub options: Option<crate::layouts::BarChartOptions>,
    /// defaults (PS, Month/Week, the standard font).
    #[serde(default)]
    pub timescale: Option<crate::layouts::Timescale>,
    /// differs from the standard defaults (MS Sans Serif 8, the window colours, 18 pixel rows).
    #[serde(default)]
    pub table: Option<crate::layouts::TableLook>,
    /// What of the standard chart settings SAM could not carry.
    #[serde(default)]
    pub chart_notes: Vec<String>,
    /// printlane: The standard Levels (each group level's band colour and font), level 1 first.
    #[serde(default)]
    pub band_fonts: Vec<crate::layouts::TextFont>,
    /// The Relationship Lines toolbar button as the layout keeps it: GanttSettings > DependStyles show_depend|Y/N
    /// (the 25.12 release behaviour: the only difference between a layout saved with the button on and off).
    #[serde(default)]
    pub relationship_lines: Option<bool>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct BarFact {
    /// A SAM bar kind in snake_case (planned, actual, critical, milestone, wbs_summary, baseline, …).
    pub kind: String,
    pub show: bool,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub start: Option<PartFact>,
    #[serde(default)]
    pub middle: Option<PartFact>,
    #[serde(default)]
    pub end: Option<PartFact>,
    #[serde(default)]
    pub labels: Vec<(String, String)>,
    /// True when the bar's Labels element is in the file (an empty one means no labels).
    #[serde(default)]
    pub labels_present: bool,
    /// The standard Bar Settings: the bar's summary and show_collapsed attributes, Y or N, when the file has them.
    #[serde(default)]
    pub summary: Option<bool>,
    #[serde(default)]
    pub show_collapsed: Option<bool>,
}
/// One part of a bar: The standard shape code, colour (#RRGGBB) and pattern code (brush_style or fill_pattern).
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct PartFact {
    #[serde(default)]
    pub shape: Option<u8>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub pattern: Option<u8>,
}

/// bar name -> SAM bar kind, and back (name, start field, end field).
fn bar_of(name: &str) -> Option<BarKind> {
    Some(match name {
        "Remaining Work" => BarKind::Planned,
        "Critical Remaining Work" => BarKind::Critical,
        "Remaining Level of Effort" => BarKind::LevelOfEffort,
        "Actual Work" => BarKind::Actual,
        "Milestone" => BarKind::Milestone,
        "Summary" | "summary" => BarKind::WbsSummary,
        "Primary Baseline" | "Project Baseline Bar" => BarKind::Baseline,
        "Second Baseline" | "Secondary Baseline" => BarKind::SecondaryBaseline,
        "Third Baseline" | "Tertiary Baseline" => BarKind::TertiaryBaseline,
        "Float Bar" | "Float bar" => BarKind::TotalFloat,
        // The names `write` gives SAM's early and late bars, so a written layout reads back.
        "Early Bar" => BarKind::Early,
        "Late Bar" => BarKind::Late,
        _ => return None,
    })
}
fn bar_name(kind: BarKind) -> Option<(&'static str, &'static str, &'static str)> {
    Some(match kind {
        BarKind::Planned => ("Remaining Work", "restart_date", "reend_date"),
        BarKind::Critical => ("Critical Remaining Work", "restart_date", "reend_date"),
        BarKind::LevelOfEffort => ("Remaining Level of Effort", "restart_date", "reend_date"),
        BarKind::Actual => ("Actual Work", "act_start_date", "act_progress_date"),
        BarKind::Milestone => ("Milestone", "start_date", "end_date"),
        BarKind::WbsSummary => ("Summary", "start_date", "end_date"),
        BarKind::Baseline => ("Primary Baseline", "primary_base_start_date", "primary_base_end_date"),
        BarKind::SecondaryBaseline => ("Second Baseline", "secondary_base_start_date", "secondary_base_end_date"),
        BarKind::TertiaryBaseline => ("Third Baseline", "tertiary_base_start_date", "tertiary_base_end_date"),
        BarKind::TotalFloat => ("Float Bar", "end_date", "late_end_date"),
        BarKind::Early => ("Early Bar", "early_start_date", "early_end_date"),
        BarKind::Late => ("Late Bar", "late_start_date", "late_end_date"),
        // A bar added in SAM has no built-in name or fixed dates: it stays out of a layout file.
        BarKind::Extra1 | BarKind::Extra2 | BarKind::Extra3 | BarKind::Extra4 => return None,
    })
}
/// A bar lists under a name of its own (the standard Bars dialog lets the user rename a bar): its kind from the dates it
/// spans (its Timescale), the shared remaining dates told apart by the name.
fn bar_of_fields(name: &str, start: Option<&str>, end: Option<&str>) -> Option<BarKind> {
    // The standard bar names (its 41 built-in layouts): a named bar SAM has no kind for stays unread.
    const COMPAT_NAMES: [&str; 26] = [
        "% Complete", "Actual Level of Effort", "Actual Summary", "Actual Work", "All EPS Elements", "All Projects",
        "Baseline Milestone", "Critical Remaining Work", "Current Bar Labels", "Finish Constraint", "Float Bar", "Milestone",
        "Neg Float Bar", "Planned Summary", "Planned Work", "Primary Baseline", "Progress", "Project Baseline Bar",
        "Remaining Level of Effort", "Remaining Summary", "Remaining Work", "Second Baseline", "Start Constraint", "Summary",
        "Third Baseline", "WBS Elements below Project",
    ];
    if COMPAT_NAMES.iter().any(|n| n.eq_ignore_ascii_case(name.trim())) || name.contains("Label Bar") {
        return None;
    }
    let lower = name.to_ascii_lowercase();
    let kind = BarKind::ALL.into_iter().find(|k| bar_name(*k).is_some_and(|(_, s, e)| Some(s) == start && Some(e) == end))?;
    Some(match kind {
        BarKind::Planned | BarKind::Critical | BarKind::LevelOfEffort if lower.contains("critical") => BarKind::Critical,
        BarKind::Planned | BarKind::Critical | BarKind::LevelOfEffort if lower.contains("level of effort") || lower.contains("loe") => BarKind::LevelOfEffort,
        BarKind::Planned | BarKind::Critical | BarKind::LevelOfEffort => BarKind::Planned,
        BarKind::Milestone | BarKind::WbsSummary if lower.contains("summary") => BarKind::WbsSummary,
        BarKind::Milestone | BarKind::WbsSummary => BarKind::Milestone,
        BarKind::TotalFloat | BarKind::Late if lower.contains("late") => BarKind::Late,
        BarKind::TotalFloat | BarKind::Late => BarKind::TotalFloat,
        other => other,
    })
}
fn bar_kind(text: &str) -> Option<BarKind> {
    serde_json::from_value(serde_json::Value::String(text.to_owned())).ok()
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct GroupFact {
    pub field: String,
    #[serde(default)]
    pub descending: bool,
    #[serde(default)]
    pub band: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
}

/// field name -> SAM column.
pub fn column_of(field: &str) -> Option<ActivityColumn> {
    use ActivityColumn::*;
    Some(match field {
        "task_code" => Id,
        "task_name" => Name,
        "wbs_id" | "wbs_short_name" => Wbs,
        "wbs_name" => WbsName,
        "target_drtn_hr_cnt" => OriginalDurationHours,
        "remain_drtn_hr_cnt" => RemainingDurationHours,
        "start_date" => Start,
        "end_date" => Finish,
        "act_start_date" => ActualStart,
        "act_end_date" => ActualFinish,
        "early_start_date" => EarlyStart,
        "early_end_date" => EarlyFinish,
        "late_start_date" => LateStart,
        "late_end_date" => LateFinish,
        "total_float_hr_cnt" => TotalFloatHours,
        "free_float_hr_cnt" => FreeFloatHours,
        "status_code" => Status,
        "task_type" => ActivityType,
        "clndr_id" => Calendar,
        "duration_type" => DurationType,
        "priority_type" => LevelingPriority,
        "est_wt" => EstWeight,
        "auto_compute_act_flag" => AutoComputeActuals,
        "driving_path_flag" => LongestPath,
        "cstr_type" => PrimaryConstraint,
        "cstr_type2" => SecondaryConstraint,
        "cstr_date" => PrimaryConstraintDate,
        "cstr_date2" => SecondaryConstraintDate,
        "expect_end_date" => ExpectedFinish,
        // The standard Resources column lists every resource; Primary Resource is rsrc_id.
        "resource_list" => Resources,
        "rsrc_id" => PrimaryResource,
        "drtn_complete_pct" => DurationPercentComplete,
        // The standard built-in Costs - Budgeted layout lists Budgeted Total Cost as target_cost.
        "target_cost" => BudgetedTotalCost,
        "sched_complete_pct" => SchedulePercentComplete,
        "pred_list" => Predecessors,
        "succ_list" => Successors,
        _ => return None,
    })
}

/// SAM column -> field name.
pub fn field_of(column: ActivityColumn) -> Option<&'static str> {
    use ActivityColumn::*;
    Some(match column {
        Id => "task_code",
        Name => "task_name",
        Wbs => "wbs_id",
        WbsName => "wbs_name",
        OriginalDurationHours => "target_drtn_hr_cnt",
        RemainingDurationHours => "remain_drtn_hr_cnt",
        Start => "start_date",
        Finish => "end_date",
        ActualStart => "act_start_date",
        ActualFinish => "act_end_date",
        EarlyStart => "early_start_date",
        EarlyFinish => "early_end_date",
        LateStart => "late_start_date",
        LateFinish => "late_end_date",
        TotalFloatHours => "total_float_hr_cnt",
        FreeFloatHours => "free_float_hr_cnt",
        Status => "status_code",
        ActivityType => "task_type",
        Calendar => "clndr_id",
        DurationType => "duration_type",
        LevelingPriority => "priority_type",
        EstWeight => "est_wt",
        AutoComputeActuals => "auto_compute_act_flag",
        LongestPath => "driving_path_flag",
        PrimaryConstraint => "cstr_type",
        SecondaryConstraint => "cstr_type2",
        PrimaryConstraintDate => "cstr_date",
        SecondaryConstraintDate => "cstr_date2",
        ExpectedFinish => "expect_end_date",
        PrimaryResource => "rsrc_id",
        Resources => "resource_list",
        DurationPercentComplete => "drtn_complete_pct",
        BudgetedTotalCost => "target_cost",
        SchedulePercentComplete => "sched_complete_pct",
        Predecessors => "pred_list",
        Successors => "succ_list",
        _ => return None,
    })
}

fn group_of(field: &str) -> Option<GroupBy> {
    Some(match field {
        "wbs" | "wbs_id" => GroupBy::Wbs,
        "status_code" => GroupBy::Status,
        "clndr_id" => GroupBy::Calendar,
        "task_type" => GroupBy::ActivityType,
        "rsrc_id" | "resource_list" => GroupBy::PrimaryResource,
        _ => return None,
    })
}

fn bgr_hex(v: &str) -> Option<String> {
    let n: i64 = v.trim().parse().ok()?;
    if !(0..=0xFF_FF_FF).contains(&n) {
        return None;
    }
    Some(format!("#{:02X}{:02X}{:02X}", n & 0xFF, (n >> 8) & 0xFF, (n >> 16) & 0xFF))
}
fn hex_bgr(v: &str) -> Option<i64> {
    let h = v.strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    let n = i64::from_str_radix(h, 16).ok()?;
    Some(((n & 0xFF) << 16) | (n & 0xFF00) | ((n >> 16) & 0xFF))
}

/// The facts of layout text: its name, columns, groups and sorts.
pub fn facts(text: &str) -> Result<Facts, String> {
    let roots = parse(text)?;
    fn mentions_curtains(node: &Node) -> bool {
        node.name.to_ascii_lowercase().contains("curtain")
            || node.attrs.iter().any(|(key, _)| key.to_ascii_lowercase().contains("curtain"))
            || node.children.iter().any(mentions_curtains)
    }
    if roots.iter().any(mentions_curtains) {
        return Err("This source layout contains curtain settings that SAM cannot map. The source file is unchanged.".into());
    }
    let name = roots.iter().find_map(|r| r.attr("view_name")).map(str::to_owned).unwrap_or_default();
    let find = |n: &str| roots.iter().find_map(|r| r.find(n));
    let columns = find("TaskColumns")
.map(|c| c.children.iter().map(|x| (x.name.clone(), x.attr("width").and_then(|w| w.parse().ok()).unwrap_or(0))).collect())
.unwrap_or_default();
    let bands: Vec<Option<String>> = find("Levels").map(|l| l.children.iter().map(|x| x.attr("back_color").and_then(bgr_hex)).collect()).unwrap_or_default();
    // printlane: each level's band font and colour as the standard behaviour keeps them (Item1, Item2,...), when names a font.
    let band_fonts: Vec<crate::layouts::TextFont> = find("Levels")
.filter(|l| l.children.iter().any(|x| x.attr("font_name").is_some()))
.map(|l| {
            l.children
.iter()
.take(crate::layouts::MAX_BAND_LEVELS)
.map(|x| {
                    read_font(x).unwrap_or_else(|| crate::layouts::TextFont {
                        face: "Arial".into(),
                        size: compat_points_to_sam(8.),
                        bold: true,
                        italic: false,
                        underline: false,
                        strikeout: false,
                        color: "#000000".into(),
                        back: x.attr("back_color").and_then(bgr_hex),
                    })
                })
.collect()
        })
.unwrap_or_default();
    let group_by = find("GroupBys")
.map(|g| {
            g.children
.iter()
.enumerate()
.map(|(i, x)| GroupFact {
                    field: if x.attr("join_path") == Some("PROJWBS") && x.attr("groupby_type") == Some("T") {
                        "wbs".into()
                    } else {
                        x.attr("source_field").unwrap_or_default().to_string()
                    },
                    descending: x.attr("sort_type") == Some("DESC"),
                    band: bands.get(i).cloned().flatten(),
                    title: x.attr("column_title").filter(|t| !t.is_empty()).map(str::to_owned),
                })
.collect()
        })
.unwrap_or_default();
    let mut bars: Vec<BarFact> = vec![];
    if let Some(gb) = find("GanttBars") {
        for b in &gb.children {
            let Some(kind) = bar_of(&b.name).or_else(|| bar_of_fields(&b.name, b.attr("start_source_field"), b.attr("end_source_field"))) else { continue };
            let kind_text = serde_json::to_value(kind).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default();
            if bars.iter().any(|x| x.kind == kind_text) {
                continue;
            }
            let color = b.children.iter().find(|c| c.name == "MidRect" || c.name == "StartPoint").and_then(|c| c.attr("color")).and_then(bgr_hex);
            // The standard Bar Style parts: shape code, colour and pattern of each part the bar has.
            let part = |name: &str| {
                b.children.iter().find(|c| c.name == name).map(|c| PartFact {
                    shape: c.attr("shape").and_then(|s| s.trim().parse().ok()),
                    color: c.attr("color").and_then(bgr_hex),
                    pattern: c.attr("brush_style").or_else(|| c.attr("fill_pattern")).and_then(|s| s.trim().parse().ok()),
                })
            };
            bars.push(BarFact {
                kind: kind_text,
                show: b.attr("hide") != Some("Y"),
                color,
                name: Some(b.name.clone()),
                start: part("StartPoint"),
                middle: part("MidRect"),
                end: part("EndPoint"),
                labels_present: b.children.iter().any(|c| c.name == "Labels"),
                summary: b.attr("summary").map(|v| v.trim().eq_ignore_ascii_case("Y")),
                show_collapsed: b.attr("show_collapsed").map(|v| v.trim().eq_ignore_ascii_case("Y")),
                labels: b
.children
.iter()
.find(|c| c.name == "Labels")
.map(|l| l.children.iter().map(|c| (c.name.clone(), c.attr("position").unwrap_or("R").trim().to_owned())).collect())
.unwrap_or_default(),
            });
        }
    }
    let sorts = find("SortBys")
.map(|s| s.children.iter().map(|x| (x.attr("source_field").unwrap_or_default().to_string(), x.attr("sort_type").unwrap_or("ASC").to_lowercase())).collect())
.unwrap_or_default();
    let (page, page_notes) = crate::compat_page_setup::read(&roots, false).map_or((None, Vec::new()), |(page, notes)| (Some(page), notes));
    // The root's own components first: The standard behaviour keeps a GanttSettings, DateRange and GridSettings per view component, and
    // the Activities layout's are the root's children.
    let own = |n: &str| roots.iter().find_map(|r| r.children.iter().find(|c| c.name == n)).or_else(|| find(n));
    let mut chart_notes = Vec::new();
    let options = own("GanttSettings").and_then(|g| read_options(g, &mut chart_notes));
    let timescale = own("DateRange").and_then(|d| read_timescale(d, &mut chart_notes));
    let mut table = own("GridSettings").and_then(|g| g.children.iter().find(|c| c.name == "DataStyle")).and_then(read_table);
    // Show Icons: GridSettings' own show_icons.
    if own("GridSettings").and_then(|g| g.attr("show_icons")).is_some_and(|v| v.trim().eq_ignore_ascii_case("Y")) {
        table.get_or_insert_with(Default::default).show_icons = true;
    }
    // Optimize height by row content and Do not exceed: GridSettings > More_Settings > Custom_Rowheight.
    if let Some(c) = own("GridSettings")
.and_then(|g| g.children.iter().find(|c| c.name == "More_Settings"))
.and_then(|m| m.children.iter().find(|c| c.name == "Custom_Rowheight"))
.filter(|c| c.attr("Optimize_row_height").is_some_and(|v| v.trim().eq_ignore_ascii_case("Y")))
    {
        let t = table.get_or_insert_with(Default::default);
        t.optimize_rows = true;
        t.row_height = None;
        if c.attr("Do_not_exceed").is_some_and(|v| v.trim().eq_ignore_ascii_case("Y")) {
            t.max_lines = c.attr("Max_lines_per_row").and_then(|v| v.trim().parse::<u8>().ok()).filter(|n| (1..=crate::layouts::MAX_ROW_LINES).contains(n));
        }
    }
    let relationship_lines = own("GanttSettings")
.and_then(|g| g.children.iter().find(|c| c.name == "DependStyles"))
.and_then(|d| d.attr("show_depend"))
.map(|v| v.trim().eq_ignore_ascii_case("Y"));
    Ok(Facts { name, columns, group_by, sorts, bars, page, page_notes, ordered: true, options, timescale, table, chart_notes, band_fonts, relationship_lines })
}

// Read from the 22.12 release's 41 built-in layouts: GanttSettings show_legend|Y/N and
// its gantt_bar_notebook_size child; SightLines > Horizontal > Major (Enabled, Style) and Minor (Enabled, Style,
// Frequency), Vertical > Major and Minor (Enabled, Style, Frequency, Interval Q/M); DateRange start_date (PS or a day
// number), date_scale, major_date_unit, minor_date_unit and its timescale child; GridSettings > DataStyle font_name,
// size, style, color, back_color, row_height. Line styles are Delphi pen styles (0 solid, 1 dash, 2 dot, 3 dash dot,
// 4 dash dot dot); colours are Windows BGR numbers, a negative one a system colour (the standard default). The keys of the
// notebook size (width, height) and of the timescale font (DataStyle's) were never seen with values in the standard
// layouts; SAM writes and reads them as its reading of the same scheme.

/// Delphi's pen style number -> SAM's line style.
fn pen_style(code: Option<&str>) -> crate::layouts::LineStyle {
    use crate::layouts::LineStyle as L;
    match code.and_then(|c| c.trim().parse::<u8>().ok()) {
        Some(1) => L::Dash,
        Some(2) => L::Dot,
        Some(3) => L::DashDot,
        Some(4) => L::DashDotDot,
        _ => L::Solid,
    }
}
fn pen_code(style: crate::layouts::LineStyle) -> u8 {
    use crate::layouts::LineStyle as L;
    match style {
        L::Solid => 0,
        L::Dash => 1,
        L::Dot => 2,
        L::DashDot => 3,
        L::DashDotDot => 4,
    }
}
/// A day number (days since 30 December 1899, as the standard behaviour stores dates in layout text) as YYYY-MM-DD.
fn ole_day(text: &str) -> Option<String> {
    let days: f64 = text.trim().parse().ok()?;
    if !(1.0..=2_958_465.0).contains(&days) {
        return None;
    }
    let base = chrono::NaiveDate::from_ymd_opt(1899, 12, 30)?;
    Some((base + chrono::Duration::days(days.floor() as i64)).format("%Y-%m-%d").to_string())
}
fn day_ole(day: &str) -> Option<i64> {
    let d = chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()?;
    Some((d - chrono::NaiveDate::from_ymd_opt(1899, 12, 30)?).num_days())
}
/// A timescale or sight-line start: The standard relative token as it is, a day number as a date.
fn date_token(text: &str) -> Option<String> {
    let t = text.trim();
    if crate::layouts::TIMESCALE_TOKENS.iter().any(|(k, _)| *k == t) {
        return Some(t.to_owned());
    }
    ole_day(t)
}
fn token_text(value: &str) -> String {
    day_ole(value).map_or_else(|| value.to_owned(), |n| n.to_string())
}
fn yes(v: Option<&str>) -> bool {
    v.is_some_and(|v| v.trim().eq_ignore_ascii_case("Y"))
}

fn read_options(g: &Node, notes: &mut Vec<String>) -> Option<crate::layouts::BarChartOptions> {
    use crate::layouts::{BarChartOptions, SightInterval, VerticalLines};
    let mut o = BarChartOptions::default();
    o.show_legend = yes(g.attr("show_legend"));
    if let Some(n) = g.children.iter().find(|c| c.name == "gantt_bar_notebook_size") {
        let size = |k: &str| n.attr(k).and_then(|v| v.trim().parse::<u16>().ok()).map(|v| v.clamp(crate::layouts::MIN_NOTEBOOK_SIZE, crate::layouts::MAX_NOTEBOOK_SIZE));
        o.notebook_width = size("width").unwrap_or(o.notebook_width);
        o.notebook_height = size("height").unwrap_or(o.notebook_height);
    }
    if let Some(sight) = g.children.iter().find(|c| c.name == "SightLines") {
        let group = |n: &str| sight.children.iter().find(|c| c.name == n);
        let line = |grp: Option<&Node>, n: &str| grp.and_then(|g| g.children.iter().find(|c| c.name == n)).cloned();
        let (h, v) = (group("Horizontal"), group("Vertical"));
        let (hmaj, hmin, vmaj, vmin) = (line(h, "Major"), line(h, "Minor"), line(v, "Major"), line(v, "Minor"));
        // (enabled, style code, frequency, interval) with the standard defaults for what is left out.
        let read = |l: &Option<Node>, on: bool, style: &str, every: &str, interval: &str| {
            let a = |k: &str, d: &str| l.as_ref().and_then(|n| n.attr(k)).unwrap_or(d).trim().to_owned();
            (a("Enabled", if on { "Y" } else { "N" }).eq_ignore_ascii_case("Y"), a("Style", style), a("Frequency", every), a("Interval", interval), l.as_ref().and_then(|n| n.attr("StartDate").or_else(|| n.attr("start_date"))).and_then(date_token))
        };
        let parts = [read(&hmaj, false, "0", "1", ""), read(&hmin, true, "2", "5", ""), read(&vmaj, false, "0", "1", "Q"), read(&vmin, true, "2", "1", "M")];
        // The standard default sight lines keep SAM's default options (and SAM's own grid), as the standard behaviour draws them by default.
        let compat_default = parts.iter().zip([(false, "0", "1", ""), (true, "2", "5", ""), (false, "0", "1", "Q"), (true, "2", "1", "M")]).all(|(p, d)| {
            p.0 == d.0 && p.1 == d.1 && p.2 == d.2 && p.3.eq_ignore_ascii_case(d.3) && p.4.is_none()
        });
        if !compat_default {
            let every = |s: &str| s.parse::<u16>().ok().filter(|n| *n >= 1).unwrap_or(1).min(crate::layouts::MAX_SIGHT_EVERY);
            o.major_rows = parts[0].0.then(|| pen_style(Some(&parts[0].1)));
            o.minor_rows = parts[1].0.then(|| (every(&parts[1].2), pen_style(Some(&parts[1].1))));
            let vertical = |p: &(bool, String, String, String, Option<String>), fallback: SightInterval| {
                p.0.then(|| VerticalLines {
                    every: every(&p.2),
                    interval: SightInterval::from_compat_letter(&p.3).unwrap_or(fallback),
                    style: pen_style(Some(&p.1)),
                    from: p.4.clone().unwrap_or_else(|| "PS".into()),
                })
            };
            o.major_columns = vertical(&parts[2], SightInterval::Quarter);
            o.minor_columns = vertical(&parts[3], SightInterval::Month);
            if o.minor_columns.as_ref().is_some_and(|v| v.interval == SightInterval::Year) {
                notes.push("Minor vertical sight lines every year are drawn every quarter (the minor list has no Year).".into());
                o.minor_columns.as_mut().unwrap().interval = SightInterval::Quarter;
            }
        }
    }
    (!o.is_default()).then_some(o)
}

fn read_font(n: &Node) -> Option<crate::layouts::TextFont> {
    let face = n.attr("font_name").map(str::trim).filter(|f| !f.is_empty())?.to_owned();
    let style = n.attr("style").unwrap_or_default();
    let size = n.attr("size").and_then(|s| s.trim().parse::<f32>().ok()).unwrap_or(8.);
    let color = n.attr("color").and_then(bgr_hex).unwrap_or_else(|| "#000000".into());
    Some(crate::layouts::TextFont {
        face,
        size: compat_points_to_sam(size),
        bold: style.contains("Bold"),
        italic: style.contains("Italic"),
        underline: style.contains("Underline"),
        strikeout: style.contains("StrikeOut") || style.contains("Strikeout"),
        color,
        back: n.attr("back_color").and_then(bgr_hex),
    })
}
/// The standard font points -> SAM's text size (egui points at 96 dots per inch), within the table's bounds.
fn compat_points_to_sam(pt: f32) -> u8 {
    (pt * 4. / 3.).round().clamp(f32::from(crate::layouts::MIN_TABLE_FONT), f32::from(crate::layouts::MAX_TABLE_FONT)) as u8
}
fn sam_to_compat_points(size: u8) -> u8 {
    (f32::from(size) * 3. / 4.).round().max(1.) as u8
}
/// The standard Levels style words ("Regular, Bold" in its built-in layouts).
fn level_style(bold: bool, italic: bool) -> &'static str {
    match (bold, italic) {
        (false, false) => "Regular",
        (true, false) => "Regular, Bold",
        (false, true) => "Regular, Italic",
        (true, true) => "Regular, Bold, Italic",
    }
}
fn style_words(bold: bool, italic: bool) -> &'static str {
    match (bold, italic) {
        (false, false) => "",
        (true, false) => "Bold",
        (false, true) => "Italic",
        (true, true) => "Bold, Italic",
    }
}

fn read_timescale(d: &Node, notes: &mut Vec<String>) -> Option<crate::layouts::Timescale> {
    use crate::layouts::{Timescale, TimescaleTiers};
    let mut t = Timescale::default();
    // The start: PS is SAM's own default (the earliest start); another token or a day is kept.
    if let Some(s) = d.attr("start_date").and_then(date_token).filter(|s| s != "PS") {
        t.start = Some(s);
    }
    let pair = match (d.attr("major_date_unit"), d.attr("minor_date_unit")) {
        (Some(a), Some(b)) => TimescaleTiers::from_compat_units(a, b),
        _ => d.attr("date_scale").and_then(|n| n.trim().parse::<u8>().ok()).and_then(TimescaleTiers::from_compat_date_scale),
    };
    match pair {
        // The standard default Month/Week is SAM's Automatic (weeks under months).
        Some(TimescaleTiers::MonthWeek) | None => {}
        Some(p) => t.tiers = Some(p),
    }
    if d.attr("shift_id").is_some_and(|s| s.trim() != "0" && s.trim() != "1") && t.tiers == Some(TimescaleTiers::DayShift) {
        notes.push("The Shift Calendar is a shift of the source database; SAM uses the project's first shift until one is chosen.".into());
    }
    t.font = d.children.iter().find(|c| c.name == "timescale").and_then(read_font);
    (!t.is_default()).then_some(t)
}

fn read_table(s: &Node) -> Option<crate::layouts::TableLook> {
    let mut t = crate::layouts::TableLook::default();
    if let Some(face) = s.attr("font_name").map(str::trim).filter(|f| !f.is_empty() && *f != "MS Sans Serif") {
        t.font_face = Some(face.to_owned());
    }
    if let Some(size) = s.attr("size").and_then(|v| v.trim().parse::<f32>().ok()).filter(|v| (*v - 8.).abs() > 0.01) {
        t.font_size = Some(compat_points_to_sam(size));
    }
    let style = s.attr("style").unwrap_or_default();
    t.font_bold = style.contains("Bold");
    t.font_italic = style.contains("Italic");
    t.font_color = s.attr("color").and_then(bgr_hex);
    t.back_color = s.attr("back_color").and_then(bgr_hex);
    if let Some(h) = s.attr("row_height").and_then(|v| v.trim().parse::<f32>().ok()).filter(|h| (*h - 18.).abs() > 0.01) {
        // The standard 18-pixel row is SAM's 28-point row; other heights keep that proportion.
        t.row_height = Some((h * f32::from(crate::layouts::DEFAULT_ROW_HEIGHT) / 18.).round().clamp(f32::from(crate::layouts::MIN_ROW_HEIGHT), f32::from(crate::layouts::MAX_ROW_HEIGHT)) as u8);
    }
    (!t.is_default()).then_some(t)
}

/// SAM points per pixel of column width: SAM's table text is the standard 8-point text times 4/3 (the scale its rows and
/// taken as SAM points, and the screen cut "Original Duration" to "Or... Du..."). Read widths times this, write them
/// back divided by it (whole pixels round-trip); print divides by it again.
pub const COMPAT_WIDTH_SCALE: f32 = 4. / 3.;

/// A SAM Activities layout from facts, with the parts SAM's table cannot show named in `notes`.
pub fn to_layout(f: &Facts) -> (ActivityLayout, Vec<String>) {
    let mut layout = ActivityLayout::default();
    let mut notes = Vec::new();
    let mut columns = Vec::new();
    let mut widths = BTreeMap::new();
    for (field, width) in &f.columns {
        match column_of(field) {
            Some(c) if !columns.contains(&c) => {
                columns.push(c);
                if *width > 0 {
                    let points = (f32::from(*width) * COMPAT_WIDTH_SCALE).round().min(f32::from(u16::MAX)) as u16;
                    widths.insert(c, points.clamp(crate::layouts::MIN_COLUMN_WIDTH, crate::layouts::MAX_COLUMN_WIDTH));
                }
            }
            Some(_) => {}
            None => notes.push(format!("Column {field} is not in SAM's Activities table.")),
        }
    }
    if !columns.contains(&ActivityColumn::Id) {
        columns.insert(0, ActivityColumn::Id);
    }
    layout.columns = columns;
    layout.widths = widths;
    let mut levels = Vec::new();
    for g in &f.group_by {
        match group_of(&g.field) {
            Some(by) => levels.push(GroupLevel { by, descending: g.descending, band_color: g.band.clone(), ..Default::default() }),
            None if g.field.is_empty() => {}
            None => notes.push(format!("Grouping by {} is not one SAM offers.", g.field)),
        }
    }
    if !levels.is_empty() {
        layout.grouping = ActivityGrouping::None;
        layout.group_by = levels;
        layout.version = layout.version.max(5);
    } else if f.group_by.is_empty() {
        layout.grouping = ActivityGrouping::None;
    }
    let mut sorts = f.sorts.iter().filter_map(|(field, dir)| {
        let c = column_of(field);
        if c.is_none() {
            notes.push(format!("Sorting by {field} is not one SAM offers."));
        }
        c.map(|c| ActivitySort { field: c, descending: dir == "desc", custom: None })
    });
    layout.sort = sorts.next();
    layout.sort_then = sorts.collect();
    // Gantt bars: each bar lists, shown or hidden, with its colour.
    let mut order = Vec::new();
    for b in &f.bars {
        if let Some(kind) = bar_kind(&b.kind) {
            let mut set = BarSetting { show: Some(b.show), color: b.color.clone(), ..Default::default() };
            // The standard Bar Settings tab: kept when they differ from the kind's default.
            let defaults = crate::layouts::GanttSettings::default().resolved(kind);
            set.group_band = b.summary.filter(|v| *v != defaults.group_band);
            set.when_collapsed = b.show_collapsed.filter(|v| *v != defaults.when_collapsed);
            if f.ordered {
                bar_style_from_compat(kind, b, &mut set, &mut notes);
                bar_labels_from_compat(b, &mut set, &mut notes);
                if !order.contains(&kind) {
                    order.push(kind);
                }
            }
            layout.gantt.bars.insert(kind, set);
            layout.version = layout.version.max(4);
        }
    }
    // A layout file's Bars list is the layout's own, in the standard order: what the standard behaviour does not list is not drawn.
    if f.ordered && !order.is_empty() && order != crate::layouts::DEFAULT_BAR_ORDER.to_vec() {
        layout.gantt.order = order;
    }
    // Bar Chart Options, Time Scale and Table Font and Row, when the standard differ from its defaults.
    if let Some(o) = &f.options {
        layout.gantt.options = o.clone();
    }
    // The Relationship Lines button lives in the layout (DependStyles show_depend).
    if f.relationship_lines.is_some() {
        layout.gantt.relationship_lines = f.relationship_lines;
        layout.version = layout.version.max(4);
    }
    if let Some(t) = &f.timescale {
        layout.gantt.timescale = t.clone();
    }
    if let Some(t) = &f.table {
        layout.table = t.clone();
    }
    notes.extend(f.chart_notes.iter().cloned());
    if layout.uses_version_5() {
        layout.version = layout.version.max(5);
    }
    // Print and page settings, carried as version 5.
    if let Some(page) = &f.page {
        layout.page = Some(page.clone());
        layout.version = layout.version.max(5);
        notes.extend(f.page_notes.iter().cloned());
    }
    // printlane: The standard band fonts and colours per level, carried as version 5.
    if !f.band_fonts.is_empty() {
        layout.band_fonts = f.band_fonts.clone();
        layout.version = layout.version.max(5);
    }
    (layout, notes)
}

/// The standard name and Bar Style parts onto a SAM bar: only what differs from how SAM draws the kind by default is kept, so a
/// bar drawn as SAM draws it stays plain. Codes outside the standard lists are named in `notes`.
fn bar_style_from_compat(kind: BarKind, b: &BarFact, set: &mut BarSetting, notes: &mut Vec<String>) {
    use crate::layouts::{BarEnd, COMPAT_BAR_SHAPES, COMPAT_END_SHAPES, COMPAT_PATTERNS};
    let plain = crate::layouts::GanttSettings::default().resolved(kind);
    if let Some(name) = b.name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
        let name: String = name.chars().filter(|c| !c.is_control()).take(crate::layouts::MAX_BAR_NAME_CHARS).collect::<String>().trim().to_owned();
        // The standard name for the kind (Remaining Work, Milestone,...) is the kind's: only a name of the user's is kept.
        let compat_name = bar_name(kind).map(|(n, _, _)| n);
        if !name.is_empty() && !name.eq_ignore_ascii_case(&plain.name) && compat_name.is_none_or(|n| !n.eq_ignore_ascii_case(&name)) {
            set.name = Some(name);
        }
    }
    // A bar with endpoints and no MidRect has no bar between them (the standard milestones); a bar with no parts at all keeps
    // SAM's drawing.
    let middle_shape = match &b.middle {
        Some(m) => m.shape.unwrap_or(plain.middle_shape),
        None if b.start.is_some() || b.end.is_some() => 0,
        None => plain.middle_shape,
    };
    let middle_shape = if COMPAT_BAR_SHAPES.contains(&middle_shape) { middle_shape } else {
        notes.push(format!("The bar shape {middle_shape} ({}) is drawn as a full bar.", plain.name));
        1
    };
    if middle_shape != plain.middle_shape {
        set.middle_shape = Some(middle_shape);
    }
    let pattern = match b.middle.as_ref().and_then(|m| m.pattern) {
        Some(c) if COMPAT_PATTERNS.contains(&c) => c,
        Some(c) => {
            notes.push(format!("The bar pattern {c} is not in the list as SAM read it; the bar is drawn solid."));
            0
        }
        None => 0,
    };
    if pattern != plain.pattern {
        set.pattern = Some(pattern);
    }
    let bar_color = set.color.clone();
    let end_of = |p: &Option<PartFact>, notes: &mut Vec<String>| -> Option<BarEnd> {
        let p = p.as_ref()?;
        let shape = p.shape?;
        if !COMPAT_END_SHAPES.contains(&shape) {
            notes.push(format!("The endpoint shape {shape} is not in the list as SAM read it; it is left off."));
            return None;
        }
        Some(BarEnd { shape, color: p.color.clone().filter(|c| Some(c) != bar_color.as_ref()), pattern: p.pattern.filter(|c| COMPAT_PATTERNS.contains(c)).unwrap_or(0) })
    };
    let start = end_of(&b.start, notes);
    let end = end_of(&b.end, notes);
    let none = |e: &Option<BarEnd>| e.as_ref().is_none_or(|e| e.shape == 0);
    if !(none(&start) && none(&plain.start)) && start != plain.start {
        set.start = Some(start.unwrap_or_default());
    }
    if !(none(&end) && none(&plain.end)) && end != plain.end {
        set.end = Some(end.unwrap_or_default());
    }
}

/// The standard Bar Labels source fields SAM draws, and the field names SAM writes for them (Labels > <field>(position|..)).
/// Seen in the 22.12 release's layouts: task_name, start_date, act_start_date, end_date, reend_date, resource_list, caption.
const LABEL_FIELDS: [(crate::layouts::BarLabel, &str, &[&str]); 8] = {
    use crate::layouts::BarLabel as L;
    [
        (L::Id, "task_code", &["task_code"]),
        (L::Name, "task_name", &["task_name"]),
        (L::Start, "start_date", &["start_date", "act_start_date", "restart_date", "target_start_date"]),
        (L::Finish, "end_date", &["end_date", "reend_date", "act_end_date", "target_end_date"]),
        (L::Duration, "target_drtn_hr_cnt", &["target_drtn_hr_cnt", "duration"]),
        (L::EstimateTimeToComplete, "remain_drtn_hr_cnt", &["remain_drtn_hr_cnt"]),
        (L::EtcLaborUnits, "remain_work_qty", &["remain_work_qty"]),
        (L::Resources, "resource_list", &["resource_list"]),
    ]
};
/// Position codes: L and R are read from the standard layouts; A, B, IS and IE for the other four positions are SAM's reading
/// (the standard codes for them were not in the captured layouts).
const LABEL_POSITIONS: [(crate::layouts::LabelSide, &str); 6] = {
    use crate::layouts::LabelSide as S;
    [(S::Left, "L"), (S::Right, "R"), (S::Above, "A"), (S::Below, "B"), (S::InsideStart, "IS"), (S::InsideEnd, "IE")]
};
/// The standard Bar Labels onto a SAM bar: the first is the bar's label, the rest its further labels (up to the limit); a field
/// SAM has no label for (caption,...) is named in `notes`.
fn bar_labels_from_compat(b: &BarFact, set: &mut BarSetting, notes: &mut Vec<String>) {
    use crate::layouts::{BarLabelEntry, MAX_EXTRA_LABELS};
    let mut entries: Vec<BarLabelEntry> = Vec::new();
    for (field, position) in &b.labels {
        let Some((label, _, _)) = LABEL_FIELDS.iter().find(|(_, _, names)| names.contains(&field.as_str())) else {
            notes.push(format!("The bar label {field} is not one SAM draws; it is left out."));
            continue;
        };
        let side = LABEL_POSITIONS.iter().find(|(_, c)| c.eq_ignore_ascii_case(position)).map_or(crate::layouts::LabelSide::Right, |(s, _)| *s);
        entries.push(BarLabelEntry { position: side, field: *label });
    }
    if entries.len() > MAX_EXTRA_LABELS + 1 {
        notes.push(format!("A bar carries at most {} labels; the rest are left out.", MAX_EXTRA_LABELS + 1));
        entries.truncate(MAX_EXTRA_LABELS + 1);
    }
    if let Some((first, rest)) = entries.split_first() {
        set.label = Some(first.field);
        set.label_side = Some(first.position);
        set.extra_labels = rest.to_vec();
    } else if b.labels_present {
        set.label = Some(crate::layouts::BarLabel::None);
        set.extra_labels.clear();
    }
}
/// The Labels element of a bar: each label as its field with its position.
fn labels_text(r: &crate::layouts::ResolvedBar) -> String {
    let item = |field: crate::layouts::BarLabel, side: crate::layouts::LabelSide| {
        let name = LABEL_FIELDS.iter().find(|(l, _, _)| *l == field).map(|(_, n, _)| *n)?;
        let code = LABEL_POSITIONS.iter().find(|(s, _)| *s == side).map(|(_, c)| *c)?;
        Some(format!("(0||{name}(position|{code})())"))
    };
    let all: String = std::iter::once((r.label, r.label_side)).chain(r.extra_labels.iter().map(|e| (e.field, e.position))).filter_map(|(f, s)| item(f, s)).collect();
    if all.is_empty() { "(0||Labels()())".to_owned() } else { format!("(0||Labels()({all}))") }
}
fn esc(v: &str) -> String {
    v.replace(['|', '(', ')'], " ")
}

/// The standard text of one Bar Style part.
fn part_text(name: &str, shape: u8, color: Option<&str>, pattern: u8) -> String {
    let color = color.and_then(hex_bgr).unwrap_or(0);
    format!("(0||{name}(height|8|shape|{shape}|color|{color}|border_color|0|brush_style|{pattern})())")
}

/// GanttSettings' attributes and the children beside GanttBars: Show Legend, the notebook item size and
/// the sight lines, in the standard keys.
fn options_text(o: &crate::layouts::BarChartOptions) -> (String, String) {
    let attrs = format!("show_legend|{}", if o.show_legend { "Y" } else { "N" });
    let mut kids = String::new();
    if o.notebook_width != crate::layouts::DEFAULT_NOTEBOOK_WIDTH || o.notebook_height != crate::layouts::DEFAULT_NOTEBOOK_HEIGHT {
        kids.push_str(&format!("(0||gantt_bar_notebook_size(width|{}|height|{})())", o.notebook_width, o.notebook_height));
    } else {
        kids.push_str("(0||gantt_bar_notebook_size()())");
    }
    if !o.is_default() {
        let yn = |b: bool| if b { "Y" } else { "N" };
        let hmaj = format!("(0||Major(Enabled|{}|Style|{})())", yn(o.major_rows.is_some()), pen_code(o.major_rows.unwrap_or_default()));
        let (n, s) = o.minor_rows.unwrap_or((5, crate::layouts::LineStyle::Dot));
        let hmin = format!("(0||Minor(Enabled|{}|Style|{}|Frequency|{n})())", yn(o.minor_rows.is_some()), pen_code(s));
        let vertical = |name: &str, v: &Option<crate::layouts::VerticalLines>, letter: &str| {
            let on = v.is_some();
            let (every, interval, style, from) = v.as_ref().map_or((1, letter.to_owned(), 0, String::new()), |v| (v.every, v.interval.compat_letter().to_owned(), pen_code(v.style), v.from.clone()));
            let start = if on && from != "PS" && !from.is_empty() { format!("|StartDate|{}", token_text(&from)) } else { String::new() };
            format!("(0||{name}(Enabled|{}|Style|{style}|Frequency|{every}|Interval|{interval}{start})())", yn(on))
        };
        let vmaj = vertical("Major", &o.major_columns, "Q");
        let vmin = vertical("Minor", &o.minor_columns, "M");
        kids.push_str(&format!("(0||SightLines()((0||Horizontal()({hmaj}{hmin}))(0||Vertical()({vmaj}{vmin}))))"));
    }
    (attrs, kids)
}

/// The DateRange node: start, the standard date_scale number when SAM knows it, the unit letters and the time
/// scale font.
fn timescale_text(t: &crate::layouts::Timescale) -> String {
    let start = t.start.as_deref().map_or_else(|| "PS".to_owned(), token_text);
    let pair = t.tiers.unwrap_or(crate::layouts::TimescaleTiers::MonthWeek);
    let (major, minor) = pair.compat_units();
    let scale = pair.compat_date_scale().map(|n| format!("|date_scale|{n}")).unwrap_or_default();
    let font = t.font.as_ref().map(|f| {
        let back = f.back.as_deref().and_then(hex_bgr).map(|b| format!("|back_color|{b}")).unwrap_or_default();
        format!(
            "font_name|{}|color|{}|size|{}|style|{}{back}",
            esc(&f.face),
            hex_bgr(&f.color).unwrap_or(0),
            sam_to_compat_points(f.size),
            style_words(f.bold, f.italic)
)
    }).unwrap_or_default();
    format!("(0||DateRange(start_date|{start}{scale}|date_offset_type|N|major_date_unit|{major}|minor_date_unit|{minor})((0||timescale({font})())))")
}

/// GridSettings > DataStyle when the layout sets Table Font and Row.
fn table_text(t: &crate::layouts::TableLook) -> String {
    if !t.has_font_look() && t.font_size.is_none() && t.row_height.is_none() && !t.show_icons && !t.optimize_rows {
        return String::new();
    }
    let face = t.font_face.as_deref().map_or_else(|| "MS Sans Serif".to_owned(), esc);
    let size = t.font_size.map_or(8, sam_to_compat_points);
    let color = t.font_color.as_deref().and_then(hex_bgr).unwrap_or(-2_147_483_640);
    let back = t.back_color.as_deref().and_then(hex_bgr).unwrap_or(-2_147_483_643);
    let rows = t.row_height.map_or(18, |h| (f32::from(h) * 18. / f32::from(crate::layouts::DEFAULT_ROW_HEIGHT)).round() as i64);
    // Optimize height by row content (the standard Custom_Rowheight; Do not exceed with its line limit).
    let more = if t.optimize_rows {
        format!(
            "(0||More_Settings(Change_current_row_height|Y)((0||Current_Rowheight()())(0||Custom_Rowheight(row_height|{rows}|Optimize_row_height|Y|Do_not_exceed|{}|Max_lines_per_row|{})())))",
            if t.max_lines.is_some() { "Y" } else { "N" },
            t.max_lines.unwrap_or(2)
)
    } else {
        String::new()
    };
    format!(
        "(0||GridSettings(show_icons|{})((0||DataStyle(font_name|{face}|color|{color}|size|{size}|style|{}|back_color|{back}|row_height|{rows})()){more}))",
        if t.show_icons { "Y" } else { "N" },
        style_words(t.font_bold, t.font_italic)
)
}

/// layout text for a SAM Activities layout (columns with widths, group levels with bands, sorts).
pub fn write(name: &str, layout: &ActivityLayout) -> String {
    let mut cols = String::new();
    for c in &layout.columns {
        if let Some(f) = field_of(*c) {
            // SAM points back to pixels (COMPAT_WIDTH_SCALE).
            let w = layout.widths.get(c).map_or(80, |w| (f32::from(*w) / COMPAT_WIDTH_SCALE).round() as u16);
            cols.push_str(&format!("(0||{f}(width|{w})())"));
        }
    }
    let mut groups = String::new();
    let mut levels = String::new();
    let wbs_only = layout.group_by.is_empty() && layout.grouping == ActivityGrouping::Wbs;
    let group_levels: Vec<GroupLevel> = if wbs_only { vec![GroupLevel { by: GroupBy::Wbs, ..Default::default() }] } else { layout.group_by.clone() };
    for (i, g) in group_levels.iter().enumerate() {
        let n = i + 1;
        let order = if g.descending { "DESC" } else { "ASC" };
        let item = match g.by {
            GroupBy::Wbs => format!("(0||Item{n}(table_name|TASK|join_path|PROJWBS|groupby_type|T|sort_type|{order}|max_level|20|include_all|Y)())"),
            other => {
                let field = match other {
                    GroupBy::Status => "status_code",
                    GroupBy::Calendar => "clndr_id",
                    GroupBy::ActivityType => "task_type",
                    GroupBy::PrimaryResource => "rsrc_id",
                    _ => continue,
                };
                format!("(0||Item{n}(join_path|TASK|source_field|{field}|groupby_type|F|sort_type|{order}|include_all|N|summary_pos|B)())")
            }
        };
        groups.push_str(&item);
        if layout.band_fonts.is_empty() {
            let back = g.band_color.as_deref().and_then(hex_bgr).unwrap_or(16_777_215);
            levels.push_str(&format!("(0||Item{n}(back_color|{back}|font_name|Arial|color|0|size|9|style|Regular, Bold)())"));
        }
    }
    // printlane: the layout's own band fonts and colours, every level the standard behaviour keeps.
    for (i, f) in layout.band_fonts.iter().enumerate() {
        let back = f.back.as_deref().and_then(hex_bgr).unwrap_or(16_777_215);
        let color = hex_bgr(&f.color).unwrap_or(0);
        levels.push_str(&format!(
            "(0||Item{}(back_color|{back}|font_name|{}|color|{color}|size|{}|style|{})())",
            i + 1,
            f.face.replace(['|', '(', ')'], " "),
            sam_to_compat_points(f.size),
            level_style(f.bold, f.italic),
));
    }
    let mut sorts = String::new();
    for (i, s) in layout.sort.iter().chain(layout.sort_then.iter()).enumerate() {
        if let Some(f) = field_of(s.field) {
            sorts.push_str(&format!("(0||Item{}(source_field|{f}|sort_type|{})())", i + 1, if s.descending { "DESC" } else { "ASC" }));
        }
    }
    // layout's Bars list, in its order, with its name and Bar Style, as the standard layouts list them; a bar left out is one
    // the layout deleted (reading back gives the same list).
    let mut bars = String::new();
    for kind in layout.gantt.bar_list() {
        let setting = layout.gantt.bars.get(&kind).cloned().unwrap_or_default();
        // A bar added in SAM is written as a bar of its own name spanning its timescale's dates.
        let named = bar_name(kind).or_else(|| kind.is_extra().then(|| bar_name(setting.timescale.unwrap_or(BarKind::Planned)).map(|(_, s, e)| (kind.label(), s, e))).flatten());
        if let Some((bar, start, end)) = named {
            let r = layout.gantt.resolved(kind);
            let hide = if !r.show { "|hide|Y" } else { "" };
            // The standard Bar Settings tab: summary and show_collapsed, as the standard layouts write them.
            let hide = format!("{hide}{}{}", if r.group_band { "|summary|Y" } else { "" }, if r.when_collapsed { "|show_collapsed|Y" } else { "" });
            let shown_name = setting.name.as_deref().map_or(bar.to_owned(), esc);
            // Every part the bar draws, in its colours: The standard behaviour reads a bar with no MidRect as having no bar.
            let end_part = |name: &str, e: &Option<crate::layouts::BarEnd>| {
                e.as_ref().filter(|e| e.shape != 0).map(|e| part_text(name, e.shape, Some(e.color.as_deref().unwrap_or(&r.color)), e.pattern)).unwrap_or_default()
            };
            let middle = if r.middle_shape != 0 { part_text("MidRect", r.middle_shape, Some(&r.color), r.pattern) } else { String::new() };
            let parts = format!("{}{middle}{}{}", end_part("StartPoint", &r.start), labels_text(&r), end_part("EndPoint", &r.end));
            bars.push_str(&format!("(0||{shown_name}(start_source_field|{start}|end_source_field|{end}|row_position|1{hide})({parts}))"));
        }
    }
    let (gantt_attrs, gantt_kids) = options_text(&layout.gantt.options);
    let date_range = if layout.gantt.timescale.is_default() { String::new() } else { timescale_text(&layout.gantt.timescale) };
    let grid = table_text(&layout.table);
    let depend = layout.gantt.relationship_lines.map_or(String::new(), |on| format!("(0||DependStyles(show_depend|{})())", if on { "Y" } else { "N" }));
    // Print and page settings when the layout keeps them.
    let page = layout.page.as_ref().map(crate::compat_page_setup::write).unwrap_or_default();
    format!(
        "(0||(view_name|{}|view_type|VP_ACT|app_name|ORIONVDBENGINE|user_id|-99|product_id|orion)((0||TaskColumns()({cols}))(0||GroupBys()({groups}))(0||SortBys()({sorts}))(0||Levels()({levels}))(0||GanttSettings({gantt_attrs})({depend}(0||GanttBars()({bars})){gantt_kids})){date_range}{grid}{page}))",
        esc(name)
)
}

#[derive(Deserialize)]
struct Builtin {
    layouts: Vec<Facts>,
}

/// The 22.12 release's built-in Activities layouts as SAM layouts, by name.
pub fn builtin() -> Vec<(String, ActivityLayout, Vec<String>)> {
    let data: Builtin = serde_json::from_str(include_str!("../data/compat_builtin_activity_layouts.json")).unwrap_or(Builtin { layouts: vec![] });
    data.layouts
.iter()
.map(|f| {
            let (layout, notes) = to_layout(f);
            (f.name.clone(), layout, notes)
        })
        // SAM's own, beside them: the table and chart as Microsoft Project shows them.
.chain(std::iter::once((crate::task_sheet::NAME.to_owned(), crate::task_sheet::layout(), Vec::new())))
.collect()
}

#[cfg(test)]
mod printlane_band_font_tests {
    use super::*;

    /// The 22.12 release's Classic WBS Layout keeps each level's band colour and font (Levels); they read into the layout's
    /// band fonts and write back the same (printlane).
    #[test]
    fn compat_levels_fonts_and_colours_read_and_write_back() {
        let text = "(0||(view_name|Bands|view_type|VP_ACT)((0||TaskColumns()((0||task_code(width|97)())(0||task_name(width|139)())))(0||GroupBys()((0||Item1(table_name|TASK|join_path|PROJWBS|groupby_type|T|sort_type|ASC|max_level|20|include_all|Y)())))(0||Levels()((0||Item1(back_color|16711680|font_name|Arial|color|65535|size|12|style|Regular, Bold)())(0||Item2(back_color|8454016|font_name|Arial|color|0|size|11|style|Regular, Bold)())(0||Item3(back_color|12632256|font_name|Tahoma|color|16777215|size|9|style|Regular, Italic)())))))";
        let read = facts(text).unwrap();
        assert_eq!(read.band_fonts.len(), 3);
        let first = &read.band_fonts[0];
        assert_eq!((first.face.as_str(), first.bold, first.color.as_str(), first.back.as_deref()), ("Arial", true, "#FFFF00", Some("#0000FF")));
        assert_eq!(first.size, compat_points_to_sam(12.));
        assert!(read.band_fonts[2].italic && !read.band_fonts[2].bold);
        let (layout, _) = to_layout(&read);
        assert_eq!(layout.band_fonts, read.band_fonts);
        assert!(layout.validate().is_ok());
        let again = facts(&write("Bands", &layout)).unwrap();
        assert_eq!(again.band_fonts, read.band_fonts);
    }

    #[test]
    fn levels_with_colours_only_keep_no_fonts() {
        let text = "(0||(view_name|Plain|view_type|VP_ACT)((0||TaskColumns()((0||task_code(width|97)())))(0||Levels()((0||Item1(back_color|13696976)())))))";
        assert!(facts(text).unwrap().band_fonts.is_empty());
    }
}

#[cfg(test)]
mod uifit4a_tests {
    use super::*;
    use crate::layouts::{BarEnd, LineStyle, ProgressBaseline, SightInterval, TextFont, TimescaleTiers, VerticalLines};

    /// The standard text for the defaults, as its built-in layouts write them (Classic Schedule Layout's parts).
    const COMPAT_DEFAULTS: &str = "(0||(view_name|Defaults|view_type|VP_ACT)((0||TaskColumns()((0||task_code(width|90)())))(0||GanttSettings(show_summary|Y|show_legend|N)((0||GanttBars()((0||Remaining Work(start_source_field|restart_date|end_source_field|reend_date|row_position|1)((0||MidRect(height|8|shape|1|color|16711680|border_color|0|brush_style|0)())))(0||Milestone(start_source_field|start_date|end_source_field|end_date|row_position|1)((0||StartPoint(height|8|shape|4|color|0|border_color|0|brush_style|0)())(0||EndPoint(height|8|shape|4|color|0|border_color|0|brush_style|0)())))))(0||gantt_bar_notebook_size()())(0||SightLines()((0||Horizontal()((0||Major(Enabled|N|Style|0)())(0||Minor(Enabled|Y|Style|2|Frequency|5)())))(0||Vertical()((0||Major(Enabled|N|Style|0|Frequency|1|Interval|Q)())(0||Minor(Enabled|Y|Style|2|Frequency|1|Interval|M)())))))))(0||GridSettings(show_icons|N)((0||DataStyle(font_name|MS Sans Serif|color|-2147483640|size|8|style||CharSet|1|back_color|-2147483643|row_height|18)())))(0||DateRange(start_date|PS|date_scale|4|date_offset_type|N)((0||timescale()())))))";

    #[test]
    fn optimized_row_height_round_trips_with_its_line_limit() {
        let mut layout = ActivityLayout::default();
        layout.table.optimize_rows = true;
        layout.table.max_lines = Some(3);
        let text = write("R", &layout);
        assert!(text.contains("Optimize_row_height|Y|Do_not_exceed|Y|Max_lines_per_row|3"), "{text}");
        let (back, _) = to_layout(&facts(&text).unwrap());
        assert!(back.table.optimize_rows && back.table.max_lines == Some(3) && back.table.row_height.is_none());
        layout.table.max_lines = None;
        let (back, _) = to_layout(&facts(&write("R", &layout)).unwrap());
        assert!(back.table.optimize_rows && back.table.max_lines.is_none());
    }
    #[test]
    fn bar_labels_round_trip_with_their_positions() {
        use crate::layouts::{BarKind, BarLabel, BarLabelEntry, LabelSide};
        let mut layout = ActivityLayout::default();
        let set = crate::layouts::BarSetting {
            label: Some(BarLabel::Name),
            label_side: Some(LabelSide::Above),
            extra_labels: vec![BarLabelEntry { position: LabelSide::Right, field: BarLabel::Finish }, BarLabelEntry { position: LabelSide::InsideStart, field: BarLabel::Duration }],
..Default::default()
        };
        layout.gantt.bars.insert(BarKind::Planned, set);
        let text = write("L", &layout);
        assert!(text.contains("task_name(position|A)") && text.contains("end_date(position|R)") && text.contains("target_drtn_hr_cnt(position|IS)"), "{text}");
        let (back, _) = to_layout(&facts(&text).unwrap());
        let r = back.gantt.resolved(BarKind::Planned);
        assert_eq!((r.label, r.label_side), (BarLabel::Name, LabelSide::Above));
        assert_eq!(r.extra_labels, vec![BarLabelEntry { position: LabelSide::Right, field: BarLabel::Finish }, BarLabelEntry { position: LabelSide::InsideStart, field: BarLabel::Duration }]);
        assert!(back.uses_version_5());
    }
    #[test]
    fn reference_default_chart_settings_keep_sams_defaults() {
        let f = facts(COMPAT_DEFAULTS).unwrap();
        assert!(f.options.is_none() && f.timescale.is_none() && f.table.is_none(), "{f:?}");
        let (layout, notes) = to_layout(&f);
        assert!(layout.gantt.options.is_default() && layout.gantt.timescale.is_default() && layout.table.is_default(), "{notes:?}");
        // The milestone's two diamonds: the start is SAM's own diamond, the finish one is added.
        let m = layout.gantt.resolved(BarKind::Milestone);
        assert_eq!((m.start.map(|e| e.shape), m.end.map(|e| e.shape)), (Some(4), Some(4)));
        assert_eq!(layout.gantt.resolved(BarKind::Planned).middle_shape, 1);
        assert_eq!(layout.gantt.order, [BarKind::Planned, BarKind::Milestone], "The standard list, in its order");
        assert!(!layout.gantt.drawn(BarKind::Critical), "a bar the standard behaviour does not list is not drawn");
    }

    /// The 25.12 release: the Relationship Lines button is GanttSettings > DependStyles show_depend|Y/N.
    #[test]
    fn relationship_lines_button_reads_and_writes_back_as_show_depend() {
        for on in [true, false] {
            let mut layout = ActivityLayout::default();
            layout.gantt.relationship_lines = Some(on);
            let text = write("Lines", &layout);
            assert!(text.contains(&format!("DependStyles(show_depend|{})", if on { "Y" } else { "N" })), "{text}");
            let (back, notes) = to_layout(&facts(&text).unwrap());
            assert_eq!(back.gantt.relationship_lines, Some(on), "{notes:?}");
        }
        let (none, _) = to_layout(&facts(&write("Plain", &ActivityLayout::default())).unwrap());
        assert_eq!(none.gantt.relationship_lines, None, "a layout that never set the button writes none");
        let compat = "(0||(view_name|Rel off|view_type|VP_ACT)((0||TaskColumns()((0||task_code(width|90)())))(0||GanttSettings(neutral_contex|Activities)((0||DependStyles(show_depend|N)((0||LinkingStyle(color|16711680|style|0|width|1)())))(0||GanttBars()()))))))";
        let (read, _) = to_layout(&facts(compat).unwrap());
        assert_eq!(read.gantt.relationship_lines, Some(false));
    }

    #[test]
    fn show_icons_reads_and_writes_back() {
        let on = COMPAT_DEFAULTS.replace("GridSettings(show_icons|N)", "GridSettings(show_icons|Y)");
        let (layout, _) = to_layout(&facts(&on).unwrap());
        assert!(layout.table.show_icons);
        let layout = layout.migrated();
        layout.validate().unwrap();
        let text = write("Icons", &layout);
        assert!(text.contains("GridSettings(show_icons|Y)"), "{text}");
        let (back, _) = to_layout(&facts(&text).unwrap());
        assert!(back.table.show_icons);
        let (plain, _) = to_layout(&facts(COMPAT_DEFAULTS).unwrap());
        assert!(!plain.table.show_icons && plain.table.is_default());
    }

    /// The standard Bars > Bar Settings tab: a bar's summary and show_collapsed attributes read and
    /// write back; a bar without them keeps its kind's default (only the summary bar on the grouping bands, only the
    #[test]
    fn bar_settings_grouping_band_reads_and_writes_back() {
        let plain_bar = "(0||Remaining Work(start_source_field|restart_date|end_source_field|reend_date|row_position|1)";
        assert!(COMPAT_DEFAULTS.contains(plain_bar));
        let text = COMPAT_DEFAULTS.replace(plain_bar, "(0||Remaining Work(start_source_field|restart_date|end_source_field|reend_date|row_position|1|summary|Y|show_collapsed|Y)");
        let (layout, _) = to_layout(&facts(&text).unwrap());
        let r = layout.gantt.resolved(BarKind::Planned);
        assert!(r.group_band && r.when_collapsed);
        assert!(layout.uses_version_5());
        let layout = layout.migrated();
        layout.validate().unwrap();
        let written = write("Bands", &layout);
        assert!(written.contains("row_position|1|summary|Y|show_collapsed|Y)"), "{written}");
        let (back, _) = to_layout(&facts(&written).unwrap());
        let b = back.gantt.resolved(BarKind::Planned);
        assert!(b.group_band && b.when_collapsed);
        let (plain, _) = to_layout(&facts(COMPAT_DEFAULTS).unwrap());
        let (p, m) = (plain.gantt.resolved(BarKind::Planned), plain.gantt.resolved(BarKind::Milestone));
        assert!(!p.group_band && !p.when_collapsed && !m.group_band && !m.when_collapsed);
        assert!(plain.gantt.resolved(BarKind::WbsSummary).group_band && plain.gantt.resolved(BarKind::Critical).when_collapsed);
    }

    #[test]
    fn legend_sight_lines_time_scale_and_table_font_read_and_write_back() {
        let mut layout = ActivityLayout::default();
        let o = &mut layout.gantt.options;
        o.show_legend = true;
        o.notebook_width = 160;
        o.notebook_height = 70;
        o.progress_baseline = ProgressBaseline::Primary;
        o.minor_rows = Some((3, LineStyle::Dash));
        o.major_columns = Some(VerticalLines { every: 2, interval: SightInterval::Week, style: LineStyle::DashDot, from: "2026-11-02".into() });
        o.minor_columns = Some(VerticalLines { every: 6, interval: SightInterval::Hour, style: LineStyle::Dot, from: "PS".into() });
        layout.gantt.timescale.tiers = Some(TimescaleTiers::DayHour);
        layout.gantt.timescale.start = Some("DD".into());
        layout.gantt.timescale.font = Some(TextFont { face: "Arial".into(), size: 12, bold: true, italic: false, underline: false, strikeout: false, color: "#B84237".into(), back: Some("#FFFFE0".into()) });
        layout.table.font_face = Some("Tahoma".into());
        layout.table.font_italic = true;
        layout.table.font_size = Some(16);
        layout.table.font_color = Some("#223746".into());
        layout.table.back_color = Some("#F0F8FF".into());
        let set = layout.gantt.bars.entry(BarKind::WbsSummary).or_default();
        set.name = Some("Summary band".into());
        set.middle_shape = Some(2);
        set.start = Some(BarEnd { shape: 2, ..Default::default() });
        set.end = Some(BarEnd { shape: 13, color: Some("#FFFF00".into()), pattern: 0 });
        layout.gantt.order = vec![BarKind::Baseline, BarKind::Planned, BarKind::Critical, BarKind::Milestone, BarKind::WbsSummary];
        let layout = layout.migrated();
        layout.validate().unwrap();
        let text = write("Round trip", &layout);
        assert!(text.contains("show_legend|Y") && text.contains("gantt_bar_notebook_size(width|160|height|70)"), "{text}");
        assert!(text.contains("Minor(Enabled|Y|Style|1|Frequency|3)") && text.contains("Interval|H"), "{text}");
        assert!(text.contains("DateRange(start_date|DD|date_scale|8|") && text.contains("major_date_unit|D|minor_date_unit|H"), "{text}");
        assert!(text.contains("DataStyle(font_name|Tahoma|") && text.contains("|size|12|style|Italic|"), "{text}");
        assert!(text.contains("(0||Summary band(start_source_field|start_date|end_source_field|end_date"), "{text}");
        let f = facts(&text).unwrap();
        let (back, notes) = to_layout(&f);
        let o = &back.gantt.options;
        assert!(o.show_legend && (o.notebook_width, o.notebook_height) == (160, 70), "{notes:?}");
        assert_eq!(o.minor_rows, Some((3, LineStyle::Dash)));
        assert_eq!(o.major_columns, layout.gantt.options.major_columns);
        assert_eq!(o.minor_columns, layout.gantt.options.minor_columns);
        assert_eq!(back.gantt.timescale.tiers, Some(TimescaleTiers::DayHour));
        assert_eq!(back.gantt.timescale.start.as_deref(), Some("DD"));
        assert_eq!(back.gantt.timescale.font, layout.gantt.timescale.font);
        assert_eq!((back.table.font_face.as_deref(), back.table.font_italic, back.table.font_size), (Some("Tahoma"), true, Some(16)));
        assert_eq!((back.table.font_color.as_deref(), back.table.back_color.as_deref()), (Some("#223746"), Some("#F0F8FF")));
        assert_eq!(back.gantt.order, layout.gantt.order);
        let s = back.gantt.resolved(BarKind::WbsSummary);
        assert_eq!((s.name.as_str(), s.middle_shape, s.start.map(|e| e.shape), s.end.as_ref().map(|e| (e.shape, e.color.clone()))), ("Summary band", 2, Some(2), Some((13, Some("#FFFF00".to_string())))));
        // The progress line's baseline has no key SAM read; it stays SAM's.
        assert_eq!(back.gantt.options.progress_baseline, ProgressBaseline::Project);
        assert_eq!(back.version, crate::layouts::LAYOUT_VERSION);
    }

    #[test]
    fn day_numbers_and_unknown_codes_are_read_in_words() {
        assert_eq!(ole_day("36369").as_deref(), Some("1999-07-28"));
        assert_eq!(day_ole("1999-07-28"), Some(36369));
        let text = COMPAT_DEFAULTS.replace("start_date|PS|date_scale|4", "start_date|36369|date_scale|3").replace("shape|1|color|16711680", "shape|9|color|16711680");
        let f = facts(&text).unwrap();
        let t = f.timescale.clone().unwrap();
        assert_eq!((t.start.as_deref(), t.tiers), (Some("1999-07-28"), Some(TimescaleTiers::QuarterMonth)));
        let (layout, notes) = to_layout(&f);
        assert!(notes.iter().any(|n| n.contains("bar shape 9")), "{notes:?}");
        assert_eq!(layout.gantt.resolved(BarKind::Planned).middle_shape, 1);
    }
}

#[cfg(test)]
mod layout_cost_column_tests {
    /// The standard Budgeted Total Cost is target_cost in its layout files (built-in Costs - Budgeted layout), both ways.
    #[test]
    fn budgeted_total_cost_reads_and_writes_as_target_cost() {
        use crate::layouts::ActivityColumn as C;
        assert_eq!(super::column_of("target_cost"), Some(C::BudgetedTotalCost));
        assert_eq!(super::field_of(C::BudgetedTotalCost), Some("target_cost"));
        assert!(C::ALL.contains(&C::BudgetedTotalCost));
        assert_eq!(C::BudgetedTotalCost.compat_align(), crate::layouts::ColumnAlign::Right);
    }
}
