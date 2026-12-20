# Schedule Reports

Tools > Schedule Reports... prints the six reports a planner uses for the update and the submission, from the project's current calculation. Nothing is written into the project.

SAM stores each Arabic or Hebrew name in reading order for copying and searching, including spaces, numbers and Latin words. Some PDF readers work out the order from the page instead. If a reader joins words, reverses letters or moves a phrase such as `Phase 2`, copy the name from the HTML or Excel report. Those reports also show letters that appear as empty boxes in the PDF.

Code: `crates/commands/src/schedule_reports/` (one module per report) and the report page writer `crates/commands/src/report_page/` (pages as marks, PDF, HTML, Excel), which also prints Schedule Health, Time Impact Analysis and the Submission Pack's changes. Command line: `sam-scheduler schedule-report`. Agent operation: `schedule_report.run`. Desktop: `apps/desktop/src/schedule_reports_ui.rs` (Print Preview draws the writer's own marks, so what is previewed is what is printed).

* Look-Ahead: unfinished work that starts or runs by the end of the period (the next 3 weeks from the data date, the next 6 weeks, or from / to), by WBS, with daily bars (critical red, the done share dark, baseline bars thin when chosen).
* Progress This Period: what started, finished or progressed since the last recorded submission's data date (the days after it), or from a date you give (that day counts) to a date.
* Critical Activities: the longest path in order, then activities with little total float (10 working days or less unless chosen otherwise).
* Milestones: every milestone with its baseline and forecast dates, variance and status.
* Baseline Variance: the project finish against the baseline, then each activity's start and finish variance, largest finish slip first. Variance is in working days of the project's default calendar and is negative when later than the baseline.
* Open Ends and Constraints: activities missing a predecessor or a successor, and every constraint, with the reasons marked deliberate in Schedule Health.

Every page has the same title block and footer ("Calculated by SAM Scheduler from the project as saved; nothing was changed." and the page count). Paper: A3, A4, Letter or Tabloid, landscape or portrait; a table's headings repeat on every page and a WBS band never ends a page. Add to Submission Pack keeps the chosen report and its options for the project's next pack.
