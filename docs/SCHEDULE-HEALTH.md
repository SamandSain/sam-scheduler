# Schedule Health

Tools > Schedule Health... runs the 14 standard schedule checks on the open project as it is now, before a planner trusts or submits it. It writes nothing into the project.

Code: `crates/commands/src/schedule_health/` (report.rs the types, the run, the critical path test, the index, review items, marks, export); pages for printing in `crates/commands/src/printed_pages.rs`. Command line: `sam-scheduler health` (docs/COMMAND-LINE-AND-MCP.md). Agent operations: `schedule_health.run`, `schedule_health.marks`, `schedule_health.mark`, `schedule_health.unmark`. Desktop: `apps/desktop/src/schedule_health_ui.rs` and `schedule_health_view.rs`.

## The checks

1 Logic, 2 Leads, 3 Lags, 4 Relationship types, 5 Hard constraints, 6 High float, 7 Negative float, 8 High duration, 9 Invalid dates, 10 Resources, 11 Missed activities, 12 Critical path test, 13 Critical path length index, 14 Baseline execution index.

* The limits are those of the published 14-point standard, read from its own text (DCMA-EA PAM 200.1, July 2012, section 4): 5% or less for 1, 3, 5, 6, 8 and 11; none for 2, 7, 9 and 10; 90% or more for 4; 0.95 or more for 13 and 14. A target the planner changed in Check Schedule Parameters is used instead; one left at Check Schedule's default is not, because some of those are stricter than the standard (hard constraints and high float under 1%) and some looser (leads, negative float and invalid dates under 1%). Thresholds (44 working days) are Check Schedule's. Three checks also count as the standard does. 5 Hard constraints counts Start On or Before and Finish On or Before too, which the standard names as hard. 10 Resources counts unfinished activities, and is not counted when no activity carries a resource or a cost: The standard does not ask for a loaded schedule. 11 Missed activities counts only the work the baseline has due by the data date. Known differences left: 8 High duration reads the remaining duration, the standard the baseline duration of work in its detail planning period.
* Checks 1 to 11 and 14 start from Check Schedule's results, with one more deliberate difference in check 1 Logic: Health leaves out the project's one start milestone with no predecessor and its one finish milestone with no successor (a schedule has to start and end somewhere), while Check Schedule counts them as its report always has. So Health's Logic can read one or two fewer than Check Schedule's on the same project; when a project has several open starts or ends, or ends on an ordinary activity, both count every one. A check that needs what the project lacks (a baseline, a calculation) is not counted and says why: never a silent pass or fail. The second difference is for a project with no baseline: Health does not count check 11 Missed activities (Late Activities) or check 14 Baseline execution index and says "needs a baseline" for each, while Check Schedule, which keeps its long-standing method and says so in its own notes, still shows Late Activities and the Baseline Execution Index as counted results (measured against the project's own planned dates) for the same project. Read those two Check Schedule rows as informal figures when the project has no baseline.
* 12 Critical path test: in a copy of the project, 600 working days are added to the remaining duration of the first unfinished activity on the longest path, and the copy is recalculated with the project's own options at its data date. When the longest path begins at an activity a constraint holds (a Mandatory Finish on a milestone, say), the test starts upstream, at the first unfinished activity of the work leading into it, because a delay there is exactly what the constraint hides. An unbroken path moves the finish by all 600 days. When it moves less, the window walks the path from the tested activity and names the first activity that moved less, and why: its own constraint, an open end, a lag or relationship type into the next path activity, or another path driving the next one.
* 13 Critical path length index: (path length + float to the finish target) / path length, in working days on the project's default calendar. The target is the project's Must Finish By, otherwise its baseline's finish; target 0.95 or more. With neither, it is not counted.
* Fix first lists the failing checks by what each failure does to the dates: 12, 7, 1, 5, 2, 3, 4, 6, 8, 9, 11, 14, 13, 10.

## Review items

Not counted in the 14, but a reviewer will ask about them: dangling starts and finishes (an unfinished activity whose start no finish-to-start or start-to-start drives, or whose finish drives no finish-to-start or finish-to-finish), start-to-finish relationships, level of effort activities missing a predecessor or a successor, and out-of-sequence progress.

## Marked deliberate

A planner marks an item that fails on purpose (a contract date, a supplier's lead time) with the reason. It stays counted; the window, every export and the Submission Pack show it as deliberate with the reason. Marks are kept inside the workspace file (a backup or copy of the workspace carries them); a mark whose item no longer fails is listed so it can be removed.

## Export

HTML, Excel (the summary, then one sheet per failed check), PDF, or JSON (the same data the command line and MCP return), with or without the items, how to fix each check, and the review items and marks.

## Marks on a shared project

On a project on SAM's shared server the deliberate marks are the team's: they are kept on the server (a `health-marks` record of the project, the same JSON as the local file), not in a file on one computer. One scheduler marks an item deliberate and the next person sees it, in the window, every export and the Submission Pack. Two people marking different items both keep their marks; reading them needs the project's read access and changing them the privilege to edit activities. See docs/COMMAND-LINE-AND-MCP.md, "Shared records".
