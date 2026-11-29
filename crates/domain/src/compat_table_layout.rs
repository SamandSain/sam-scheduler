//! INTERFACE-013). The node format is the one `compat_layout` parses; these views keep their columns in `Columns`,
//! their groups in `GroupBys` (a `join_path` such as OBS, RSRC or PROJWBS, or a `source_field`) and their sorts
//! in `SortBys`. The field names and the seven built-in layouts (101 to 107) were read from the 22.12 release's empty-database
//! seed; SAM keeps only facts of them
//! (data/compat_builtin_table_layouts.json: names, field names, groups and sorts), never the standard text.
//!
//! `read` turns such text into a SAM table layout and names what SAM's tables cannot show; `write` turns a SAM
//! views, the assignment resource field name, and the standard treatment of a group by WBS inside the WBS window.
use crate::compat_layout::{parse, Node};
use crate::planner_profiles::{Column, Layout, SortKey, View};
use serde::{Deserialize, Serialize};

/// The view_type of a SAM table view.
pub fn view_type(view: View) -> &'static str {
    match view {
        View::Projects => "VP_PROJ",
        View::Wbs => "VP_WBS",
        View::Assignments => "VP_ASSGN",
    }
}

pub fn view_of(view_type: &str) -> Option<View> {
    match view_type.trim().to_ascii_uppercase().as_str() {
        "VP_PROJ" => Some(View::Projects),
        "VP_WBS" => Some(View::Wbs),
        "VP_ASSGN" => Some(View::Assignments),
        _ => None,
    }
}

/// A field name without its table prefix: `PROJECT\7Cproj_short_name` and `task\7ctask_code` become
/// `proj_short_name` and `task_code` (the standard behaviour writes the joining bar as `\7C`).
pub fn bare_field(name: &str) -> String {
    let lower = name.trim().to_ascii_lowercase().replace("\\7c", "|");
    let lower = lower.strip_prefix("u:").unwrap_or(&lower).to_string();
    lower.rsplit('|').next().unwrap_or_default().to_string()
}

/// field -> SAM table column, per view.
pub fn column_of(view: View, field: &str) -> Option<Column> {
    use Column::*;
    let field = bare_field(field);
    Some(match (view, field.as_str()) {
        (View::Projects, "proj_short_name") => Id,
        (View::Projects, "proj_name") => Name,
        (View::Projects, "plan_start_date") => PlannedStart,
        (View::Projects, "plan_end_date") => MustFinishBy,
        (View::Projects, "data_date" | "last_recalc_date") => DataDate,
        (View::Projects, "status_code") => Status,
        // Inferred from the XER PROJECT table's column names and the PROJECTC<column> pattern of the captured
        // layouts.
        (View::Projects, "priority_num") => LevelingPriority,
        (View::Projects, "checkout_flag") => CheckoutStatus,
        (View::Wbs, "wbs_short_name" | "wbs_concat_name") => Id,
        (View::Wbs, "wbs_name") => Name,
        (View::Wbs, "parent_wbs_id") => Parent,
        (View::Assignments, "task_code") => Activity,
        (View::Assignments, "task_name") => ActivityName,
        (View::Assignments, "rsrc_id" | "rsrc_short_name" | "rsrc_name") => Resource,
        (View::Assignments, "target_qty") => PlannedUnits,
        (View::Assignments, "act_qty") => ActualUnits,
        (View::Assignments, "remain_qty") => RemainingUnits,
        (View::Assignments, "wbs_id") => Wbs,
        (View::Projects | View::Wbs, "obs_id" | "obs_name") => Manager,
        (_, "start_date") => Start,
        (_, "end_date") => Finish,
        _ => return None,
    })
}

