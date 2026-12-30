//! The built-in layout that shows a project the way Microsoft Project does when it opens a file: the view Gantt Chart with the table
//! Entry. Every column, width, colour and bar here
//! was read from Project 2024 itself, not drawn from memory: evidence r152-project-look, NOTES.md. How the rows and bars are drawn
//! that no other layout has: `TableLook::task_list`, `GanttSettings::task_bars` (crates/ui-kit/src/task_sheet.rs).
use crate::layouts::{ActivityColumn as C, ActivityGrouping, ActivityLayout, BarKind, BarLabel, BarSetting, ColumnAlign, LabelSide};

/// The layout's name in the list of built-in layouts.
pub const NAME: &str = "Microsoft Project";

/// Project's own colours on a white sheet.
pub const TASK: &str = "#8ABBED";
pub const PROGRESS: &str = "#3B87D4";
pub const SUMMARY: &str = "#545454";
pub const PROJECT_SUMMARY: &str = "#B6B6B6";
pub const MILESTONE: &str = "#545454";
pub const LINK: &str = "#267CD3";
pub const DEADLINE: &str = "#86BE3C";
pub const START_LINE: &str = "#A2A2A2";
pub const GRID: &str = "#E1E1E1";

fn page() -> crate::page_setup::PageSetup {
    use crate::page_setup::{Align, Band, Fit, IncludeOn, PageSetup, Paper, Paragraph, Section, SectionContent, html_of};
    let words = |lines: &[&str], align: Align| SectionContent::Text { html: html_of(&lines.iter().map(|text| Paragraph { align, size: 8., bold: false, italic: false, text: (*text).into() }).collect::<Vec<_>>()) };
    PageSetup {
        paper: Paper::Letter,
        landscape: true,
        fit: Fit::Timescale { wide: 1 },
        header_band: None,
        header: String::new(),
        footer: String::new(),
        footer_band: Some(Band { include_on: IncludeOn::AllPages, height_in: 0.6, dividers: true, sections: vec![
            Section { width: 130, content: words(&["[project_name]", "[date]"], Align::Left) },
            Section { width: 330, content: SectionContent::GanttLegend },
            Section { width: 90, content: words(&["Page [page_number] of [total_pages]"], Align::Right) },
        ] }),
..PageSetup::default()
    }
}

pub fn layout() -> ActivityLayout {
    let columns = [
        // Project's widths are 6, 6, 9, 24, 13, 13, 13, 17 and 17 characters. It breaks a long name or date over several lines; SAM's
        // rows have one line, so those columns are as wide as that line needs.
        (C::Id, 44, Some("ID")),
        (C::Indicators, 40, None),
        (C::TaskMode, 52, None),
        (C::Name, 270, Some("Task Name")),
        (C::OriginalDurationHours, 82, Some("Duration")),
        (C::Start, 118, None),
        (C::Finish, 118, None),
        (C::Predecessors, 118, None),
        (C::Resources, 200, Some("Resource Names")),
    ];
    let mut layout = ActivityLayout {
        columns: columns.iter().map(|(c, ..)| *c).collect(),
        grouping: ActivityGrouping::Wbs,
        widths: columns.iter().map(|(c, w, _)| (*c, *w)).collect(),
..ActivityLayout::default()
    };
    let table = &mut layout.table;
    table.titles = columns.iter().filter_map(|(c, _, title)| Some((*c, (*title)?.to_owned()))).collect();
    // Everything stands at the left, durations too; the row numbers in the middle.
    table.align = [(C::Id, ColumnAlign::Center), (C::OriginalDurationHours, ColumnAlign::Left)].into();
    // Calibri 11, in rows of one line.
    table.font_face = Some("Calibri".into());
    table.font_size = Some(14);
    table.row_height = Some(22);
    table.task_list = true;

    let gantt = &mut layout.gantt;
    gantt.task_bars = true;
    gantt.relationship_lines = Some(true);
    gantt.driving_lines = Some(false);
    let bar = |color: &str, label: BarLabel| BarSetting { color: Some(color.into()), label: Some(label), label_side: Some(LabelSide::Right), ..BarSetting::default() };
    // A critical task looks like any other: Project colours it only when asked to (Format > Critical Tasks).
    gantt.bars = [
        (BarKind::Planned, BarSetting { neck_activity: Some(true), ..bar(TASK, BarLabel::Resources) }),
        (BarKind::LevelOfEffort, bar(TASK, BarLabel::Resources)),
        (BarKind::Actual, bar(PROGRESS, BarLabel::None)),
        (BarKind::Critical, BarSetting { show: Some(false), ..BarSetting::default() }),
        (BarKind::Milestone, bar(MILESTONE, BarLabel::StartDay)),
        (BarKind::WbsSummary, bar(SUMMARY, BarLabel::None)),
    ]
.into();
    // On paper: a sheet on its side, the whole time from left to right on one page, and under it the project, the day and the legend.
    layout.page = Some(page());
    // No lines behind the bars.
    gantt.options.minor_rows = None;
    gantt.options.minor_columns = None;
    layout.migrated()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_layout_is_valid_is_built_in_and_comes_back_from_its_text() {
        let own = layout();
        own.validate().unwrap();
        assert_eq!(own.version, crate::layouts::LAYOUT_VERSION);
        assert_eq!(serde_json::from_str::<ActivityLayout>(&serde_json::to_string(&own).unwrap()).unwrap(), own);
        let built_in = crate::compat_layout::builtin();
        assert_eq!(built_in.iter().filter(|(name, ..)| name == NAME).map(|(_, l, _)| l).collect::<Vec<_>>(), [&own]);
        let titles: Vec<_> = own.columns.iter().map(|c| own.column_title(*c)).collect();
        assert_eq!(titles, ["ID", "Indicators", "Task Mode", "Task Name", "Duration", "Start", "Finish", "Predecessors", "Resource Names"]);
        assert!(!own.gantt.drawn(BarKind::Critical), "80 of the 108 tasks of the file it was read from are critical, and every bar is blue");
    }

    #[test]
    fn a_layout_without_the_new_switches_is_written_as_before() {
        let text = serde_json::to_string(&ActivityLayout::default()).unwrap();
        assert!(!text.contains("task_list") && !text.contains("task_bars"), "{text}");
        let mut only_bars = ActivityLayout::default();
        only_bars.gantt.task_bars = true;
        assert_eq!(only_bars.migrated().version, crate::layouts::LAYOUT_VERSION);
    }
}
