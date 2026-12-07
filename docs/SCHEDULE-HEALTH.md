# Schedule Health

Tools > Schedule Health... runs the 14 standard schedule checks on the open project as it is now, before a planner trusts or submits it. It writes nothing into the project.

Code: `crates/commands/src/schedule_health/` (report.rs the types, the run, the critical path test, the index, review items, marks, export); pages for printing in `crates/commands/src/printed_pages.rs`. Command line: `sam-scheduler health` (docs/COMMAND-LINE-AND-MCP.md). Agent operations: `schedule_health.run`, `schedule_health.marks`, `schedule_health.mark`, `schedule_health.unmark`. Desktop: `apps/desktop/src/schedule_health_ui.rs` and `schedule_health_view.rs`.

## The checks

1 Logic, 2 Leads, 3 Lags, 4 Relationship types, 5 Hard constraints, 6 High float, 7 Negative float, 8 High duration, 9 Invalid dates, 10 Resources, 11 Missed activities, 12 Critical path test, 13 Critical path length index, 14 Baseline execution index.

* Checks 1 to 11 and 14 are Check Schedule's own results with the project's saved Check Schedule Parameters (thresholds and targets), so the two windows always agree. A check that needs what the project lacks (a baseline, a calculation) is not counted and says why: never a silent pass or fail.
* 12 Critical path test: in a copy of the project, 600 working days are added to the remaining duration of the first unfinished activity on the longest path, and the copy is recalculated with the project's own options at its data date. When the longest path begins at an activity a constraint holds (a Mandatory Finish on a milestone, say), the test starts upstream, at the first unfinished activity of the work leading into it, because a delay there is exactly what the constraint hides. An unbroken path moves the finish by all 600 days. When it moves less, the window walks the path from the tested activity and names the first activity that moved less, and why: its own constraint, an open end, a lag or relationship type into the next path activity, or another path driving the next one.
* 13 Critical path length index: (path length + float to the finish target) / path length, in working days on the project's default calendar. The target is the project's Must Finish By, otherwise its baseline's finish; target 0.95 or more. With neither, it is not counted.
* Fix first lists the failing checks by what each failure does to the dates: 12, 7, 1, 5, 2, 3, 4, 6, 8, 9, 11, 14, 13, 10.

## Review items

Not counted in the 14, but a reviewer will ask about them: dangling starts and finishes (an unfinished activity whose start no finish-to-start or start-to-start drives, or whose finish drives no finish-to-start or finish-to-finish), start-to-finish relationships, level of effort activities missing a predecessor or a successor, and out-of-sequence progress.

## Marked deliberate

A planner marks an item that fails on purpose (a contract date, a supplier's lead time) with the reason. It stays counted; the window, every export and the Submission Pack show it as deliberate with the reason. Marks are kept in `<workspace folder>\schedule-health\<project id>.json`; a mark whose item no longer fails is listed so it can be removed.

## Export

HTML, Excel (the summary, then one sheet per failed check), PDF, or JSON (the same data the command line and MCP return), with or without the items, how to fix each check, and the review items and marks.