/// SAM table column -> the field written for it. `None` for SAM-only columns (EPS, Project Count, filter fields)
/// Total Activities (a count SAM derives from the project; the layout field name of its Number of Activities group was
/// not captured) and the project code columns (a code column is named by the code type's own ID in that database, which a SAM
/// layout cannot know: left unmapped, kept in SAM's own layouts only).
pub fn field_of(view: View, column: Column) -> Option<&'static str> {
    use Column::*;
    Some(match (view, column) {
        (View::Projects, Id) => "PROJECT\\7Cproj_short_name",
        (View::Projects, Name) => "PROJECT\\7Cproj_name",
        (View::Projects, PlannedStart) => "PROJECT\\7Cplan_start_date",
        (View::Projects, MustFinishBy) => "PROJECT\\7Cplan_end_date",
        (View::Projects, DataDate) => "PROJECT\\7Cdata_date",
        (View::Projects, Status) => "status_code",
        (View::Projects, LevelingPriority) => "PROJECT\\7Cpriority_num",
        (View::Projects, CheckoutStatus) => "PROJECT\\7Ccheckout_flag",
        (View::Wbs, Id) => "wbs_short_name",
        (View::Wbs, Name) => "wbs_name",
        (View::Wbs, Parent) => "parent_wbs_id",
        (View::Assignments, Activity) => "task\\7Ctask_code",
        (View::Assignments, ActivityName) => "task\\7Ctask_name",
        (View::Assignments, Resource) => "rsrc_id",
        (View::Assignments, PlannedUnits) => "target_qty",
        (View::Assignments, ActualUnits) => "act_qty",
        (View::Assignments, RemainingUnits) => "remain_qty",
        (View::Assignments, Wbs) => "wbs_id",
        (View::Projects | View::Wbs, Manager) => "obs_id",
        (_, Start) => "start_date",
        (_, Finish) => "end_date",
        _ => return None,
    })
}

/// One group level as SAM keeps its facts.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupFact {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub join_path: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source_field: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub descending: bool,
}

/// The facts of one Projects, WBS or Assignments layout.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableFacts {
    pub name: String,
    pub view_type: String,
    /// field names, in order.
    pub columns: Vec<String>,
    #[serde(default)]
    pub groups: Vec<GroupFact>,
    /// (field, "asc"/"desc")
    #[serde(default)]
    pub sorts: Vec<(String, String)>,
    /// Print and page settings, and what of the standard the page setup cannot hold.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<crate::page_setup::PageSetup>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub page_notes: Vec<String>,
}

fn group_of(view: View, g: &GroupFact) -> Option<Column> {
    let join = g.join_path.trim().to_ascii_uppercase();
    match (view, join.as_str()) {
        (_, "OBS") => return Some(Column::Manager),
        (View::Assignments, "RSRC") => return Some(Column::Resource),
        (View::Projects, "PROJWBS") if g.source_field.is_empty() => return Some(Column::Eps),
        (View::Assignments, "PROJWBS") if g.source_field.is_empty() => return Some(Column::Wbs),
        _ => {}
    }
    if g.source_field.is_empty() {
        return None;
    }
    column_of(view, &g.source_field)
}

/// The facts of layout text for one of the three table views.
pub fn facts(text: &str) -> Result<TableFacts, String> {
    let roots = parse(text)?;
    let first = roots.first().ok_or("This is not a source layout.")?;
    let view_type = first.attr("view_type").unwrap_or_default().to_string();
    if view_of(&view_type).is_none() {
        return Err(format!(
            "This source layout is for the {} view; SAM reads Projects (VP_PROJ), WBS (VP_WBS) and Assignments (VP_ASSGN) layouts here, and Activities layouts in the Activities window.",
            if view_type.is_empty() { "an unnamed" } else { view_type.as_str() }
));
    }
    let name = first.attr("view_name").unwrap_or_default().to_string();
    let find = |n: &str| roots.iter().find_map(|r| r.find(n));
    let columns = find("Columns").map(|c| c.children.iter().map(|x| x.name.clone()).collect()).unwrap_or_default();
    let groups = find("GroupBys")
.map(|g| g.children.iter().map(|x: &Node| GroupFact {
            join_path: x.attr("join_path").unwrap_or_default().to_string(),
            source_field: x.attr("source_field").unwrap_or_default().to_string(),
            descending: x.attr("sort_type") == Some("DESC"),
        }).collect())
.unwrap_or_default();
    let sorts = find("SortBys")
.map(|s| s.children.iter().map(|x| (
            x.attr("source_field").unwrap_or_default().to_string(),
            x.attr("sort_type").unwrap_or("ASC").to_ascii_lowercase(),
)).collect())
.unwrap_or_default();
    let (page, page_notes) = crate::compat_page_setup::read(&roots, true).map_or((None, Vec::new()), |(page, notes)| (Some(page), notes));
    Ok(TableFacts { name, view_type, columns, groups, sorts, page, page_notes })
}

