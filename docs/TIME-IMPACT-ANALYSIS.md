# Time Impact Analysis

Tools > Time Impact Analysis... measures what an event does to the finish, for a prospective extension-of-time request.

Code: `crates/commands/src/time_impact/` (report.rs the types, the run, saved analyses, export; it reuses Window Analysis's update reading, calculation view and working-day measure). Command line: `sam-scheduler time-impact`. Agent operations: `time_impact.run` and the saved-analysis operations. Desktop: `apps/desktop/src/time_impact_ui.rs`.

* The update: the open project as saved, a baseline of it, or an MPP, XER or XML file, read only. The event: its name and the date notice was given. The fragment: the new activities the event brings (ID, name, duration in working days, calendar) and how they tie in (predecessor, successor, type, lag; each end an activity of the update or of the fragment). An ID the update already has, a tie to an unknown activity and a relationship loop are refused in plain words. A tie into an activity that is already finished is left out of the calculation (a finished activity's dates are fixed, so nothing can push it) and the result's notes name it.
* SAM calculates a copy of the update twice at its data date with its own schedule options: without the fragment and with it. The update itself is never changed.
* Delay: working days from the finish without the event to the finish with it (positive is later). Added: the longest chain through the fragment's own activities. Float used: added minus delay, never below 0 nor above added.
* Milestones: each one's finish without and with the event, and how far it moved. The driving path through the event: the longest path when it passes through the fragment, otherwise the chain that drives from the fragment to the finish, the fragment's activities in bold.
* Saved analyses are kept inside the workspace file (a backup or copy of the workspace carries them) with the update's fingerprint, the fragment, the settings and the analyst's notes; opening one names an update whose file changed. From the command line `--save NAME` refuses a name that is already saved unless `--replace` is added; the desktop does the same for a new analysis. Export: HTML, Excel, PDF or JSON, from the desktop and from the command line.

## Saved analyses on a shared project

On a project on SAM's shared server a saved analysis is kept on the server (a `time-impact` record named as the analysis, the same JSON as the local record), so the whole team opens, adds notes to and deletes the same analyses. A save made from an older open is refused in plain words ("Someone else changed this since you opened it: ...") and changes nothing. See docs/COMMAND-LINE-AND-MCP.md, "Shared records".
