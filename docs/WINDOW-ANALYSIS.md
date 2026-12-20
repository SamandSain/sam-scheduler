# Window Analysis

Windows (time-slice) analysis with the half-step split, as the recognised recommended practice for forensic schedule analysis names the methods. A planner loads a project's schedule updates, ordered by data date, and reads for each window (the time between two updates) how far the forecast finish moved, which longest-path activities moved it, and how much came from progress against the planner's own revisions. SAM measures where time went; who caused it is the analyst's call, so each window carries only the analyst's own cause code and note, never SAM's verdict.

Code: `crates/commands/src/window_analysis/` (report.rs the types, updates.rs loading, measure.rs the calculated view and units, half_step.rs, checks.rs, paths.rs, progress.rs, revisions.rs, saved.rs, export.rs, mod.rs the run). Command line: `sam-scheduler window-analysis` (docs/COMMAND-LINE-AND-MCP.md). Agent operation: `window_analysis.run`.

## The rules of every measure

* Updates are ordered by data date. Two with one data date, or of different projects, are refused with the reason.
* Each update is recalculated by SAM at its own data date with its own saved options; the file's own dates stay beside SAM's.
* Window i is (update i, update i+1). Finish at start is SAM's finish of update i, at end of update i+1. Movement is the working days between them on the window's calendar (default: the earlier update's project default calendar; or calendar days); positive is later. Cumulative is the sum from the first window.
* Half-step of a window: update i's activities, relationships, durations, constraints and calendars with update i+1's progress (status, actual dates, remaining duration once started, percent complete, suspend and resume) for every activity in both; activities only in i+1 are left out, activities only in i keep their values; the data date is i+1's. Progress effect is the half-step finish minus the finish at start; revision effect is the finish at end minus the half-step finish. They add up to the movement exactly in minutes (`split_adds_up`). Assignment-level progress is not carried into the half-step.
* Driving path: the longest path of each update in path order (SAM's longest path; where it is not calculated for the network, the activities with no total float stand in and the window says so). The window's driving activity is the one on the end path whose own finish moved most beyond what its on-path predecessors moved. The path moved when the end path shares no activity with the start path before the project finish, or its first non-shared activity is new.
* Progress tab: activities update i planned to start, finish or progress between the two data dates, against update i+1: on plan, behind (with its finish movement), early, not started, removed.
* Revisions tab: every non-progress change between the two updates, from the stored-input comparison, each marked when on the end path, with its effect where it is.
* Update checks: open starts and finishes, mandatory constraints, out-of-sequence progress, actual dates after the data date, SAM against the file, measured milestones present.

## Saved analyses

One record per analysis inside the workspace file (a backup or copy of the workspace carries it): the request, the last report, each update's source and SHA-256. Opening one names an update whose file changed.

## Submissions as updates

Add Submissions (0.4) lists the open project's recorded Submission Packs as updates: each pack's own copy of the XER it submitted (kept in the workspace, written out as a file beside it when the analysis reads it), named as the pack was named, so the windows run between what was actually submitted.