/// A SAM table layout from facts, with the parts SAM's tables cannot show named in the notes.
pub fn to_layout(f: &TableFacts) -> Result<(View, Layout, Vec<String>), String> {
    let view = view_of(&f.view_type).ok_or("This is not a Projects, WBS or Assignments layout.")?;
    let mut layout = Layout::standard(view);
    let mut notes = Vec::new();
    let mut columns = Vec::new();
    for field in &f.columns {
        match column_of(view, field) {
            Some(c) if !columns.contains(&c) => columns.push(c),
            Some(_) => {}
            None => notes.push(format!("Column {} is not in SAM's {} table.", bare_field(field), view.label())),
        }
    }
    if !columns.is_empty() {
        layout.columns = columns;
    } else {
        notes.push(format!("No column of this layout is in SAM's {} table; the standard columns are shown.", view.label()));
    }
    let mut groups = Vec::new();
    for g in &f.groups {
        match group_of(view, g) {
            Some(c) if !groups.contains(&c) && groups.len() < crate::layouts::MAX_GROUP_LEVELS => groups.push(c),
            Some(_) => notes.push("A repeated or further group level was left out.".into()),
            None => notes.push(format!(
                "Grouping by {} is not one SAM offers in {}.",
                if g.source_field.is_empty() { &g.join_path } else { &g.source_field },
                view.label()
)),
        }
    }
    if let Some((first, rest)) = groups.split_first() {
        layout.group = Some(*first);
        layout.group_then = rest.to_vec();
    }
    let mut keys = Vec::new();
    for (field, dir) in &f.sorts {
        match column_of(view, field) {
            Some(column) if !keys.iter().any(|k: &SortKey| k.column == column) && keys.len() < crate::planner_profiles::MAX_SORT_KEYS => {
                keys.push(SortKey { column, descending: dir == "desc" });
            }
            Some(_) => {}
            None => notes.push(format!("Sorting by {} is not one SAM offers in {}.", bare_field(field), view.label())),
        }
    }
    if let Some((first, rest)) = keys.split_first() {
        layout.sort = Some(first.column);
        layout.descending = first.descending;
        layout.sort_then = rest.to_vec();
    }
    // Print and page settings: these windows print their table.
    if let Some(page) = &f.page {
        layout.page = page.clone();
        notes.extend(f.page_notes.iter().cloned());
    }
    layout.validate(view)?;
    Ok((view, layout, notes))
}

/// Read layout text of a Projects, WBS or Assignments layout: (view, layout name, layout, notes).
pub fn read(text: &str) -> Result<(View, String, Layout, Vec<String>), String> {
    let f = facts(text)?;
    let (view, layout, notes) = to_layout(&f)?;
    Ok((view, f.name, layout, notes))
}

fn esc(v: &str) -> String {
    v.replace(['|', '(', ')'], " ")
}

fn group_item(view: View, n: usize, column: Column) -> Option<String> {
    let body = match (view, column) {
        (_, Column::Manager) => "join_path|OBS|groupby_type|T".to_string(),
        (View::Assignments, Column::Resource) => "join_path|RSRC|groupby_type|R".to_string(),
        (View::Projects, Column::Eps) | (View::Assignments, Column::Wbs) => "join_path|PROJWBS|groupby_type|T".to_string(),
        (View::Projects, Column::Status) => "join_path|PROJWBS|source_field|status_code|groupby_type|F".to_string(),
        (_, other) => format!("source_field|{}|groupby_type|F", field_of(view, other)?),
    };
    Some(format!("(0||Item{n}({body}|sort_type|ASC|show_code_value|V)())"))
}

/// layout text for a SAM table layout: columns, group levels and sorts. Columns and groups the standard behaviour has no field
/// for (EPS as a column, Project Count, the filter fields) are left out of the text.
pub fn write(name: &str, view: View, layout: &Layout) -> String {
    let mut cols = String::new();
    for c in &layout.columns {
        if let Some(f) = field_of(view, *c) {
            cols.push_str(&format!("(0||{f}(width|100)())"));
        }
    }
    let mut groups = String::new();
    for (i, column) in layout.groups().enumerate() {
        if let Some(item) = group_item(view, i + 1, column) {
            groups.push_str(&item);
        }
    }
    let mut sorts = String::new();
    for (i, key) in layout.sort_keys().enumerate() {
        if let Some(f) = field_of(view, key.column) {
            sorts.push_str(&format!(
                "(0||Item{}(source_field|{f}|sort_type|{})())",
                i + 1,
                if key.descending { "DESC" } else { "ASC" }
));
        }
    }
    format!(
        "(0||(view_name|{}|view_type|{}|app_name|ORIONVDBENGINE|user_id|-99|product_id|orion)((0||Columns()({cols}))(0||GroupSortBy()((0||GroupBys()({groups}))(0||SortBys()({sorts})))){}))",
        esc(name),
        view_type(view),
        crate::compat_page_setup::write(&layout.page)
)
}

#[derive(Deserialize)]
struct Builtin {
    layouts: Vec<TableFacts>,
}

/// The 22.12 release's built-in Projects, WBS and Assignments layouts as SAM table layouts: (view, name, layout, notes).
pub fn builtin() -> Vec<(View, String, Layout, Vec<String>)> {
    let data: Builtin = serde_json::from_str(include_str!("../data/compat_builtin_table_layouts.json")).unwrap_or(Builtin { layouts: vec![] });
    data.layouts
.iter()
.filter_map(|f| to_layout(f).ok().map(|(view, layout, notes)| (view, f.name.clone(), layout, notes)))
.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const GROUPED_BY_STATUS: &str = "(0||(view_name|Grouped|view_type|VP_PROJ|user_id|-99)((0||Columns()((0||PROJECT\\7Cproj_short_name(width|150)())(0||PROJECT\\7Cproj_name(width|150)())(0||start_date(width|100)())(0||end_date(width|100)())(0||PROJECT\\7Cdata_date(width|100)())))(0||GroupSortBy()((0||GroupBys()((0||Item1(join_path|PROJWBS|source_field|status_code|groupby_type|F|sort_type|ASC)())))(0||SortBys()((0||Item1(source_field|start_date|alternate_sort_enabled|N)())))))))";

    #[test]
    fn projects_grouped_by_status_reads_columns_group_and_sort() {
        let (view, name, layout, notes) = read(GROUPED_BY_STATUS).unwrap();
        assert_eq!(view, View::Projects);
        assert_eq!(name, "Grouped");
        assert_eq!(layout.columns, vec![Column::Id, Column::Name, Column::Start, Column::Finish, Column::DataDate]);
        assert_eq!(layout.group, Some(Column::Status));
        assert_eq!(layout.sort, Some(Column::Start));
        assert!(!layout.descending);
        assert!(notes.is_empty(), "{notes:?}");
    }

    #[test]
    fn wbs_grouped_by_responsible_manager_and_assignments_by_resource() {
        let wbs = "(0||(view_name|Dates|view_type|VP_WBS)((0||Columns()((0||wbs_concat_name(width|150)())(0||wbs_name(width|200)())(0||start_date(width|100)())(0||end_date(width|100)())))(0||GroupSortBy()((0||GroupBys()((0||Item1(join_path|OBS|groupby_type|T|sort_type|ASC)())))))))";
        let (view, _, layout, _) = read(wbs).unwrap();
        assert_eq!(view, View::Wbs);
        assert_eq!(layout.group, Some(Column::Manager));
        assert_eq!(layout.columns, vec![Column::Id, Column::Name, Column::Start, Column::Finish]);
        let assignments = "(0||(view_name|Status|view_type|VP_ASSGN)((0||Columns()((0||task\\7ctask_code(width|90)())(0||task\\7ctask_name(width|257)())(0||target_qty(width|80)())(0||act_qty(width|66)())(0||remain_qty(width|75)())(0||target_cost(width|60)())))(0||GroupSortBy()((0||GroupBys()((0||Item1(join_path|RSRC|groupby_type|R|sort_type|ASC)())))))))";
        let (view, _, layout, notes) = read(assignments).unwrap();
        assert_eq!(view, View::Assignments);
        assert_eq!(layout.group, Some(Column::Resource));
        assert_eq!(layout.columns, vec![Column::Activity, Column::ActivityName, Column::PlannedUnits, Column::ActualUnits, Column::RemainingUnits]);
        assert!(notes.iter().any(|n| n.contains("target_cost")), "{notes:?}");
    }

    #[test]
    fn written_text_reads_back_to_the_same_layout() {
        for view in View::ALL {
            let mut layout = Layout::standard(view);
            layout.columns = view.columns().iter().copied().filter(|c| field_of(view, *c).is_some()).collect();
            let groupable: Vec<Column> = layout.columns.iter().copied().filter(|c| group_item(view, 1, *c).is_some()).take(2).collect();
            layout.group = groupable.first().copied();
            layout.group_then = groupable.get(1).copied().into_iter().collect();
            layout.sort = layout.columns.last().copied();
            layout.descending = true;
            layout.sort_then = vec![SortKey { column: layout.columns[0], descending: false }];
            let text = write("Round trip", view, &layout);
            let (read_view, name, back, notes) = read(&text).unwrap();
            assert_eq!(read_view, view);
            assert_eq!(name, "Round trip");
            assert_eq!(back.columns, layout.columns, "{view:?}");
            assert_eq!(back.groups().collect::<Vec<_>>(), layout.groups().collect::<Vec<_>>(), "{view:?}");
            assert_eq!(back.sort_keys().collect::<Vec<_>>(), layout.sort_keys().collect::<Vec<_>>(), "{view:?}");
            assert!(notes.is_empty(), "{view:?} {notes:?}");
        }
    }

    #[test]
    fn an_activities_layout_is_refused_here() {
        let text = "(0||(view_name|A|view_type|VP_ACT)((0||TaskColumns()())))";
        assert!(read(text).unwrap_err().contains("VP_ACT"));
    }

    #[test]
    fn builtin_offers_the_seven_compat_table_layouts() {
        let all = builtin();
        assert_eq!(all.len(), 7);
        let status = all.iter().find(|(_, n, _, _)| n == "Projects Grouped by Status").unwrap();
        assert_eq!(status.2.group, Some(Column::Status));
        let manager = all.iter().find(|(_, n, _, _)| n == "WBS Dates Grouped by Resp. Manager").unwrap();
        assert_eq!((manager.0, manager.2.group), (View::Wbs, Some(Column::Manager)));
        assert!(all.iter().filter(|(v, ..)| *v == View::Assignments).all(|(_, _, l, _)| l.group == Some(Column::Resource)));
    }
}
